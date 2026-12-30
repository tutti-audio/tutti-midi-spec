//! The [`Translator`], which converts a whole MIDI 1.0 stream (M2-104 Appendix D.3).

use crate::midi2;
use crate::translation;
use tutti_units::Losses;

use crate::midi2::Attribute;
use crate::{Address, Group, Message, Ump};
use crate::{midi2::Bank, midi2::ControlValue, midi2::Velocity};
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_midi1::{
    control_change::ControllerNumber, parameter_number::Nrpn, parameter_number::Rpn, system,
    system::RealTime,
};

/// Which parameter number a channel's Data Entry belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Selected {
    /// None selected, or the Null Function (D.3.3), or one half of a number still to come:
    /// Data Entry is not translated.
    None,
    Registered(Rpn),
    Assignable(Nrpn),
}

/// The two halves of a parameter number, as far as each has arrived.
///
/// A receiver acts on a number once it has both (M1, Registered and Non-Registered Parameter
/// Numbers); after that either half alone changes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Halves {
    msb: Option<U7>,
    lsb: Option<U7>,
}

/// The parameter numbers MIDI 1.0 input has given a channel, whole or in part: the last RPN and
/// the last NRPN. The kind that came last is the one Data Entry belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ParameterSelection {
    /// The bank and index of the RPN, of Control Changes 101 and 100, as far as each has arrived.
    pub registered: [Option<U7>; 2],
    /// The bank and index of the NRPN, of Control Changes 99 and 98, as far as each has arrived.
    pub assignable: [Option<U7>; 2],
    /// Whether the RPN came last.
    pub is_registered: bool,
}

impl ParameterSelection {
    /// Nothing selected yet.
    pub const NONE: Self = Self {
        registered: [None; 2],
        assignable: [None; 2],
        is_registered: true,
    };
}

impl Halves {
    const NONE: Self = Self {
        msb: None,
        lsb: None,
    };

    /// Both halves of the Null Function, as a Reset All Controllers leaves them (RP-015).
    const NULL: Self = Self {
        msb: Some(U7::MAX),
        lsb: Some(U7::MAX),
    };

    /// The number, bank first, once both halves have arrived and it is not the null one.
    fn number(self) -> Option<(U7, U7)> {
        let number = (self.msb?, self.lsb?);
        (number != (U7::MAX, U7::MAX)).then_some(number)
    }
}

/// The Data Entry of a channel's selected parameter, kept until a trigger sends it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Entry {
    /// No Data Entry MSB, and no LSB waiting for one.
    Empty,
    /// A CC 38 that arrived before any CC 6: it waits for the CC 6.
    EarlyLsb(U7),
    /// A CC 6 not sent yet.
    Waiting(U7),
    /// A CC 6 that was sent: a later CC 38 sends again with it.
    Sent(U7),
}

/// What a [`Translator`] keeps for one channel from one message to the next.
///
/// A MIDI 1.0 stream says some things in several messages: which setting a Data Entry changes,
/// the bank a Program Change is in, the low bits of the next velocity. This is what has been read
/// of them. Its contents are private: copy it out with [`Translator::group_channels`] and put it
/// back with [`Translator::set_group_channels`], so that a stream can be resumed where it was.
///
/// The default is a channel nothing has been read on.
///
/// # Examples
///
/// A Data Entry MSB waits for its LSB, and counts as lost if the channel is thrown away now:
///
/// ```
/// use tutti_ump::midi1::{MidiChannel, U7, channel_voice, control_change::ControllerNumber};
/// use tutti_ump::translation::{Pushed, Translator, TranslatorChannel};
/// use tutti_ump::tutti_units::Losses;
/// use tutti_ump::{Address, Group, Message};
///
/// let address = Address { group: Group::MIN, channel: MidiChannel::MIN };
/// let mut translator = Translator::new();
/// for (controller, value) in [
///     (ControllerNumber::RPN_MSB, 0),
///     (ControllerNumber::RPN_LSB, 0),
///     (ControllerNumber::DATA_ENTRY_MSB, 12),
/// ] {
///     let change = channel_voice::Message::control_change(controller, U7::new(value).unwrap());
///     assert_eq!(translator.push(Message::Midi1ChannelVoice(address, change).into()), Pushed::Kept);
/// }
/// let channels = translator.group_channels(Group::MIN);
/// assert_eq!(channels[0].waiting(), Losses::lost(1));
/// assert_eq!(TranslatorChannel::default().waiting(), Losses::ZERO);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TranslatorChannel {
    /// The registered and the assignable number: a select of one half keeps the
    /// other half as last selected.
    rpn: Halves,
    nrpn: Halves,
    selected: Selected,
    /// Whether the half that came last is a registered number's.
    is_registered: bool,
    entry: Entry,
    /// The Bank Select as last sent, once one has arrived: the bank is valid
    /// from then on (D.3.4).
    bank: Option<Bank>,
    /// The low 7 bits a High Resolution Velocity Prefix (CC 88) gave the next
    /// Note On or Note Off on this channel.
    velocity_low: Option<U7>,
}

impl Default for TranslatorChannel {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl TranslatorChannel {
    const EMPTY: Self = Self {
        rpn: Halves::NONE,
        nrpn: Halves::NONE,
        selected: Selected::None,
        is_registered: true,
        entry: Entry::Empty,
        bank: None,
        velocity_low: None,
    };

    /// The Data Entry that is still waiting for a trigger, as one lost message.
    /// Returns the loss that throwing this state away would be: one if a Data Entry is in it that
    /// no packet has carried yet, and none otherwise.
    #[must_use]
    pub const fn waiting(&self) -> Losses {
        match self.entry {
            Entry::Waiting(_) | Entry::EarlyLsb(_) => Losses::lost(1),
            Entry::Empty | Entry::Sent(_) => Losses::ZERO,
        }
    }

    /// The 16-bit velocity of a Note On or Off whose 7 high bits are `high`:
    /// with a pending High Resolution Velocity Prefix the 14-bit velocity
    /// (`high << 7 | prefix`) scaled Min-Center-Max; the prefix is then
    /// cleared (CA-031: the low 7 bits of the receiver's velocity register
    /// are cleared once the Note On or Note Off is parsed).
    fn velocity(&mut self, high: U7) -> Velocity {
        match self.velocity_low.take() {
            Some(low) => Velocity::from(U14::from_msb_lsb(high, low)),
            None => Velocity::from(high),
        }
    }

    /// A Control Change on this channel: absorbed into a sequence or a bank, or
    /// translated. The Control Change that sends a sequence sends it and is itself
    /// absorbed.
    fn control_change(
        &mut self,
        controller: ControllerNumber,
        value: U7,
    ) -> Option<midi2::ChannelVoice> {
        match controller {
            ControllerNumber::RPN_MSB
            | ControllerNumber::RPN_LSB
            | ControllerNumber::NRPN_MSB
            | ControllerNumber::NRPN_LSB => {
                let sent = self.flush();
                let is_msb = matches!(
                    controller,
                    ControllerNumber::RPN_MSB | ControllerNumber::NRPN_MSB
                );
                let registered = matches!(
                    controller,
                    ControllerNumber::RPN_MSB | ControllerNumber::RPN_LSB
                );
                self.is_registered = registered;
                let halves = if registered {
                    &mut self.rpn
                } else {
                    &mut self.nrpn
                };
                if is_msb {
                    halves.msb = Some(value);
                } else {
                    halves.lsb = Some(value);
                }
                self.selected = match halves.number() {
                    Some((bank, index)) if registered => {
                        Selected::Registered(Rpn::new(bank, index))
                    }
                    Some((bank, index)) => Selected::Assignable(Nrpn::new(bank, index)),
                    None => Selected::None,
                };
                sent
            }
            ControllerNumber::DATA_ENTRY_MSB => self.data_msb(value),
            ControllerNumber::DATA_ENTRY_LSB => self.data_lsb(value),
            // CA-031: Bn 58 vv is the lower 7 bits of the next Note On or Note Off's
            // velocity on this channel. It is the MIDI 1.0 spelling of what the
            // 16-bit velocity carries, so it is absorbed (M2-104 section 7.4.6: CC 88
            // is not used for High Resolution Velocity in the MIDI 2.0 Protocol).
            ControllerNumber::HIGH_RESOLUTION_VELOCITY_PREFIX => {
                self.velocity_low = Some(value);
                None
            }
            ControllerNumber::BANK_SELECT => {
                let lsb = self.bank.map_or(U7::MIN, |bank| bank.lsb);
                self.bank = Some(Bank { msb: value, lsb });
                None
            }
            ControllerNumber::BANK_SELECT_LSB => {
                let msb = self.bank.map_or(U7::MIN, |bank| bank.msb);
                self.bank = Some(Bank { msb, lsb: value });
                None
            }
            _ => Some(midi2::ChannelVoice::control_change(
                controller,
                ControlValue::from(value),
            )),
        }
    }

    /// A Data Entry MSB: a CC 6 still waiting is sent first (a later CC 6 ends
    /// the sequence before it, with LSB 0), and this one waits for its LSB, or is
    /// sent at once with a CC 38 that came first. With nothing selected, or
    /// after the Null Function, it is not translated (D.3.3).
    fn data_msb(&mut self, msb: U7) -> Option<midi2::ChannelVoice> {
        if self.selected == Selected::None {
            return None;
        }
        match self.entry {
            Entry::Empty | Entry::Sent(_) => {
                self.entry = Entry::Waiting(msb);
                None
            }
            Entry::Waiting(kept) => {
                self.entry = Entry::Waiting(msb);
                self.controller(kept, U7::MIN)
            }
            Entry::EarlyLsb(lsb) => {
                self.entry = Entry::Sent(msb);
                self.controller(msb, lsb)
            }
        }
    }

    /// A Data Entry LSB: it sends the sequence with the kept CC 6, or waits for one.
    fn data_lsb(&mut self, lsb: U7) -> Option<midi2::ChannelVoice> {
        if self.selected == Selected::None {
            return None;
        }
        match self.entry {
            Entry::Empty | Entry::EarlyLsb(_) => {
                self.entry = Entry::EarlyLsb(lsb);
                None
            }
            Entry::Waiting(msb) | Entry::Sent(msb) => {
                self.entry = Entry::Sent(msb);
                self.controller(msb, lsb)
            }
        }
    }

    /// Sends what a sequence that is ending has not sent: a CC 6 with no CC 38 after
    /// it (LSB 0), or a CC 38 that never had a CC 6 (MSB 0).
    fn flush(&mut self) -> Option<midi2::ChannelVoice> {
        match self.entry {
            Entry::Waiting(msb) => {
                self.entry = Entry::Sent(msb);
                self.controller(msb, U7::MIN)
            }
            Entry::EarlyLsb(lsb) => {
                self.entry = Entry::Empty;
                self.controller(U7::MIN, lsb)
            }
            Entry::Empty | Entry::Sent(_) => None,
        }
    }

    /// RP-015: Reset All Controllers sets the RPN and NRPN to null and forgets the
    /// kept CC 6. What a sequence had not sent goes with it (sending it as well would make
    /// two packets of one), and the count of it lost is returned.
    fn reset_all(&mut self) -> Losses {
        let lost = self.waiting();
        self.rpn = Halves::NULL;
        self.nrpn = Halves::NULL;
        self.selected = Selected::None;
        self.is_registered = true;
        self.entry = Entry::Empty;
        lost
    }

    /// The selected parameter at 14-bit data of `msb` and `lsb`.
    fn controller(&self, msb: U7, lsb: U7) -> Option<midi2::ChannelVoice> {
        let data = U14::from_msb_lsb(msb, lsb);
        match self.selected {
            Selected::None => None,
            Selected::Registered(controller) => Some(midi2::ChannelVoice::RegisteredController {
                controller,
                value: ControlValue::from_registered(controller.index(), data),
            }),
            Selected::Assignable(controller) => Some(midi2::ChannelVoice::AssignableController {
                controller,
                value: ControlValue::from(data),
            }),
        }
    }
}

/// What [`Translator::push`] made of a packet.
///
/// Where only the packet matters, take it with [`packet`](Self::packet), or extend a collection
/// with this, which adds the packet if there is one.
///
/// # Examples
///
/// ```
/// use tutti_ump::midi1::{MidiChannel, U7, channel_voice, control_change::ControllerNumber};
/// use tutti_ump::translation::{Pushed, Translator};
/// use tutti_ump::{Message, Ump};
///
/// let change = |controller, value| {
///     let change = channel_voice::Message::control_change(controller, U7::new(value).unwrap());
///     Ump::from(Message::midi1(MidiChannel::MIN, change))
/// };
/// let mut translator = Translator::new();
/// // No parameter is selected, so there is nothing for a Data Entry to set.
/// let entry = change(ControllerNumber::DATA_ENTRY_MSB, 2);
/// assert_eq!(translator.push(entry), Pushed::Discarded);
/// // A select waits for its Data Entry.
/// assert_eq!(translator.push(change(ControllerNumber::RPN_MSB, 0)), Pushed::Kept);
/// let volume = change(ControllerNumber::CHANNEL_VOLUME, 100);
/// assert!(translator.push(volume).packet().is_some());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[must_use = "the translation is the packet in it"]
pub enum Pushed {
    /// The converted packet. A select or a CC 6 that completes a sequence gives that
    /// sequence's message, and is itself part of it.
    Packet(Ump),
    /// A part of a message that a later packet completes or takes along: a select, a Data
    /// Entry that waits, a Bank Select or a High Resolution Velocity Prefix.
    Kept,
    /// Nothing comes of the packet, now or later: a Data Entry with no parameter selected, or
    /// a MIDI 2.0 Control Change that the Protocol ignores. The specification says these do
    /// nothing, so this is no loss by itself and [`Translator::losses`] does not count it.
    Discarded,
}

impl Pushed {
    /// Returns the converted packet, or `None` where there is none.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::translation::Pushed;
    ///
    /// assert_eq!(Pushed::Kept.packet(), None);
    /// ```
    #[must_use]
    pub const fn packet(self) -> Option<Ump> {
        match self {
            Self::Packet(packet) => Some(packet),
            Self::Kept | Self::Discarded => None,
        }
    }
}

impl IntoIterator for Pushed {
    type Item = Ump;
    type IntoIter = core::option::IntoIter<Ump>;

    fn into_iter(self) -> Self::IntoIter {
        self.packet().into_iter()
    }
}

/// Converts a stream of MIDI 1.0 packets to MIDI 2.0, joining messages that belong together.
///
/// MIDI 1.0 sends some things in several messages: a bank before a program, or a setting as a
/// select followed by its value. A [`Translator`] remembers what came before, and sends one MIDI
/// 2.0 message. Use it instead of [`Message::to_midi2`] when the input may contain these.
///
/// It keeps each Group and channel apart, keeps the Group, and allocates nothing. Every packet in
/// gives at most one packet out.
///
/// # Examples
///
/// Setting the pitch wheel's range takes four MIDI 1.0 messages. One MIDI 2.0 message comes out:
///
/// ```
/// use tutti_ump::{Address, Message, Group, Ump};
/// use tutti_ump::midi1::{channel_voice, MidiChannel, U7};
/// use tutti_ump::midi1::control_change::ControllerNumber;
/// use tutti_ump::midi2::ChannelVoice;
/// use tutti_ump::translation::Translator;
///
/// let address = Address { group: Group::MIN, channel: MidiChannel::MIN };
/// let cc = |controller, value| {
///     let controller = ControllerNumber::new(controller).unwrap();
///     let value = U7::new(value).unwrap();
///     let change = channel_voice::Message::ControlChange { controller, value };
///     Ump::from(Message::Midi1ChannelVoice(address, change))
/// };
/// let mut translator = Translator::new();
/// let mut out = Vec::new();
/// // Select the setting (101, 100), then give its value of 12 semitones (6, 38).
/// for packet in [cc(101, 0), cc(100, 0), cc(6, 12), cc(38, 0)] {
///     out.extend(translator.push(packet));
/// }
/// assert_eq!(out.len(), 1);
/// let Ok(Message::Midi2ChannelVoice(_, ChannelVoice::RegisteredController { value, .. })) =
///     out[0].decode()
/// else {
///     unreachable!()
/// };
/// // The semitones are in the top 7 bits.
/// assert_eq!(value.get(), 12 << 25);
/// ```
///
/// # What is converted
///
/// A note or knob message becomes its MIDI 2.0 message as by
/// `crate::midi2::ChannelVoice::try_from` (M2-104 D.3.1, M2-115 section 3). Some need the
/// messages around them:
///
/// - **Settings**: a select (CC 101 and 100, or 99 and 98) and its Data Entry (CC 6 and 38) are
///   one message. It is sent on a CC 38, a later CC 6 or a new select (D.3.3). The Null Function
///   is not translated. A number is selected once both its halves have arrived; after that
///   either half alone changes it (MIDI 1.0, Registered and Non-Registered Parameter Numbers).
/// - **Program Change** carries the channel's Bank Select, once one has arrived (D.3.4).
/// - **Note On and Off**: a High Resolution Velocity Prefix (CC 88, CA-031) gives the low 7 bits
///   of the velocity (D.2.1).
/// - **Reset All Controllers** (CC 121, RP-015) also nulls the selected setting. It keeps the
///   Bank Select, as RP-015 has it, and a pending velocity prefix.
/// - **System Reset** (`FF`) passes through. It returns the sixteen channels of its Group to the
///   state of [`new`](Self::new), as it returns a MIDI 1.0 device to its power-up state (MIDI
///   1.0, System Real Time). A Data Entry it discards is counted in [`losses`](Self::losses).
///
/// A MIDI 2.0 Control Change of CC 0, 6, 32, 38 or 98 to 101 is dropped (M2-104 section 7.4.6,
/// [`is_ignored_by_midi2_receivers`](crate::translation::is_ignored_by_midi2_receivers)). Every
/// other packet passes through unchanged.
///
/// # Velocity and round trips
///
/// [`Message::to_midi1`](crate::Message::to_midi1) writes the prefix back, so a MIDI 1.0 stream
/// comes back as it was (D.1.2). Two cases 16 bits cannot tell apart are the exception. A prefix
/// of 0 is a note with no prefix. And fifteen prefixed velocities come back as their 7 bits:
/// those of 65 to 71 and of 120 to 127 (127 with 127 among them) whose 14 bits equal what the 7
/// alone scale up to.
///
/// # Messages kept back
///
/// A Data Entry MSB (CC 6) waits for its LSB (CC 38), a later CC 6 or a new select. If your
/// stream ends first, call [`flush`](Self::flush).
///
/// The specification suggests a short timeout for this (D.3.3):
/// [`TimedTranslator`](super::TimedTranslator) has one. A translator made
/// [`with_msb_at_once`](Self::with_msb_at_once) keeps no MSB back. Call
/// [`reset_group`](Self::reset_group) when the transport starts a new stream for a Group.
#[derive(Clone, Debug)]
pub struct Translator {
    channels: [[TranslatorChannel; 16]; 16],
    losses: Losses,
    msb_at_once: bool,
}

impl translation::Translator {
    /// Creates a translator with nothing selected on any channel.
    #[must_use]
    #[expect(
        clippy::new_without_default,
        reason = "an empty state is no value of the spec, so there is no Default"
    )]
    pub const fn new() -> Self {
        Self {
            channels: [[TranslatorChannel::EMPTY; 16]; 16],
            losses: Losses::ZERO,
            msb_at_once: false,
        }
    }

    /// Returns a translator that sends a setting at its Data Entry MSB (CC 6), with an LSB of 0,
    /// instead of keeping it for the LSB.
    ///
    /// For a target that acts on each message as it comes, such as an instrument. A CC 38 that
    /// follows sends the setting again, with both bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, U7, channel_voice, control_change::ControllerNumber};
    /// use tutti_ump::translation::Translator;
    /// use tutti_ump::{Address, Group, Message, Ump};
    ///
    /// let address = Address { group: Group::MIN, channel: MidiChannel::MIN };
    /// let mut translator = Translator::new().with_msb_at_once();
    /// let mut sent = |controller, value| {
    ///     let change = channel_voice::Message::control_change(controller, U7::new(value).unwrap());
    ///     translator.push(Ump::from(Message::Midi1ChannelVoice(address, change)))
    /// };
    /// assert_eq!(sent(ControllerNumber::RPN_MSB, 0).packet(), None);
    /// assert_eq!(sent(ControllerNumber::RPN_LSB, 0).packet(), None);
    /// assert!(sent(ControllerNumber::DATA_ENTRY_MSB, 12).packet().is_some());
    /// assert!(sent(ControllerNumber::DATA_ENTRY_LSB, 50).packet().is_some());
    /// ```
    #[must_use]
    pub fn with_msb_at_once(mut self) -> Self {
        self.msb_at_once = true;
        self
    }

    /// Whether a Data Entry MSB read on `address` waits for its LSB.
    pub(super) fn is_msb_waiting(&self, address: Address) -> bool {
        let channel = &self.channels[address.group.index()][address.channel.index()];
        matches!(channel.entry, Entry::Waiting(_))
    }

    /// Returns what is kept of the sixteen channels of `group`, channel 1 first.
    #[must_use]
    pub fn group_channels(&self, group: Group) -> [TranslatorChannel; 16] {
        self.channels[group.index()]
    }

    /// Puts the sixteen channels of `group` back as [`group_channels`](Self::group_channels) read
    /// them.
    ///
    /// A Data Entry that was waiting is replaced without counting as lost: the stream it was part
    /// of is the one being left.
    ///
    /// # Examples
    ///
    /// A second translator takes up a stream in the middle of a bank selection:
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, U7, channel_voice, control_change::ControllerNumber};
    /// use tutti_ump::translation::{Pushed, Translator};
    /// use tutti_ump::{Address, Group, Message, Ump};
    ///
    /// let address = Address { group: Group::MIN, channel: MidiChannel::MIN };
    /// let packet = |message| Ump::from(Message::Midi1ChannelVoice(address, message));
    /// let bank = U7::new(121).unwrap();
    /// let mut first = Translator::new();
    /// assert_eq!(
    ///     first.push(packet(channel_voice::Message::control_change(
    ///         ControllerNumber::BANK_SELECT,
    ///         bank,
    ///     ))),
    ///     Pushed::Kept
    /// );
    ///
    /// let mut second = Translator::new();
    /// second.set_group_channels(Group::MIN, &first.group_channels(Group::MIN));
    /// let program = packet(channel_voice::Message::ProgramChange(U7::new(5).unwrap()));
    /// assert_eq!(second.push(program), first.push(program));
    /// ```
    pub fn set_group_channels(&mut self, group: Group, channels: &[TranslatorChannel; 16]) {
        self.channels[group.index()] = *channels;
    }

    /// Sets the MSB that a Data Entry LSB (CC 38) with no MSB of its own completes.
    ///
    /// A translator completes a lone LSB with the latest CC 6 it read, even one sent for another
    /// setting (M2-104 Appendix D.3.3). A receiver knows the value of the setting that is
    /// selected, so it calls this right after a selection to have the LSB fine-tune that value.
    ///
    /// Does nothing if no setting is selected on `address`, or if a Data Entry that was read
    /// there is still waiting to be sent.
    ///
    /// # Examples
    ///
    /// Fine tuning is selected after a bend range of 12 was entered, then a lone LSB arrives:
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, U7, channel_voice, control_change::ControllerNumber};
    /// use tutti_ump::midi1::parameter_number::Rpn;
    /// use tutti_ump::midi2::{ChannelVoice, ControlValue};
    /// use tutti_ump::translation::Translator;
    /// use tutti_ump::{Address, Group, Message, Ump};
    ///
    /// let address = Address { group: Group::MIN, channel: MidiChannel::MIN };
    /// let change = |controller, value| {
    ///     let change = channel_voice::Message::control_change(controller, U7::new(value).unwrap());
    ///     Ump::from(Message::Midi1ChannelVoice(address, change))
    /// };
    /// let mut translator = Translator::new();
    /// for packet in [
    ///     change(ControllerNumber::RPN_MSB, 0),
    ///     change(ControllerNumber::RPN_LSB, 0),
    ///     change(ControllerNumber::DATA_ENTRY_MSB, 12),
    ///     change(ControllerNumber::RPN_LSB, 1),
    /// ] {
    ///     let _ = translator.push(packet);
    /// }
    /// translator.set_data_msb(address, U7::new(64).unwrap());
    ///
    /// let sent = translator.push(change(ControllerNumber::DATA_ENTRY_LSB, 0)).packet().unwrap();
    /// let centre = ChannelVoice::RegisteredController {
    ///     controller: Rpn::CHANNEL_FINE_TUNING,
    ///     value: ControlValue::CENTER,
    /// };
    /// assert_eq!(sent.decode(), Ok(Message::Midi2ChannelVoice(address, centre)));
    /// ```
    pub fn set_data_msb(&mut self, address: Address, msb: U7) {
        let channel = &mut self.channels[address.group.index()][address.channel.index()];
        if channel.selected != Selected::None
            && matches!(channel.entry, Entry::Empty | Entry::Sent(_))
        {
            channel.entry = Entry::Sent(msb);
        }
    }

    /// Forgets every selection, Data Entry and Bank Select, as at [`new`](Self::new).
    ///
    /// Nothing kept back is sent. Each discarded Data Entry is counted in
    /// [`losses`](Self::losses), and the count itself is kept.
    ///
    /// # Examples
    ///
    /// See the example on [`losses`](Self::losses).
    pub fn reset(&mut self) {
        for group in Group::all() {
            self.reset_group(group);
        }
    }

    /// [`reset`](Self::reset) for the sixteen channels of `group` alone.
    ///
    /// A Group is a separate set of channels (M2-104 section 2.1.2), so sequences in progress on
    /// the other Groups stay.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::midi1::{channel_voice, control_change::ControllerNumber, MidiChannel, U7};
    /// # use tutti_ump::translation::Translator;
    /// # use tutti_ump::{Address, Group, Message, Ump};
    /// # let address = Address { group: Group::MIN, channel: MidiChannel::MIN };
    /// # let mut translator = Translator::new();
    /// # for (controller, value) in [
    /// #     (ControllerNumber::RPN_MSB, 0),
    /// #     (ControllerNumber::RPN_LSB, 0),
    /// #     (ControllerNumber::DATA_ENTRY_MSB, 12),
    /// # ] {
    /// #     let change = channel_voice::Message::control_change(controller, U7::new(value).unwrap());
    /// #     let _ = translator.push(Ump::from(Message::Midi1ChannelVoice(address, change)));
    /// # }
    /// // A setting was selected and its first value byte sent (CC 101, 100 and 6).
    /// translator.reset_group(Group::new(1).unwrap());
    /// assert_eq!(translator.losses(), tutti_units::Losses::ZERO);
    /// translator.reset_group(Group::MIN);
    /// assert_eq!(translator.losses(), tutti_units::Losses::lost(1));
    /// ```
    pub fn reset_group(&mut self, group: Group) {
        for channel in &mut self.channels[group.index()] {
            self.losses += channel.waiting();
            *channel = TranslatorChannel::EMPTY;
        }
    }

    /// Returns the parameter numbers the channel at `address` was given.
    #[must_use]
    pub fn selection(&self, address: Address) -> ParameterSelection {
        let channel = &self.channels[address.group.index()][address.channel.index()];
        ParameterSelection {
            registered: [channel.rpn.msb, channel.rpn.lsb],
            assignable: [channel.nrpn.msb, channel.nrpn.lsb],
            is_registered: channel.is_registered,
        }
    }

    /// Returns the standard setting selected on `address`, or `None`.
    ///
    /// `None` also means a device-specific setting, the Null Function or nothing is selected.
    ///
    /// Data Increment and Decrement (CC 96 and 97) pass through as Control Changes (M2-104 Appendix
    /// D.3.3). A MIDI 1.0 receiver that acts on them reads this to know which setting they step
    /// (RP-018). Call [`flush`](Self::flush) first.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::{channel_voice, control_change::ControllerNumber, parameter_number::Rpn, U7};
    /// use tutti_ump::translation::Translator;
    /// use tutti_ump::{Address, Group, Message, Ump};
    ///
    /// let address = Address { group: Group::MIN, channel: tutti_ump::midi1::MidiChannel::MIN };
    /// let select = |controller, value| {
    ///     let change = channel_voice::Message::control_change(controller, U7::new(value).unwrap());
    ///     Ump::from(Message::Midi1ChannelVoice(address, change))
    /// };
    /// let mut translator = Translator::new();
    /// assert_eq!(translator.selected_registered(address), None);
    /// assert_eq!(translator.push(select(ControllerNumber::RPN_MSB, 0)).packet(), None);
    /// assert_eq!(translator.push(select(ControllerNumber::RPN_LSB, 0)).packet(), None);
    /// assert_eq!(translator.selected_registered(address), Some(Rpn::PITCH_BEND_SENSITIVITY));
    /// ```
    #[must_use]
    pub fn selected_registered(&self, address: Address) -> Option<Rpn> {
        let channel = &self.channels[address.group.index()][address.channel.index()];
        match channel.selected {
            Selected::Registered(rpn) => Some(rpn),
            Selected::None | Selected::Assignable(_) => None,
        }
    }

    /// Returns the assignable parameter (NRPN) a Data Entry of `address` would change now, if
    /// one is selected.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, U7, channel_voice, control_change::ControllerNumber};
    /// use tutti_ump::translation::Translator;
    /// use tutti_ump::{Address, Group, Message, Ump};
    ///
    /// let address = Address { group: Group::MIN, channel: MidiChannel::MIN };
    /// let mut translator = Translator::new();
    /// for (controller, value) in [(ControllerNumber::NRPN_MSB, 3), (ControllerNumber::NRPN_LSB, 4)] {
    ///     let message = channel_voice::Message::control_change(controller, U7::new(value).unwrap());
    ///     translator.push(Ump::from(Message::Midi1ChannelVoice(address, message)));
    /// }
    /// assert_eq!(translator.selected_assignable(address).map(|nrpn| nrpn.index().get()), Some(4));
    /// assert_eq!(translator.selected_registered(address), None);
    /// ```
    #[must_use]
    pub fn selected_assignable(&self, address: Address) -> Option<Nrpn> {
        let channel = &self.channels[address.group.index()][address.channel.index()];
        match channel.selected {
            Selected::Assignable(nrpn) => Some(nrpn),
            Selected::None | Selected::Registered(_) => None,
        }
    }

    /// Returns the Bank Select that the next Program Change on `address` is in, or `None` if none
    /// has arrived.
    ///
    /// A bank stays for every Program Change after it, until another Bank Select
    /// (M2-104 Appendix D.3.4).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, U7, channel_voice, control_change::ControllerNumber};
    /// use tutti_ump::midi2::Bank;
    /// use tutti_ump::translation::Translator;
    /// use tutti_ump::{Address, Group, Message};
    ///
    /// let address = Address { group: Group::MIN, channel: MidiChannel::MIN };
    /// let bank = U7::new(121).unwrap();
    /// let mut translator = Translator::new();
    /// assert_eq!(translator.bank(address), None);
    /// let select = channel_voice::Message::control_change(ControllerNumber::BANK_SELECT, bank);
    /// let _ = translator.push(Message::Midi1ChannelVoice(address, select).into());
    /// assert_eq!(translator.bank(address), Some(Bank { msb: bank, lsb: U7::MIN }));
    /// ```
    #[must_use]
    pub fn bank(&self, address: Address) -> Option<Bank> {
        self.channels[address.group.index()][address.channel.index()].bank
    }

    /// Returns the Data Entry LSB (CC 38) that waits on `address` for the Data Entry MSB (CC 6)
    /// it goes with, having come before it, or `None` where none does.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::{Address, Message, Group, Ump};
    /// use tutti_ump::midi1::{channel_voice, MidiChannel, U7};
    /// use tutti_ump::midi1::control_change::ControllerNumber;
    /// use tutti_ump::translation::Translator;
    ///
    /// let address = Address { group: Group::MIN, channel: MidiChannel::MIN };
    /// let mut translator = Translator::new();
    /// let mut change = |controller, value| {
    ///     let value = U7::new(value).unwrap();
    ///     let voice = channel_voice::Message::control_change(controller, value);
    ///     translator.push(Ump::from(Message::midi1(address, voice)));
    ///     translator.early_data_lsb(address).map(U7::get)
    /// };
    /// change(ControllerNumber::RPN_MSB, 0);
    /// change(ControllerNumber::RPN_LSB, 1);
    /// assert_eq!(change(ControllerNumber::DATA_ENTRY_LSB, 5), Some(5));
    /// assert_eq!(change(ControllerNumber::DATA_ENTRY_MSB, 64), None);
    /// ```
    #[must_use]
    pub fn early_data_lsb(&self, address: Address) -> Option<U7> {
        match self.channels[address.group.index()][address.channel.index()].entry {
            Entry::EarlyLsb(lsb) => Some(lsb),
            Entry::Empty | Entry::Waiting(_) | Entry::Sent(_) => None,
        }
    }

    /// Whether a Data Entry LSB (CC 38) on `address` now would wait for its MSB: a parameter is
    /// selected there with no Data Entry MSB, so the LSB would send nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::{Address, Group};
    /// use tutti_ump::midi1::MidiChannel;
    /// use tutti_ump::translation::Translator;
    ///
    /// let address = Address { group: Group::MIN, channel: MidiChannel::MIN };
    /// // Nothing is selected, so Data Entry goes nowhere.
    /// assert!(!Translator::new().takes_early_data_lsb(address));
    /// ```
    #[must_use]
    pub fn takes_early_data_lsb(&self, address: Address) -> bool {
        let channel = &self.channels[address.group.index()][address.channel.index()];
        channel.selected != Selected::None
            && matches!(channel.entry, Entry::Empty | Entry::EarlyLsb(_))
    }

    /// Returns how many kept-back Data Entry messages were discarded.
    ///
    /// A CC 6 or CC 38 still waiting is discarded by [`reset`](Self::reset),
    /// [`reset_group`](Self::reset_group), a System Reset or a Reset All Controllers, and counted
    /// once. The count is never reset.
    ///
    /// A Data Entry after the Null Function, or with nothing selected, is not a loss: D.3.3 does
    /// not translate it.
    ///
    /// # Examples
    ///
    /// A CC 6 with nothing following it is lost on reset:
    ///
    /// ```
    /// use tutti_ump::midi1::{channel_voice, control_change::ControllerNumber, U7};
    /// use tutti_ump::translation::Translator;
    /// use tutti_ump::tutti_units::Losses;
    /// use tutti_ump::{Address, Group, Message, Ump};
    ///
    /// let address = Address { group: Group::MIN, channel: tutti_ump::midi1::MidiChannel::MIN };
    /// let send = |translator: &mut Translator, controller, value| {
    ///     let change = channel_voice::Message::control_change(controller, U7::new(value).unwrap());
    ///     let _ = translator.push(Ump::from(Message::Midi1ChannelVoice(address, change)));
    /// };
    /// let mut translator = Translator::new();
    /// send(&mut translator, ControllerNumber::RPN_MSB, 0);
    /// send(&mut translator, ControllerNumber::RPN_LSB, 0);
    /// send(&mut translator, ControllerNumber::DATA_ENTRY_MSB, 12);
    /// translator.reset();
    /// assert_eq!(translator.losses(), Losses::lost(1));
    /// ```
    #[must_use]
    pub const fn losses(&self) -> Losses {
        self.losses
    }

    /// Sends every message still kept back, adding each packet to `out`.
    ///
    /// A CC 6 with no CC 38 is sent with LSB 0, and a CC 38 with no CC 6 with MSB 0. The selections
    /// stay.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::{channel_voice, control_change::ControllerNumber, U7};
    /// use tutti_ump::translation::Translator;
    /// use tutti_ump::{Address, Group, Message, Ump};
    ///
    /// let address = Address { group: Group::MIN, channel: tutti_ump::midi1::MidiChannel::MIN };
    /// let mut translator = Translator::new();
    /// for (controller, value) in [(ControllerNumber::RPN_MSB, 0), (ControllerNumber::RPN_LSB, 0),
    ///                             (ControllerNumber::DATA_ENTRY_MSB, 12)] {
    ///     let change = channel_voice::Message::control_change(controller, U7::new(value).unwrap());
    ///     assert_eq!(translator.push(Ump::from(Message::Midi1ChannelVoice(address, change))).packet(), None);
    /// }
    /// let mut out = Vec::new();
    /// translator.flush(&mut out);
    /// assert_eq!(out.len(), 1);
    /// ```
    pub fn flush(&mut self, out: &mut impl Extend<Ump>) {
        for (group, row) in Group::all().zip(&mut self.channels) {
            for (channel, state) in MidiChannel::all().zip(row) {
                if let Some(voice) = state.flush() {
                    out.extend([
                        Message::Midi2ChannelVoice(Address { group, channel }, voice).into(),
                    ]);
                }
            }
        }
    }

    /// Returns the packet kept back on `address`'s channel, if there is one.
    ///
    /// It is [`flush`](Self::flush) for one channel. An MPE receiver acts on settings 0 and 6 at
    /// their CC 6, so it calls this after that CC 6. Other channels keep waiting for their CC 38.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::midi1::{channel_voice, control_change::ControllerNumber, MidiChannel, U7};
    /// # use tutti_ump::translation::Translator;
    /// # use tutti_ump::{Address, Group, Message, Ump};
    /// # let address = Address { group: Group::MIN, channel: MidiChannel::MIN };
    /// # let mut translator = Translator::new();
    /// # for (controller, value) in [
    /// #     (ControllerNumber::RPN_MSB, 0),
    /// #     (ControllerNumber::RPN_LSB, 0),
    /// #     (ControllerNumber::DATA_ENTRY_MSB, 12),
    /// # ] {
    /// #     let change = channel_voice::Message::control_change(controller, U7::new(value).unwrap());
    /// #     let _ = translator.push(Ump::from(Message::Midi1ChannelVoice(address, change)));
    /// # }
    /// // A setting was selected and its first value byte sent (CC 101, 100 and 6).
    /// assert!(translator.flush_channel(address).is_some());
    /// assert_eq!(translator.flush_channel(address), None);
    /// ```
    #[must_use = "the translation is the returned packet"]
    pub fn flush_channel(&mut self, address: Address) -> Option<Ump> {
        self.channels[address.group.index()][address.channel.index()]
            .flush()
            .map(|voice| Message::Midi2ChannelVoice(address, voice).into())
    }

    /// Converts one packet.
    ///
    /// Returns [`Pushed::Kept`] for a packet kept back as part of an unfinished sequence, and
    /// [`Pushed::Discarded`] for one that nothing comes of: a Data Entry with no parameter selected, or a MIDI 2.0 Control Change the Protocol
    /// ignores (CC 0, 6, 32, 38, 98 to 101).
    ///
    /// Otherwise it returns the converted packet. A select or CC 6 that completes a sequence
    /// returns that sequence's message, and is itself absorbed.
    ///
    /// # Examples
    ///
    /// See the example on [`Translator`].
    pub fn push(&mut self, ump: Ump) -> Pushed {
        let (address, voice) = match ump.decode() {
            Ok(Message::Midi1ChannelVoice(address, voice)) => (address, voice),
            // The MIDI 2.0 Protocol has messages of its own for what these
            // controllers carry, and a receiver ignores them as Control Change.
            Ok(Message::Midi2ChannelVoice(
                _,
                midi2::ChannelVoice::ControlChange { controller, .. },
            )) if crate::translation::is_ignored_by_midi2_receivers(controller) => {
                return Pushed::Discarded;
            }
            // Every channel of the Group goes back to its power-up state.
            Ok(Message::System(group, system::Message::RealTime(RealTime::Reset))) => {
                self.reset_group(group);
                return Pushed::Packet(ump);
            }
            _ => return Pushed::Packet(ump),
        };
        let channel = &mut self.channels[address.group.index()][address.channel.index()];
        // A Control Change that gives nothing is a part of a later message, but for a Data
        // Entry with nothing for it to set; any other message gives its own.
        let spent = match voice {
            tutti_midi1::channel_voice::Message::ControlChange { controller, .. } => {
                matches!(
                    controller,
                    ControllerNumber::DATA_ENTRY_MSB | ControllerNumber::DATA_ENTRY_LSB
                ) && channel.selected == Selected::None
            }
            _ => true,
        };
        let voice = match voice {
            tutti_midi1::channel_voice::Message::ControlChange {
                controller: ControllerNumber::RESET_ALL_CONTROLLERS,
                value,
            } => {
                self.losses += channel.reset_all();
                Some(midi2::ChannelVoice::control_change(
                    ControllerNumber::RESET_ALL_CONTROLLERS,
                    ControlValue::from(value),
                ))
            }
            tutti_midi1::channel_voice::Message::ControlChange { controller, value } => {
                let sent = channel.control_change(controller, value);
                if self.msb_at_once && controller == ControllerNumber::DATA_ENTRY_MSB {
                    sent.or_else(|| channel.flush())
                } else {
                    sent
                }
            }
            tutti_midi1::channel_voice::Message::ProgramChange(program) => {
                Some(midi2::ChannelVoice::ProgramChange {
                    program,
                    bank: channel.bank,
                })
            }
            tutti_midi1::channel_voice::Message::NoteOn { note, velocity }
                if velocity.get() != 0 =>
            {
                Some(midi2::ChannelVoice::NoteOn {
                    note,
                    velocity: channel.velocity(velocity),
                    attribute: Attribute::NoAttributeData,
                })
            }
            tutti_midi1::channel_voice::Message::NoteOff { note, velocity } => {
                Some(midi2::ChannelVoice::NoteOff {
                    note,
                    velocity: channel.velocity(velocity),
                    attribute: Attribute::NoAttributeData,
                })
            }
            other => {
                // A Note On at velocity 0 is a Note Off, and the prefix has no
                // effect on it (CA-031), but the Note On/Off it was for is parsed.
                if matches!(other, tutti_midi1::channel_voice::Message::NoteOn { .. }) {
                    channel.velocity_low = None;
                }
                midi2::ChannelVoice::try_from(other).ok()
            }
        };
        match voice {
            Some(voice) => Pushed::Packet(Message::Midi2ChannelVoice(address, voice).into()),
            None if spent => Pushed::Discarded,
            None => Pushed::Kept,
        }
    }
}
