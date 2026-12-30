//! Moving a note message to another key, and ending the note it starts.

use tutti_midi1::channel_voice::{self, DEFAULT_RELEASE_VELOCITY, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;

use crate::midi2::{Attribute, ChannelVoice, ControlValue, RegisteredPerNoteController, Velocity};
use crate::reserved::MaybeReserved;
use crate::stream::Protocol;
use crate::{Address, Group, Message};
use tutti_midi1::system::{self, RealTime};

/// The pedals that keep sounds going: the damper and the sostenuto, which keep a note sounding
/// past its Note Off, and Hold 2, which MIDI 1.0 gives no fixed function and some instruments
/// keep notes by.
pub(crate) const SUSTAINING_PEDALS: [ControllerNumber; 3] = [
    ControllerNumber::DAMPER_PEDAL,
    ControllerNumber::SOSTENUTO,
    ControllerNumber::HOLD_2,
];

impl Message {
    /// Returns the Group this message is for, or `None` for one that has none.
    ///
    /// Utility and UMP Stream messages are about the connection, not a Group.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::system::{Message as System, RealTime};
    /// use tutti_ump::utility::Utility;
    /// use tutti_ump::{Group, Message};
    ///
    /// let start = Message::System(Group::MIN, System::RealTime(RealTime::Start));
    /// assert_eq!(start.group(), Some(Group::MIN));
    /// assert_eq!(Message::Utility(Utility::Noop).group(), None);
    /// ```
    #[must_use]
    pub const fn group(&self) -> Option<Group> {
        match *self {
            Self::Midi1ChannelVoice(address, _) | Self::Midi2ChannelVoice(address, _) => {
                Some(address.group)
            }
            Self::System(group, _)
            | Self::SysEx7(group, _)
            | Self::SysEx8(group, _)
            | Self::MixedDataSet(group, _)
            | Self::FlexData(group, _) => Some(group),
            Self::Utility(_) | Self::Stream(_) => None,
        }
    }

    /// Returns the note number this message names, or `None` if it is about no single note.
    ///
    /// A Portamento Control message (CC 84) names the note the glide starts from (CA-019).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, U7, channel_voice, control_change::ControllerNumber};
    /// use tutti_ump::Message;
    ///
    /// let glide = channel_voice::Message::control_change(
    ///     ControllerNumber::PORTAMENTO_CONTROL,
    ///     U7::new(60).unwrap(),
    /// );
    /// let message = Message::midi1(MidiChannel::MIN, glide);
    /// assert_eq!(message.named_note().map(|note| note.get()), Some(60));
    /// ```
    #[must_use]
    pub fn named_note(&self) -> Option<NoteNumber> {
        use channel_voice::Message as M;
        const GLIDE: ControllerNumber = ControllerNumber::PORTAMENTO_CONTROL;
        match *self {
            Self::Midi1ChannelVoice(_, voice) => match voice {
                M::NoteOn { note, .. }
                | M::NoteOff { note, .. }
                | M::PolyphonicKeyPressure { note, .. } => Some(note),
                M::ControlChange {
                    controller: GLIDE,
                    value,
                } => Some(value.into()),
                _ => None,
            },
            Self::Midi2ChannelVoice(_, voice) => match voice {
                ChannelVoice::ControlChange {
                    controller: GLIDE,
                    value,
                } => NoteNumber::new(value.to_u7().get()),
                _ => voice.note(),
            },
            _ => None,
        }
    }

    /// Returns this channel message for the channel `address` and the key `note`.
    ///
    /// The note it [names](Self::named_note) becomes `note`. A pitch it carries for that note
    /// (the Pitch 7.9 attribute, or Registered Per-Note Controller 3) moves by the same number
    /// of semitones. A message about no single note only changes channel.
    ///
    /// Returns `None` for a message that is not a channel message, and when the pitch would
    /// leave its range.
    ///
    /// # Examples
    ///
    /// A keyboard split sends the low notes an octave up, on another channel:
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, channel_voice::NoteNumber};
    /// use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// use tutti_ump::{Address, Group, Message};
    ///
    /// let note = |number| NoteNumber::new(number).unwrap();
    /// let on = Message::midi2(MidiChannel::MIN, ChannelVoice::note_on(note(40), Velocity::CENTER));
    /// let to = Address { group: Group::MIN, channel: MidiChannel::new(1).unwrap() };
    /// assert_eq!(
    ///     on.retargeted(to, note(52)),
    ///     Some(Message::midi2(to, ChannelVoice::note_on(note(52), Velocity::CENTER))),
    /// );
    /// ```
    #[must_use]
    pub fn retargeted(self, address: Address, note: NoteNumber) -> Option<Self> {
        let interval = self.named_note().map_or(0, |from| {
            // Both are below 128, so the difference fits.
            (i16::from(note.get()) - i16::from(from.get())) as i8
        });
        Some(match self {
            Self::Midi1ChannelVoice(_, voice) => {
                Self::Midi1ChannelVoice(address, retarget_midi1(voice, note))
            }
            Self::Midi2ChannelVoice(_, voice) => {
                Self::Midi2ChannelVoice(address, retarget_midi2(voice, note, interval)?)
            }
            _ => return None,
        })
    }

    /// Returns the Note Off for `note` at `address` in `protocol`, for a release nobody
    /// measured.
    ///
    /// The release velocity is 64 in MIDI 1.0 and [`Velocity::DEFAULT_RELEASE`] in MIDI 2.0.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, channel_voice::NoteNumber};
    /// use tutti_ump::stream::Protocol;
    /// use tutti_ump::{Group, Message, Ump};
    ///
    /// let note = NoteNumber::new(60).unwrap();
    /// let off = Message::default_note_off(MidiChannel::MIN.into(), note, Protocol::Midi1);
    /// assert_eq!(Ump::from(off).words(), [0x2080_3C40]);
    /// ```
    #[must_use]
    pub fn default_note_off(address: Address, note: NoteNumber, protocol: Protocol) -> Self {
        match protocol {
            Protocol::Midi1 => Self::midi1(
                address,
                channel_voice::Message::note_off(note, DEFAULT_RELEASE_VELOCITY),
            ),
            Protocol::Midi2 => Self::midi2(
                address,
                ChannelVoice::note_off(note, Velocity::DEFAULT_RELEASE),
            ),
        }
    }

    /// Returns whether this ends every note of its channel: All Sound Off, All Notes Off or a mode
    /// message (MIDI 1.0 Detailed Specification, Channel Mode Messages).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, U7, channel_voice, control_change::ControllerNumber};
    /// use tutti_ump::Message;
    ///
    /// let off = channel_voice::Message::control_change(ControllerNumber::ALL_NOTES_OFF, U7::MIN);
    /// assert!(Message::midi1(MidiChannel::MIN, off).ends_notes());
    /// ```
    #[must_use]
    pub fn ends_notes(&self) -> bool {
        matches!(
            *self,
            Self::Midi1ChannelVoice(_, channel_voice::Message::ControlChange { controller, .. })
            | Self::Midi2ChannelVoice(_, ChannelVoice::ControlChange { controller, .. })
                if controller.ends_notes()
        )
    }

    /// Returns whether this can end a note that sounds, or lift a pedal that keeps one: a
    /// message a sender must not simply lose.
    ///
    /// These are a Note Off, a MIDI 1.0 Note On of velocity 0 among them; a lift of the damper,
    /// the sostenuto or Hold 2, a value in the lower half of the range; the Channel Mode
    /// messages that [end notes](Self::ends_notes), and Reset All Controllers, which lifts the
    /// pedals (MIDI 1.0 Detailed Specification, Channel Mode Messages); and System Reset.
    ///
    /// Local Control, the other Channel Mode message, does neither. System Exclusive is not
    /// read, so a message that resets a receiver by it, such as GM System On, answers `false`.
    ///
    /// Of the pedals and switches it answers for the three that may keep a note sounding.
    /// [`Record::release`](crate::sender::Record::release) lifts all six (CC 64 to 69), so a lift
    /// of the Portamento switch, the soft pedal or the Legato Footswitch takes from what a record
    /// releases, and this still says `false`.
    ///
    /// The answer is about the message alone, not about what is sounding.
    /// [`Record`](crate::sender::Record) keeps what an output refused of these.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, U7, channel_voice, control_change::ControllerNumber};
    /// use tutti_ump::Message;
    ///
    /// let damper = |value| {
    ///     let pedal = ControllerNumber::DAMPER_PEDAL;
    ///     let voice = channel_voice::Message::control_change(pedal, U7::new(value).unwrap());
    ///     Message::midi1(MidiChannel::MIN, voice)
    /// };
    /// assert!(damper(0).can_release());
    /// assert!(!damper(127).can_release());
    /// ```
    #[must_use]
    pub fn can_release(&self) -> bool {
        if self.ended_note().is_some() || self.ends_notes() {
            return true;
        }
        let lifts = |controller: ControllerNumber, off: bool| {
            controller == ControllerNumber::RESET_ALL_CONTROLLERS
                || (off && SUSTAINING_PEDALS.contains(&controller))
        };
        match *self {
            Self::Midi1ChannelVoice(
                _,
                channel_voice::Message::ControlChange { controller, value },
            ) => lifts(controller, value.get() < 64),
            Self::Midi2ChannelVoice(_, ChannelVoice::ControlChange { controller, value }) => {
                lifts(controller, value.get() < 1 << 31)
            }
            Self::System(_, system::Message::RealTime(RealTime::Reset)) => true,
            _ => false,
        }
    }

    /// Returns the [default Note Off](Self::default_note_off) for the note this message
    /// starts, in the same Protocol, or `None` if it starts none.
    ///
    /// Keep it when you send a Note On, to end that note later whatever becomes of the key.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, channel_voice::NoteNumber};
    /// use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// use tutti_ump::Message;
    ///
    /// let note = NoteNumber::new(60).unwrap();
    /// let on = Message::midi2(MidiChannel::MIN, ChannelVoice::note_on(note, Velocity::MAX));
    /// let off = on.to_note_off().unwrap();
    /// assert_eq!(off.ended_note(), on.started_note());
    /// ```
    #[must_use]
    pub fn to_note_off(&self) -> Option<Self> {
        let (address, note) = self.started_note()?;
        let protocol = match self {
            Self::Midi1ChannelVoice(..) => Protocol::Midi1,
            _ => Protocol::Midi2,
        };
        Some(Self::default_note_off(address, note, protocol))
    }
}

fn retarget_midi1(voice: channel_voice::Message, note: NoteNumber) -> channel_voice::Message {
    use channel_voice::Message as M;
    match voice {
        M::NoteOff { velocity, .. } => M::NoteOff { note, velocity },
        M::NoteOn { velocity, .. } => M::NoteOn { note, velocity },
        M::PolyphonicKeyPressure { pressure, .. } => M::PolyphonicKeyPressure { note, pressure },
        M::ControlChange {
            controller: ControllerNumber::PORTAMENTO_CONTROL,
            ..
        } => M::control_change(ControllerNumber::PORTAMENTO_CONTROL, note.into()),
        other @ (M::ControlChange { .. }
        | M::ProgramChange(_)
        | M::ChannelPressure(_)
        | M::PitchBend(_)) => other,
    }
}

fn retarget_midi2(mut voice: ChannelVoice, to: NoteNumber, interval: i8) -> Option<ChannelVoice> {
    match &mut voice {
        ChannelVoice::NoteOn {
            note, attribute, ..
        }
        | ChannelVoice::NoteOff {
            note, attribute, ..
        } => {
            *note = to;
            if let Attribute::Pitch7_9(pitch) = attribute {
                *pitch = pitch.transposed(interval)?;
            }
        }
        ChannelVoice::RegisteredPerNoteController {
            note,
            controller,
            value,
        } => {
            *note = to;
            if *controller == MaybeReserved::Value(RegisteredPerNoteController::Pitch7_25) {
                let pitch = crate::midi2::Pitch::from_q7_25(value.get()).transposed(interval)?;
                *value = ControlValue::new(pitch.q7_25());
            }
        }
        ChannelVoice::AssignablePerNoteController { note, .. }
        | ChannelVoice::PerNotePitchBend { note, .. }
        | ChannelVoice::PolyPressure { note, .. }
        | ChannelVoice::PerNoteManagement { note, .. } => *note = to,
        ChannelVoice::ControlChange {
            controller: ControllerNumber::PORTAMENTO_CONTROL,
            value,
        } => {
            // The note is the top 7 bits; the rest stays.
            let low = value.get() & 0x01FF_FFFF;
            *value = ControlValue::new((u32::from(to.get()) << 25) | low);
        }
        ChannelVoice::ControlChange { .. }
        | ChannelVoice::RegisteredController { .. }
        | ChannelVoice::AssignableController { .. }
        | ChannelVoice::RelativeRegisteredController { .. }
        | ChannelVoice::RelativeAssignableController { .. }
        | ChannelVoice::ProgramChange { .. }
        | ChannelVoice::ChannelPressure(_)
        | ChannelVoice::PitchBend(_) => {}
    }
    Some(voice)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::midi2::Pitch;
    use tutti_midi1::system;
    use tutti_midi1::{MidiChannel, U7};

    fn note(number: u8) -> NoteNumber {
        NoteNumber::new(number).unwrap()
    }

    fn address() -> Address {
        Address {
            group: Group::new(3).unwrap(),
            channel: MidiChannel::new(4).unwrap(),
        }
    }

    /// The pitch fields of M2-104 sections 7.4.14 and 7.4.15.3 are absolute, so they move with
    /// the key: a quarter-tone above note 60 stays a quarter-tone above note 67.
    #[test]
    fn a_retargeted_note_keeps_its_place_between_the_keys() {
        let quarter = |n: u32| Pitch::from_q7_25((n << 25) | (1 << 24));
        let on = Message::midi2(
            MidiChannel::MIN,
            ChannelVoice::NoteOn {
                note: note(60),
                velocity: Velocity::MAX,
                attribute: Attribute::Pitch7_9(quarter(60)),
            },
        );
        assert_eq!(
            on.retargeted(address(), note(67)),
            Some(Message::midi2(
                address(),
                ChannelVoice::NoteOn {
                    note: note(67),
                    velocity: Velocity::MAX,
                    attribute: Attribute::Pitch7_9(quarter(67)),
                },
            ))
        );
        let per_note = |n, pitch: Pitch| {
            Message::midi2(
                MidiChannel::MIN,
                ChannelVoice::RegisteredPerNoteController {
                    note: note(n),
                    controller: MaybeReserved::Value(RegisteredPerNoteController::Pitch7_25),
                    value: ControlValue::new(pitch.q7_25()),
                },
            )
        };
        assert_eq!(
            per_note(60, quarter(60)).retargeted(MidiChannel::MIN.into(), note(48)),
            Some(per_note(48, quarter(48)))
        );
        // A pitch that would leave the 7 bits of note number has no message.
        assert_eq!(
            per_note(60, quarter(120)).retargeted(address(), note(90)),
            None
        );
    }

    /// CA-019: the value of CC 84 is a note number, so it is retargeted as one, in both
    /// Protocols; a message about no note keeps its data.
    #[test]
    fn a_glide_source_is_a_note_and_a_wheel_is_not() {
        let portamento = ControllerNumber::PORTAMENTO_CONTROL;
        let midi1 = |n: u8| {
            Message::midi1(
                MidiChannel::MIN,
                channel_voice::Message::control_change(portamento, U7::new(n).unwrap()),
            )
        };
        assert_eq!(
            midi1(60).retargeted(MidiChannel::MIN.into(), note(72)),
            Some(midi1(72))
        );
        let midi2 = |raw| {
            Message::midi2(
                MidiChannel::MIN,
                ChannelVoice::control_change(portamento, ControlValue::new(raw)),
            )
        };
        assert_eq!(midi2((60 << 25) | 9).named_note(), Some(note(60)));
        assert_eq!(
            midi2((60 << 25) | 9).retargeted(MidiChannel::MIN.into(), note(72)),
            Some(midi2((72 << 25) | 9))
        );
        let bend = Message::midi2(
            MidiChannel::MIN,
            ChannelVoice::PitchBend(crate::midi2::BendValue::new(7)),
        );
        assert_eq!(
            bend.retargeted(address(), note(1)),
            Some(Message::midi2(
                address(),
                ChannelVoice::PitchBend(crate::midi2::BendValue::new(7))
            ))
        );
        let system = Message::System(
            Group::MIN,
            system::Message::RealTime(system::RealTime::Stop),
        );
        assert_eq!(system.retargeted(address(), note(1)), None);
    }

    /// M2-104 Appendix D.3.1: the release velocity nobody measured is 0x8000, 64 in MIDI 1.0,
    /// and the Note Off is in the Protocol of the Note On.
    #[test]
    fn a_releasing_note_off_has_the_neutral_velocity_in_the_protocol_of_the_note_on() {
        let on1 = Message::midi1(
            address(),
            channel_voice::Message::note_on(note(60), U7::new(1).unwrap()),
        );
        assert_eq!(
            on1.to_note_off(),
            Some(Message::midi1(
                address(),
                channel_voice::Message::note_off(note(60), U7::new(64).unwrap())
            ))
        );
        let on2 = Message::midi2(address(), ChannelVoice::note_on(note(60), Velocity::MIN));
        assert_eq!(
            on2.to_note_off(),
            Some(Message::midi2(
                address(),
                ChannelVoice::note_off(note(60), Velocity::new(0x8000))
            ))
        );
        // A MIDI 1.0 Note On at velocity 0 starts nothing.
        let silent = Message::midi1(
            address(),
            channel_voice::Message::note_on(note(60), U7::MIN),
        );
        assert_eq!(silent.to_note_off(), None);
    }
    /// M2-104 D.3.1 and MIDI 1.0 Detailed Specification p. 10: a Note On of velocity 0 is a
    /// Note Off of velocity 64, which is 0x8000 in MIDI 2.0.
    #[test]
    fn the_unmeasured_release_is_one_figure_at_both_widths() {
        assert_eq!(DEFAULT_RELEASE_VELOCITY, U7::new(64).unwrap());
        assert_eq!(Velocity::DEFAULT_RELEASE, Velocity::new(0x8000));
        assert_eq!(
            Velocity::from(DEFAULT_RELEASE_VELOCITY),
            Velocity::DEFAULT_RELEASE
        );
        let silent = channel_voice::Message::note_on(note(60), U7::MIN);
        assert!(matches!(
            ChannelVoice::try_from(silent),
            Ok(ChannelVoice::NoteOff {
                velocity: Velocity::DEFAULT_RELEASE,
                ..
            })
        ));
    }
}
