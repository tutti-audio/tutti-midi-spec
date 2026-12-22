//! Global Parameter Control (CA-024, section "Global Parameter Control"): Universal Real Time System Exclusive sub-ID#1 `04`
//! (Device Control), sub-ID#2 `05`, the editing of a parameter of a device that belongs to no
//! Channel, such as an effect's, found by a path through the device's objects.
//!
//! `F0 7F <device ID> 04 05 sw pw vw [[sh sl] ...] [pp vv] ... F7`: the number of two-byte
//! entries of the slot path (`sw`, which may be `0`), the byte widths of a parameter id (`pw`)
//! and of a value (`vw`), the slot path, and parameter and value pairs to the end. A parameter
//! id is sent most significant byte first and a value least significant byte first. A slot path
//! of one entry whose MSB is `1` is reserved for General MIDI Level 2:
//! [`SlotPath::gm2_reverb`] and [`SlotPath::gm2_chorus`] are its two effects.
//!
//! The specification bounds no width or length. A parameter id and a value are kept as
//! [`U28`], so a width is `1` to `4` bytes ([`ParameterIdWidth`], [`ValueWidth`]: the septets of
//! a `U28`, not a limit the specification states). The path is at most [`MAX_SLOT_PATH`]
//! entries, which `sw`, a seven-bit count, bounds. The pairs are as many as fit
//! [`MAX_PAYLOAD`] with the path
//! ([`MAX_PARAMETERS`] at most); a message past one is
//! [`Read::Malformed`](crate::universal::Read::Malformed). [`read()`](fn@crate::read)
//! turns it into [`Message`] of [`device_control::Message::GlobalParameterControl`](crate::device_control::Message::GlobalParameterControl).

use crate::universal;
use tutti_midi1::data_types::U28;
use tutti_midi1::{U7, U14, data_types::DataBytes};
use tutti_units::Unit;

use crate::cursor::run;
use crate::grammar::{Parsed, family};
use crate::inline_list::InlineList;
use crate::read::ReadResult;
use crate::universal::write::{ADDRESS, MAX_PAYLOAD, items_fitting};
use winnow::Parser;

/// The most slot path entries of one message: `sw` is a seven-bit count.
pub const MAX_SLOT_PATH: usize = 127;

/// The bytes before the path: `04 05 sw pw vw`.
const HEADER: usize = 5;

/// The most parameter and value pairs this crate holds in one message, at one byte each: the pairs that fit in
/// [`MAX_PAYLOAD`] after the header, with no path.
pub const MAX_PARAMETERS: usize = items_fitting(HEADER, 2);

/// The byte width of a parameter id, `pw`: `1` to `4`.
///
/// Specification: CA-024, section "Global Parameter Control", field `pw` "Parameter ID Width".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(min = 1, max = 4))]
pub struct ParameterIdWidth(u8);

/// The byte width of a parameter value, `vw`: `1` to `4`.
///
/// Specification: CA-024, section "Global Parameter Control", field `vw` "Value Width".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(min = 1, max = 4))]
pub struct ValueWidth(u8);

/// One slot path entry `sh sl`: a 14-bit slot number, its MSB first.
///
/// Specification: CA-024, section "Global Parameter Control", fields `sh sl` "Slot Number MSB" and "Slot Number LSB".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SlotNumber(pub U14);

/// The slot path to the object that holds the parameters: the entries from the top of the
/// device's hierarchy down, none for top-level parameters.
///
/// Specification: CA-024, section "Global Parameter Control", field `sw` "Slot Path Length" and the slot path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SlotPath(InlineList<SlotNumber, MAX_SLOT_PATH>);

impl SlotPath {
    /// The path of the top-level parameters, `sw` of `0`.
    #[must_use]
    pub fn top() -> Self {
        Self(InlineList::with_filler(SlotNumber(U14::MIN)))
    }

    /// This path with `slot` below it; `None` past [`MAX_SLOT_PATH`].
    #[must_use]
    pub fn then(mut self, slot: SlotNumber) -> Option<Self> {
        self.0.push_within_capacity(slot).ok().map(|()| self)
    }

    /// The entries, top first.
    #[must_use]
    pub fn as_slice(&self) -> &[SlotNumber] {
        self.0.as_slice()
    }

    /// General MIDI Level 2's Reverb, slot `01 01` (CA-024's example).
    #[must_use]
    pub fn gm2_reverb() -> Self {
        Self::top()
            .then(SlotNumber(U14::from_msb_lsb(U7::masked(1), U7::masked(1))))
            .unwrap_or_else(Self::top)
    }

    /// General MIDI Level 2's Chorus, slot `01 02` (CA-024's example).
    #[must_use]
    pub fn gm2_chorus() -> Self {
        Self::top()
            .then(SlotNumber(U14::from_msb_lsb(U7::masked(1), U7::masked(2))))
            .unwrap_or_else(Self::top)
    }
}

/// One parameter and its value.
///
/// Specification: CA-024, section "Global Parameter Control", fields `pp vv` "Parameter ID" and "Parameter Value".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Parameter {
    /// `pp`: the parameter id, `pw` bytes.
    pub id: U28,
    /// `vv`: the value, `vw` bytes.
    pub value: U28,
}

/// Why a pair cannot join a [`Message`].
///
/// Specification: CA-024, section "Global Parameter Control" (a pair that does not fit is the pair alone ignored).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The id does not fit the parameter width.
    #[error("the parameter id does not fit the parameter width")]
    IdTooWide,
    /// The value does not fit the value width.
    #[error("the value does not fit the value width")]
    ValueTooWide,
    /// The pair would pass the longest payload ([`MAX_PAYLOAD`]).
    #[error("the parameters do not fit the longest payload")]
    Full,
}

/// A Global Parameter Control message (CA-024).
///
/// Specification: CA-024, section "Global Parameter Control", sub-ID#2 `05` of Device Control (M1 Table VIIa).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Message {
    /// The slot path of the object edited.
    pub slot_path: SlotPath,
    /// `pw`.
    pub parameter_id_width: ParameterIdWidth,
    /// `vw`.
    pub value_width: ValueWidth,
    parameters: InlineList<Parameter, MAX_PARAMETERS>,
}

impl Message {
    /// A message to `slot_path` with ids and values of the given byte widths and no pair yet.
    #[must_use]
    pub fn new(
        slot_path: SlotPath,
        parameter_id_width: ParameterIdWidth,
        value_width: ValueWidth,
    ) -> Self {
        Self {
            slot_path,
            parameter_id_width,
            value_width,
            parameters: InlineList::with_filler(Parameter {
                id: U28::MIN,
                value: U28::MIN,
            }),
        }
    }

    /// This message with `parameter` added.
    ///
    /// # Errors
    ///
    /// [`Error`] when the id or value is wider than its width, or the message is
    /// full.
    pub fn parameter(mut self, parameter: Parameter) -> Result<Self, Error> {
        if DataBytes::new(u64::from(parameter.id.get()), self.parameter_id_width.get()).is_none() {
            return Err(Error::IdTooWide);
        }
        if DataBytes::new(u64::from(parameter.value.get()), self.value_width.get()).is_none() {
            return Err(Error::ValueTooWide);
        }
        let used = ADDRESS
            + HEADER
            + 2 * self.slot_path.as_slice().len()
            + usize::from(self.parameter_id_width.get() + self.value_width.get())
                * (self.parameters.as_slice().len() + 1);
        if used > MAX_PAYLOAD {
            return Err(Error::Full);
        }
        self.parameters
            .push_within_capacity(parameter)
            .map_err(|_| Error::Full)?;
        Ok(self)
    }

    /// The pairs, in order.
    #[must_use]
    pub fn parameters(&self) -> &[Parameter] {
        self.parameters.as_slice()
    }
}

/// `05 sw pw vw [sh sl]* [pp vv]*`, after the `04` of Device Control.
pub(crate) fn parse_body(input: &mut &[u8]) -> ReadResult<Message> {
    run(input, |c| {
        let path_len = c.u7()?.get();
        let parameter_id_width = ParameterIdWidth::new(c.u7()?.get())?;
        let value_width = ValueWidth::new(c.u7()?.get())?;
        let mut slot_path = SlotPath::top();
        for _ in 0..path_len {
            slot_path = slot_path.then(SlotNumber(c.u14_be()?))?;
        }
        let mut message = Message::new(slot_path, parameter_id_width, value_width);
        while !c.is_empty() {
            let mut id = [U7::MIN; 4];
            let id = id.get_mut(..usize::from(parameter_id_width.get()))?;
            for byte in id.iter_mut().rev() {
                *byte = c.u7()?;
            }
            let mut value = [U7::MIN; 4];
            let value = value.get_mut(..usize::from(value_width.get()))?;
            for byte in value.iter_mut() {
                *byte = c.u7()?;
            }
            let parameter = Parameter {
                id: U28::new(u32::try_from(DataBytes::from_le_bytes(id)?.get()).ok()?)?,
                value: U28::new(u32::try_from(DataBytes::from_le_bytes(value)?.get()).ok()?)?,
            };
            message = message.parameter(parameter).ok()?;
        }
        Some(message)
    })
}

/// The `04` family is the Device Control one; this is its sub-ID#2 `05` as a [`Parsed`].
pub(crate) fn parsed(input: &mut &[u8]) -> ReadResult<Parsed<Message>> {
    family(0x04, |input, sub| {
        if sub != 0x05 {
            return Ok(None);
        }
        Ok(Some(Parsed::unchecked(parse_body.parse_next(input)?)))
    })
    .parse_next(input)
}

impl universal::Payload {
    /// `04 05 sw pw vw [sh sl]* [pp vv]*`.
    pub(crate) fn put_global_parameter(&mut self, message: &Message) {
        self.put_all([0x04, 0x05]);
        self.put_u7(crate::bits::count_byte(message.slot_path.as_slice().len()));
        self.put_u7(U7::masked(message.parameter_id_width.get()));
        self.put_u7(U7::masked(message.value_width.get()));
        for slot in message.slot_path.as_slice() {
            self.put_u7s([slot.0.msb(), slot.0.lsb()]);
        }
        for parameter in message.parameters() {
            // `parameter` checked that both fit their widths.
            let id = DataBytes::new(
                u64::from(parameter.id.get()),
                message.parameter_id_width.get(),
            );
            self.put_u7s(id.into_iter().flat_map(|id| id.to_le_bytes().rev()));
            let value = DataBytes::new(u64::from(parameter.value.get()), message.value_width.get());
            self.put_u7s(value.into_iter().flat_map(DataBytes::to_le_bytes));
        }
    }
}
