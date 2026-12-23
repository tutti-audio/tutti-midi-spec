//! What General MIDI 2 section 4.8 lets Key-Based Instrument Control (CA-023) set for one key
//! of a Drum Set. The message is
//! [`tutti_universal_sysex::key_based_instrument_control`].

use tutti_midi1::U7;
use tutti_units::Amplitude;
use tutti_universal_sysex::key_based_instrument_control::{Control, ControllerNumber};

/// The Volume of a key nothing set: 100 %.
pub const DEFAULT_VOLUME: U7 = U7::new(0x40).unwrap();

/// What is set of one key. A Pan or send that is `None` is the key's preset in the Drum Set
/// ([`percussion::preset_pan`](crate::percussion::preset_pan); the send presets are the
/// instrument's).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Controls {
    /// Volume, CC 7, relative to the preset: [`volume_ratio`].
    pub volume: U7,
    /// Pan, CC 10, in place of the preset: 0 left, 64 centre, 127 right.
    pub pan: Option<U7>,
    /// Reverb Send Level, CC 91, in place of the preset.
    pub reverb_send: Option<U7>,
    /// Chorus Send Level, CC 93, in place of the preset.
    pub chorus_send: Option<U7>,
}

impl Controls {
    /// The presets.
    pub const PRESET: Self = Self {
        volume: DEFAULT_VOLUME,
        pan: None,
        reverb_send: None,
        chorus_send: None,
    };

    /// Takes one pair of a message. A controller General MIDI 2 does not list changes
    /// nothing.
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

    /// The pairs that set these from the presets.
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
    fn default() -> Self {
        Self::PRESET
    }
}

/// The part of the preset volume the Volume value `volume` asks for: `volume / 64`, up to
/// 127/64.
#[must_use]
pub fn volume_ratio(volume: U7) -> Amplitude {
    Amplitude::clamped(f64::from(volume.get()) / 64.0)
}

impl Extend<Control> for Controls {
    /// Sets each control in turn, as [`set`](Controls::set).
    fn extend<I: IntoIterator<Item = Control>>(&mut self, controls: I) {
        controls.into_iter().for_each(|control| self.set(control));
    }
}

#[cfg(test)]
mod tests;
