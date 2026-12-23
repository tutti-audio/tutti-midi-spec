//! The reader of Flex Data text (M2-104 sections 7.5.2 and 7.5.9): the
//! [`TextAssembler`] joins the packets of a text message. The writer is
//! the rest of [`flex`].

use crate::Form;
use crate::assembler::{CapacityError, RegionPool, Slot, Step};
use crate::flex;
use crate::flex::{BYTES_PER_PACKET, Packet};
use crate::unicode::BoundedText;
use crate::{Group, Message, Ump};
use tutti_midi1::system;
use tutti_units::Losses;

/// A message in `region`, `len` bytes so far, of the text `of`.
#[derive(Clone, Copy, Debug)]
struct Open {
    region: usize,
    len: usize,
    key: TextKey,
}

/// The message a packet belongs to: its address and kind. A message that was
/// dropped or found invalid skips the remaining packets of the same message
/// up to its `End`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TextKey {
    address: flex::Address,
    kind: flex::Status,
}

/// Where `umps` breaks the rule on interrupting a Flex Data message (M2-104 section 7.5.2: within a
/// Group, only the message's own Continue packets and System Real Time messages go between its
/// Start and End), or `None` where it keeps it: the index of the first UMP of a Group with a text
/// message open that is not one of those, or of a Continue or End with no message of its own open;
/// of the last UMP when a message is left open.
///
/// For checking a sequence before it is written; [`TextAssembler`] reads one that breaks the rule.
///
/// ```
/// use tutti_ump::Group;
/// use tutti_ump::flex::{self, MetadataText};
///
/// let name = MetadataText::CompositionName("a name of two packets".parse().unwrap());
/// let packets: Vec<_> = name.packets(Group::MIN, flex::Address::Group).collect();
/// assert_eq!(flex::find_text_interruption(packets.iter().copied()), None);
/// assert_eq!(flex::find_text_interruption(packets[..1].iter().copied()), Some(0));
/// ```
#[must_use]
pub fn find_text_interruption(umps: impl IntoIterator<Item = Ump>) -> Option<usize> {
    let mut open: [Option<TextKey>; 16] = [None; 16];
    let mut last = None;
    for (index, ump) in umps.into_iter().enumerate() {
        last = Some(index);
        let Some(group) = ump.group() else {
            continue;
        };
        let slot = &mut open[group.index()];
        let text = match ump.decode() {
            Ok(Message::FlexData(_, data)) => data.text(),
            Ok(Message::System(_, system::Message::RealTime(_))) => continue,
            _ => None,
        };
        let Some(packet) = text else {
            if slot.is_some() {
                return Some(index);
            }
            continue;
        };
        let key = TextKey {
            address: packet.address,
            kind: packet.status,
        };
        match (packet.form, *slot) {
            (Form::Complete, None) => {}
            (Form::Start, None) => *slot = Some(key),
            (Form::Continue, Some(own)) if own == key => {}
            (Form::End, Some(own)) if own == key => *slot = None,
            _ => return Some(index),
        }
    }
    last.filter(|_| open.iter().any(Option::is_some))
}

/// A text message the [`TextAssembler`] completed: where it came from and
/// its text, without the zero padding.
///
/// M2-104 section 7.5.9 (Text Messages Common Format).
///
/// It borrows the assembler and is valid until the next
/// [`push`](TextAssembler::push).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Text<'a> {
    /// The Group it arrived on.
    pub group: Group,
    /// The Channel or Group it is addressed to.
    pub address: flex::Address,
    /// Which text it is.
    pub status: flex::Status,
    /// The text: UTF-8, with no Byte Order Mark. An empty one is the
    /// all-zero Complete message that Lyrics and Ruby use as a melisma
    /// (M2-104 sections 7.5.10.1 and 7.5.12.1).
    pub text: &'a str,
}

/// Joins the packets of a Flex Data text message (M2-104 section 7.5.9) into a
/// [`Text`], the reading counterpart of [`flex::MetadataText::packets`] and
/// [`flex::PerformanceText::packets`], as [`sysex7::Assembler`](crate::sysex7::Assembler)
/// is for SysEx7. It never allocates: its room is the buffer you give it.
///
/// `N` is the longest text accepted, in bytes. The buffer holds one open message
/// for each of `simultaneous` Groups, `N` bytes each. A Flex Data message has
/// at most 32 packets of 12 bytes (section 7.5.1, [`flex::TEXT_MAX_LEN`]
/// bytes), so a larger `N` is never reached.
///
/// # Rules (M2-104 sections 7.5.1, 7.5.2 and 7.5.9)
///
/// - **A message is a Complete packet, or a Start, any number of Continue and
///   an End,** all of one Group, one address and one text kind (Status Bank
///   and Status of Table 16).
/// - **One message is open per Group.** Section 7.5.2 lets nothing but the
///   message's own Continue packets, System Real Time messages and JR Clock
///   messages between its Start and End, so any other UMP of the Group, and a
///   Start or a packet of another message, ends the open one: it is dropped,
///   counted once, and the rest of it is skipped uncounted. At most `simultaneous` Groups are open at once (each has a slot of
///   `N` bytes in the buffer).
/// - **The text is UTF-8 without a Byte Order Mark,** checked when the message
///   is whole (a packet may end inside a character). The zero padding is the
///   end of the text, as [the rules every assembler follows](crate#assemblers)
///   say, and a message that breaks any of that is not delivered and is counted
///   in [`invalid`](Self::invalid), once.
/// - **Over capacity the whole message is dropped,** never cut: past
///   `N` bytes, or with no free region. Its remaining packets are skipped
///   up to its End, and it is counted in [`dropped`](Self::dropped).
/// - A Continue or End with no open message is a lost message, counted in
///   [`dropped`](Self::dropped); a message is counted there or in
///   [`invalid`](Self::invalid), never both.
///
/// # Notes
///
/// Section 7.5.10 also calls a zero in a Continue packet a melisma. That line
/// contradicts section 7.5.9 and the Start rule beside it, and a melisma is the
/// all-zero Complete packet; this type reads section 7.5.9.
///
/// # Examples
///
/// ```
/// use tutti_ump::flex::{MetadataText, TextAssembler};
/// use tutti_ump::{Group};
/// use tutti_ump::unicode::BoundedText;
/// use tutti_ump::assembler::Step;
///
/// let mut assembler = TextAssembler::<_, 64>::new([0u8; 64], 1).unwrap();
/// let group = Group::new(0).unwrap();
/// let text = "thirty-one bytes of text, in all".parse::<BoundedText<0, 384>>().unwrap();
/// let packets = MetadataText::CopyrightNotice(text).packets(group, tutti_ump::flex::Address::Group);
/// let mut done = None;
/// for ump in packets {
///     if let Step::Complete(text) = assembler.push(ump) {
///         done = Some(text.text.to_owned());
///     }
/// }
/// assert_eq!(done.as_deref(), Some("thirty-one bytes of text, in all"));
/// ```
#[derive(Debug)]
pub struct TextAssembler<B, const N: usize> {
    /// One sequence slot per Group, each naming its region.
    pool: RegionPool<B, Slot<Open, TextKey>>,
    /// A Complete packet's text, which has no region.
    single: [u8; BYTES_PER_PACKET],
    invalid: Losses,
}

impl<const N: usize> TextAssembler<(), N> {
    /// The buffer length that holds `simultaneous` open texts of `N` bytes.
    ///
    /// It is on `TextAssembler<(), N>` so that a caller sizing a buffer names no
    /// buffer type: `TextAssembler::<(), 64>::buffer_len(simultaneous)`.
    #[must_use]
    pub const fn buffer_len(simultaneous: usize) -> usize {
        N * simultaneous
    }
}

impl<B: AsRef<[u8]> + AsMut<[u8]>, const N: usize> TextAssembler<B, N> {
    /// An assembler over `buffer` for texts of up to `N` bytes, with up to `simultaneous`
    /// Groups open at once (at most sixteen). It needs `simultaneous * N` bytes. With no
    /// regions it drops (and counts) every message of more than one packet.
    ///
    /// # Errors
    ///
    /// [`CapacityError`] for more than sixteen regions, or a buffer shorter than
    /// `simultaneous * N`.
    pub fn new(buffer: B, simultaneous: usize) -> Result<Self, CapacityError> {
        Ok(Self {
            pool: RegionPool::new(buffer, N, simultaneous, |s: &Slot<Open, TextKey>| {
                s.lost(|open| open.key)
            })?,
            single: [0; BYTES_PER_PACKET],
            invalid: Losses::ZERO,
        })
    }

    /// Take in one UMP of the stream, whatever it is. Never allocates.
    pub fn push(&mut self, ump: Ump) -> Step<Text<'_>> {
        let Ok(Message::FlexData(group, data)) = ump.decode() else {
            self.pool.interrupt(ump);
            return Step::Ignored;
        };
        let Some(Packet {
            address,
            status: kind,
            form,
            bytes,
        }) = data.text()
        else {
            self.pool.interrupt(ump);
            return Step::Ignored;
        };
        let g = group.index();
        let same = |a: flex::Address, k: flex::Status| a == address && k == kind;
        match form {
            Form::Complete => {
                self.pool.lose(g);
                self.complete_single(group, address, kind, &bytes)
            }
            Form::Start => {
                self.pool.supersede(g);
                self.start(g, address, kind, &bytes);
                Step::Consumed
            }
            Form::Continue | Form::End => match self.pool.slot(g) {
                Some(Slot::Assembling(Open {
                    region,
                    len,
                    key:
                        TextKey {
                            address: a,
                            kind: k,
                        },
                })) if same(a, k) => {
                    if form == Form::Continue {
                        self.extend(g, region, len, &bytes, false);
                        Step::Consumed
                    } else {
                        self.finish(group, region, len, &bytes)
                    }
                }
                Some(Slot::Discarding(TextKey {
                    address: a,
                    kind: k,
                })) if same(a, k) => {
                    if form == Form::End {
                        self.pool.clear(g);
                    }
                    Step::Consumed
                }
                // Another message's packet interrupts the open one, and is itself
                // a packet of no message the assembler holds.
                Some(_) => {
                    self.pool.lose(g);
                    self.orphan(g, address, kind, form);
                    Step::Consumed
                }
                None => {
                    self.orphan(g, address, kind, form);
                    Step::Consumed
                }
            },
        }
    }

    /// An upstream queue dropped packets after the ones just pushed, or the
    /// consumer was reset: drop every open message, counted once each and
    /// skipped up to its End, so a later packet is not spliced onto one.
    pub fn reset(&mut self) {
        self.pool.reset();
    }

    /// Messages lost since this assembler was made, each counted once, when it
    /// is lost, however it broke (see [the rules every assembler
    /// follows](crate#assemblers)): longer than `N` bytes, with no free region,
    /// interrupted before their End, open at a [`reset`](Self::reset),
    /// or missing their Start. A message refused for its content is in
    /// [`invalid`](Self::invalid) and never here.
    #[must_use]
    pub fn dropped(&self) -> Losses {
        self.pool.dropped()
    }

    /// Messages refused since this assembler was made for breaking the text
    /// format: a zero where only text may be, a non-zero after the padding
    /// began, text that is not UTF-8, or one that begins with a Byte Order
    /// Mark.
    #[must_use]
    pub fn invalid(&self) -> Losses {
        self.invalid
    }

    /// A Continue or End of a message the assembler holds none of: counted, and
    /// the rest of a Continue's message skipped up to its End.
    fn orphan(&mut self, g: usize, address: flex::Address, kind: flex::Status, form: Form) {
        if form == Form::Continue {
            self.pool.drop_whole(g, TextKey { address, kind });
        } else {
            self.pool.count_drop();
        }
    }

    fn start(&mut self, g: usize, address: flex::Address, kind: flex::Status, bytes: &[u8; 12]) {
        if bytes.contains(&0) {
            // Zero is the padding, and only an End or a Complete has any.
            self.invalid += Losses::lost(1);
            self.pool
                .set(g, Slot::Discarding(TextKey { address, kind }));
            return;
        }
        let free = self.pool.free_region(|entry| match entry {
            Slot::Assembling(open) => Some(open.region),
            Slot::Discarding(_) => None,
        });
        let Some(region) = free else {
            self.pool.drop_whole(g, TextKey { address, kind });
            return;
        };
        let key = TextKey { address, kind };
        self.pool.set(
            g,
            Slot::Assembling(Open {
                region,
                len: 0,
                key,
            }),
        );
        self.extend(g, region, 0, bytes, false);
    }

    /// Append a Start or Continue packet (all 12 bytes text) to the message of
    /// `len` bytes in `region`. `last` says the bytes are an End's, whose zeros
    /// are checked by the caller.
    fn extend(&mut self, g: usize, region: usize, len: usize, bytes: &[u8], last: bool) -> bool {
        let Some(Slot::Assembling(Open { key, .. })) = self.pool.slot(g) else {
            return false;
        };
        if !last && bytes.contains(&0) {
            self.invalid += Losses::lost(1);
            self.pool.set(g, Slot::Discarding(key));
            return false;
        }
        if len + bytes.len() > self.pool.region_len() {
            self.pool.drop_whole(g, key);
            return false;
        }
        self.pool.region_mut(region)[len..len + bytes.len()].copy_from_slice(bytes);
        let len = len + bytes.len();
        self.pool
            .set(g, Slot::Assembling(Open { region, len, key }));
        true
    }

    /// The text of a packet's bytes: up to the first zero, the rest zero.
    fn padded(bytes: &[u8]) -> Option<&[u8]> {
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        bytes[end..].iter().all(|&b| b == 0).then(|| &bytes[..end])
    }

    fn finish(
        &mut self,
        group: Group,
        region: usize,
        len: usize,
        bytes: &[u8; 12],
    ) -> Step<Text<'_>> {
        let g = group.index();
        let Some(Slot::Assembling(Open {
            key: TextKey { address, kind },
            ..
        })) = self.pool.slot(g)
        else {
            return Step::Consumed;
        };
        let Some(tail) = Self::padded(bytes) else {
            self.invalid += Losses::lost(1);
            self.pool.clear(g);
            return Step::Consumed;
        };
        let tail = tail.len();
        if !self.extend(g, region, len, &bytes[..tail], true) {
            self.pool.clear(g);
            return Step::Consumed;
        }
        self.pool.clear(g);
        let total = len + tail;
        self.deliver(group, address, kind, Some(region), total)
    }

    fn complete_single(
        &mut self,
        group: Group,
        address: flex::Address,
        kind: flex::Status,
        bytes: &[u8; 12],
    ) -> Step<Text<'_>> {
        let Some(text) = Self::padded(bytes) else {
            self.invalid += Losses::lost(1);
            return Step::Consumed;
        };
        let len = text.len();
        self.single[..len].copy_from_slice(text);
        self.deliver(group, address, kind, None, len)
    }

    /// Check the text of `len` bytes in `region` (`None`: the Complete packet's)
    /// and hand it on.
    fn deliver(
        &mut self,
        group: Group,
        address: flex::Address,
        kind: flex::Status,
        region: Option<usize>,
        len: usize,
    ) -> Step<Text<'_>> {
        let bytes = match region {
            None => &self.single[..len],
            Some(region) => &self.pool.region(region)[..len],
        };
        match core::str::from_utf8(bytes) {
            Ok(text) if text.parse::<BoundedText<0, N>>().is_ok() => Step::Complete(Text {
                group,
                address,
                status: kind,
                text,
            }),
            _ => {
                self.invalid += Losses::lost(1);
                Step::Consumed
            }
        }
    }
}
