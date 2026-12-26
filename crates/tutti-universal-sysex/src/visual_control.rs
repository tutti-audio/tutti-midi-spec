//! MIDI Visual Control: messages that set up a video or lighting device to follow a
//! performance.
//!
//! A video player can show a clip for each key, or change its speed from a knob. These messages
//! say which channel and which controls it listens to. The specification is RP-050 (the MVC
//! Command Set, version 1.0, section 2.3).
//!
//! A [`Message`] is a list of [`Parameter`] settings. Each parameter has an [`Address`], and the
//! settings of one message sit at consecutive addresses. On the wire it is
//! `F0 7E <device ID> 0C 01 {[10 xx yy] data ...} SUM F7` (sections 2.3.1 to 2.3.3), MIDI
//! System Exclusive (SysEx, MIDI's container for longer data) of the Universal Non-Real Time
//! kind, sub-ID#1 `0C`, sub-ID#2 `01`.
//!
//! Only the first address is sent, then the data of each parameter. The checksum `SUM` makes the
//! low seven bits of the address, the data and itself sum to zero
//! ([`Checksum::AddressSum`]).
//!
//! An address in a reserved area, a value outside its parameter's range, or a message starting
//! in the middle of a two-byte setting is
//! [`Read::Malformed`](crate::universal::Read::Malformed).
//!
//! [`Parameter::Enabled`] switches Visual Control. A message starting with `true`, optionally
//! followed by the channels and the note switch, is "MIDI Visual Control ON". `false` alone is
//! "MIDI Visual Control OFF" (sections 2.3.4 and 2.3.5). [`read()`](fn@crate::read) gives a
//! message as [`VisualControl`](crate::universal::NonRealTime::VisualControl).

use crate::universal;
use tutti_midi_derive::WireEnum;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::data_types::U4;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::reserved::MaybeReserved;
use tutti_units::Unit;

use crate::grammar::Parsed;
use crate::inline_list::InlineList;
use crate::read::{ReadResult, field, u7, u7s};
use crate::universal::Checksum;
use crate::universal::MalformedError;

/// The most settings one [`Message`] has room for.
///
/// The address map never has more than four consecutive settings, so this limit is not reached.
pub const MAX_SETTINGS: usize = 8;

/// The Control Change number (a knob or fader) assigned to a visual control: `01` to `1F` or `40`
/// to `5F` (section 2.3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(
    what = "an MVC control change number (01 to 1F, 40 to 5F)",
    valid = |raw| matches!(raw, 0x01..=0x1F | 0x40..=0x5F)
))]
pub struct ControllerNumber(u8);

/// An assignment value the table leaves reserved (section 2.3.2).
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::visual_control::ReservedAssignment;
///
/// assert_eq!(ReservedAssignment::new(0x20).map(ReservedAssignment::get), Some(0x20));
/// assert_eq!(ReservedAssignment::new(0x40), None); // `40` is Control Change 0x40.
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(
    what = "a reserved MVC assignment (not 01 to 1F, 40 to 5F, D0, E0 or FF)",
    valid = |raw| !matches!(raw, 0x01..=0x1F | 0x40..=0x5F | 0xD0 | 0xE0 | 0xFF)
))]
pub struct ReservedAssignment(u8);

/// Which MIDI message drives a visual control.
///
/// It is one 8-bit value, sent as two data bytes: its high and then its low four bits (section
/// 2.3.2).
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::visual_control::{Assignment, ControllerNumber};
///
/// assert_eq!(Assignment::from_raw(0xE0), Assignment::PitchBend);
/// // Control Change 0x40, the sustain pedal.
/// let pedal = Assignment::ControlChange(ControllerNumber::new(0x40).unwrap());
/// assert_eq!(Assignment::from_raw(0x40), pedal);
/// assert_eq!(pedal.to_raw(), 0x40);
/// // A value the table leaves reserved is kept.
/// assert_eq!(Assignment::from_raw(0x20).to_raw(), 0x20);
/// assert!(matches!(Assignment::from_raw(0x20), Assignment::Reserved(_)));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Assignment {
    /// `D0`: Channel Pressure (how hard keys are pressed, also called aftertouch).
    Aftertouch,
    /// `E0`: Pitch Bend Change.
    PitchBend,
    /// `FF`: no assignment.
    NotAssigned,
    /// A Control Change number.
    ControlChange(ControllerNumber),
    /// A value the table leaves reserved, as read.
    Reserved(ReservedAssignment),
}

impl Assignment {
    /// Returns the assignment the 8-bit value `raw` stands for.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn from_raw(raw: u8) -> Self {
        match raw {
            0xD0 => Self::Aftertouch,
            0xE0 => Self::PitchBend,
            0xFF => Self::NotAssigned,
            _ => ControllerNumber::new(raw)
                .map_or(Self::Reserved(ReservedAssignment(raw)), Self::ControlChange),
        }
    }

    /// Returns the 8-bit value.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn to_raw(self) -> u8 {
        match self {
            Self::Aftertouch => 0xD0,
            Self::PitchBend => 0xE0,
            Self::NotAssigned => 0xFF,
            Self::ControlChange(controller) => controller.get(),
            Self::Reserved(reserved) => reserved.get(),
        }
    }
}

/// The channel a device listens on, or off (`10`).
///
/// Specification: RP-050 sections 2.3.6 and 2.3.7.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Receive {
    /// `00` to `0F`: channels 1 to 16.
    Channel(MidiChannel),
    /// `10`: off.
    Off,
}

/// Which of the three effect controls, `1` to `3`.
///
/// By default they are Control Changes `47`, `49` and `4A`. Specification: RP-050 section
/// 2.3.2.1, "Parameter Address Map".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(min = 1, max = 3))]
pub struct EffectControlNumber(u8);

/// The playback speeds at a control's minimum, centre and maximum (section 2.3.9).
///
/// `1.0` is normal speed and a negative number plays backwards.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum SpeedRange {
    /// `00`: 0.0, 1.0, 2.0 (the default).
    #[wire(0x00)]
    ZeroToTwo,
    /// `01`: 0.5, 1.0, 2.0.
    #[wire(0x01)]
    HalfToTwo,
    /// `02`: 0.0, 1.0, 4.0.
    #[wire(0x02)]
    ZeroToFour,
    /// `03`: 0.5, 1.0, 4.0.
    #[wire(0x03)]
    HalfToFour,
    /// `04`: 0.0, 1.0, 8.0.
    #[wire(0x04)]
    ZeroToEight,
    /// `05`: 0.5, 1.0, 8.0.
    #[wire(0x05)]
    HalfToEight,
    /// `06`: 0.0, 1.0, 16.0.
    #[wire(0x06)]
    ZeroToSixteen,
    /// `07`: 0.5, 1.0, 16.0.
    #[wire(0x07)]
    HalfToSixteen,
    /// `08`: 0.0, 1.0, 32.0.
    #[wire(0x08)]
    ZeroToThirtyTwo,
    /// `09`: 0.5, 1.0, 32.0.
    #[wire(0x09)]
    HalfToThirtyTwo,
    /// `14`: 0.0, 2.0, 4.0.
    #[wire(0x14)]
    CentreTwo,
    /// `15`: 0.0, 4.0, 8.0.
    #[wire(0x15)]
    CentreFour,
    /// `16`: 0.0, 8.0, 16.0.
    #[wire(0x16)]
    CentreEight,
    /// `17`: 0.0, 16.0, 32.0.
    #[wire(0x17)]
    CentreSixteen,
    /// `1E`: -2.0, 1.0, 4.0.
    #[wire(0x1E)]
    ReverseTwoToFour,
    /// `1F`: -6.0, 1.0, 8.0.
    #[wire(0x1F)]
    ReverseSixToEight,
}

/// One setting of a visual device, with its value (section 2.3.2.1).
///
/// # Examples
///
/// An assignment takes two data bytes and a switch one:
///
/// ```
/// use tutti_universal_sysex::visual_control::{Assignment, Parameter};
///
/// let switch = Parameter::Enabled(true);
/// assert_eq!(switch.width(), 1);
/// assert_eq!(switch.address().0.map(|b| b.get()), [0x10, 0x00, 0x00]);
///
/// let speed = Parameter::PlaybackSpeedControlAssign(Assignment::PitchBend);
/// assert_eq!(speed.width(), 2);
/// assert_eq!(speed.address().0.map(|b| b.get()), [0x10, 0x10, 0x00]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Parameter {
    /// `10 00 00`: MIDI Visual Control on (`1`) or off (`0`).
    Enabled(bool),
    /// `10 00 01`: CCM, the channel that selects and controls video clips.
    ClipControlChannel(Receive),
    /// `10 00 02`: ECM, the channel that controls effects.
    EffectControlChannel(Receive),
    /// `10 00 03`: NME, Note On and Off messages select visual content.
    NoteMessageEnabled(bool),
    /// `10 10 00` and `01`: the control assigned to Playback Speed.
    PlaybackSpeedControlAssign(Assignment),
    /// `10 10 02` and `03`: the control assigned to Dissolve Time.
    DissolveTimeControlAssign(Assignment),
    /// `10 20 00` to `05`: the control assigned to an Effect Control.
    EffectControlAssign(EffectControlNumber, Assignment),
    /// `10 30 01`: the Playback Speed Control Range, or the reserved value read.
    PlaybackSpeedRange(MaybeReserved<SpeedRange>),
    /// `10 30 02`: the lowest note of the Keyboard Range.
    KeyboardLower(NoteNumber),
    /// `10 30 03`: the highest note of the Keyboard Range.
    KeyboardUpper(NoteNumber),
}

/// The address of a parameter: three data bytes, `10 xx yy`.
///
/// Specification: RP-050 section 2.3.2.1, "Parameter Address Map".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Address(pub [U7; 3]);

impl Parameter {
    /// Returns the address of the setting's first data byte.
    #[must_use]
    pub fn address(&self) -> Address {
        let (mid, low) = match self {
            Self::Enabled(_) => (0x00, 0x00),
            Self::ClipControlChannel(_) => (0x00, 0x01),
            Self::EffectControlChannel(_) => (0x00, 0x02),
            Self::NoteMessageEnabled(_) => (0x00, 0x03),
            Self::PlaybackSpeedControlAssign(_) => (0x10, 0x00),
            Self::DissolveTimeControlAssign(_) => (0x10, 0x02),
            Self::EffectControlAssign(number, _) => (0x20, 2 * (number.get() - 1)),
            Self::PlaybackSpeedRange(_) => (0x30, 0x01),
            Self::KeyboardLower(_) => (0x30, 0x02),
            Self::KeyboardUpper(_) => (0x30, 0x03),
        };
        Address([0x10, mid, low].map(U7::masked))
    }

    /// Returns how many data bytes the setting takes: two for an assignment, else one.
    #[must_use]
    pub fn width(&self) -> u8 {
        match self {
            Self::PlaybackSpeedControlAssign(_)
            | Self::DissolveTimeControlAssign(_)
            | Self::EffectControlAssign(..) => 2,
            _ => 1,
        }
    }

    fn put(&self, out: &mut universal::Payload) {
        let byte = |raw: u8| U7::masked(raw);
        match self {
            Self::Enabled(on) | Self::NoteMessageEnabled(on) => out.put_u7(byte(u8::from(*on))),
            Self::ClipControlChannel(receive) | Self::EffectControlChannel(receive) => {
                out.put_u7(byte(match receive {
                    Receive::Channel(channel) => channel.get(),
                    Receive::Off => 0x10,
                }))
            }
            Self::PlaybackSpeedControlAssign(assignment)
            | Self::DissolveTimeControlAssign(assignment)
            | Self::EffectControlAssign(_, assignment) => {
                let [low, high] = U4::split_byte(assignment.to_raw());
                out.put_u7s([byte(high.get()), byte(low.get())]);
            }
            Self::PlaybackSpeedRange(range) => out.put_u7(byte(range.to_raw())),
            Self::KeyboardLower(note) | Self::KeyboardUpper(note) => out.put_u7(byte(note.get())),
        }
    }
}

/// A MIDI Visual Control Data Set message: settings at consecutive addresses.
///
/// Specification: RP-050 sections 2.3.2 "MIDI Visual Control Data Set" and 2.3.3 "Set Parameter
/// Message".
///
/// # Examples
///
/// Switching Visual Control on:
///
/// ```
/// use tutti_universal_sysex::visual_control::Message;
/// use tutti_universal_sysex::universal::NonRealTime;
/// use tutti_universal_sysex::{Addressed, Recipient, Universal};
///
/// use tutti_universal_sysex::visual_control::Parameter;
///
/// let message = Message::on();
/// // `on` is short for this.
/// assert_eq!(message, Message::new(Parameter::Enabled(true)));
/// let addressed = Addressed {
///     device_id: Recipient::AllCall,
///     message: Universal::NonRealTime(NonRealTime::VisualControl(message)),
/// };
/// let bytes: Vec<u8> = addressed.payload().as_slice().iter().map(|b| b.get()).collect();
/// // Non-Real Time, all devices, `0C 01`, address `10 00 00`, on, checksum.
/// assert_eq!(bytes, [0x7E, 0x7F, 0x0C, 0x01, 0x10, 0x00, 0x00, 0x01, 0x6F]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Message {
    settings: InlineList<Parameter, MAX_SETTINGS>,
}

impl Message {
    /// Creates a message with one setting.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn new(first: Parameter) -> Self {
        let mut settings = InlineList::with_filler(Parameter::Enabled(false));
        // One of the capacity is free in a new list.
        let _ = settings.push_within_capacity(first);
        Self { settings }
    }

    /// Creates "MIDI Visual Control ON" with no further setting (section 2.3.4).
    #[must_use]
    pub fn on() -> Self {
        Self::new(Parameter::Enabled(true))
    }

    /// Creates "MIDI Visual Control OFF" (section 2.3.5).
    #[must_use]
    pub fn off() -> Self {
        Self::new(Parameter::Enabled(false))
    }

    /// Returns this message with `next` added after the last setting.
    ///
    /// Returns `None` if `next` is not at the address that follows the last setting, or if the
    /// message already has [`MAX_SETTINGS`].
    ///
    /// # Examples
    ///
    /// The clip control channel follows the on switch; the keyboard range does not:
    ///
    /// ```
    /// use tutti_universal_sysex::visual_control::{Message, Parameter, Receive};
    /// use tutti_midi1::MidiChannel;
    /// use tutti_midi1::channel_voice::NoteNumber;
    ///
    /// let channel = Parameter::ClipControlChannel(Receive::Channel(MidiChannel::new(0).unwrap()));
    /// let message = Message::on().with_setting(channel).unwrap();
    /// assert_eq!(message.settings(), [Parameter::Enabled(true), channel]);
    ///
    /// let low = Parameter::KeyboardLower(NoteNumber::new(36).unwrap());
    /// assert!(Message::on().with_setting(low).is_none());
    /// ```
    #[must_use]
    pub fn with_setting(mut self, next: Parameter) -> Option<Self> {
        let last = self.settings.as_slice().last()?;
        let [a, b, c] = last.address().0;
        let after = Address([a, b, U7::new(c.get() + last.width())?]);
        if next.address() != after {
            return None;
        }
        self.settings.push_within_capacity(next).ok().map(|()| self)
    }

    /// Returns the settings, in address order.
    #[must_use]
    pub fn settings(&self) -> &[Parameter] {
        self.settings.as_slice()
    }
}

fn receive(input: &mut &[u8]) -> ReadResult<Receive> {
    match u7(input)?.get() {
        0x10 => Ok(Receive::Off),
        raw => MidiChannel::new(raw)
            .map(Receive::Channel)
            .ok_or(MalformedError::Field),
    }
}

fn switch(input: &mut &[u8]) -> ReadResult<bool> {
    match u7(input)?.get() {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(MalformedError::Field),
    }
}

/// The high nibble and then the low one.
fn assignment(input: &mut &[u8]) -> ReadResult<Assignment> {
    let high = field(input, U4::new)?;
    let low = field(input, U4::new)?;
    Ok(Assignment::from_raw(U4::join_byte(low, high)))
}

/// The setting whose address is `[10 mid low]`, read from the front of `input`.
fn setting(mid: u8, low: u8, input: &mut &[u8]) -> ReadResult<Parameter> {
    Ok(match (mid, low) {
        (0x00, 0x00) => Parameter::Enabled(switch(input)?),
        (0x00, 0x01) => Parameter::ClipControlChannel(receive(input)?),
        (0x00, 0x02) => Parameter::EffectControlChannel(receive(input)?),
        (0x00, 0x03) => Parameter::NoteMessageEnabled(switch(input)?),
        (0x10, 0x00) => Parameter::PlaybackSpeedControlAssign(assignment(input)?),
        (0x10, 0x02) => Parameter::DissolveTimeControlAssign(assignment(input)?),
        (0x20, 0x00 | 0x02 | 0x04) => Parameter::EffectControlAssign(
            EffectControlNumber::new(low / 2 + 1).ok_or(MalformedError::Field)?,
            assignment(input)?,
        ),
        (0x30, 0x01) => Parameter::PlaybackSpeedRange(MaybeReserved::from_raw(u7(input)?.get())),
        (0x30, 0x02) => Parameter::KeyboardLower(NoteNumber::from(u7(input)?)),
        (0x30, 0x03) => Parameter::KeyboardUpper(NoteNumber::from(u7(input)?)),
        _ => return Err(MalformedError::Field),
    })
}

/// The settings from the address `[10 mid low]` to the end of `input`.
fn settings(input: &mut &[u8]) -> ReadResult<Message> {
    let [area, mid, low] = u7s(input)?.map(U7::get);
    if area != 0x10 {
        return Err(MalformedError::Field);
    }
    let mut low = low;
    let first = setting(mid, low, input)?;
    let mut message = Message::new(first);
    low += first.width();
    while !input.is_empty() {
        let next = setting(mid, low, input)?;
        low += next.width();
        message = message.with_setting(next).ok_or(MalformedError::Field)?;
    }
    Ok(message)
}

/// After `0C`: `01 [10 xx yy] data ... SUM`. The checksum is the message's last byte.
pub(crate) fn parse(input: &mut &[u8]) -> ReadResult<Option<Parsed<Message>>> {
    if u7(input)?.get() != 0x01 {
        return Ok(None);
    }
    let (&sum, mut data) = input.split_last().ok_or(MalformedError::Truncated)?;
    *input = &[];
    let sum = U7::new(sum).ok_or(MalformedError::Field)?;
    let message = settings(&mut data)?;
    Ok(Some(Parsed::checked(message, Checksum::AddressSum(sum))))
}

impl universal::Payload {
    /// `0C 01 [10 xx yy] data ... SUM`.
    pub(crate) fn put_visual_control(&mut self, message: &Message) {
        self.put_all([0x0C, 0x01]);
        let start = self.len();
        if let Some(first) = message.settings().first() {
            self.put_u7s(first.address().0);
        }
        for setting in message.settings() {
            setting.put(self);
        }
        self.put_address_sum(start);
    }
}
