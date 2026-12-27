//! Controller Destination Setting: messages that choose what pressing harder on a key, or moving
//! a controller, does to the sound.
//!
//! A player can make key pressure open the filter or a knob add vibrato. The message routes one
//! source on one channel to sound parameters, each with a range. The specification is CA-022,
//! "Controller Destination Setting".
//!
//! It is MIDI System Exclusive (SysEx, MIDI's container for longer data), Universal Real Time
//! with sub-ID#1 `09`: `F0 7F <device ID> 09 <source> 0n [cc] [pp rr] ... F7`. The source
//! sub-ID#2 `01` is Channel Pressure (one pressure for the channel), `02` Polyphonic Key
//! Pressure (one per key) and `03` a Control Change (a knob or pedal), followed by its number
//! `cc`.
//!
//! `cc` is `01` to `1F` or `40` to `5F`. A receiver ignores any other, so a message with one is
//! [`Read::Malformed`](crate::universal::Read::Malformed). Each `pp` names a
//! [`ControlledParameter`]; other values are kept as reserved. The range `rr` is defined by the
//! recommended practice that uses the message (General MIDI Level 2).
//!
//! On receipt, destinations set earlier for that source are cleared, channel by channel.
//! [`read()`](fn@crate::read) gives it as
//! [`ControllerDestinationSetting`](crate::universal::RealTime::ControllerDestinationSetting).

use core::ops::RangeInclusive;

use crate::universal;
use tutti_midi_derive::WireEnum;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::midi2::ControlValue;
use tutti_ump::reserved::MaybeReserved;
use tutti_units::{Amplitude, Cents, Normalized, RoundFrom, Semitones, Unit};

use crate::grammar::Parsed;
use crate::inline_list::InlineList;
use crate::read::{ReadResult, field, u7};
use crate::universal::MalformedError;
use crate::universal::write::items_fitting;

/// The most parameter and range pairs one message can carry here.
///
/// The specification sets no limit. This is how many fit in
/// [`MAX_PAYLOAD`](crate::universal::MAX_PAYLOAD) after `09 <source> 0n [cc]`.
pub const MAX_DESTINATIONS: usize = items_fitting(5, 2);

/// A property of the sound that can be controlled (CA-022, field `pp`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum ControlledParameter {
    /// `00`: Pitch Control.
    #[wire(0x00)]
    Pitch,
    /// `01`: Filter Cutoff Control.
    #[wire(0x01)]
    FilterCutoff,
    /// `02`: Amplitude Control.
    #[wire(0x02)]
    Amplitude,
    /// `03`: how much the LFO (a slow wobble) moves the pitch, as in vibrato.
    #[wire(0x03)]
    LfoPitchDepth,
    /// `04`: how much the LFO moves the filter.
    #[wire(0x04)]
    LfoFilterDepth,
    /// `05`: how much the LFO moves the loudness, as in tremolo.
    #[wire(0x05)]
    LfoAmplitudeDepth,
}

/// The number of a Control Change source: `01` to `1F` or `40` to `5F`.
///
/// Specification: CA-022, section "Controller Destination Setting", the "controller number" field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(
    what = "a Controller Destination control number (01 to 1F, 40 to 5F)",
    valid = |raw| matches!(raw, 0x01..=0x1F | 0x40..=0x5F)
))]
pub struct ControllerNumber(u8);

/// What the player moves (CA-022, section "Controller Destination Setting", sub-ID#2 "Control
/// Source").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ControlSource {
    /// `01`: Channel Pressure (aftertouch for the whole channel).
    ChannelPressure,
    /// `02`: Polyphonic Key Pressure (aftertouch for each key).
    PolyKeyPressure,
    /// `03`: a Control Change message, by its number.
    ControlChange(ControllerNumber),
}

/// One `pp rr` pair: a parameter to control and how far.
///
/// Specification: CA-022, section "Controller Destination Setting", field `pp rr`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Destination {
    /// `pp`: the parameter, or the reserved value read.
    pub parameter: MaybeReserved<ControlledParameter>,
    /// `rr`: the range, as the recommended practice defines it.
    pub range: U7,
}

/// A Controller Destination Setting message: one source and what it controls.
///
/// Specification: CA-022, section "Controller Destination Setting".
///
/// # Examples
///
/// Making channel pressure open the filter on channel 1:
///
/// ```
/// use tutti_midi1::{MidiChannel, U7};
/// use tutti_ump::reserved::MaybeReserved;
/// use tutti_universal_sysex::controller_destination_setting::{
///     ControlSource, ControlledParameter, Destination, Message,
/// };
/// use tutti_universal_sysex::universal::RealTime;
/// use tutti_universal_sysex::{Addressed, Recipient, Universal};
///
/// let filter = Destination {
///     parameter: MaybeReserved::Value(ControlledParameter::FilterCutoff),
///     range: U7::new(0x50).unwrap(),
/// };
/// let channel = MidiChannel::new(0).unwrap();
/// let message = Message::new(ControlSource::ChannelPressure, channel)
///     .with_destination(filter)
///     .unwrap();
/// let addressed = Addressed {
///     device_id: Recipient::AllCall,
///     message: Universal::RealTime(RealTime::ControllerDestinationSetting(message)),
/// };
/// let bytes: Vec<u8> = addressed.payload().as_slice().iter().map(|b| b.get()).collect();
/// // Real Time, all devices, `09 01`, channel, parameter, range.
/// assert_eq!(bytes, [0x7F, 0x7F, 0x09, 0x01, 0x00, 0x01, 0x50]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Message {
    /// What the player moves.
    pub source: ControlSource,
    /// `0n`: the channel.
    pub channel: MidiChannel,
    destinations: InlineList<Destination, MAX_DESTINATIONS>,
}

impl Message {
    /// Creates a message for `source` on `channel` with no destination, which clears the
    /// source's destinations.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn new(source: ControlSource, channel: MidiChannel) -> Self {
        Self {
            source,
            channel,
            destinations: InlineList::with_filler(Destination {
                parameter: MaybeReserved::Value(ControlledParameter::Pitch),
                range: U7::MIN,
            }),
        }
    }

    /// Returns this message with `destination` added, or `None` if it already has
    /// [`MAX_DESTINATIONS`]. The [type's example](Self) shows it.
    #[must_use]
    pub fn with_destination(mut self, destination: Destination) -> Option<Self> {
        self.destinations
            .push_within_capacity(destination)
            .ok()
            .map(|()| self)
    }

    /// Returns the pairs, in order.
    #[must_use]
    pub fn destinations(&self) -> &[Destination] {
        self.destinations.as_slice()
    }
}

/// `pp rr`.
fn destination(input: &mut &[u8]) -> ReadResult<Destination> {
    Ok(Destination {
        parameter: MaybeReserved::from_raw(u7(input)?.get()),
        range: u7(input)?,
    })
}

/// After `09`: `<source> 0n [cc] [pp rr] ...`.
pub(crate) fn parse(input: &mut &[u8]) -> ReadResult<Option<Parsed<Message>>> {
    let sub = u7(input)?.get();
    if !matches!(sub, 0x01..=0x03) {
        return Ok(None);
    }
    let channel = field(input, MidiChannel::new)?;
    let source = match sub {
        0x01 => ControlSource::ChannelPressure,
        0x02 => ControlSource::PolyKeyPressure,
        _ => ControlSource::ControlChange(field(input, ControllerNumber::new)?),
    };
    let mut message = Message::new(source, channel);
    while !input.is_empty() {
        message = message
            .with_destination(destination(input)?)
            .ok_or(MalformedError::Field)?;
    }
    Ok(Some(Parsed::unchecked(message)))
}

/// The values that the pitch range may take, 28H to 58H (General MIDI 2 section 4.6).
pub const PITCH_RANGES: RangeInclusive<u8> = 0x28..=0x58;

/// How far one input reaches into each of six effects.
///
/// The ranges and what they reach are those of General MIDI 2 section 4.6, the one recommended
/// practice that defines them. A range is added to what the instrument does on its own (section
/// 3.7). The specification does not say how an effect grows between zero and full.
///
/// Each field is the message's `rr` byte. The default changes nothing.
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::controller_destination_setting::Ranges;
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
    /// use tutti_universal_sysex::controller_destination_setting::Ranges;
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
    /// use tutti_universal_sysex::controller_destination_setting::Ranges;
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
    /// use tutti_universal_sysex::controller_destination_setting::Ranges;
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
    /// use tutti_universal_sysex::controller_destination_setting::Ranges;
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
    /// use tutti_universal_sysex::controller_destination_setting::Ranges;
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
    /// use tutti_universal_sysex::controller_destination_setting::Ranges;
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
    /// use tutti_universal_sysex::controller_destination_setting::Ranges;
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
    /// use tutti_universal_sysex::controller_destination_setting::Ranges;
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

/// What a channel's pressures and its chosen Control Change are routed to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Routing {
    /// What Channel Pressure changes; nothing until a message says otherwise.
    pub channel_pressure: Ranges,
    /// What a key's Poly Pressure changes on its notes. General MIDI 2 does not require it.
    pub poly_pressure: Ranges,
    /// The Control Change that has effects, if any.
    ///
    /// It controls its effects and nothing else. A message for another controller takes its place
    /// and returns this one to its default (section 4.6.2).
    pub control_change: Option<ControlChange>,
}

impl Routing {
    /// Returns the Pitch Control the channel's notes have at Channel Pressure `pressure`, with
    /// the routed controller at `position`, or where it is for `None`. It grows evenly with
    /// each; [`poly_pressure`](Self::poly_pressure) is a note's own.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_units::{Normalized, Semitones};
    /// use tutti_universal_sysex::controller_destination_setting::{Ranges, Routing};
    ///
    /// let octave = Ranges { pitch: U7::new(0x4C).unwrap(), ..Ranges::default() };
    /// let routing = Routing { channel_pressure: octave, ..Routing::default() };
    /// assert_eq!(routing.pitch_offset(Normalized::MAX, None), Semitones::new(12.0));
    /// ```
    #[must_use]
    pub fn pitch_offset(self, pressure: Normalized, position: Option<ControlValue>) -> Semitones {
        let mut pitch = self.channel_pressure.pitch_offset() * pressure.get();
        if let Some(routed) = self.control_change {
            let position = Normalized::round_from(position.unwrap_or(routed.position));
            pitch += routed.ranges.pitch_offset() * position.get();
        }
        pitch
    }

    /// Returns what a note has besides pitch, from its channel's pressure, its own Poly
    /// Pressure, and the routed controller at `position`, or where it is for `None`.
    ///
    /// Each source moves each destination evenly from nothing at 0 to its full range, and the
    /// sources add: the loudness is 1 and what each takes it from 1, never below silence, and
    /// the wobble of the loudness is at most all of it.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_units::{Amplitude, Normalized};
    /// use tutti_universal_sysex::controller_destination_setting::{Ranges, Routing};
    ///
    /// let silent = Ranges { amplitude: U7::MIN, ..Ranges::default() };
    /// let routing = Routing { poly_pressure: silent, ..Routing::default() };
    /// let none = Normalized::MIN;
    /// assert_eq!(routing.modulation(none, none, None).amplitude, Amplitude::UNITY);
    /// let full = routing.modulation(none, Normalized::MAX, None);
    /// assert_eq!(full.amplitude.get(), 0.0);
    /// ```
    #[must_use]
    pub fn modulation(
        self,
        channel_pressure: Normalized,
        poly_pressure: Normalized,
        position: Option<ControlValue>,
    ) -> Modulation {
        let control = self.control_change.map(|routed| {
            let position = position.unwrap_or(routed.position);
            (routed.ranges, Normalized::round_from(position))
        });
        let sources = [
            Some((self.channel_pressure, channel_pressure)),
            Some((self.poly_pressure, poly_pressure)),
            control,
        ];
        let (mut cutoff, mut amplitude, mut lfo_pitch) = (0.0, 1.0, 0.0);
        let (mut lfo_filter, mut lfo_amplitude) = (0.0, 0.0);
        for (ranges, at) in sources.into_iter().flatten() {
            let at = at.get();
            cutoff += ranges.filter_cutoff_offset().get() * at;
            amplitude += (ranges.amplitude_ratio().get() - 1.0) * at;
            lfo_pitch += ranges.lfo_pitch().get() * at;
            lfo_filter += ranges.lfo_filter().get() * at;
            lfo_amplitude += ranges.lfo_amplitude().get() * at;
        }
        Modulation {
            filter_cutoff: Cents::new(cutoff),
            amplitude: Amplitude::clamped(amplitude),
            lfo_pitch: Cents::new(lfo_pitch),
            lfo_filter: Cents::new(lfo_filter),
            lfo_amplitude: Normalized::clamped(lfo_amplitude),
        }
    }
}

/// What the Controller Destination Settings add to a note besides its pitch
/// ([`Routing::modulation`]), every source together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Modulation {
    /// How far the filter's cutoff moves.
    pub filter_cutoff: Cents,
    /// What the loudness is multiplied by.
    pub amplitude: Amplitude,
    /// How much further the wobble moves the pitch.
    pub lfo_pitch: Cents,
    /// How far the wobble moves the brightness.
    pub lfo_filter: Cents,
    /// How much the wobble moves the loudness.
    pub lfo_amplitude: Normalized,
}

impl universal::Payload {
    /// `09 <source> 0n [cc] [pp rr] ...`.
    pub(crate) fn put_controller_destination(&mut self, message: &Message) {
        self.put_all([0x09]);
        let (sub, controller) = match message.source {
            ControlSource::ChannelPressure => (0x01, None),
            ControlSource::PolyKeyPressure => (0x02, None),
            ControlSource::ControlChange(controller) => (0x03, Some(controller)),
        };
        self.put_all([sub]);
        self.put_u7(U7::masked(message.channel.get()));
        if let Some(controller) = controller {
            self.put_u7(U7::masked(controller.get()));
        }
        for destination in message.destinations() {
            self.put_u7(U7::masked(destination.parameter.to_raw()));
            self.put_u7(destination.range);
        }
    }
}

#[cfg(test)]
mod tests;
