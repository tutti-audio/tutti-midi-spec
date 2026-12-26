//! The channel mode messages a sender writes (MIDI 1.0 Table IV).

use crate::channel_voice::Message;
use crate::control_change::ControllerNumber;
use crate::{MidiChannel, U7};

use super::{Mode, NumberOfChannels, Receiver};

/// A channel mode message, as something to ask for: each with the one value Table IV gives it.
///
/// Send one through an [`Instrument`], which puts it on the right channel and refuses what a
/// sender must not ask.
///
/// # Examples
///
/// ```
/// use tutti_midi1::channel_mode::Command;
///
/// let all_off = Command::AllNotesOff.message();
/// assert_eq!(all_off.to_bytes(tutti_midi1::MidiChannel::MIN).as_slice(), [0xB0, 123, 0]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    /// All Sound Off (120).
    AllSoundOff,
    /// Reset All Controllers (121).
    ResetAllControllers,
    /// Local Control (122): `true` connects a keyboard to its own sound, `false` does not.
    LocalControl(bool),
    /// All Notes Off (123).
    AllNotesOff,
    /// Omni Mode Off (124).
    OmniOff,
    /// Omni Mode On (125).
    OmniOn,
    /// Mono Mode On (126) with the number of channels, `0` for as many as the receiver has
    /// voices.
    Mono(NumberOfChannels),
    /// Poly Mode On (127).
    Poly,
}

impl Command {
    /// Returns the Control Change this is. See [`Command`] for an example.
    #[must_use]
    pub const fn message(self) -> Message {
        let (controller, value) = match self {
            Self::AllSoundOff => (ControllerNumber::ALL_SOUND_OFF, U7::MIN),
            Self::ResetAllControllers => (ControllerNumber::RESET_ALL_CONTROLLERS, U7::MIN),
            Self::LocalControl(on) => (
                ControllerNumber::LOCAL_CONTROL,
                if on { U7::MAX } else { U7::MIN },
            ),
            Self::AllNotesOff => (ControllerNumber::ALL_NOTES_OFF, U7::MIN),
            Self::OmniOff => (ControllerNumber::OMNI_MODE_OFF, U7::MIN),
            Self::OmniOn => (ControllerNumber::OMNI_MODE_ON, U7::MIN),
            Self::Mono(channels) => (ControllerNumber::MONO_MODE_ON, channels.to_data_byte()),
            Self::Poly => (ControllerNumber::POLY_MODE_ON, U7::MIN),
        };
        Message::control_change(controller, value)
    }
}

/// Mono Mode On for more than one channel was asked of a receiver in Omni on, which has no use
/// for the number (MIDI 1.0 p. 23).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("Mono Mode On with more than one channel is not sent to a receiver in Omni on")]
pub struct MonoWithOmniOn;

/// The instrument mode messages are for: its Basic Channel, and the mode it was last asked
/// for.
///
/// # Examples
///
/// ```
/// use tutti_midi1::MidiChannel;
/// use tutti_midi1::channel_mode::{Command, Instrument, Mode, NumberOfChannels};
///
/// let channel = MidiChannel::new(2).unwrap();
/// let mut synth = Instrument::new(channel, Mode::OmniOnPoly);
/// let four = Command::Mono(NumberOfChannels::new(4).unwrap());
/// assert!(synth.write(four).is_err());
/// let (on, _) = synth.write(Command::OmniOff).unwrap();
/// assert_eq!(on, channel);
/// assert!(synth.write(four).is_ok());
/// assert_eq!(synth.mode(), Mode::OmniOffMono);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Instrument {
    // The mode the receiver is in if it took every message.
    model: Receiver,
}

impl Instrument {
    /// Creates the instrument on Basic Channel `basic`, taken to be in `mode`.
    ///
    /// See [`Instrument`](Instrument#examples).
    #[must_use]
    pub const fn new(basic: MidiChannel, mode: Mode) -> Self {
        Self {
            model: Receiver::new(basic, mode),
        }
    }

    /// Returns the Basic Channel. See [`Instrument`] for an example.
    #[must_use]
    pub const fn basic_channel(self) -> MidiChannel {
        self.model.basic_channel()
    }

    /// Returns the mode asked for. See [`Instrument`] for an example.
    #[must_use]
    pub const fn mode(self) -> Mode {
        self.model.mode()
    }

    /// Returns the channel and message to send for `command`, and keeps the mode it asks for.
    /// Mode messages go on the Basic Channel alone (MIDI 1.0 p. 20).
    ///
    /// # Errors
    ///
    /// Returns [`MonoWithOmniOn`] for Mono Mode On with more than one channel while Omni is on.
    /// See [`Instrument`] for an example.
    pub fn write(&mut self, command: Command) -> Result<(MidiChannel, Message), MonoWithOmniOn> {
        if let Command::Mono(channels) = command
            && channels.get() > 1
            && self.model.mode().is_omni_on()
        {
            return Err(MonoWithOmniOn);
        }
        let message = command.message();
        if let Message::ControlChange { controller, value } = message {
            self.model
                .receive(self.model.basic_channel(), controller, value);
        }
        Ok((self.model.basic_channel(), message))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value_of(command: Command) -> (u8, u8) {
        let Message::ControlChange { controller, value } = command.message() else {
            unreachable!()
        };
        (controller.get(), value.get())
    }

    /// MIDI 1.0 Table IV: every mode message but Local Control and Mono has the value 0.
    ///
    /// Spec: m1/tables/mode-value-zero
    #[test]
    fn mode_messages_have_their_table_values() {
        let zero = [
            (Command::AllSoundOff, 120),
            (Command::ResetAllControllers, 121),
            (Command::AllNotesOff, 123),
            (Command::OmniOff, 124),
            (Command::OmniOn, 125),
            (Command::Poly, 127),
        ];
        for (command, number) in zero {
            assert_eq!(value_of(command), (number, 0), "{command:?}");
        }
        assert_eq!(value_of(Command::LocalControl(false)), (122, 0));
        assert_eq!(value_of(Command::LocalControl(true)), (122, 127));
        let three = NumberOfChannels::new(3).unwrap();
        assert_eq!(value_of(Command::Mono(three)), (126, 3));
    }

    /// MIDI 1.0 p. 20 and 23: mode messages go on the Basic Channel, and Mono with M above 1
    /// is not sent to a receiver in Omni on.
    ///
    /// Spec: m1/tx/mode-messages-on-basic-channel, m1/tx/omni-mono-m
    #[test]
    fn a_mode_message_is_on_the_basic_channel_and_omni_refuses_many_voices() {
        let basic = MidiChannel::new(9).unwrap();
        let mut synth = Instrument::new(basic, Mode::OmniOnPoly);
        let channels = |count| Command::Mono(NumberOfChannels::new(count).unwrap());
        assert_eq!(synth.write(channels(2)), Err(MonoWithOmniOn));
        assert_eq!(synth.mode(), Mode::OmniOnPoly);
        // M of 1 or 0 (all the voices of the receiver, p. 22) is meaningful with Omni on.
        assert_eq!(synth.write(channels(1)).unwrap().0, basic);
        assert_eq!(synth.mode(), Mode::OmniOnMono);
        synth.write(Command::OmniOff).unwrap();
        assert_eq!(synth.write(channels(16)).unwrap().0, basic);
        assert_eq!(synth.mode(), Mode::OmniOffMono);
    }
}
