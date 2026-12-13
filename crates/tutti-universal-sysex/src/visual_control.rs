//! MIDI Visual Control (RP-050): Universal Non-Real Time System Exclusive sub-ID#1 `0C`,
//! sub-ID#2 `01` (the MVC Command Set, version 1.0), the mode and parameter settings of a
//! visual presentation device (section 2.3).
//!
//! `F0 7E <device ID> 0C 01 {[10 xx yy] data ...} SUM F7` (sections 2.3.1 to 2.3.3): the
//! address of the first parameter, its data and the data of the parameters at the addresses
//! after it, then a checksum that makes the low seven bits of the address, the data and the
//! checksum sum to zero ([`Checksum::AddressSum`]). A message is
//! the [`MvcSetting`]s it carries, the first at its address and each next one at the address
//! after the last: [`VisualControl::then`] refuses one that does not follow. An address in a
//! reserved area, a value outside its parameter's range or a message that starts in the middle
//! of a two-byte setting is [`UniversalRead::Malformed`](crate::UniversalRead::Malformed).
//!
//! The message with [`MvcSetting::Enabled`] (`true`, then optionally the channels and the note
//! switch) is "MIDI Visual Control ON", and `false` alone is "MIDI Visual Control OFF" (sections
//! 2.3.4 and 2.3.5). [`read()`](fn@crate::read) turns a message into
//! [`Universal::VisualControl`](crate::Universal::VisualControl).

use tutti_midi_derive::WireEnum;
use tutti_midi1::U4;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::reserved::Field;
use tutti_units::Unit;

use crate::Checksum;
use crate::cursor::{Cursor, run};
use crate::grammar::{Parsed, family};
use crate::inline_list::InlineList;
use crate::read::Res;
use crate::universal::write::UniversalPayload;
use winnow::Parser;

/// The most settings of one message: the parameters of the address map from `10 00 00` on.
pub const MAX_MVC_SETTINGS: usize = 8;

/// The Control Change number assigned to a control: `01` to `1F` or `40` to `5F` (section
/// 2.3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(
    what = "an MVC control change number (01 to 1F, 40 to 5F)",
    valid = |raw| matches!(raw, 0x01..=0x1F | 0x40..=0x5F)
))]
pub struct MvcController(u8);

/// A control's message assignment: the 8-bit value a pair of data bytes (its most and its least
/// significant nibble) carries (section 2.3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MvcAssignment {
    /// `D0`: Channel Pressure (Aftertouch).
    Aftertouch,
    /// `E0`: Pitch Bend Change.
    PitchBend,
    /// `FF`: no assignment.
    NotAssigned,
    /// A Control Change number.
    ControlChange(MvcController),
    /// A value the table leaves reserved, as read.
    Reserved(u8),
}

impl MvcAssignment {
    /// The assignment of the 8-bit value `raw`.
    #[must_use]
    pub fn from_raw(raw: u8) -> Self {
        match raw {
            0xD0 => Self::Aftertouch,
            0xE0 => Self::PitchBend,
            0xFF => Self::NotAssigned,
            _ => MvcController::new(raw).map_or(Self::Reserved(raw), Self::ControlChange),
        }
    }

    /// The 8-bit value.
    #[must_use]
    pub fn to_raw(self) -> u8 {
        match self {
            Self::Aftertouch => 0xD0,
            Self::PitchBend => 0xE0,
            Self::NotAssigned => 0xFF,
            Self::ControlChange(controller) => controller.get(),
            Self::Reserved(raw) => raw,
        }
    }
}

/// A receive Channel setting: a Channel or off (`10`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MvcReceive {
    /// `00` to `0F`: Channels 1 to 16.
    Channel(MidiChannel),
    /// `10`: off.
    Off,
}

/// An Effect Control number, `1` to `3`: Effect Control 1, 2 and 3 are CC `47`, `49` and `4A` by
/// default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(min = 1, max = 3))]
pub struct EffectControlNumber(u8);

/// A Playback Speed Control Range (section 2.3.9): the speed multiples at the control's
/// minimum, centre and maximum.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum MvcSpeedRange {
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

/// One parameter of the MVC address map and its value (section 2.3.2.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MvcSetting {
    /// `10 00 00`: MIDI Visual Control on (`1`) or off (`0`).
    Enabled(bool),
    /// `10 00 01`: CCM, the Clip Control receive Channel.
    ClipChannel(MvcReceive),
    /// `10 00 02`: ECM, the Effect Control receive Channel.
    EffectChannel(MvcReceive),
    /// `10 00 03`: NME, Note On and Off messages select visual content.
    NoteMessages(bool),
    /// `10 10 00` and `01`: the control assigned to Playback Speed.
    PlaybackSpeedControl(MvcAssignment),
    /// `10 10 02` and `03`: the control assigned to Dissolve Time.
    DissolveTimeControl(MvcAssignment),
    /// `10 20 00` to `05`: the control assigned to an Effect Control.
    EffectControl(EffectControlNumber, MvcAssignment),
    /// `10 30 01`: the Playback Speed Control Range, or the reserved value read.
    PlaybackSpeedRange(Field<MvcSpeedRange>),
    /// `10 30 02`: the lowest note of the Keyboard Range.
    KeyboardLower(NoteNumber),
    /// `10 30 03`: the highest note of the Keyboard Range.
    KeyboardUpper(NoteNumber),
}

/// The address of a parameter: three data bytes, `10 xx yy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MvcAddress(pub [U7; 3]);

impl MvcSetting {
    /// The address of the setting's first data byte.
    #[must_use]
    pub fn address(&self) -> MvcAddress {
        let (mid, low) = match self {
            Self::Enabled(_) => (0x00, 0x00),
            Self::ClipChannel(_) => (0x00, 0x01),
            Self::EffectChannel(_) => (0x00, 0x02),
            Self::NoteMessages(_) => (0x00, 0x03),
            Self::PlaybackSpeedControl(_) => (0x10, 0x00),
            Self::DissolveTimeControl(_) => (0x10, 0x02),
            Self::EffectControl(number, _) => (0x20, 2 * (number.get() - 1)),
            Self::PlaybackSpeedRange(_) => (0x30, 0x01),
            Self::KeyboardLower(_) => (0x30, 0x02),
            Self::KeyboardUpper(_) => (0x30, 0x03),
        };
        MvcAddress([0x10, mid, low].map(U7::masked))
    }

    /// How many data bytes the setting is: two for an assignment (its two nibbles), else one.
    #[must_use]
    pub fn width(&self) -> u8 {
        match self {
            Self::PlaybackSpeedControl(_)
            | Self::DissolveTimeControl(_)
            | Self::EffectControl(..) => 2,
            _ => 1,
        }
    }

    fn put(&self, out: &mut UniversalPayload) {
        let byte = |raw: u8| U7::masked(raw);
        match self {
            Self::Enabled(on) | Self::NoteMessages(on) => out.put_u7(byte(u8::from(*on))),
            Self::ClipChannel(receive) | Self::EffectChannel(receive) => {
                out.put_u7(byte(match receive {
                    MvcReceive::Channel(channel) => channel.get(),
                    MvcReceive::Off => 0x10,
                }))
            }
            Self::PlaybackSpeedControl(assignment)
            | Self::DissolveTimeControl(assignment)
            | Self::EffectControl(_, assignment) => {
                let [low, high] = U4::nibbles_of(assignment.to_raw());
                out.put_u7s([byte(high.get()), byte(low.get())]);
            }
            Self::PlaybackSpeedRange(range) => out.put_u7(byte(range.to_raw())),
            Self::KeyboardLower(note) | Self::KeyboardUpper(note) => out.put_u7(byte(note.get())),
        }
    }
}

/// A MIDI Visual Control Data Set message: settings at consecutive addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VisualControl {
    settings: InlineList<MvcSetting, MAX_MVC_SETTINGS>,
}

impl VisualControl {
    /// A message that sets `first`.
    #[must_use]
    pub fn new(first: MvcSetting) -> Self {
        let mut settings = InlineList::with_filler(MvcSetting::Enabled(false));
        // One of the capacity is free in a new list.
        let _ = settings.push_within_capacity(first);
        Self { settings }
    }

    /// "MIDI Visual Control ON" with no further setting (section 2.3.4).
    #[must_use]
    pub fn on() -> Self {
        Self::new(MvcSetting::Enabled(true))
    }

    /// "MIDI Visual Control OFF" (section 2.3.5).
    #[must_use]
    pub fn off() -> Self {
        Self::new(MvcSetting::Enabled(false))
    }

    /// This message with `next` set after the last setting; `None` when `next` is not at the
    /// address that follows it, or past [`MAX_MVC_SETTINGS`].
    #[must_use]
    pub fn then(mut self, next: MvcSetting) -> Option<Self> {
        let last = self.settings.as_slice().last()?;
        let [a, b, c] = last.address().0;
        let after = MvcAddress([a, b, U7::new(c.get() + last.width())?]);
        if next.address() != after {
            return None;
        }
        self.settings.push_within_capacity(next).ok().map(|()| self)
    }

    /// The settings, in address order.
    #[must_use]
    pub fn settings(&self) -> &[MvcSetting] {
        self.settings.as_slice()
    }
}

fn receive(c: &mut Cursor<'_>) -> Option<MvcReceive> {
    let raw = c.u7()?.get();
    match raw {
        0x10 => Some(MvcReceive::Off),
        _ => MidiChannel::new(raw).map(MvcReceive::Channel),
    }
}

fn switch(c: &mut Cursor<'_>) -> Option<bool> {
    match c.u7()?.get() {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

fn assignment(c: &mut Cursor<'_>) -> Option<MvcAssignment> {
    let high = U4::new(c.u7()?.get())?;
    let low = U4::new(c.u7()?.get())?;
    Some(MvcAssignment::from_raw(U4::byte_of(low, high)))
}

/// The setting whose address is `[10 mid low]`, read from the bytes at `c`.
fn setting(mid: u8, low: u8, c: &mut Cursor<'_>) -> Option<MvcSetting> {
    Some(match (mid, low) {
        (0x00, 0x00) => MvcSetting::Enabled(switch(c)?),
        (0x00, 0x01) => MvcSetting::ClipChannel(receive(c)?),
        (0x00, 0x02) => MvcSetting::EffectChannel(receive(c)?),
        (0x00, 0x03) => MvcSetting::NoteMessages(switch(c)?),
        (0x10, 0x00) => MvcSetting::PlaybackSpeedControl(assignment(c)?),
        (0x10, 0x02) => MvcSetting::DissolveTimeControl(assignment(c)?),
        (0x20, 0x00 | 0x02 | 0x04) => {
            MvcSetting::EffectControl(EffectControlNumber::new(low / 2 + 1)?, assignment(c)?)
        }
        (0x30, 0x01) => MvcSetting::PlaybackSpeedRange(Field::from_raw(c.u7()?.get())),
        (0x30, 0x02) => MvcSetting::KeyboardLower(NoteNumber::new(c.u7()?.get())?),
        (0x30, 0x03) => MvcSetting::KeyboardUpper(NoteNumber::new(c.u7()?.get())?),
        _ => return None,
    })
}

/// `0C 01 [10 xx yy] data ... SUM`.
pub(crate) fn parse(input: &mut &[u8]) -> Res<Parsed<VisualControl>> {
    family(0x0C, |input, sub| {
        if sub != 0x01 {
            return Ok(None);
        }
        let parsed = run(input, |c| {
            let (&sum, body) = c.rest().split_last()?;
            let sum = U7::new(sum)?;
            let mut data = Cursor::new(body);
            let (area, mid, mut low) = (data.u7()?.get(), data.u7()?.get(), data.u7()?.get());
            if area != 0x10 {
                return None;
            }
            let first = setting(mid, low, &mut data)?;
            let mut message = VisualControl::new(first);
            low += first.width();
            while !data.is_empty() {
                let next = setting(mid, low, &mut data)?;
                low += next.width();
                message = message.then(next)?;
            }
            Some(Parsed::checked(message, Checksum::AddressSum(sum)))
        })?;
        Ok(Some(parsed))
    })
    .parse_next(input)
}

impl UniversalPayload {
    /// `0C 01 [10 xx yy] data ... SUM`.
    pub(crate) fn put_visual_control(&mut self, message: &VisualControl) {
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
