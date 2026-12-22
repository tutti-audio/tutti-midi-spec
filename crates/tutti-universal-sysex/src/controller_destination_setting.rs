//! Controller Destination Setting (CA-022, section "Controller Destination Setting"): Universal Real Time System Exclusive sub-ID#1 `09`,
//! which routes Channel Pressure, Polyphonic Key Pressure or a Control Change on one Channel to
//! sound parameters, each with a range.
//!
//! `F0 7F <device ID> 09 <source> 0n [cc] [pp rr] ... F7`: sub-ID#2 `01` is Channel Pressure,
//! `02` Polyphonic Key Pressure and `03` a Control Change, which carries its controller number
//! `cc` (`01` to `1F` and `40` to `5F`: any other number is ignored by a receiver, so a message
//! with one is [`Read::Malformed`](crate::universal::Read::Malformed)). The pairs name a
//! controlled parameter and its range; the parameters the table defines are
//! [`ControlledParameter`] and any other `pp` is kept as a [`MaybeReserved`]'s reserved value. The range
//! `rr` is defined by the recommended practice that uses the message (General MIDI Level 2).
//! Destinations set earlier for the source are cleared on receipt, Channel by Channel.
//! [`read()`](fn@crate::read) turns it into
//! [`Message`](crate::universal::RealTime::ControllerDestinationSetting).

use crate::universal;
use tutti_midi_derive::WireEnum;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::reserved::MaybeReserved;
use tutti_units::Unit;

use crate::cursor::run;
use crate::grammar::{Parsed, family};
use crate::inline_list::InlineList;
use crate::read::ReadResult;
use crate::universal::write::items_fitting;
use winnow::Parser;

/// The most pairs this crate holds in one message. The specification sets no limit, so this is
/// the number of pairs that fit in
/// [`MAX_PAYLOAD`](crate::universal::MAX_PAYLOAD) after `09 <source> 0n [cc]`.
pub const MAX_DESTINATIONS: usize = items_fitting(5, 2);

/// A controlled parameter (CA-022, `pp`).
///
/// Specification: CA-022, section "Controller Destination Setting", field `pp`.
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
    /// `03`: LFO Pitch Depth.
    #[wire(0x03)]
    LfoPitchDepth,
    /// `04`: LFO Filter Depth.
    #[wire(0x04)]
    LfoFilterDepth,
    /// `05`: LFO Amplitude Depth.
    #[wire(0x05)]
    LfoAmplitudeDepth,
}

/// The Control Change number of a Control Change source: `01` to `1F` or `40` to `5F`.
///
/// Specification: CA-022, section "Controller Destination Setting", the "controller number" field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(
    what = "a Controller Destination control number (01 to 1F, 40 to 5F)",
    valid = |raw| matches!(raw, 0x01..=0x1F | 0x40..=0x5F)
))]
pub struct ControllerNumber(u8);

/// What is routed (CA-022, sub-ID#2).
///
/// Specification: CA-022, section "Controller Destination Setting", sub-ID#2 "Control Source".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ControlSource {
    /// `01`: Channel Pressure (Aftertouch).
    ChannelPressure,
    /// `02`: Polyphonic Key Pressure (Aftertouch).
    PolyKeyPressure,
    /// `03`: a Control Change message, by its number.
    ControlChange(ControllerNumber),
}

/// One `pp rr` pair: a controlled parameter and the range of the response.
///
/// Specification: CA-022, section "Controller Destination Setting", field `pp rr`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Destination {
    /// `pp`: the parameter, or the reserved value read.
    pub parameter: MaybeReserved<ControlledParameter>,
    /// `rr`: the range, as the recommended practice defines it.
    pub range: U7,
}

/// A Controller Destination Setting message (CA-022).
///
/// Specification: CA-022, section "Controller Destination Setting".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Message {
    /// The source routed.
    pub source: ControlSource,
    /// `0n`: the Channel.
    pub channel: MidiChannel,
    destinations: InlineList<Destination, MAX_DESTINATIONS>,
}

impl Message {
    /// A message for `source` on `channel` with no destination, which clears the source's.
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

    /// This message with `destination` added; `None` past [`MAX_DESTINATIONS`].
    #[must_use]
    pub fn with_destination(mut self, destination: Destination) -> Option<Self> {
        self.destinations
            .push_within_capacity(destination)
            .ok()
            .map(|()| self)
    }

    /// The pairs, in order.
    #[must_use]
    pub fn destinations(&self) -> &[Destination] {
        self.destinations.as_slice()
    }
}

/// `09 <source> 0n [cc] [pp rr] ...`.
pub(crate) fn parse(input: &mut &[u8]) -> ReadResult<Parsed<Message>> {
    family(0x09, |input, sub| {
        if !matches!(sub, 0x01..=0x03) {
            return Ok(None);
        }
        let message = run(input, |c| {
            let channel = MidiChannel::new(c.u7()?.get())?;
            let source = match sub {
                0x01 => ControlSource::ChannelPressure,
                0x02 => ControlSource::PolyKeyPressure,
                _ => ControlSource::ControlChange(ControllerNumber::new(c.u7()?.get())?),
            };
            let mut message = Message::new(source, channel);
            while !c.is_empty() {
                let parameter = MaybeReserved::from_raw(c.u7()?.get());
                let range = c.u7()?;
                message = message.with_destination(Destination { parameter, range })?;
            }
            Some(message)
        })?;
        Ok(Some(Parsed::unchecked(message)))
    })
    .parse_next(input)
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
