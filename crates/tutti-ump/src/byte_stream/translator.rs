//! The stateful MIDI 1.0 to MIDI 2.0 translation of M2-104 Appendix D.3: the
//! [`crate::byte_stream::Translator`].

use crate::byte_stream;
use crate::midi2;
use tutti_units::Losses;

use crate::midi2::Attribute;
use crate::{Address, Message, MidiGroup, Ump};
use crate::{channel_voice::Bank, channel_voice::ControlValue, channel_voice::NoteVelocity};
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_midi1::{controller::ControllerNumber, controller::Nrpn, controller::Rpn};

/// Which parameter number a channel's Data Entry belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Selected {
    /// None selected, or the Null Function (D.3.3): Data Entry is not translated.
    None,
    Registered,
    Assignable,
}

/// The Data Entry of a channel's selected parameter, held until a trigger sends it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

/// One channel's state.
#[derive(Clone, Copy, Debug)]
struct Channel {
    /// The registered and the assignable number, each kept whole: a select of
    /// one half keeps the other half as last selected.
    rpn: Rpn,
    nrpn: Nrpn,
    selected: Selected,
    entry: Entry,
    /// The Bank Select as last sent, once one has arrived: the bank is valid
    /// from then on (D.3.4).
    bank: Option<Bank>,
    /// The low 7 bits a High Resolution Velocity Prefix (CC 88) gave the next
    /// Note On or Note Off on this channel.
    velocity_low: Option<U7>,
}

impl Channel {
    const EMPTY: Self = Self {
        rpn: Rpn::new(U7::MIN, U7::MIN),
        nrpn: Nrpn::new(U7::MIN, U7::MIN),
        selected: Selected::None,
        entry: Entry::Empty,
        bank: None,
        velocity_low: None,
    };

    /// The Data Entry that is still waiting for a trigger, as one lost message.
    const fn waiting(&self) -> Losses {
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
    fn velocity(&mut self, high: U7) -> NoteVelocity {
        match self.velocity_low.take() {
            Some(low) => NoteVelocity::from(U14::from_halves(high, low)),
            None => NoteVelocity::from(high),
        }
    }

    /// A Control Change on this channel: absorbed into a run or a bank, or
    /// translated. The Control Change that sends a run sends it and is itself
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
                let (selected, null) = if matches!(
                    controller,
                    ControllerNumber::RPN_MSB | ControllerNumber::RPN_LSB
                ) {
                    self.rpn = if is_msb {
                        self.rpn.with_bank(value)
                    } else {
                        self.rpn.with_index(value)
                    };
                    (Selected::Registered, self.rpn.is_null())
                } else {
                    self.nrpn = if is_msb {
                        self.nrpn.with_bank(value)
                    } else {
                        self.nrpn.with_index(value)
                    };
                    (Selected::Assignable, self.nrpn.is_null())
                };
                self.selected = if null { Selected::None } else { selected };
                sent
            }
            ControllerNumber::DATA_ENTRY => self.data_msb(value),
            ControllerNumber::DATA_ENTRY_LSB => self.data_lsb(value),
            // CA-031: Bn 58 vv is the lower 7 bits of the next Note On or Note Off's
            // velocity on this channel. It is the MIDI 1.0 spelling of what the
            // 16-bit velocity carries, so it is absorbed (M2-104 section 7.4.6: CC 88
            // is not used for High Resolution Velocity in the MIDI 2.0 Protocol).
            ControllerNumber::VELOCITY_PREFIX => {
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
    /// the run before it, with LSB 0), and this one waits for its LSB, or is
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
            Entry::Waiting(held) => {
                self.entry = Entry::Waiting(msb);
                self.controller(held, U7::MIN)
            }
            Entry::EarlyLsb(lsb) => {
                self.entry = Entry::Sent(msb);
                self.controller(msb, lsb)
            }
        }
    }

    /// A Data Entry LSB: it sends the run with the held CC 6, or waits for one.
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

    /// Sends what a run that is ending has not sent: a CC 6 with no CC 38 after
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
    /// held CC 6. What a run had not sent goes with it (sending it as well would make
    /// two packets of one), and the count of it lost is returned.
    fn reset_all(&mut self) -> Losses {
        let lost = self.waiting();
        self.rpn = Rpn::NULL;
        self.nrpn = Nrpn::NULL;
        self.selected = Selected::None;
        self.entry = Entry::Empty;
        lost
    }

    /// The selected parameter at 14-bit data of `msb` and `lsb`.
    fn controller(&self, msb: U7, lsb: U7) -> Option<midi2::ChannelVoice> {
        let data = U14::from_halves(msb, lsb);
        match self.selected {
            Selected::None => None,
            Selected::Registered => Some(midi2::ChannelVoice::Registered {
                controller: self.rpn,
                value: ControlValue::from_registered(self.rpn.index(), data),
            }),
            Selected::Assignable => Some(midi2::ChannelVoice::Assignable {
                controller: self.nrpn,
                value: ControlValue::from(data),
            }),
        }
    }
}

/// Converts a stream of MIDI 1.0 packets to MIDI 2.0, combining Control Change sequences
/// into single messages.
///
/// Use it instead of [`Message::to_midi2`] when the input may contain Bank Select, RPN or
/// NRPN sequences, or High Resolution Velocity prefixes. It is the stateful Default
/// Translation of M2-104 Appendix D.3. Each Group and channel is tracked separately, and
/// the Group is kept. A MIDI 1.0 channel voice message becomes the MIDI 2.0 channel voice
/// message it means, by
/// `crate::midi2::ChannelVoice::try_from` (M2-104 D.3.1, M2-115 section 3) except for what needs the
/// messages around it:
///
/// - Registered and Assignable Controllers: a select (CC 101 and 100, or 99 and 98)
///   and its Data Entry (CC 6 and 38) are one message, sent on a CC 38, a later CC
///   6 or a new select (D.3.3). The Null Function is not translated.
/// - Program Change: it carries the channel's Bank Select, once one has arrived
///   (D.3.4).
/// - Note On and Note Off: a High Resolution Velocity Prefix (CC 88, CA-031) gives
///   the low 7 bits of the velocity (D.2.1).
/// - Reset All Controllers (CC 121, RP-015) also nulls the selected parameter.
///
/// A MIDI 2.0 Control Change of CC 0, 6, 32, 38 or 98 to 101 is dropped (M2-104
/// section 7.4.6, [`is_ignored_by_midi2_receivers`](crate::byte_stream::is_ignored_by_midi2_receivers)), and every other packet
/// passes through unchanged. Each packet in gives at most one packet out.
///
/// A Data Entry MSB (CC 6) is held back until its LSB (CC 38), a later CC 6 or a new select
/// completes it. If your stream ends first, call [`flush`](Self::flush) to send what is
/// still held. The specification suggests a short timeout for this (D.3.3); the translator
/// does not implement it, because it takes no time input. Call
/// [`reset_group`](Self::reset_group) when a transport that delimits the stream of one
/// Group starts a new stream.
///
/// It does not allocate.
///
/// # Examples
///
/// ```
/// use tutti_ump::{Address, Message, MidiGroup, Ump};
/// use tutti_ump::midi1::{MidiChannel, U7};
/// use tutti_ump::midi1::controller::ControllerNumber;
///
/// let address = Address { group: MidiGroup::MIN, channel: MidiChannel::MIN };
/// let cc = |controller: u8, value: u8| {
///     Ump::from(Message::Midi1ChannelVoice(address, tutti_ump::midi1::channel_voice::ChannelVoice::ControlChange {
///         controller: ControllerNumber::new(controller).unwrap(),
///         value: U7::new(value).unwrap(),
///     }))
/// };
/// let mut translator = tutti_ump::byte_stream::Translator::new();
/// let mut out = Vec::new();
/// // Pitch bend sensitivity, 12 semitones: RPN 0/0, Data Entry 12 then 0.
/// for ump in [cc(101, 0), cc(100, 0), cc(6, 12), cc(38, 0)] {
///     out.extend(translator.push(ump));
/// }
/// assert_eq!(out.len(), 1);
/// let Ok(Message::Midi2ChannelVoice(_, tutti_ump::midi2::ChannelVoice::Registered { value, .. })) = out[0].decode() else {
///     unreachable!()
/// };
/// // Zero-extended: the semitones are the top 7 bits.
/// assert_eq!(value.get(), 12 << 25);
/// ```
#[derive(Clone, Debug)]
pub struct Translator {
    channels: [[Channel; 16]; 16],
    dropped: Losses,
}

impl byte_stream::Translator {
    /// A translator with nothing selected on any channel.
    #[must_use]
    #[expect(
        clippy::new_without_default,
        reason = "an empty state is no value of the spec, so there is no Default"
    )]
    pub const fn new() -> Self {
        Self {
            channels: [[Channel::EMPTY; 16]; 16],
            dropped: Losses::ZERO,
        }
    }

    /// Forgets every selection, Data Entry and Bank Select, as at [`new`](Self::new).
    ///
    /// Nothing held back is sent: each Data Entry it discards is counted in
    /// [`dropped`](Self::dropped), which it keeps.
    pub fn reset(&mut self) {
        for group in MidiGroup::all() {
            self.reset_group(group);
        }
    }

    /// [`reset`](Self::reset) for the sixteen channels of `group` alone.
    ///
    /// A Group is a channel space of its own (M2-104 section 2.1.2), so the sequences in
    /// progress on the other Groups stay as they were.
    pub fn reset_group(&mut self, group: MidiGroup) {
        for channel in &mut self.channels[group.index()] {
            self.dropped += channel.waiting();
            *channel = Channel::EMPTY;
        }
    }

    /// Returns the number of held Data Entry messages that were discarded.
    ///
    /// A CC 6 or a CC 38 still waiting for its completion is discarded by
    /// [`reset`](Self::reset), [`reset_group`](Self::reset_group) or a Reset All
    /// Controllers, and counted once. The count is never reset. A Data Entry after the
    /// Null Function or with nothing selected is not a loss: D.3.3 does not translate it.
    #[must_use]
    pub const fn dropped(&self) -> Losses {
        self.dropped
    }

    /// Sends every sequence still held back, as its CC 6 or CC 38 would have (a CC 6 with
    /// no CC 38 is sent with LSB 0, a CC 38 with no CC 6 with MSB 0), appending each packet
    /// to `out`. Nothing else changes: the selections stay.
    pub fn flush(&mut self, out: &mut impl Extend<Ump>) {
        for (group, row) in MidiGroup::all().zip(&mut self.channels) {
            for (channel, state) in MidiChannel::all().zip(row) {
                if let Some(voice) = state.flush() {
                    out.extend([
                        Message::Midi2ChannelVoice(Address { group, channel }, voice).into(),
                    ]);
                }
            }
        }
    }

    /// Converts one packet.
    ///
    /// Returns `None` if the packet is held back as part of a sequence that is not
    /// finished yet (a select, Data Entry or Bank Select that ends no sequence), or is a
    /// MIDI 2.0 Control Change that the Protocol ignores (CC 0, 6, 32, 38, 98 to 101).
    /// Otherwise it returns the converted packet; a select or a CC 6 that ends a sequence
    /// returns that sequence's controller, and is itself absorbed.
    #[must_use = "the translation is the returned packet"]
    pub fn push(&mut self, ump: Ump) -> Option<Ump> {
        let (address, voice) = match ump.decode() {
            Ok(Message::Midi1ChannelVoice(address, voice)) => (address, voice),
            // The MIDI 2.0 Protocol has messages of its own for what these
            // controllers carry, and a receiver ignores them as Control Change.
            Ok(Message::Midi2ChannelVoice(
                _,
                midi2::ChannelVoice::ControlChange { controller, .. },
            )) if crate::byte_stream::is_ignored_by_midi2_receivers(controller) => {
                return None;
            }
            _ => return Some(ump),
        };
        let channel = &mut self.channels[address.group.index()][address.channel.index()];
        let voice = match voice {
            tutti_midi1::channel_voice::ChannelVoice::ControlChange {
                controller: ControllerNumber::RESET_ALL,
                value,
            } => {
                self.dropped += channel.reset_all();
                Some(midi2::ChannelVoice::control_change(
                    ControllerNumber::RESET_ALL,
                    ControlValue::from(value),
                ))
            }
            tutti_midi1::channel_voice::ChannelVoice::ControlChange { controller, value } => {
                channel.control_change(controller, value)
            }
            tutti_midi1::channel_voice::ChannelVoice::ProgramChange(program) => {
                Some(midi2::ChannelVoice::ProgramChange {
                    program,
                    bank: channel.bank,
                })
            }
            tutti_midi1::channel_voice::ChannelVoice::NoteOn { note, velocity }
                if velocity.get() != 0 =>
            {
                Some(midi2::ChannelVoice::NoteOn {
                    note,
                    velocity: channel.velocity(velocity),
                    attribute: Attribute::None,
                })
            }
            tutti_midi1::channel_voice::ChannelVoice::NoteOff { note, velocity } => {
                Some(midi2::ChannelVoice::NoteOff {
                    note,
                    velocity: channel.velocity(velocity),
                    attribute: Attribute::None,
                })
            }
            other => {
                // A Note On at velocity 0 is a Note Off, and the prefix has no
                // effect on it (CA-031), but the Note On/Off it was for is parsed.
                if matches!(
                    other,
                    tutti_midi1::channel_voice::ChannelVoice::NoteOn { .. }
                ) {
                    channel.velocity_low = None;
                }
                midi2::ChannelVoice::try_from(other).ok()
            }
        };
        voice.map(|voice| Message::Midi2ChannelVoice(address, voice).into())
    }
}
