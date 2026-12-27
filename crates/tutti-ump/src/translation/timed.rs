//! A [`Translator`] that sends a Data Entry MSB whose LSB does not come.

use core::ops::Add;

use super::Translator;
use crate::{Address, Group, Message, Ump};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::{MidiChannel, channel_voice};
use tutti_units::Losses;

/// The channels of every Group, each of which keeps at most one Data Entry MSB back.
const CHANNELS: usize = 256;

/// A [`Translator`] with the short timeout M2-104 Appendix D.3.3 suggests.
///
/// Many MIDI 1.0 devices send no Data Entry LSB (CC 38), so a setting's MSB (CC 6) would wait for
/// the next message about another setting. This translator sends it once the timeout has passed
/// with no LSB.
///
/// It reads no clock. You count in your own unit: a time `T` and a span `D` of it, such as std's
/// `Instant` with `Duration`, microseconds in a `u64`, or a frame position with its length in
/// frames. You pass each packet's time to [`push`](Self::push), ask
/// [`deadline`](Self::deadline) when to wake, and take what is due with
/// [`pop_due`](Self::pop_due). A time plus the timeout must not overflow, as for
/// `Instant + Duration`. It allocates nothing, and no call searches the channels for the
/// earliest deadline.
///
/// # A time that goes back
///
/// What waits is kept in the order it arrived, which is the order of the deadlines as long as the
/// times you push do not go back. Where one does, its deadline is earlier than some before it:
/// [`deadline`](Self::deadline) and [`pop_due`](Self::pop_due) still go by arrival, so it waits
/// for those pushed before it and is handed out after them, with its own deadline. Nothing is
/// lost.
///
/// # Examples
///
/// ```
/// use tutti_ump::midi1::{MidiChannel, U7, channel_voice};
/// use tutti_ump::midi1::control_change::ControllerNumber;
/// use tutti_ump::translation::TimedTranslator;
/// use tutti_ump::{Address, Group, Message, Ump};
///
/// let address = Address { group: Group::MIN, channel: MidiChannel::MIN };
/// // In microseconds.
/// let mut translator = TimedTranslator::<u64, u64>::new(5_000);
/// for (controller, value) in [
///     (ControllerNumber::RPN_MSB, 0),
///     (ControllerNumber::RPN_LSB, 0),
///     (ControllerNumber::DATA_ENTRY_MSB, 12),
/// ] {
///     let change = channel_voice::Message::control_change(controller, U7::new(value).unwrap());
///     let packet = Ump::from(Message::Midi1ChannelVoice(address, change));
///     assert_eq!(translator.push(packet, 1_000), [None, None]);
/// }
/// assert_eq!(translator.deadline(), Some(6_000));
/// assert_eq!(translator.pop_due(5_999), None);
///
/// let (at, _packet) = translator.pop_due(7_000).unwrap();
/// assert_eq!(at, 6_000);
/// assert_eq!(translator.deadline(), None);
/// ```
#[derive(Clone, Debug)]
pub struct TimedTranslator<T, D> {
    translator: Translator,
    timeout: D,
    /// The channels that keep an MSB back, linked in the order it arrived.
    waits: [Wait<T>; CHANNELS],
    first: Option<u8>,
    last: Option<u8>,
}

/// A channel's place in the list of those that wait.
#[derive(Clone, Copy, Debug)]
struct Wait<T> {
    /// When its MSB is due, and `None` where it is not in the list.
    due: Option<T>,
    before: Option<u8>,
    after: Option<u8>,
}

impl<T> Wait<T> {
    const NONE: Self = Self {
        due: None,
        before: None,
        after: None,
    };
}

/// The place of `address` in the table, and the address of a place.
fn place(address: Address) -> u8 {
    address.group.get() << 4 | address.channel.get()
}

fn address(place: u8) -> Option<Address> {
    let (group, channel) = (Group::new(place >> 4)?, MidiChannel::new(place & 0x0F)?);
    Some(Address { group, channel })
}

impl<T, D> TimedTranslator<T, D>
where
    T: Copy + Ord + Add<D, Output = T>,
    D: Copy,
{
    /// Creates a translator that keeps a Data Entry MSB for `timeout` at most.
    ///
    /// See the [type's example](Self#examples).
    #[must_use]
    pub const fn new(timeout: D) -> Self {
        Self {
            translator: Translator::new(),
            timeout,
            waits: [const { Wait::NONE }; CHANNELS],
            first: None,
            last: None,
        }
    }

    /// Converts one packet that arrived at `now`, as [`Translator::push`] does, and returns what
    /// there is to send, in order, each with its time.
    ///
    /// The first is the Data Entry MSB of the packet's channel, where that was due by `now` and
    /// you had not taken it, with its deadline: it is sent before the packet, and the packet is
    /// read after it, so what comes out of a channel is the same whether or not you called
    /// [`pop_due`](Self::pop_due) first. The second is the packet's translation, at `now`. What
    /// other channels have due stays for [`pop_due`](Self::pop_due).
    ///
    /// A System Reset is not a channel's: it discards what its Group keeps back, due or not, and
    /// counts it. Take what is due before you push one.
    ///
    /// # Examples
    ///
    /// A CC 38 that comes too late is not the lower half of the value that was due:
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, U7, channel_voice};
    /// use tutti_ump::midi1::control_change::ControllerNumber;
    /// use tutti_ump::translation::TimedTranslator;
    /// use tutti_ump::{Address, Group, Message, Ump};
    ///
    /// let address = Address { group: Group::MIN, channel: MidiChannel::MIN };
    /// let cc = |controller, value| {
    ///     let change = channel_voice::Message::control_change(controller, U7::new(value).unwrap());
    ///     Ump::from(Message::Midi1ChannelVoice(address, change))
    /// };
    /// let mut translator = TimedTranslator::<u64, u64>::new(100);
    /// translator.push(cc(ControllerNumber::RPN_MSB, 0), 0);
    /// translator.push(cc(ControllerNumber::RPN_LSB, 0), 0);
    /// translator.push(cc(ControllerNumber::DATA_ENTRY_MSB, 12), 0);
    /// let [due, sent] = translator.push(cc(ControllerNumber::DATA_ENTRY_LSB, 50), 300);
    /// assert_eq!(due.map(|(at, _)| at), Some(100));
    /// assert_eq!(sent.map(|(at, _)| at), Some(300));
    /// ```
    #[must_use = "the translation is what is returned"]
    pub fn push(&mut self, ump: Ump, now: T) -> [Option<(T, Ump)>; 2] {
        let decoded = ump.decode();
        let channel = match decoded {
            Ok(Message::Midi1ChannelVoice(address, _) | Message::Midi2ChannelVoice(address, _)) => {
                Some(address)
            }
            _ => None,
        };
        let due = channel.and_then(|address| {
            let place = place(address);
            let at = self.waits[usize::from(place)].due.filter(|&at| at <= now)?;
            self.unlink(place);
            let packet = self.translator.flush_channel(address)?;
            Some((at, packet))
        });
        let sent = self.translator.push(ump).packet();
        match decoded {
            Ok(Message::Midi1ChannelVoice(address, voice)) => {
                let place = place(address);
                let entered = matches!(
                    voice,
                    channel_voice::Message::ControlChange {
                        controller: ControllerNumber::DATA_ENTRY_MSB,
                        ..
                    }
                );
                if !self.translator.is_msb_waiting(address) {
                    self.unlink(place);
                } else if entered {
                    self.unlink(place);
                    self.link_last(place, now + self.timeout);
                }
            }
            // The one other packet that changes what waits: a System Reset.
            Ok(Message::System(group, _)) => self.unlink_not_waiting(group),
            _ => {}
        }
        [due, sent.map(|packet| (now, packet))]
    }

    /// Returns when the MSB that has waited longest is due, or `None` while none is kept.
    ///
    /// That is the earliest deadline, unless a time you pushed went back
    /// ([see the type](Self#a-time-that-goes-back)). See the [type's example](Self#examples).
    #[must_use]
    pub fn deadline(&self) -> Option<T> {
        self.waits[usize::from(self.first?)].due
    }

    /// Takes the MSB that has waited longest, if it is due by `now`: its deadline, and the
    /// setting with an LSB of 0.
    ///
    /// Call it until it returns `None` to take all that is due, earliest first, those with equal
    /// deadlines in the order they were pushed. See the [type's example](Self#examples).
    pub fn pop_due(&mut self, now: T) -> Option<(T, Ump)> {
        // Each turn takes one channel off the list.
        while let Some(place) = self.first {
            let at = self.waits[usize::from(place)].due.filter(|&at| at <= now)?;
            self.unlink(place);
            let packet = address(place).and_then(|at| self.translator.flush_channel(at));
            if let Some(packet) = packet {
                return Some((at, packet));
            }
        }
        None
    }

    /// Takes `place` out of the list, where it is in it.
    fn unlink(&mut self, place: u8) {
        let wait = core::mem::replace(&mut self.waits[usize::from(place)], Wait::NONE);
        if wait.due.is_none() {
            return;
        }
        match wait.before {
            Some(before) => self.waits[usize::from(before)].after = wait.after,
            None => self.first = wait.after,
        }
        match wait.after {
            Some(after) => self.waits[usize::from(after)].before = wait.before,
            None => self.last = wait.before,
        }
    }

    /// Puts `place`, which is not in the list, at its end.
    fn link_last(&mut self, place: u8, due: T) {
        self.waits[usize::from(place)] = Wait {
            due: Some(due),
            before: self.last,
            after: None,
        };
        match self.last {
            Some(last) => self.waits[usize::from(last)].after = Some(place),
            None => self.first = Some(place),
        }
        self.last = Some(place);
    }

    /// Takes the channels of `group` that keep nothing any more out of the list.
    fn unlink_not_waiting(&mut self, group: Group) {
        for channel in MidiChannel::all() {
            let address = Address { group, channel };
            if !self.translator.is_msb_waiting(address) {
                self.unlink(place(address));
            }
        }
    }

    /// Sends what is kept back, due or not, as [`Translator::flush`] does.
    ///
    /// # Examples
    ///
    /// See [`Translator::flush`].
    pub fn flush(&mut self, out: &mut impl Extend<Ump>) {
        self.translator.flush(out);
        for group in Group::all() {
            self.unlink_not_waiting(group);
        }
    }

    /// Forgets the sixteen channels of `group`, as [`Translator::reset_group`] does.
    ///
    /// # Examples
    ///
    /// See [`Translator::reset_group`].
    pub fn reset_group(&mut self, group: Group) {
        self.translator.reset_group(group);
        self.unlink_not_waiting(group);
    }

    /// Returns how many kept-back Data Entry messages were discarded
    /// ([`Translator::losses`]).
    ///
    /// # Examples
    ///
    /// See [`Translator::losses`].
    #[must_use]
    pub const fn losses(&self) -> Losses {
        self.translator.losses()
    }

    /// Returns the translator, to read what is selected.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::time::Duration;
    /// # use std::time::Instant;
    /// # use tutti_ump::midi1::MidiChannel;
    /// # use tutti_ump::translation::TimedTranslator;
    /// # use tutti_ump::{Address, Group};
    /// let translator = TimedTranslator::<Instant, Duration>::new(Duration::from_millis(5));
    /// let address = Address { group: Group::MIN, channel: MidiChannel::MIN };
    /// assert_eq!(translator.translator().selected_registered(address), None);
    /// ```
    #[must_use]
    pub const fn translator(&self) -> &Translator {
        &self.translator
    }
}
