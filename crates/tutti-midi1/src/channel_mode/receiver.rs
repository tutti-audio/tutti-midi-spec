//! [`Receiver`]: the mode a device is in on one Basic Channel.

use crate::control_change::ControllerNumber;
use crate::{MidiChannel, U7};

use super::{Mode, NumberOfChannels};

/// The Omni and Poly or Mono switches of a device on one Basic Channel.
///
/// The *Basic Channel* is the channel a device takes mode messages on. MIDI says "a receiver should
/// set individual flags indicating Omni On/Off and Poly/Mono" (Channel Mode Messages). It also
/// keeps the channel count of the last Mono Mode On.
///
/// An instrument that is several devices keeps one per Basic Channel. Every Channel Mode message
/// also turns notes off
/// ([`ControllerNumber::stop`](crate::control_change::ControllerNumber::stop)), which this type
/// does not do.
///
/// # Examples
///
/// Switching to Mono:
///
/// ```
/// use tutti_midi1::channel_mode::{Mode, Receiver};
/// use tutti_midi1::control_change::ControllerNumber;
/// use tutti_midi1::{MidiChannel, U7};
///
/// let mut receiver = Receiver::new(MidiChannel::MIN, Mode::OmniOffPoly);
/// let one = U7::new(1).unwrap();
/// assert!(receiver.receive(MidiChannel::MIN, ControllerNumber::MONO_MODE_ON, one));
/// assert_eq!(receiver.mode(), Mode::OmniOffMono);
/// assert_eq!(receiver.basic_channel(), MidiChannel::MIN);
/// assert_eq!(receiver.channels().get(), 1);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Receiver {
    basic: MidiChannel,
    mode: Mode,
    channels: NumberOfChannels,
}

impl Receiver {
    /// Creates a receiver on `basic` in `mode`. A Mono mode starts with one channel.
    ///
    /// See [`Receiver`] for an example.
    #[must_use]
    pub const fn new(basic: MidiChannel, mode: Mode) -> Self {
        Self {
            basic,
            mode,
            channels: const { NumberOfChannels::new(1).unwrap() },
        }
    }

    /// Returns the Basic Channel.
    ///
    /// See [`Receiver`](Receiver#examples) for an example.
    #[must_use]
    pub const fn basic_channel(self) -> MidiChannel {
        self.basic
    }

    /// Returns the mode it is in.
    ///
    /// See [`Receiver`](Receiver#examples) for an example.
    #[must_use]
    pub const fn mode(self) -> Mode {
        self.mode
    }

    /// Returns the channel count the last Mono Mode On asked for.
    ///
    /// See [`Receiver`](Receiver#examples) for an example.
    #[must_use]
    pub const fn channels(self) -> NumberOfChannels {
        self.channels
    }

    /// Reads a Control Change received on `channel`, and returns `true` if the mode or channel
    /// count changed.
    ///
    /// Only a mode message on the Basic Channel counts. A Mono Mode On asking for more than 16
    /// channels changes nothing.
    ///
    /// # Examples
    ///
    /// A message on another channel is ignored:
    ///
    /// ```
    /// use tutti_midi1::channel_mode::{Mode, Receiver};
    /// use tutti_midi1::control_change::ControllerNumber;
    /// use tutti_midi1::{MidiChannel, U7};
    ///
    /// let mut receiver = Receiver::new(MidiChannel::MIN, Mode::OmniOffPoly);
    /// assert!(!receiver.receive(MidiChannel::MAX, ControllerNumber::OMNI_MODE_ON, U7::MIN));
    /// assert_eq!(receiver.mode(), Mode::OmniOffPoly);
    /// ```
    pub fn receive(
        &mut self,
        channel: MidiChannel,
        controller: ControllerNumber,
        value: U7,
    ) -> bool {
        if channel != self.basic {
            return false;
        }
        let (mut omni, mut mono) = (
            self.mode.is_omni_on(),
            matches!(self.mode, Mode::OmniOnMono | Mode::OmniOffMono),
        );
        let mut channels = self.channels;
        match controller {
            ControllerNumber::OMNI_MODE_OFF => omni = false,
            ControllerNumber::OMNI_MODE_ON => omni = true,
            ControllerNumber::POLY_MODE_ON => mono = false,
            ControllerNumber::MONO_MODE_ON => {
                let Some(asked) = NumberOfChannels::from_data_byte(value) else {
                    return false;
                };
                (mono, channels) = (true, asked);
            }
            _ => return false,
        }
        let mode = match (omni, mono) {
            (true, false) => Mode::OmniOnPoly,
            (true, true) => Mode::OmniOnMono,
            (false, false) => Mode::OmniOffPoly,
            (false, true) => Mode::OmniOffMono,
        };
        let changed = (mode, channels) != (self.mode, self.channels);
        (self.mode, self.channels) = (mode, channels);
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control_change::Stop;

    fn receive(receiver: &mut Receiver, controller: ControllerNumber, value: u8) -> bool {
        let channel = receiver.basic_channel();
        receiver.receive(channel, controller, U7::new(value).unwrap())
    }

    /// M1 Channel Mode Messages: Omni and Poly or Mono are separate flags, set in any order,
    /// and only on the Basic Channel.
    ///
    /// Spec: m1/rx/channel-modes, m1/p.7#6, m1/rx/mono-mode-m, m1/rx/mode-message-repeated,
    /// m1/rx/independent-flags
    #[test]
    fn omni_and_mono_are_separate_flags_read_on_the_basic_channel() {
        let basic = MidiChannel::new(3).unwrap();
        let mut r = Receiver::new(basic, Mode::OmniOnPoly);
        let other = MidiChannel::new(4).unwrap();
        assert!(!r.receive(other, ControllerNumber::OMNI_MODE_OFF, U7::MIN));
        assert_eq!(r.mode(), Mode::OmniOnPoly);
        assert!(receive(&mut r, ControllerNumber::MONO_MODE_ON, 4));
        assert_eq!(r.mode(), Mode::OmniOnMono);
        assert_eq!(r.channels().get(), 4);
        assert!(receive(&mut r, ControllerNumber::OMNI_MODE_OFF, 0));
        assert_eq!(r.mode(), Mode::OmniOffMono);
        assert!(
            !receive(&mut r, ControllerNumber::OMNI_MODE_OFF, 0),
            "repeated"
        );
        assert!(!receive(&mut r, ControllerNumber::MONO_MODE_ON, 17));
        assert!(receive(&mut r, ControllerNumber::POLY_MODE_ON, 0));
        assert_eq!(r.mode(), Mode::OmniOffPoly);
    }

    /// GM2 sections 3.5.6 and 3.5.7: Mono and Poly Mode On turn the notes off and switch the
    /// mode.
    ///
    /// Spec: gm2/rx/mono-poly-messages
    #[test]
    fn mono_and_poly_messages_end_notes_and_switch_the_mode() {
        let mut r = Receiver::new(MidiChannel::MIN, Mode::OmniOffPoly);
        for (controller, mode) in [
            (ControllerNumber::MONO_MODE_ON, Mode::OmniOffMono),
            (ControllerNumber::POLY_MODE_ON, Mode::OmniOffPoly),
        ] {
            assert_eq!(controller.stop(), Some(Stop::Release));
            assert!(receive(&mut r, controller, 1));
            assert_eq!(r.mode(), mode);
        }
    }
}
