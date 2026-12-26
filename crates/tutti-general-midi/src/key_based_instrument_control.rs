//! Settings for a single drum of a drum kit (General MIDI 2 section 4.8; CA-023).
//!
//! On a drum channel each key is a different drum. A message called Key-Based Instrument Control
//! can set the volume, pan and effect sends of one of them. The message is
//! [`tutti_universal_sysex::key_based_instrument_control`].

use tutti_midi1::U7;
use tutti_units::Amplitude;
use tutti_universal_sysex::key_based_instrument_control::{Control, ControllerNumber};

/// The volume of a drum that no message changed: 100 %, which is the value 40H.
pub const DEFAULT_VOLUME: U7 = U7::new(0x40).unwrap();

/// What has been set for one drum.
///
/// A `None` means the drum's own starting setting. The pan's is
/// [`percussion::preset_pan`](crate::percussion::preset_pan), and the sends' are up to your
/// synthesizer.
///
/// # Examples
///
/// ```
/// use tutti_general_midi::key_based_instrument_control::Controls;
/// use tutti_midi1::U7;
/// use tutti_universal_sysex::key_based_instrument_control::{Control, ControllerNumber};
///
/// let mut drum = Controls::default();
/// drum.set(Control { controller: ControllerNumber::PAN, value: U7::MIN });
/// assert_eq!(drum.pan, Some(U7::MIN));
/// assert_eq!(drum.controls().count(), 1);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Controls {
    /// Volume, CC 7, as a change to the starting volume: see [`volume_ratio`].
    pub volume: U7,
    /// Pan, CC 10, replacing the starting pan: 0 left, 64 centre, 127 right.
    pub pan: Option<U7>,
    /// Reverb Send Level, CC 91, replacing the starting one.
    pub reverb_send: Option<U7>,
    /// Chorus Send Level, CC 93, replacing the starting one.
    pub chorus_send: Option<U7>,
}

impl Controls {
    /// The drum as it starts: nothing set.
    pub const PRESET: Self = Self {
        volume: DEFAULT_VOLUME,
        pan: None,
        reverb_send: None,
        chorus_send: None,
    };

    /// Takes one controller and value from a message.
    ///
    /// A controller that General MIDI 2 does not list changes nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::key_based_instrument_control::Controls;
    /// use tutti_midi1::U7;
    /// use tutti_universal_sysex::key_based_instrument_control::{Control, ControllerNumber};
    ///
    /// let mut drum = Controls::PRESET;
    /// drum.set(Control { controller: ControllerNumber::NOTE_VOLUME, value: U7::MAX });
    /// assert_eq!(drum.volume, U7::MAX);
    /// ```
    pub fn set(&mut self, control: Control) {
        let value = control.value;
        match control.controller {
            ControllerNumber::NOTE_VOLUME => self.volume = value,
            ControllerNumber::PAN => self.pan = Some(value),
            ControllerNumber::REVERB_SEND => self.reverb_send = Some(value),
            ControllerNumber::CHORUS_SEND => self.chorus_send = Some(value),
            _ => {}
        }
    }

    /// Returns the controller and value pairs that would set these from the start.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::key_based_instrument_control::Controls;
    ///
    /// assert_eq!(Controls::PRESET.controls().count(), 0);
    /// ```
    pub fn controls(self) -> impl Iterator<Item = Control> {
        [
            (
                ControllerNumber::NOTE_VOLUME,
                (self.volume != DEFAULT_VOLUME).then_some(self.volume),
            ),
            (ControllerNumber::PAN, self.pan),
            (ControllerNumber::REVERB_SEND, self.reverb_send),
            (ControllerNumber::CHORUS_SEND, self.chorus_send),
        ]
        .into_iter()
        .filter_map(|(controller, value)| value.map(|value| Control { controller, value }))
    }
}

impl Default for Controls {
    /// Returns [`Controls::PRESET`].
    fn default() -> Self {
        Self::PRESET
    }
}

/// Returns how much the drum's starting loudness is multiplied by at volume setting `volume`.
///
/// It is `volume / 64`, from 0 up to 127/64.
///
/// # Examples
///
/// ```
/// use tutti_general_midi::key_based_instrument_control::{DEFAULT_VOLUME, volume_ratio};
/// use tutti_units::Amplitude;
///
/// assert_eq!(volume_ratio(DEFAULT_VOLUME), Amplitude::UNITY);
/// ```
#[must_use]
pub fn volume_ratio(volume: U7) -> Amplitude {
    Amplitude::clamped(f64::from(volume.get()) / 64.0)
}

impl Extend<Control> for Controls {
    /// Sets each control in turn, as [`set`](Controls::set) does.
    fn extend<I: IntoIterator<Item = Control>>(&mut self, controls: I) {
        controls.into_iter().for_each(|control| self.set(control));
    }
}

#[cfg(test)]
mod tests;
