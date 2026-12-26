//! Global Parameter Control: editing a setting that belongs to the whole device, such as a
//! reverb's (CA-024; Universal Real Time `04 05`).
//!
//! The device's effects and other parts form a tree. A *slot path* walks down it to the object to
//! edit, and the message then lists parameter numbers with their new values.
//!
//! The message is `F0 7F <device ID> 04 05 sw pw vw [[sh sl] ...] [pp vv] ... F7`: the number of
//! path entries (`sw`, may be `0`), the byte widths of a parameter ID (`pw`) and of a value (`vw`),
//! the path, then the pairs to the end. An ID is sent most significant byte first and a value least
//! significant byte first. A one-entry path whose upper byte is `1` is reserved for General MIDI
//! Level 2; `tutti-general-midi`'s `slot_path` has its two effects.
//!
//! # Limits
//!
//! The specification bounds no width or length. Here:
//!
//! - an ID or a value is a [`U28`], so a width is 1 to 4 bytes ([`ParameterIdWidth`],
//!   [`ValueWidth`]);
//! - the path has at most [`MAX_SLOT_PATH`] entries, as `sw` is a 7-bit count;
//! - the pairs are as many as fit [`MAX_PAYLOAD`] with the path, and at most [`MAX_PARAMETERS`].
//!
//! A message past a limit is [`Read::Malformed`](crate::universal::Read::Malformed).

use crate::universal;
use tutti_midi1::data_types::U28;
use tutti_midi1::{U7, U14, data_types::DataBytes};
use tutti_units::Unit;

use crate::inline_list::InlineList;
use crate::read::{ReadResult, field, u7, u14_msb_first};
use crate::universal::MalformedError;
use crate::universal::write::{ADDRESS, MAX_PAYLOAD, items_fitting};

/// The most slot path entries of one message (`sw` is a 7-bit count).
pub const MAX_SLOT_PATH: usize = 127;

/// The bytes before the path: `04 05 sw pw vw`.
const HEADER: usize = 5;

/// The most parameter and value pairs one message holds: those that fit in [`MAX_PAYLOAD`] with
/// one-byte IDs and values and no path.
pub const MAX_PARAMETERS: usize = items_fitting(HEADER, 2);

/// How many bytes a parameter ID takes (`pw`): 1 to 4.
///
/// Specification: CA-024, section "Global Parameter Control", field `pw` "Parameter ID Width".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(min = 1, max = 4))]
pub struct ParameterIdWidth(u8);

/// How many bytes a parameter value takes (`vw`): 1 to 4.
///
/// Specification: CA-024, section "Global Parameter Control", field `vw` "Value Width".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(min = 1, max = 4))]
pub struct ValueWidth(u8);

/// One step of a slot path (`sh sl`): a 14-bit slot number, sent upper byte first.
///
/// Specification: CA-024, section "Global Parameter Control", fields `sh sl` "Slot Number MSB" and
/// "Slot Number LSB".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SlotNumber(pub U14);

/// The way down the device's tree to the object whose parameters are edited. Empty for
/// top-level parameters.
///
/// Specification: CA-024, section "Global Parameter Control", field `sw` "Slot Path Length" and the
/// slot path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SlotPath(InlineList<SlotNumber, MAX_SLOT_PATH>);

impl SlotPath {
    /// Returns the empty path, for top-level parameters (`sw` of `0`).
    #[must_use]
    pub fn top() -> Self {
        Self(InlineList::with_filler(SlotNumber(U14::MIN)))
    }

    /// Returns this path with `slot` added at the bottom, or `None` past [`MAX_SLOT_PATH`].
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U14;
    /// use tutti_universal_sysex::device_control::global_parameter_control::{SlotNumber, SlotPath};
    ///
    /// let path = SlotPath::top().with_slot(SlotNumber(U14::CENTER)).unwrap();
    /// assert_eq!(path.as_slice(), [SlotNumber(U14::CENTER)]);
    /// ```
    #[must_use]
    pub fn with_slot(mut self, slot: SlotNumber) -> Option<Self> {
        self.0.push_within_capacity(slot).ok().map(|()| self)
    }

    /// Returns the entries, top first.
    #[must_use]
    pub fn as_slice(&self) -> &[SlotNumber] {
        self.0.as_slice()
    }
}

/// One parameter and its new value.
///
/// Specification: CA-024, section "Global Parameter Control", fields `pp vv` "Parameter ID" and
/// "Parameter Value".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Parameter {
    /// The parameter's number (`pp`).
    pub id: U28,
    /// Its new value (`vv`).
    pub value: U28,
}

/// Why a pair cannot be added to a [`Message`].
///
/// Specification: CA-024, section "Global Parameter Control" (a pair that does not fit is the pair
/// alone ignored).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The ID is too big for the ID width.
    #[error("the parameter id does not fit the parameter width")]
    IdTooWide,
    /// The value is too big for the value width.
    #[error("the value does not fit the value width")]
    ValueTooWide,
    /// The message would be longer than [`MAX_PAYLOAD`].
    #[error("the parameters do not fit the longest payload")]
    Full,
}

/// A Global Parameter Control message: new values for parameters of one object of a device.
///
/// # Examples
///
/// ```
/// use tutti_midi1::data_types::U28;
/// use tutti_universal_sysex::device_control::global_parameter_control::{
///     Error, Message, Parameter, ParameterIdWidth, SlotPath, ValueWidth,
/// };
///
/// let one = ParameterIdWidth::new(1).unwrap();
/// let message = Message::new(SlotPath::top(), one, ValueWidth::new(1).unwrap());
/// let pair = |value| Parameter { id: U28::new(1).unwrap(), value: U28::new(value).unwrap() };
/// let message = message.with_parameter(pair(100)).unwrap();
/// assert_eq!(message.parameters().len(), 1);
/// // One byte holds 0 to 127.
/// assert_eq!(message.with_parameter(pair(128)), Err(Error::ValueTooWide));
/// ```
///
/// Specification: CA-024, section "Global Parameter Control", sub-ID#2 `05` of Device Control (M1
/// Table VIIa).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Message {
    /// The slot path of the object edited.
    pub slot_path: SlotPath,
    /// Bytes per parameter ID (`pw`).
    pub parameter_id_width: ParameterIdWidth,
    /// Bytes per value (`vw`).
    pub value_width: ValueWidth,
    parameters: InlineList<Parameter, MAX_PARAMETERS>,
}

impl Message {
    /// Creates a message with no pair yet for `slot_path`, with these byte widths.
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

    /// Returns the message with `parameter` added.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] if the ID or value is wider than its width, or the message is full. See
    /// [the type's example](Self#examples).
    pub fn with_parameter(mut self, parameter: Parameter) -> Result<Self, Error> {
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

    /// Returns the pairs, in order.
    #[must_use]
    pub fn parameters(&self) -> &[Parameter] {
        self.parameters.as_slice()
    }
}

/// The first `width` of four data bytes, read in wire order.
fn number_bytes(input: &mut &[u8], width: usize) -> ReadResult<[U7; 4]> {
    let mut bytes = [U7::MIN; 4];
    for byte in bytes.get_mut(..width).ok_or(MalformedError::Field)? {
        *byte = u7(input)?;
    }
    Ok(bytes)
}

/// `number` as a parameter's id or value.
fn wide(number: Option<DataBytes>) -> ReadResult<U28> {
    number
        .and_then(|number| u32::try_from(number.get()).ok())
        .and_then(U28::new)
        .ok_or(MalformedError::Field)
}

/// `pp vv`: the id most significant byte first, the value least.
fn pair(
    input: &mut &[u8],
    id_width: ParameterIdWidth,
    value_width: ValueWidth,
) -> ReadResult<Parameter> {
    let width = usize::from(id_width.get());
    let id = number_bytes(input, width)?;
    let id = wide(id.get(..width).and_then(DataBytes::from_be_bytes))?;
    let width = usize::from(value_width.get());
    let value = number_bytes(input, width)?;
    let value = wide(value.get(..width).and_then(DataBytes::from_le_bytes))?;
    Ok(Parameter { id, value })
}

/// After `04 05`: `sw pw vw [sh sl]* [pp vv]*`.
pub(crate) fn parse_body(input: &mut &[u8]) -> ReadResult<Message> {
    let path_len = u7(input)?.get();
    let parameter_id_width = field(input, ParameterIdWidth::new)?;
    let value_width = field(input, ValueWidth::new)?;
    let mut slot_path = SlotPath::top();
    for _ in 0..path_len {
        slot_path = slot_path
            .with_slot(SlotNumber(u14_msb_first(input)?))
            .ok_or(MalformedError::Field)?;
    }
    let mut message = Message::new(slot_path, parameter_id_width, value_width);
    while !input.is_empty() {
        message = message
            .with_parameter(pair(input, parameter_id_width, value_width)?)
            .map_err(|_| MalformedError::Field)?;
    }
    Ok(message)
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

impl Default for SlotPath {
    fn default() -> Self {
        Self::top()
    }
}
