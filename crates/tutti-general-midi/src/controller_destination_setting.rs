//! What pressing harder, or one other knob, changes on a channel (General MIDI 2 section 4.6;
//! CA-022).
//!
//! A device can route two inputs to a few effects: *Channel Pressure* (how hard the keys are
//! pressed down) and one Control Change of your choice. A message called Controller Destination
//! Setting sets how far each effect goes. The message is
//! [`tutti_universal_sysex::controller_destination_setting`].
//!
//! Each setting is a *range*: what the input reaches at full strength. It is added to what the
//! instrument does on its own (section 3.7). The specification does not say how the effect grows
//! between zero and full. The `receiver` feature grows pitch evenly; the other effects are up to
//! your synthesizer.

use core::ops::RangeInclusive;

use tutti_midi1::U7;
use tutti_ump::midi2::ControlValue;
use tutti_ump::reserved::MaybeReserved;
use tutti_units::{Amplitude, Cents, Normalized, Semitones};
use tutti_universal_sysex::controller_destination_setting::{
    ControlledParameter, ControllerNumber, Destination,
};

/// The values that the pitch range may take: 28H to 58H.
pub const PITCH_RANGES: RangeInclusive<u8> = 0x28..=0x58;

/// How far one input reaches into each of six effects.
///
/// Each field is the message's `rr` byte. The default changes nothing.
///
/// # Examples
///
/// ```
/// use tutti_general_midi::controller_destination_setting::Ranges;
/// use tutti_units::Semitones;
///
/// assert_eq!(Ranges::default().pitch_offset(), Semitones::new(0.0));
/// assert_eq!(Ranges::default().destinations().count(), 0);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Ranges {
    /// Pitch Control, `pp` 00: 40H changes nothing.
    pub pitch: U7,
    /// Filter Cutoff Control, `pp` 01: 40H changes nothing.
    pub filter_cutoff: U7,
    /// Amplitude Control, `pp` 02: 40H is 100 %, which changes nothing.
    pub amplitude: U7,
    /// LFO Pitch Depth, `pp` 03: how much a slow wobble moves the pitch.
    pub lfo_pitch_depth: U7,
    /// LFO Filter Depth, `pp` 04: how much a slow wobble moves the brightness.
    pub lfo_filter_depth: U7,
    /// LFO Amplitude Depth, `pp` 05: how much a slow wobble moves the loudness.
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
    /// Returns the ranges that a message's pairs of parameter and value set.
    ///
    /// A message replaces what its input did before, so every parameter it leaves out goes back to
    /// the default. A pair with a parameter the table lacks, or a pitch value outside
    /// [`PITCH_RANGES`], sets nothing.
    ///
    /// # Examples
    ///
    /// Ask for a whole octave of pitch at full pressure:
    ///
    /// ```
    /// use tutti_general_midi::controller_destination_setting::Ranges;
    /// use tutti_midi1::U7;
    /// use tutti_ump::reserved::MaybeReserved;
    /// use tutti_units::Semitones;
    /// use tutti_universal_sysex::controller_destination_setting::{ControlledParameter, Destination};
    ///
    /// let ranges = Ranges::from_destinations(&[Destination {
    ///     parameter: MaybeReserved::Value(ControlledParameter::Pitch),
    ///     range: U7::new(0x4C).unwrap(),
    /// }]);
    /// assert_eq!(ranges.pitch_offset(), Semitones::new(12.0));
    /// ```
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

    /// Returns the pairs that would set these ranges: one for each parameter not at its default.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::controller_destination_setting::Ranges;
    /// use tutti_midi1::U7;
    ///
    /// let ranges = Ranges { lfo_pitch_depth: U7::MAX, ..Ranges::default() };
    /// assert_eq!(Ranges::from_destinations(&ranges.destinations().collect::<Vec<_>>()), ranges);
    /// ```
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

    /// Returns the pitch change at full input: -24 to +24 semitones, one per step.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::controller_destination_setting::Ranges;
    /// use tutti_midi1::U7;
    /// use tutti_units::Semitones;
    ///
    /// let ranges = Ranges { pitch: U7::new(0x28).unwrap(), ..Ranges::default() };
    /// assert_eq!(ranges.pitch_offset(), Semitones::new(-24.0));
    /// ```
    #[must_use]
    pub fn pitch_offset(self) -> Semitones {
        Semitones::new(f64::from(self.pitch.get()) - 64.0)
    }

    /// Returns the change of brightness at full input: -9600 to +9450 cents, 150 per step.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::controller_destination_setting::Ranges;
    /// use tutti_midi1::U7;
    /// use tutti_units::Cents;
    ///
    /// let ranges = Ranges { filter_cutoff: U7::MIN, ..Ranges::default() };
    /// assert_eq!(ranges.filter_cutoff_offset(), Cents::new(-9600.0));
    /// ```
    #[must_use]
    pub fn filter_cutoff_offset(self) -> Cents {
        Cents::new((f64::from(self.filter_cutoff.get()) - 64.0) * 150.0)
    }

    /// Returns how much the loudness is multiplied by at full input: 0 to 127/64.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::controller_destination_setting::Ranges;
    /// use tutti_units::Amplitude;
    ///
    /// assert_eq!(Ranges::default().amplitude_ratio(), Amplitude::UNITY);
    /// ```
    #[must_use]
    pub fn amplitude_ratio(self) -> Amplitude {
        Amplitude::clamped(f64::from(self.amplitude.get()) / 64.0)
    }

    /// Returns how far the wobble moves the pitch at full input: 0 to 600 cents.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::controller_destination_setting::Ranges;
    /// use tutti_midi1::U7;
    /// use tutti_units::Cents;
    ///
    /// let ranges = Ranges { lfo_pitch_depth: U7::MAX, ..Ranges::default() };
    /// assert_eq!(ranges.lfo_pitch(), Cents::new(600.0));
    /// ```
    #[must_use]
    pub fn lfo_pitch(self) -> Cents {
        Cents::new(f64::from(self.lfo_pitch_depth.get()) * 600.0 / 127.0)
    }

    /// Returns how far the wobble moves the brightness at full input: 0 to 2400 cents.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::controller_destination_setting::Ranges;
    /// use tutti_units::Cents;
    ///
    /// assert_eq!(Ranges::default().lfo_filter(), Cents::new(0.0));
    /// ```
    #[must_use]
    pub fn lfo_filter(self) -> Cents {
        Cents::new(f64::from(self.lfo_filter_depth.get()) * 2400.0 / 127.0)
    }

    /// Returns how much the wobble moves the loudness at full input: 0 to 100 %.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::controller_destination_setting::Ranges;
    ///
    /// assert_eq!(Ranges::default().lfo_amplitude().get(), 0.0);
    /// ```
    #[must_use]
    pub fn lfo_amplitude(self) -> Normalized {
        Normalized::clamped(f64::from(self.lfo_amplitude_depth.get()) / 127.0)
    }
}

/// The one Control Change of a channel that has effects routed to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ControlChange {
    /// Which controller it is.
    pub controller: ControllerNumber,
    /// What it changes, and how far.
    pub ranges: Ranges,
    /// Where the controller's knob is now.
    pub position: ControlValue,
}

/// What a channel's pressure and its chosen Control Change are routed to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Routing {
    /// What Channel Pressure changes; nothing until a message says otherwise.
    pub channel_pressure: Ranges,
    /// The Control Change that has effects, if any.
    ///
    /// It controls its effects and nothing else. A message for another controller takes its place
    /// and returns this one to its default (section 4.6.2).
    pub control_change: Option<ControlChange>,
}

#[cfg(test)]
mod tests;
