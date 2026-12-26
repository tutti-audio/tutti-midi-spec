//! The Machine Control grammar, on top of the Universal one: the bytes after
//! `06` (commands) or `07` (responses) as `Sequence<Command>` and `Sequence<InformationField>`.
//!
//! ```text
//! commands   := 06 command+                          -- to a device, group or all
//! responses  := 07 field+                            -- from one device
//! command    := code0 | 40..77 count data | 78..7F   -- 00 prefixes an extension
//! field      := 01..0F time5 | 21..2F time2 | 40..77 count data | 78..7F
//! name       := nz | 00 nz | 00 00 nz                -- nz is 01..7F
//! time5      := hr mn sc fr tail                     -- tail: subframes or status
//! speed      := sh sm sl
//! ```
//!
//! A message is at most 48 bytes after the sub-ID (RP-013 p.2). A command or
//! field the specification leaves undefined is kept as reserved, its length
//! given by its code (RP-013 p.6). A response that ends before its first field,
//! or inside one, is `Truncated`; a byte with no meaning, or a field's data too
//! short or long for it, is `Field`. A command message with no command is
//! `Truncated`; a command in error is named in a `CommandString`.

use crate::machine_control::generator;
use crate::machine_control::mtc;

use tutti_midi1::U7;
use tutti_midi1::data_types::U4;

use super::command::{
    Arithmetic, Command, Event, Group, Locate, MaskedWrite, Move, Procedure, ReservedCommand,
    SystemMaster, Update,
};
use super::command_string::{CommandString, Commands};
use super::field::*;
use super::names::{CommandName, InformationFieldName};
use super::values::{
    Extension, Fragment, Position, SEGMENT_BYTES, SegmentBytes, Selection, Slot, Speed,
    StandardShortTimeCode, StandardTimeCode, StandardTrackBitmap, Step, UserBitFlags, UserBits,
    labels_of,
};
use super::{Bytes, MAX_DATA, Sequence};
use crate::device_id::{DeviceId, Recipient};
pub(crate) use crate::read::ReadResult;
use crate::universal::MalformedError;

fn bad<T>() -> ReadResult<T> {
    Err(MalformedError::Field)
}

/// A name of one to three bytes (RP-013 p.5).
pub(crate) fn name(input: &mut &[u8]) -> ReadResult<InformationFieldName> {
    Ok(front(input, Data::name)?)
}

pub(crate) fn recipient(input: &mut &[u8]) -> ReadResult<Recipient> {
    Ok(front(input, recipient_item)?)
}

/// How a code's data is laid out (RP-013 p.6).
enum Shape {
    /// Nothing follows.
    None,
    /// Five bytes of standard time code.
    Time5,
    /// Two bytes of short time code.
    Time2,
    /// A count and the data.
    Counted,
}

/// Whether a count and data follow `code` (RP-013 p.6).
pub(super) fn is_counted(code: u8) -> bool {
    matches!(shape(code), Shape::Counted)
}

fn shape(code: u8) -> Shape {
    match code {
        0x01..=0x1F => Shape::Time5,
        0x20..=0x3F => Shape::Time2,
        0x40..=0x77 => Shape::Counted,
        _ => Shape::None,
    }
}

/// A sequence of `T` over the whole of `bytes`: `Truncated` when they end inside an item.
fn whole<T: super::sealed::Sealed>(bytes: &[u8]) -> ReadResult<Sequence<T>> {
    let mut rest = bytes;
    while !rest.is_empty() {
        T::parse(&mut rest)?;
    }
    let bytes = Bytes::from_wire(bytes).map_err(|_| MalformedError::Field)?;
    Ok(Sequence::from_bytes(bytes))
}

// --- where data stops being readable ---

/// Why the data of a command or field does not read, and at which byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reject {
    /// It ends before its layout is complete, so what gave its length is at fault.
    Short,
    /// The byte here is the first after which nothing that follows could make the data read.
    Value(usize),
    /// The byte here ends `00 00 00` where a name is due.
    Name(usize),
    /// The count of a field, due here, is missing or runs past the data.
    FieldCount(usize),
    /// The name here is of a field that is read only.
    ReadOnly(usize),
    /// The name here is of a field the command cannot take.
    Unsupported(usize),
    /// The name here is no time code an EVENT can be triggered against.
    Trigger(usize),
}

impl Reject {
    /// The same of data that is the rest of outer data from its byte `start`.
    fn after(self, start: usize) -> Self {
        match self {
            Self::Short => Self::Short,
            Self::Value(at) => Self::Value(start + at),
            Self::Name(at) => Self::Name(start + at),
            Self::FieldCount(at) => Self::FieldCount(start + at),
            Self::ReadOnly(at) => Self::ReadOnly(start + at),
            Self::Unsupported(at) => Self::Unsupported(start + at),
            Self::Trigger(at) => Self::Trigger(start + at),
        }
    }

    /// The same of data that starts `start` bytes into outer data, and whose count is the
    /// byte at `count` of it.
    fn within(self, start: usize, count: usize) -> Self {
        match self {
            Self::Short => Self::Value(count),
            Self::Value(at) => Self::Value(start + at),
            Self::Name(at) => Self::Name(start + at),
            Self::FieldCount(at) => Self::FieldCount(start + at),
            Self::ReadOnly(at) => Self::ReadOnly(start + at),
            Self::Unsupported(at) => Self::Unsupported(start + at),
            Self::Trigger(at) => Self::Trigger(start + at),
        }
    }
}

impl From<Reject> for MalformedError {
    fn from(reject: Reject) -> Self {
        match reject {
            Reject::Short | Reject::FieldCount(_) => Self::Truncated,
            Reject::Value(_)
            | Reject::Name(_)
            | Reject::ReadOnly(_)
            | Reject::Unsupported(_)
            | Reject::Trigger(_) => Self::Field,
        }
    }
}

type Parsed<T> = Result<T, Reject>;

/// Data read front to back, which knows how far it is.
struct Data<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Data<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    fn is_empty(&self) -> bool {
        self.at >= self.bytes.len()
    }

    fn byte(&mut self) -> Parsed<u8> {
        let &byte = self.bytes.get(self.at).ok_or(Reject::Short)?;
        self.at += 1;
        Ok(byte)
    }

    /// The next byte, as what `from` gives it to mean.
    fn value<T>(&mut self, from: impl FnOnce(u8) -> Option<T>) -> Parsed<T> {
        let at = self.at;
        from(self.byte()?).ok_or(Reject::Value(at))
    }

    fn u7(&mut self) -> Parsed<U7> {
        self.value(U7::new)
    }

    /// The next byte, a data byte that `from` gives a meaning.
    fn meaning<T>(&mut self, from: impl FnOnce(U7) -> Option<T>) -> Parsed<T> {
        self.value(|byte| U7::new(byte).and_then(from))
    }

    /// A name of one to three bytes (RP-013 p.5).
    fn name(&mut self) -> Parsed<InformationFieldName> {
        for extension in [Extension::Base, Extension::First, Extension::Second] {
            let byte = self.u7()?;
            if let Some(name) = InformationFieldName::new(extension, byte) {
                return Ok(name);
            }
        }
        Err(Reject::Name(self.at - 1))
    }

    fn take(&mut self, count: usize) -> Parsed<&'a [u8]> {
        let taken = self
            .bytes
            .get(self.at..)
            .and_then(|rest| rest.get(..count))
            .ok_or(Reject::Short)?;
        self.at += count;
        Ok(taken)
    }

    /// Every byte left.
    fn rest(&mut self) -> &'a [u8] {
        let rest = self.bytes.get(self.at..).unwrap_or_default();
        self.at = self.bytes.len();
        rest
    }

    /// `value`, when no byte is left.
    fn end<T>(&self, value: T) -> Parsed<T> {
        if self.is_empty() {
            Ok(value)
        } else {
            Err(Reject::Value(self.at))
        }
    }

    /// The fragment of every byte left.
    fn fragment(&mut self) -> Parsed<Fragment> {
        let past = self.at + Fragment::MAX;
        Fragment::try_from(self.rest()).map_err(|_| Reject::Value(past))
    }

    /// The items `item` reads, to the end of the data.
    fn items<T>(&mut self, item: fn(&mut Self) -> Parsed<T>) -> Parsed<Sequence<T>> {
        let start = self.at;
        while !self.is_empty() {
            item(self)?;
        }
        let bytes = self.bytes.get(start..).unwrap_or_default();
        Bytes::from_wire(bytes)
            .map(Sequence::from_bytes)
            .map_err(|_| Reject::Value(start + MAX_DATA))
    }

    /// One command and no more.
    fn one_command(&mut self) -> Parsed<Sequence<Command>> {
        let start = self.at;
        command_item(self)?;
        let end = self.at;
        self.end(())?;
        let bytes = self.bytes.get(start..end).unwrap_or_default();
        Bytes::from_wire(bytes)
            .map(Sequence::from_bytes)
            .map_err(|_| Reject::Value(start + MAX_DATA))
    }
}

/// `item` off the front of `input`, which is left past what was read.
fn front<'a, T>(input: &mut &'a [u8], item: fn(&mut Data<'a>) -> Parsed<T>) -> Parsed<T> {
    let mut data = Data::new(input);
    let read = item(&mut data);
    *input = data.rest();
    read
}

// --- time code, speed, user bits ---

/// The first of `bytes` after which even zeros do not make them what `accepts` takes: the
/// byte at fault in a value whose bytes are read against each other, where zeros can end
/// any start that can be ended.
fn first_rejected<const N: usize>(bytes: [u8; N], accepts: impl Fn([u8; N]) -> bool) -> usize {
    (0..N)
        .find(|&last| {
            let mut candidate = [0; N];
            for (slot, &byte) in candidate.iter_mut().zip(&bytes).take(last + 1) {
                *slot = byte;
            }
            !accepts(candidate)
        })
        .unwrap_or(N - 1)
}

fn time_code_of(bytes: [u8; 5]) -> Option<StandardTimeCode> {
    StandardTimeCode::from_wire(super::data_bytes(bytes)?)
}

fn position_of(bytes: [u8; 5]) -> Option<Position> {
    Position::try_from(time_code_of(bytes)?).ok()
}

/// Five bytes that `from` reads.
fn five<T>(data: &mut Data<'_>, from: fn([u8; 5]) -> Option<T>) -> Parsed<T> {
    let start = data.at;
    let bytes = *<&[u8; 5]>::try_from(data.take(5)?).map_err(|_| Reject::Short)?;
    from(bytes).ok_or_else(|| {
        let at = first_rejected(bytes, |c| from(c).is_some());
        Reject::Value(start + at)
    })
}

fn short_time_code_of(bytes: [u8; 2]) -> Option<StandardShortTimeCode> {
    let [fr, last] = super::data_bytes(bytes)?;
    StandardShortTimeCode::from_wire(fr, last)
}

fn short_time_code(data: &mut Data<'_>) -> Parsed<StandardShortTimeCode> {
    let start = data.at;
    let bytes = *<&[u8; 2]>::try_from(data.take(2)?).map_err(|_| Reject::Short)?;
    short_time_code_of(bytes).ok_or_else(|| {
        let at = first_rejected(bytes, |c| short_time_code_of(c).is_some());
        Reject::Value(start + at)
    })
}

fn speed(data: &mut Data<'_>) -> Parsed<Speed> {
    Ok(Speed::from_wire([data.u7()?, data.u7()?, data.u7()?]))
}

fn user_bits(data: &mut Data<'_>) -> Parsed<UserBits> {
    let mut groups = [U4::MIN; 8];
    for group in &mut groups {
        *group = data.value(U4::new)?;
    }
    let flags = data.meaning(UserBitFlags::from_wire)?;
    Ok(UserBits { groups, flags })
}

/// The one byte of a field or command, as what `from` gives it to mean.
fn single<T>(data: &mut Data<'_>, from: impl FnOnce(u8) -> Option<T>) -> Parsed<T> {
    data.value(from)
}

fn selection(byte: u8) -> Option<Selection> {
    if byte == 0x7F {
        Some(Selection::All)
    } else {
        Slot::new(byte).map(Selection::One)
    }
}

fn event_flags(byte: u8) -> Option<EventFlags> {
    EventFlags::from_wire(U7::new(byte)?)
}

// --- information fields ---

fn support_bitmap(data: &mut Data<'_>) -> Parsed<SupportBitmap> {
    let count = data.u7()?;
    let past = data.at + Fragment::MAX;
    SupportBitmap::try_from(data.take(usize::from(count.get()))?).map_err(|_| Reject::Value(past))
}

fn signature(data: &mut Data<'_>) -> Parsed<Signature> {
    let zero = |byte| (byte == 0).then_some(());
    let major = data.u7()?;
    let minor = data.u7()?;
    data.value(zero)?;
    data.value(zero)?;
    let commands = support_bitmap(data)?;
    let fields = support_bitmap(data)?;
    Ok(Signature {
        major,
        minor,
        commands,
        fields,
    })
}

fn command_error(data: &mut Data<'_>) -> Parsed<ErrorReport> {
    let flags = data.meaning(ErrorFlags::from_wire)?;
    let level = data.u7()?;
    let start = data.at;
    let error = match data.name()? {
        code if code.extension() != Extension::Base => ErrorCode::Extended(code),
        code => ErrorKind::new(code.code().get())
            .map(ErrorCode::Kind)
            .ok_or(Reject::Value(start))?,
    };
    let count = data.u7()?.get();
    let command = if count == 0 {
        None
    } else {
        let offset = data.u7()?;
        let start = data.at;
        let command = data.take(usize::from(count) - 1)?;
        Some(ErrorCommand {
            offset,
            command: Fragment::try_from(command)
                .map_err(|_| Reject::Value(start + Fragment::MAX))?,
        })
    };
    Ok(ErrorReport {
        flags,
        level,
        error,
        command,
    })
}

fn motion_tally(data: &mut Data<'_>) -> Parsed<MotionControlTally> {
    let state = data.value(MotionControlState::new)?;
    let process = data.value(MotionControlProcess::new)?;
    let (state_success, process_success) = data.meaning(MotionControlTally::successes)?;
    Ok(MotionControlTally {
        state,
        process,
        state_success,
        process_success,
    })
}

fn generator_tally(data: &mut Data<'_>) -> Parsed<generator::Tally> {
    let command = data.value(generator::Action::new)?;
    let (frame_sync_lost, source_lost, success) = data.meaning(generator::Tally::flags)?;
    Ok(generator::Tally {
        command,
        frame_sync_lost,
        source_lost,
        success,
    })
}

fn mtc_tally(data: &mut Data<'_>) -> Parsed<mtc::Tally> {
    let command = data.value(mtc::Action::new)?;
    let success = data.value(CommandSuccess::new)?;
    Ok(mtc::Tally { command, success })
}

fn generator_set_up(data: &mut Data<'_>) -> Parsed<generator::SetUp> {
    let (run, jam) = data.meaning(generator::SetUp::references)?;
    let source = data.name()?;
    let mode = data.value(generator::JamMode::new)?;
    Ok(generator::SetUp {
        run,
        jam,
        source,
        mode,
    })
}

fn mtc_set_up(data: &mut Data<'_>) -> Parsed<mtc::SetUp> {
    let flags = data.meaning(mtc::Flags::from_wire)?;
    let source = data.name()?;
    Ok(mtc::SetUp { flags, source })
}

fn vitc(data: &mut Data<'_>) -> Parsed<VitcInsertEnable> {
    let control = data.meaning(|byte| VitcControl::new(byte.get()))?;
    let line = |byte: U7| match byte.get() {
        0x7F => Some(None),
        line => VitcFirstLine::new(line).map(Some),
    };
    let first = data.meaning(line)?;
    let at = data.at;
    let second = data.meaning(|byte| match byte.get() {
        0x7F => Some(None),
        line => VitcSecondLine::new(line).map(Some),
    })?;
    VitcInsertEnable::new(control, first, second).ok_or(Reject::Value(at))
}

fn segment(data: &mut Data<'_>) -> Parsed<Segment> {
    let id = data.u7()?;
    let past = data.at + SEGMENT_BYTES;
    let bytes = SegmentBytes::try_from(data.rest()).map_err(|_| Reject::Value(past))?;
    Ok(Segment::from_id(id, bytes))
}

fn procedure_response(data: &mut Data<'_>) -> Parsed<ProcedureResponse> {
    if data.bytes.first() == Some(&0x7F) {
        data.rest();
        return Ok(ProcedureResponse::Invalid);
    }
    Ok(ProcedureResponse::Procedure {
        procedure: data.value(Slot::new)?,
        commands: data.items(command_item)?,
    })
}

fn event_response(data: &mut Data<'_>) -> Parsed<EventResponse> {
    if data.bytes.first() == Some(&0x7F) {
        data.rest();
        return Ok(EventResponse::Invalid);
    }
    Ok(EventResponse::Event {
        event: data.value(Slot::new)?,
        flags: data.value(event_flags)?,
        trigger_source: trigger_source(data)?,
        time: five(data, position_of)?,
        command: data.one_command()?,
    })
}

fn tracks(data: &mut Data<'_>) -> Parsed<StandardTrackBitmap> {
    let bytes = data.rest();
    StandardTrackBitmap::from_wire(bytes).ok_or(Reject::Value(if bytes.len() > Fragment::MAX {
        Fragment::MAX
    } else {
        // The reserved bit is in the first byte.
        0
    }))
}

/// The data of the counted field `code`, typed; `None` for a code the table does not list.
fn field_data(code: u8, data: &mut Data<'_>) -> Option<Parsed<InformationField>> {
    use InformationField as F;
    Some(match code {
        0x40 => signature(data).map(F::Signature),
        0x41 => single(data, U7::new).map(F::UpdateRate),
        0x42 => data.items(Data::name).map(F::ResponseError),
        0x43 => command_error(data).map(F::CommandError),
        0x44 => single(data, U7::new).map(F::CommandErrorLevel),
        0x45 => single(data, |byte| {
            match crate::mtc::Rate::from_hours_byte(U7::new(byte)?) {
                (rate, 0) => Some(rate),
                _ => None,
            }
        })
        .map(F::TimeStandard),
        0x46 => single(data, TimeCodeSource::new).map(F::SelectedTimeCodeSource),
        0x47 => user_bits(data).map(F::SelectedTimeCodeUserbits),
        0x48 => motion_tally(data).map(F::MotionControlTally),
        0x49 => speed(data).map(F::VelocityTally),
        0x4A => single(data, StopMode::new).map(F::StopMode),
        0x4B => single(data, FastMode::new).map(F::FastMode),
        0x4C => single(data, RecordMode::new).map(F::RecordMode),
        0x4D => single(data, |byte| RecordStatus::from_wire(U7::new(byte)?)).map(F::RecordStatus),
        0x4E => tracks(data).map(F::TrackRecordStatus),
        0x4F => tracks(data).map(F::TrackRecordReady),
        0x50 => single(data, GlobalMonitor::new).map(F::GlobalMonitor),
        0x51 => single(data, RecordMonitor::new).map(F::RecordMonitor),
        0x52 => tracks(data).map(F::TrackSyncMonitor),
        0x53 => tracks(data).map(F::TrackInputMonitor),
        0x54 => single(data, U7::new).map(F::StepLength),
        0x55 => single(data, PlaySpeedReference::new).map(F::PlaySpeedReference),
        0x56 => single(data, U7::new).map(F::FixedSpeed),
        0x57 => single(data, LifterDefeat::new).map(F::LifterDefeat),
        0x58 => single(data, ControlDisable::new).map(F::ControlDisable),
        0x59 => single(data, ResolvedPlayMode::new).map(F::ResolvedPlayMode),
        0x5A => single(data, ChaseMode::new).map(F::ChaseMode),
        0x5B => generator_tally(data).map(F::GeneratorCommandTally),
        0x5C => generator_set_up(data).map(F::GeneratorSetUp),
        0x5D => user_bits(data).map(F::GeneratorUserBits),
        0x5E => mtc_tally(data).map(F::MtcCommandTally),
        0x5F => mtc_set_up(data).map(F::MtcSetUp),
        0x60 => procedure_response(data).map(F::ProcedureResponse),
        0x61 => event_response(data).map(F::EventResponse),
        0x62 => tracks(data).map(F::TrackMute),
        0x63 => vitc(data).map(F::VitcInsertEnable),
        0x64 => segment(data).map(F::ResponseSegment),
        0x65 => data.fragment().map(F::Failure),
        _ => return None,
    })
}

/// One information field, or where it stops reading.
fn field_item(data: &mut Data<'_>) -> Parsed<InformationField> {
    let name = data.name()?;
    let code = name.code().get();
    let base = name.extension() == Extension::Base;
    let other = |data: &mut Data<'_>| {
        Ok(InformationField::Other(OtherField {
            name,
            data: data.fragment()?,
        }))
    };
    let start = data.at;
    // A field of fixed length that this table does not name is kept as its bytes.
    let fixed = |data: &mut Data<'_>, length: usize| {
        let mut bytes = Data::new(data.take(length)?);
        other(&mut bytes)
    };
    match shape(code) {
        Shape::Time5 => match TimeCodeName::new(code).filter(|_| base) {
            Some(field) => {
                five(data, time_code_of).map(|time| InformationField::TimeCode(field, time))
            }
            None => fixed(data, 5),
        },
        Shape::Time2 => match code
            .checked_sub(0x20)
            .and_then(TimeCodeName::new)
            .filter(|_| base)
        {
            Some(field) => {
                short_time_code(data).map(|time| InformationField::ShortTimeCode(field, time))
            }
            None => fixed(data, 2),
        },
        Shape::Counted => {
            let count = data.u7().map_err(|_| Reject::FieldCount(start))?;
            let bytes = data
                .take(usize::from(count.get()))
                .map_err(|_| Reject::FieldCount(start))?;
            let mut inner = Data::new(bytes);
            let typed = if base {
                field_data(code, &mut inner)
            } else {
                None
            };
            typed
                .unwrap_or_else(|| other(&mut inner))
                .map_err(|reject| reject.within(start + 1, start))
        }
        Shape::None if base && code == 0x7C => Ok(InformationField::Wait),
        Shape::None if base && code == 0x7F => Ok(InformationField::Resume),
        Shape::None => other(&mut Data::new(&[])),
    }
}

/// The fields of a WRITE: those of a response, but for the rate bits a device ignores
/// ([`ignore_rate`]).
fn written_fields(data: &mut Data<'_>) -> Parsed<Sequence<InformationField>> {
    let start = data.at;
    let written = data.bytes.get(start..).unwrap_or_default();
    let mut buffer = [0; MAX_DATA];
    let Some(fields) = buffer.get_mut(..written.len()) else {
        // Too long for any list: refused as one.
        return data.items(field_item);
    };
    fields.copy_from_slice(written);
    let mut at = 0;
    while let Some(field) = fields.get_mut(at..).filter(|field| !field.is_empty()) {
        if let Some(&name) = field.first()
            && read_only(name)
        {
            return Err(Reject::ReadOnly(start + at));
        }
        ignore_bits(field);
        ignore_rate(field);
        let mut item = Data::new(field);
        field_item(&mut item).map_err(|reject| reject.after(start + at))?;
        at += item.at;
    }
    data.rest();
    Bytes::from_wire(fields)
        .map(Sequence::from_bytes)
        .map_err(|_| Reject::Value(start + MAX_DATA))
}

/// Whether the field `code` of the base set is read only or has no access, so no WRITE loads
/// it (RP-013 pp.44 to 74).
const fn read_only(code: u8) -> bool {
    matches!(
        code,
        0x02 | 0x04 | 0x05 | 0x07 | 0x21..=0x2F | 0x40 | 0x42 | 0x43 | 0x47..=0x49 | 0x4D | 0x4E
            | 0x5B | 0x5E | 0x60..=0x61 | 0x64..=0x65 | 0x7C | 0x7F
    )
}

/// The flags of WRITE data that a device ignores (RP-013 Appendix B), cleared. The number of the
/// time code, and its `tt`, are left as they are.
fn ignore_bits(field: &mut [u8]) {
    let [name, _hr, mn, sc, fr, last, ..] = field else {
        return;
    };
    // A byte with its top bit set is left for the field's own reading to refuse.
    if (*mn | *sc | *fr | *last) > 0x7F {
        return;
    }
    const COLOR: u8 = 0x40;
    const BLANK: u8 = 0x40;
    const SIGN: u8 = 0x40;
    const STATUS: u8 = 0x20;
    match TimeCodeName::new(*name) {
        // SELECTED and GENERATOR TIME CODE ignore every flag and the last byte.
        Some(TimeCodeName::SelectedTimeCode | TimeCodeName::GeneratorTimeCode) => {
            *mn &= !COLOR;
            *sc &= !BLANK;
            *fr = *fr & !SIGN | STATUS;
            *last = 0;
        }
        // REQUESTED OFFSET and GP0-GP7 load the last byte as subframes, or 00 for status.
        Some(name) if name == TimeCodeName::RequestedOffset || name.get() >= 0x08 => {
            if name == TimeCodeName::RequestedOffset {
                *mn &= !COLOR;
            }
            *sc &= !BLANK;
            if *fr & STATUS != 0 {
                *fr &= !STATUS;
                *last = 0;
            }
        }
        _ => {}
    }
}

/// RP-013 Appendix B: a device ignores `tt` in WRITE data for SELECTED TIME CODE, once time
/// code has been read, and for REQUESTED OFFSET, which stays non-drop at drop frame. Where the
/// `field` is one of those and its number does not exist at the rate its bits name, the bits are
/// set to 30 frames non-drop, which has every number.
fn ignore_rate(field: &mut [u8]) {
    let [name, hr, mn, sc, fr, ..] = field else {
        return;
    };
    let ignored = matches!(
        TimeCodeName::new(*name),
        Some(TimeCodeName::SelectedTimeCode | TimeCodeName::RequestedOffset)
    );
    // A byte with its top bit set is left for the field's own reading to refuse.
    let Some(head) = super::data_bytes([*hr, *mn, *sc, *fr]).filter(|_| ignored) else {
        return;
    };
    let (rate, labels) = labels_of(head);
    if crate::mtc::TimeCode::new(rate, labels).is_none() {
        *hr = crate::mtc::Rate::Fps30.hours_byte(labels.hours).get();
    }
}

/// One information field.
pub(crate) fn info_field(input: &mut &[u8]) -> ReadResult<InformationField> {
    Ok(front(input, field_item)?)
}

// --- commands ---

fn locate(data: &mut Data<'_>) -> Parsed<Locate> {
    let target = data.value(|sub| (sub <= 1).then_some(sub == 1))?;
    let locate = if target {
        Locate::Target(five(data, position_of)?)
    } else {
        Locate::Field(data.name()?)
    };
    Ok(locate)
}

fn update(data: &mut Data<'_>) -> Parsed<Update> {
    let end = data.value(|sub| (sub <= 1).then_some(sub == 1))?;
    let names = data.items(Data::name)?;
    Ok(if end {
        Update::End(names)
    } else {
        Update::Begin(names)
    })
}

/// The time code an EVENT is triggered against (RP-013 p.36).
fn trigger_source(data: &mut Data<'_>) -> Parsed<TriggerSource> {
    let at = data.at;
    let name = data.name()?;
    TriggerSource::of(name).ok_or(Reject::Trigger(at))
}

/// The register that holds an EVENT's trigger time (RP-013 p.36).
fn register(data: &mut Data<'_>) -> Parsed<Register> {
    let at = data.at;
    let name = data.name()?;
    Register::of(name).ok_or(Reject::Unsupported(at))
}

/// The sub-command of PROCEDURE and EVENT, `0` to `3`.
fn sub_command(data: &mut Data<'_>) -> Parsed<u8> {
    data.value(|sub| (sub <= 3).then_some(sub))
}

fn procedure(data: &mut Data<'_>) -> Parsed<Procedure> {
    let procedure = match sub_command(data)? {
        0 => Procedure::Assemble {
            procedure: data.value(Slot::new)?,
            commands: data.items(command_item)?,
        },
        1 => Procedure::Delete(data.value(selection)?),
        2 => Procedure::Set(data.value(selection)?),
        _ => Procedure::Execute(data.value(Slot::new)?),
    };
    Ok(procedure)
}

fn event(data: &mut Data<'_>) -> Parsed<Event> {
    let event = match sub_command(data)? {
        0 => Event::Define {
            event: data.value(Slot::new)?,
            flags: data.value(event_flags)?,
            trigger_source: trigger_source(data)?,
            time: register(data)?,
            command: data.one_command()?,
        },
        1 => Event::Delete(data.value(selection)?),
        2 => Event::Set(data.value(selection)?),
        _ => Event::Test(data.value(Slot::new)?),
    };
    Ok(event)
}

fn recipient_item(data: &mut Data<'_>) -> Parsed<Recipient> {
    Ok(Recipient::from(data.u7()?))
}

fn group(data: &mut Data<'_>) -> Parsed<Group> {
    let disassign = data.value(|sub| (sub <= 1).then_some(sub == 1))?;
    Ok(if disassign {
        Group::Disassign {
            group: recipient_item(data)?,
            devices: data.items(recipient_item)?,
        }
    } else {
        Group::Assign {
            group: data.value(DeviceId::new)?,
            devices: data.items(recipient_item)?,
        }
    })
}

fn masked_write(data: &mut Data<'_>) -> Parsed<MaskedWrite> {
    let at = data.at;
    let field = data.name()?;
    // Only a track bitmap begins right after its count (RP-013 p.26).
    match (field.extension(), field.code().get()) {
        (Extension::Base, 0x4F | 0x52 | 0x53 | 0x62) => {}
        (Extension::Base, code) if read_only(code) => return Err(Reject::ReadOnly(at)),
        _ => return Err(Reject::Unsupported(at)),
    }
    let write = MaskedWrite {
        field,
        byte: data.u7()?,
        mask: data.u7()?,
        data: data.u7()?,
    };
    Ok(write)
}

fn arithmetic(data: &mut Data<'_>) -> Parsed<Arithmetic> {
    let arithmetic = Arithmetic {
        destination: data.name()?,
        first: data.name()?,
        second: data.name()?,
    };
    Ok(arithmetic)
}

/// The data of the counted command `code`; `None` for a code the table does not list.
fn counted_command(code: u8, data: &mut Data<'_>) -> Option<Parsed<Command>> {
    use Command as C;
    Some(match code {
        0x40 => written_fields(data).map(C::Write),
        0x41 => masked_write(data).map(C::MaskedWrite),
        0x42 => data.items(Data::name).map(C::Read),
        0x43 => update(data).map(C::Update),
        0x44 => locate(data).map(C::Locate),
        0x45 => speed(data).map(C::VariablePlay),
        0x46 => speed(data).map(C::Search),
        0x47 => speed(data).map(C::Shuttle),
        0x48 => single(data, |byte| Some(Step::from_wire(U7::new(byte)?))).map(C::Step),
        0x49 => single(data, |id| match id {
            0x7F => Some(SystemMaster::Nobody),
            id => DeviceId::new(id).map(SystemMaster::Device),
        })
        .map(C::AssignSystemMaster),
        0x4A => single(data, generator::Action::new).map(C::GeneratorCommand),
        0x4B => single(data, mtc::Action::new).map(C::MidiTimeCodeCommand),
        0x4C => data
            .name()
            .and_then(|destination| {
                let source = data.name()?;
                Ok(Move {
                    destination,
                    source,
                })
            })
            .map(C::Move),
        0x4D => arithmetic(data).map(C::Add),
        0x4E => arithmetic(data).map(C::Subtract),
        0x4F => data.name().map(C::DropFrameAdjust),
        0x50 => procedure(data).map(C::Procedure),
        0x51 => event(data).map(C::Event),
        0x52 => group(data).map(C::Group),
        0x53 => segment(data).map(C::CommandSegment),
        0x54 => speed(data).map(C::DeferredVariablePlay),
        0x55 => speed(data).map(C::RecordStrobeVariable),
        _ => return None,
    })
}

fn unit_command(code: u8) -> Option<Command> {
    Some(match code {
        0x01 => Command::Stop,
        0x02 => Command::Play,
        0x03 => Command::DeferredPlay,
        0x04 => Command::FastForward,
        0x05 => Command::Rewind,
        0x06 => Command::RecordStrobe,
        0x07 => Command::RecordExit,
        0x08 => Command::RecordPause,
        0x09 => Command::Pause,
        0x0A => Command::Eject,
        0x0B => Command::Chase,
        0x0C => Command::CommandErrorReset,
        0x0D => Command::MmcReset,
        0x7C => Command::Wait,
        0x7F => Command::Resume,
        _ => return None,
    })
}

/// One command, or where it stops reading: the offset is from the command's first byte.
fn command_item(data: &mut Data<'_>) -> Parsed<Command> {
    let name = data.name()?;
    let code = name.code().get();
    let base = name.extension() == Extension::Base;
    let reserved = |data: &mut Data<'_>| {
        Ok(Command::Reserved(ReservedCommand {
            name: CommandName::from_name(name),
            data: data.fragment()?,
        }))
    };
    if !is_counted(code) {
        return match unit_command(code).filter(|_| base) {
            Some(command) => Ok(command),
            None => reserved(&mut Data::new(&[])),
        };
    }
    let count_at = data.at;
    let count = data.u7()?;
    let mut inner = Data::new(data.take(usize::from(count.get()))?);
    let typed = if base {
        counted_command(code, &mut inner)
    } else {
        None
    };
    typed
        .unwrap_or_else(|| reserved(&mut inner))
        .map_err(|reject| reject.within(count_at + 1, count_at))
}

/// The command that is the whole of `bytes`, or where it stops reading.
pub(super) fn command_at(bytes: &[u8]) -> Result<Command, Reject> {
    command_item(&mut Data::new(bytes))
}

/// One command.
pub(crate) fn command(input: &mut &[u8]) -> ReadResult<Command> {
    Ok(front(input, command_item)?)
}

/// The items after a message's sub-ID: one or more, in at most [`MAX_DATA`] bytes.
fn message<T: super::sealed::Sealed>(rest: &[u8]) -> ReadResult<Sequence<T>> {
    match rest.len() {
        0 => Err(MalformedError::Truncated),
        1..=MAX_DATA => whole(rest),
        _ => bad(),
    }
}

/// The bytes after `06`: one or more commands, as a list when every one is error free, and
/// otherwise as the string that says which are not (RP-013 pp.6 and 52).
pub(crate) fn commands(rest: &[u8]) -> ReadResult<Result<Sequence<Command>, CommandString>> {
    if rest.is_empty() {
        return Err(MalformedError::Truncated);
    }
    if rest.len() > MAX_DATA {
        return Ok(Err(CommandString::overflow()));
    }
    let bytes = Bytes::from_wire(rest).map_err(|_| MalformedError::Field)?;
    Ok(if Commands::over(rest).all(|command| command.is_ok()) {
        Ok(Sequence::from_bytes(bytes))
    } else {
        Err(CommandString::new(bytes))
    })
}

/// The bytes after `07`: one or more information fields, none of them holding a value that only
/// a WRITE may.
pub(crate) fn fields(rest: &[u8]) -> ReadResult<Sequence<InformationField>> {
    let fields: Sequence<InformationField> = message(rest)?;
    if fields.iter().any(|field| field.is_write_only()) {
        return bad();
    }
    Ok(fields)
}
