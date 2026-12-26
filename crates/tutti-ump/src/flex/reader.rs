//! The reader of Flex Data text (M2-104 sections 7.5.2 and 7.5.9): the [`TextAssembler`] joins
//! the packets of a text message. The writer is the rest of [`flex`].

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

/// Returns where a sequence of packets breaks into a Flex Data text message, or `None` if it
/// does not.
///
/// Use it to check a sequence before you send it. ([`TextAssembler`] copes with one that
/// breaks the rule.) Between the first and last packet of a text, its Group may carry only that
/// text's `Continue` packets and System Real Time messages (M2-104 section 7.5.2).
///
/// The result is the index of the first packet that breaks this: another packet of a Group with
/// a text open, or a `Continue` or `End` of a text that is not open. If a text is never
/// finished, it is the index of the last packet.
///
/// # Examples
///
/// ```
/// use tutti_ump::Group;
/// use tutti_ump::flex::{self, MetadataText};
///
/// let name = MetadataText::CompositionName("a name of two packets".parse().unwrap());
/// let packets: Vec<_> = name.packets(Group::MIN, flex::Address::Group).collect();
/// assert_eq!(flex::find_text_interruption(packets.iter().copied()), None);
/// // Cut off after the first packet.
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

/// A text a [`TextAssembler`] completed, without the zero padding.
///
/// It borrows the assembler, so it lasts until the next [`push`](TextAssembler::push).
///
/// M2-104 section 7.5.9.
///
/// # Examples
///
/// See the example on [`TextAssembler`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Text<'a> {
    /// The Group it arrived on.
    pub group: Group,
    /// The channel or group it is for.
    pub address: flex::Address,
    /// Which text it is.
    pub status: flex::Status,
    /// The text, in UTF-8 with no byte order mark.
    ///
    /// An empty one is the all-zero `Complete` packet that lyrics and ruby use for a melisma, a
    /// syllable sung on into another note (M2-104 sections 7.5.10.1 and 7.5.12.1).
    pub text: &'a str,
}

/// Joins arriving Flex Data text packets back into whole texts.
///
/// Give [`push`](Self::push) every packet of the stream. A completed [`Text`] borrows the
/// assembler until the next `push`. It works in a buffer you provide and never allocates.
///
/// `N` is the longest text accepted, in bytes. The buffer holds one open message for each of up
/// to `simultaneous` Groups, `N` bytes each. A message is never longer than
/// [`TEXT_MAX_LEN`](flex::TEXT_MAX_LEN), so a larger `N` is wasted.
///
/// # Examples
///
/// ```
/// use tutti_ump::Group;
/// use tutti_ump::assembler::Step;
/// use tutti_ump::flex::{Address, MetadataText, TextAssembler};
///
/// let mut assembler = TextAssembler::<_, 64>::new([0u8; 64], 1).unwrap();
/// let text = "thirty-one bytes of text, in all".parse().unwrap();
/// let packets = MetadataText::CopyrightNotice(text).packets(Group::MIN, Address::Group);
/// let mut done = None;
/// for ump in packets {
///     if let Step::Complete(text) = assembler.push(ump) {
///         done = Some(text.text.to_owned());
///     }
/// }
/// assert_eq!(done.as_deref(), Some("thirty-one bytes of text, in all"));
/// ```
///
/// # Which packets make a message
///
/// A message is one `Complete` packet, or a `Start`, any number of `Continue` and an `End`, all
/// with one Group, one address and one kind of text.
///
/// One message is open per Group. Only its own `Continue` packets, System Real Time messages and
/// JR Clock messages may come between (M2-104 section 7.5.2). Any other packet of the Group ends
/// it: it is dropped and counted once, and the rest is skipped.
///
/// # Lost and invalid messages
///
/// A message that is not delivered is counted once, in one of two places.
///
/// [`losses`](Self::losses) counts messages that did not arrive whole:
///
/// - longer than `N` bytes, or with no free slot;
/// - interrupted, or open at a [`reset`](Self::reset);
/// - a `Continue` or `End` whose `Start` was missed.
///
/// [`invalid`](Self::invalid) counts messages whose content is wrong: a zero in a `Start` or
/// `Continue`, a non-zero after the zero padding, text that is not UTF-8, or a leading byte
/// order mark. UTF-8 is checked when the message is whole, since a packet may end inside a
/// character.
///
/// A `Complete` needs no slot, and one longer than `N` is counted in `invalid`, not `losses`.
///
/// # Background
///
/// Section 7.5.10 also calls a zero in a `Continue` packet a melisma. That line contradicts
/// section 7.5.9 and the `Start` rule beside it, and a melisma is the all-zero `Complete`
/// packet. This type follows section 7.5.9. See also
/// [the rules every assembler follows](crate::assembler).
#[derive(Debug)]
pub struct TextAssembler<B, const N: usize> {
    /// One sequence slot per Group, each naming its region.
    pool: RegionPool<B, Slot<Open, TextKey>>,
    /// A Complete packet's text, which has no region.
    single: [u8; BYTES_PER_PACKET],
    invalid: Losses,
}

impl<const N: usize> TextAssembler<(), N> {
    /// Returns the buffer size, in bytes, for `simultaneous` open texts of `N` bytes.
    ///
    /// It needs no buffer type to call.
    ///
    /// # Panics
    ///
    /// Panics if the product overflows `usize` and overflow checks are on.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::flex::TextAssembler;
    ///
    /// assert_eq!(TextAssembler::<(), 64>::buffer_len(2), 128);
    /// ```
    #[must_use]
    pub const fn buffer_len(simultaneous: usize) -> usize {
        N * simultaneous
    }
}

impl<B: AsRef<[u8]> + AsMut<[u8]>, const N: usize> TextAssembler<B, N> {
    /// Creates an assembler over your `buffer`.
    ///
    /// Up to `simultaneous` Groups can have a message open at once. With 0, every message of more
    /// than one packet is dropped and counted.
    ///
    /// # Errors
    ///
    /// Returns a [`CapacityError`] if `simultaneous` is more than 16, or if `buffer` is shorter than
    /// `simultaneous * N` bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::flex::TextAssembler;
    ///
    /// assert!(TextAssembler::<_, 32>::new([0; 64], 2).is_ok());
    /// assert!(TextAssembler::<_, 32>::new([0; 64], 3).is_err());
    /// ```
    pub fn new(buffer: B, simultaneous: usize) -> Result<Self, CapacityError> {
        Ok(Self {
            pool: RegionPool::new(buffer, N, simultaneous, |s: &Slot<Open, TextKey>| {
                s.lost(|open| open.key)
            })?,
            single: [0; BYTES_PER_PACKET],
            invalid: Losses::ZERO,
        })
    }

    /// Takes the next packet of the stream, of any kind. Never allocates.
    ///
    /// It answers [`Step::Ignored`] to a packet that is not Flex Data text, after ending its
    /// Group's open message if it interrupts it.
    ///
    /// # Examples
    ///
    /// See the example on [`TextAssembler`].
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

    /// Drops every open message, counts each one and skips the rest of it.
    ///
    /// Call it when packets were lost before reaching you, or when whatever reads the texts was
    /// reset.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Group;
    /// use tutti_ump::flex::{Address, MetadataText, TextAssembler};
    ///
    /// let mut assembler = TextAssembler::<_, 64>::new([0; 64], 1).unwrap();
    /// let name = MetadataText::CompositionName("a name of two packets".parse().unwrap());
    /// assembler.push(name.packets(Group::MIN, Address::Group).next().unwrap());
    /// assembler.reset();
    /// assert_eq!(assembler.losses(), tutti_units::Losses::lost(1));
    /// ```
    pub fn reset(&mut self) {
        self.pool.reset();
    }

    /// Returns how many messages have been lost since this assembler was made.
    ///
    /// Invalid ones are not included. See
    /// [Lost and invalid messages](Self#lost-and-invalid-messages).
    ///
    /// # Examples
    ///
    /// See the example on [`reset`](Self::reset).
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.pool.losses()
    }

    /// Returns how many messages have been refused for their content.
    ///
    /// # Examples
    ///
    /// A `Start` packet may not be padded:
    ///
    /// ```
    /// use tutti_ump::{Form, Group, Message, Ump};
    /// use tutti_ump::flex::{Address, Data, MetadataStatus, Packet, TextAssembler};
    ///
    /// let start = Data::MetadataText(Packet {
    ///     address: Address::Group,
    ///     status: MetadataStatus::ComposerName,
    ///     form: Form::Start,
    ///     bytes: [0; 12],
    /// });
    /// let mut assembler = TextAssembler::<_, 64>::new([0; 64], 1).unwrap();
    /// assembler.push(Ump::from(Message::FlexData(Group::MIN, start)));
    /// assert_eq!(assembler.invalid(), tutti_units::Losses::lost(1));
    /// ```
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
