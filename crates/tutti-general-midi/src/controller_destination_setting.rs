//! What General MIDI 2 section 4.6 lets Controller Destination Setting (CA-022) route Channel
//! Pressure or one Control Change to: the parameters, the range of each and what it is in
//! units. The message is [`tutti_universal_sysex::controller_destination_setting`].
//!
//! A range is what the source reaches at its full value; the amount is added to what the
//! timbre does by itself (section 3.7). The specification gives no law between a source at 0
//! and at its full value. The receiver (the `receiver` feature) takes Pitch Control, which it
//! applies, as linear in the source; the others are the instrument's.

use core::ops::RangeInclusive;

use tutti_midi1::U7;
use tutti_ump::midi2::ControlValue;
use tutti_ump::reserved::MaybeReserved;
use tutti_units::{Amplitude, Cents, Normalized, Semitones};
use tutti_universal_sysex::controller_destination_setting::{
    ControlledParameter, ControllerNumber, Destination,
};

/// The range bytes of Pitch Control, 28H to 58H.
pub const PITCH_RANGES: RangeInclusive<u8> = 0x28..=0x58;

/// The range of each controlled parameter of one source, as the message's `rr` bytes. A
/// parameter no message named is at its default, which changes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Ranges {
    /// `pp` 00, Pitch Control: 40H for none.
    pub pitch: U7,
    /// `pp` 01, Filter Cutoff Control: 40H for none.
    pub filter_cutoff: U7,
    /// `pp` 02, Amplitude Control: 40H for 100 %, none.
    pub amplitude: U7,
    /// `pp` 03, LFO Pitch Depth.
    pub lfo_pitch_depth: U7,
    /// `pp` 04, LFO Filter Depth.
    pub lfo_filter_depth: U7,
    /// `pp` 05, LFO Amplitude Depth.
    pub lfo_amplitude_depth: U7,
}

const CENTER: U7 = U7::new(0x40).unwrap();

impl Default for Ranges {
    fn default() -> Self {
        Self {
            pitch: CENTER,
            filter_cutoff: CENTER,
            amplitude: CENTER,
            lfo_pitch_depth: U7::MIN,
            lfo_filter_depth: U7::MIN,
            lfo_amplitude_depth: U7::MIN,
        }
    }
}

impl Ranges {
    /// What a message's pairs set: every other parameter at its default, for a message
    /// replaces what its source did before. A pair of a parameter the table does not have, or
    /// of a Pitch Control range outside [`PITCH_RANGES`], sets nothing.
    #[must_use]
    pub fn from_destinations(destinations: &[Destination]) -> Self {
        let mut ranges = Self::default();
        for destination in destinations {
            let MaybeReserved::Value(parameter) = destination.parameter else {
                continue;
            };
            if parameter == ControlledParameter::Pitch
                && !PITCH_RANGES.contains(&destination.range.get())
            {
                continue;
            }
            *ranges.range_mut(parameter) = destination.range;
        }
        ranges
    }

    /// The pairs that set these ranges: one for each parameter not at its default.
    pub fn destinations(self) -> impl Iterator<Item = Destination> {
        let default = Self::default();
        [
            (ControlledParameter::Pitch, self.pitch, default.pitch),
            (
                ControlledParameter::FilterCutoff,
                self.filter_cutoff,
                default.filter_cutoff,
            ),
            (
                ControlledParameter::Amplitude,
                self.amplitude,
                default.amplitude,
            ),
            (
                ControlledParameter::LfoPitchDepth,
                self.lfo_pitch_depth,
                default.lfo_pitch_depth,
            ),
            (
                ControlledParameter::LfoFilterDepth,
                self.lfo_filter_depth,
                default.lfo_filter_depth,
            ),
            (
                ControlledParameter::LfoAmplitudeDepth,
                self.lfo_amplitude_depth,
                default.lfo_amplitude_depth,
            ),
        ]
        .into_iter()
        .filter(|&(_, range, default)| range != default)
        .map(|(parameter, range, _)| Destination {
            parameter: MaybeReserved::Value(parameter),
            range,
        })
    }

    fn range_mut(&mut self, parameter: ControlledParameter) -> &mut U7 {
        match parameter {
            ControlledParameter::Pitch => &mut self.pitch,
            ControlledParameter::FilterCutoff => &mut self.filter_cutoff,
            ControlledParameter::Amplitude => &mut self.amplitude,
            ControlledParameter::LfoPitchDepth => &mut self.lfo_pitch_depth,
            ControlledParameter::LfoFilterDepth => &mut self.lfo_filter_depth,
            ControlledParameter::LfoAmplitudeDepth => &mut self.lfo_amplitude_depth,
        }
    }

    /// Pitch Control: -24 to +24 semitones, a semitone to the step.
    #[must_use]
    pub fn pitch_offset(self) -> Semitones {
        Semitones::new(f64::from(self.pitch.get()) - 64.0)
    }

    /// Filter Cutoff Control: -9600 to +9450 cents, 150 to the step.
    #[must_use]
    pub fn filter_cutoff_offset(self) -> Cents {
        Cents::new((f64::from(self.filter_cutoff.get()) - 64.0) * 150.0)
    }

    /// Amplitude Control: 0 to 127/64 of the timbre's amplitude.
    #[must_use]
    pub fn amplitude_ratio(self) -> Amplitude {
        Amplitude::clamped(f64::from(self.amplitude.get()) / 64.0)
    }

    /// LFO Pitch Depth: 0 to 600 cents.
    #[must_use]
    pub fn lfo_pitch(self) -> Cents {
        Cents::new(f64::from(self.lfo_pitch_depth.get()) * 600.0 / 127.0)
    }

    /// LFO Filter Depth: 0 to 2400 cents.
    #[must_use]
    pub fn lfo_filter(self) -> Cents {
        Cents::new(f64::from(self.lfo_filter_depth.get()) * 2400.0 / 127.0)
    }

    /// LFO Amplitude Depth: 0 to 100 %.
    #[must_use]
    pub fn lfo_amplitude(self) -> Normalized {
        Normalized::clamped(f64::from(self.lfo_amplitude_depth.get()) / 127.0)
    }
}

/// The one Control Change of a Channel that has destinations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ControlChange {
    /// The controller.
    pub controller: ControllerNumber,
    /// What it reaches.
    pub ranges: Ranges,
    /// Where the controller is.
    pub position: ControlValue,
}

/// What a Channel's Channel Pressure and Control Change are routed to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Routing {
    /// What Channel Pressure reaches; the default ranges, nothing, until a message says.
    pub channel_pressure: Ranges,
    /// The Control Change that has destinations, if one does: it controls them and nothing else.
    /// A message for another controller takes its place and returns it to its default (section
    /// 4.6.2).
    pub control_change: Option<ControlChange>,
}

#[cfg(test)]
mod tests;
