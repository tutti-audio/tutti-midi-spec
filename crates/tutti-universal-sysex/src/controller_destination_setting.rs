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

use crate::universal;
use tutti_midi_derive::WireEnum;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::reserved::MaybeReserved;
use tutti_units::Unit;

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
