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
use super::values::{
    Extension, Fragment, InformationFieldName, Position, SegmentBytes, Selection, Slot, Speed,
    StandardShortTimeCode, StandardTimeCode, StandardTrackBitmap, Step, UserBitFlags, UserBits,
};
use super::{Bytes, MAX_DATA, Sequence};
use crate::device_id::{DeviceId, Recipient};
pub(crate) use crate::read::ReadResult;
use crate::read::{byte, field, take, u7};
use crate::universal::MalformedError;

fn bad<T>() -> ReadResult<T> {
    Err(MalformedError::Field)
}

/// A name of one to three bytes (RP-013 p.5).
pub(crate) fn name(input: &mut &[u8]) -> ReadResult<InformationFieldName> {
    for extension in [Extension::Base, Extension::First, Extension::Second] {
        let byte = u7(input)?;
        if let Some(name) = InformationFieldName::new(extension, byte) {
            return Ok(name);
        }
    }
    bad()
}

pub(crate) fn recipient(input: &mut &[u8]) -> ReadResult<Recipient> {
    Ok(Recipient::from(u7(input)?))
}

/// A slice parsed whole: `parser` must use every byte.
fn within<'a, T>(
    bytes: &'a [u8],
    mut parser: impl FnMut(&mut &'a [u8]) -> ReadResult<T>,
) -> Option<T> {
    let mut rest = bytes;
    let value = parser(&mut rest).ok()?;
    rest.is_empty().then_some(value)
}

/// The data bytes of one message, `count` and then that many.
fn counted<'a>(input: &mut &'a [u8]) -> ReadResult<&'a [u8]> {
    let count = u7(input)?;
    take(input, usize::from(count.get()))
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

/// A sequence inside a command's or field's data. The data is all there, so an item it ends
/// inside is a wrong field of the command or field, not a message cut short.
pub(crate) fn sequence<T: super::sealed::Sealed>(bytes: &[u8]) -> Option<Sequence<T>> {
    whole(bytes).ok()
}

fn fragment(bytes: &[u8]) -> Option<Fragment> {
    Fragment::try_from(bytes).ok()
}

// --- time code, speed, user bits ---

fn time_code_bytes(bytes: &[u8]) -> Option<StandardTimeCode> {
    StandardTimeCode::from_wire(super::data_bytes(*<&[u8; 5]>::try_from(bytes).ok()?)?)
}

fn position(input: &mut &[u8]) -> ReadResult<Position> {
    let bytes = take(input, 5)?;
    time_code_bytes(bytes)
        .and_then(|code| Position::try_from(code).ok())
        .map_or_else(bad, Ok)
}

fn short_time_code(bytes: &[u8]) -> Option<StandardShortTimeCode> {
    let [fr, last] = super::data_bytes(*<&[u8; 2]>::try_from(bytes).ok()?)?;
    StandardShortTimeCode::from_wire(fr, last)
}

fn speed(bytes: &[u8]) -> Option<Speed> {
    Some(Speed::from_wire(super::data_bytes(
        *<&[u8; 3]>::try_from(bytes).ok()?,
    )?))
}

fn user_bits(bytes: &[u8]) -> Option<UserBits> {
    let [a, b, c, d, e, f, g, h, flags] = *bytes else {
        return None;
    };
    let nibble = |n: u8| U4::new(n);
    Some(UserBits {
        groups: [
            nibble(a)?,
            nibble(b)?,
            nibble(c)?,
            nibble(d)?,
            nibble(e)?,
            nibble(f)?,
            nibble(g)?,
            nibble(h)?,
        ],
        flags: UserBitFlags::from_wire(U7::new(flags)?)?,
    })
}

fn single_byte<T>(bytes: &[u8], from_wire: fn(u8) -> Option<T>) -> Option<T> {
    match *bytes {
        [byte] => from_wire(byte),
        _ => None,
    }
}

fn one_u7(bytes: &[u8]) -> Option<U7> {
    match *bytes {
        [byte] => U7::new(byte),
        _ => None,
    }
}

fn slot(byte: u8) -> Option<Slot> {
    Slot::new(byte)
}

fn selection(byte: u8) -> Option<Selection> {
    if byte == 0x7F {
        Some(Selection::All)
    } else {
        slot(byte).map(Selection::One)
    }
}

fn event_flags(byte: u8) -> Option<EventFlags> {
    EventFlags::from_wire(U7::new(byte)?)
}

// --- information fields ---

fn signature(d: &[u8]) -> Option<Signature> {
    let [major, minor, 0, 0, rest @ ..] = d else {
        return None;
    };
    let (&n1, rest) = rest.split_first()?;
    let (commands, rest) = rest.split_at_checked(usize::from(n1))?;
    let (&n2, rest) = rest.split_first()?;
    (rest.len() == usize::from(n2)).then_some(())?;
    Some(Signature {
        major: U7::new(*major)?,
        minor: U7::new(*minor)?,
        commands: SupportBitmap::try_from(commands).ok()?,
        fields: SupportBitmap::try_from(rest).ok()?,
    })
}

/// A data byte that `from` gives a meaning.
fn field_u7<T>(input: &mut &[u8], from: fn(U7) -> Option<T>) -> ReadResult<T> {
    from(u7(input)?).ok_or(MalformedError::Field)
}

fn command_error(d: &[u8]) -> Option<ErrorReport> {
    within(d, |input: &mut &[u8]| {
        let flags = field_u7(input, ErrorFlags::from_wire)?;
        let level = u7(input)?;
        let error = match name(input)? {
            code if code.extension() != Extension::Base => ErrorCode::Extended(code),
            code => match ErrorKind::new(code.code().get()) {
                Some(kind) => ErrorCode::Kind(kind),
                None => return bad(),
            },
        };
        let count = u7(input)?.get();
        let command = if count == 0 {
            None
        } else {
            let offset = u7(input)?;
            let rest = take(input, usize::from(count) - 1)?;
            Some(ErrorCommand {
                offset,
                command: fragment(rest).map_or_else(bad, Ok)?,
            })
        };
        Ok(ErrorReport {
            flags,
            level,
            error,
            command,
        })
    })
}

fn motion_tally(d: &[u8]) -> Option<MotionControlTally> {
    let [state, process, status] = *d else {
        return None;
    };
    let (state_success, process_success) = MotionControlTally::successes(U7::new(status)?)?;
    Some(MotionControlTally {
        state: MotionControlState::new(state)?,
        process: MotionControlProcess::new(process)?,
        state_success,
        process_success,
    })
}

fn record_status(d: &[u8]) -> Option<RecordStatus> {
    let [byte] = *d else {
        return None;
    };
    RecordStatus::from_wire(U7::new(byte)?)
}

fn generator_tally(d: &[u8]) -> Option<generator::Tally> {
    let [command, status] = *d else {
        return None;
    };
    let (frame_sync_lost, source_lost, success) = generator::Tally::flags(U7::new(status)?)?;
    Some(generator::Tally {
        command: generator::Action::new(command)?,
        frame_sync_lost,
        source_lost,
        success,
    })
}

fn mtc_tally(d: &[u8]) -> Option<mtc::Tally> {
    let [command, status] = *d else {
        return None;
    };
    Some(mtc::Tally {
        command: mtc::Action::new(command)?,
        success: CommandSuccess::new(status)?,
    })
}

fn generator_set_up(d: &[u8]) -> Option<generator::SetUp> {
    within(d, |input: &mut &[u8]| {
        let reference = u7(input)?;
        let source = name(input)?;
        let mode = field(input, generator::JamMode::new)?;
        let (run, jam) = generator::SetUp::references(reference).ok_or(MalformedError::Field)?;
        Ok(generator::SetUp {
            run,
            jam,
            source,
            mode,
        })
    })
}

fn mtc_set_up(d: &[u8]) -> Option<mtc::SetUp> {
    within(d, |input: &mut &[u8]| {
        let flags = field_u7(input, mtc::Flags::from_wire)?;
        Ok(mtc::SetUp {
            flags,
            source: name(input)?,
        })
    })
}

fn vitc(d: &[u8]) -> Option<VitcInsertEnable> {
    let [control, first_line, second_line] = *d else {
        return None;
    };
    Some(VitcInsertEnable {
        control: U7::new(control)?,
        first_line: U7::new(first_line)?,
        second_line: U7::new(second_line)?,
    })
}

fn segment(d: &[u8]) -> Option<Segment> {
    let (&id, rest) = d.split_first()?;
    Some(Segment::from_id(
        U7::new(id)?,
        SegmentBytes::try_from(rest).ok()?,
    ))
}

fn procedure_response(d: &[u8]) -> Option<ProcedureResponse> {
    if *d == [0x7F] {
        return Some(ProcedureResponse::Invalid);
    }
    let (&first, rest) = d.split_first()?;
    Some(ProcedureResponse::Procedure {
        procedure: slot(first)?,
        commands: sequence(rest)?,
    })
}

fn one_command(commands: Sequence<Command>) -> Option<Sequence<Command>> {
    let mut items = commands.iter();
    items.next()?;
    items.next().is_none().then_some(commands)
}

fn event_response(d: &[u8]) -> Option<EventResponse> {
    if *d == [0x7F] {
        return Some(EventResponse::Invalid);
    }
    let mut input = d;
    let event = slot(byte(&mut input).ok()?)?;
    let flags = event_flags(byte(&mut input).ok()?)?;
    let trigger_source = name(&mut input).ok()?;
    let time = position(&mut input).ok()?;
    Some(EventResponse::Event {
        event,
        flags,
        trigger_source,
        time,
        command: one_command(sequence(input)?)?,
    })
}

/// The data of the counted field `code`, typed.
fn field_data(code: u8, d: &[u8]) -> Option<InformationField> {
    let tracks = |d: &[u8]| StandardTrackBitmap::from_wire(d);
    Some(match code {
        0x40 => InformationField::Signature(signature(d)?),
        0x41 => InformationField::UpdateRate(one_u7(d)?),
        0x42 => InformationField::ResponseError(sequence(d)?),
        0x43 => InformationField::CommandError(command_error(d)?),
        0x44 => InformationField::CommandErrorLevel(one_u7(d)?),
        0x45 => InformationField::TimeStandard(match *d {
            [byte] => match crate::mtc::Rate::from_hours_byte(U7::new(byte)?) {
                (rate, 0) => rate,
                _ => return None,
            },
            _ => return None,
        }),
        0x46 => InformationField::SelectedTimeCodeSource(single_byte(d, TimeCodeSource::new)?),
        0x47 => InformationField::SelectedTimeCodeUserbits(user_bits(d)?),
        0x48 => InformationField::MotionControlTally(motion_tally(d)?),
        0x49 => InformationField::VelocityTally(speed(d)?),
        0x4A => InformationField::StopMode(single_byte(d, StopMode::new)?),
        0x4B => InformationField::FastMode(single_byte(d, FastMode::new)?),
        0x4C => InformationField::RecordMode(single_byte(d, RecordMode::new)?),
        0x4D => InformationField::RecordStatus(record_status(d)?),
        0x4E => InformationField::TrackRecordStatus(tracks(d)?),
        0x4F => InformationField::TrackRecordReady(tracks(d)?),
        0x50 => InformationField::GlobalMonitor(single_byte(d, GlobalMonitor::new)?),
        0x51 => InformationField::RecordMonitor(single_byte(d, RecordMonitor::new)?),
        0x52 => InformationField::TrackSyncMonitor(tracks(d)?),
        0x53 => InformationField::TrackInputMonitor(tracks(d)?),
        0x54 => InformationField::StepLength(one_u7(d)?),
        0x55 => InformationField::PlaySpeedReference(single_byte(d, PlaySpeedReference::new)?),
        0x56 => InformationField::FixedSpeed(one_u7(d)?),
        0x57 => InformationField::LifterDefeat(single_byte(d, LifterDefeat::new)?),
        0x58 => InformationField::ControlDisable(single_byte(d, ControlDisable::new)?),
        0x59 => InformationField::ResolvedPlayMode(single_byte(d, ResolvedPlayMode::new)?),
        0x5A => InformationField::ChaseMode(single_byte(d, ChaseMode::new)?),
        0x5B => InformationField::GeneratorCommandTally(generator_tally(d)?),
        0x5C => InformationField::GeneratorSetUp(generator_set_up(d)?),
        0x5D => InformationField::GeneratorUserBits(user_bits(d)?),
        0x5E => InformationField::MtcCommandTally(mtc_tally(d)?),
        0x5F => InformationField::MtcSetUp(mtc_set_up(d)?),
        0x60 => InformationField::ProcedureResponse(procedure_response(d)?),
        0x61 => InformationField::EventResponse(event_response(d)?),
        0x62 => InformationField::TrackMute(tracks(d)?),
        0x63 => InformationField::VitcInsertEnable(vitc(d)?),
        0x64 => InformationField::ResponseSegment(segment(d)?),
        0x65 => InformationField::Failure(fragment(d)?),
        _ => return None,
    })
}

/// One information field.
pub(crate) fn info_field(input: &mut &[u8]) -> ReadResult<InformationField> {
    let name = name(input)?;
    let code = name.code().get();
    let base = name.extension() == Extension::Base;
    let other = |data: &[u8]| {
        fragment(data).map_or_else(bad, |data| {
            Ok(InformationField::Other(OtherField { name, data }))
        })
    };
    match shape(code) {
        Shape::Time5 => {
            let bytes = take(input, 5)?;
            match (base, TimeCodeName::new(code), time_code_bytes(bytes)) {
                (true, Some(field), Some(time)) => Ok(InformationField::TimeCode(field, time)),
                (true, None, _) | (false, ..) => other(bytes),
                _ => bad(),
            }
        }
        Shape::Time2 => {
            let bytes = take(input, 2)?;
            match (
                base,
                code.checked_sub(0x20).and_then(TimeCodeName::new),
                short_time_code(bytes),
            ) {
                (true, Some(field), Some(time)) => Ok(InformationField::ShortTimeCode(field, time)),
                (true, None, _) | (false, ..) => other(bytes),
                _ => bad(),
            }
        }
        Shape::Counted => {
            let data = counted(input)?;
            if base {
                if let Some(field) = field_data(code, data) {
                    return Ok(field);
                }
                if (0x40..=0x65).contains(&code) {
                    return bad();
                }
            }
            other(data)
        }
        Shape::None if base && code == 0x7C => Ok(InformationField::Wait),
        Shape::None if base && code == 0x7F => Ok(InformationField::Resume),
        Shape::None => other(&[]),
    }
}

// --- commands ---

fn names_pair(d: &[u8]) -> Option<(InformationFieldName, InformationFieldName)> {
    within(d, |input: &mut &[u8]| Ok((name(input)?, name(input)?)))
}

fn locate(d: &[u8]) -> Option<Locate> {
    match d.split_first()? {
        (0, rest) => within(rest, name).map(Locate::Field),
        (1, rest) => within(rest, position).map(Locate::Target),
        _ => None,
    }
}

fn update(d: &[u8]) -> Option<Update> {
    match d.split_first()? {
        (0, rest) => Some(Update::Begin(sequence(rest)?)),
        (1, rest) => Some(Update::End(sequence(rest)?)),
        _ => None,
    }
}

fn procedure(d: &[u8]) -> Option<Procedure> {
    match d.split_first()? {
        (0, [first, rest @ ..]) => Some(Procedure::Assemble {
            procedure: slot(*first)?,
            commands: sequence(rest)?,
        }),
        (1, [id]) => Some(Procedure::Delete(selection(*id)?)),
        (2, [id]) => Some(Procedure::Set(selection(*id)?)),
        (3, [id]) => Some(Procedure::Execute(slot(*id)?)),
        _ => None,
    }
}

fn event(d: &[u8]) -> Option<Event> {
    match d.split_first()? {
        (0, rest) => {
            let mut input = rest;
            let event = slot(byte(&mut input).ok()?)?;
            let flags = event_flags(byte(&mut input).ok()?)?;
            let trigger_source = name(&mut input).ok()?;
            let time = name(&mut input).ok()?;
            Some(Event::Define {
                event,
                flags,
                trigger_source,
                time,
                command: one_command(sequence(input)?)?,
            })
        }
        (1, [id]) => Some(Event::Delete(selection(*id)?)),
        (2, [id]) => Some(Event::Set(selection(*id)?)),
        (3, [id]) => Some(Event::Test(slot(*id)?)),
        _ => None,
    }
}

fn group(d: &[u8]) -> Option<Group> {
    match d.split_first()? {
        (0, [id, rest @ ..]) => Some(Group::Assign {
            group: DeviceId::new(*id)?,
            devices: sequence(rest)?,
        }),
        (1, [id, rest @ ..]) => Some(Group::DisAssign {
            group: Recipient::from(U7::new(*id)?),
            devices: sequence(rest)?,
        }),
        _ => None,
    }
}

fn masked_write(d: &[u8]) -> Option<MaskedWrite> {
    within(d, |input: &mut &[u8]| {
        Ok(MaskedWrite {
            field: name(input)?,
            byte: u7(input)?,
            mask: u7(input)?,
            data: u7(input)?,
        })
    })
}

fn counted_command(code: u8, d: &[u8]) -> Option<Command> {
    Some(match code {
        0x40 => Command::Write(sequence(d)?),
        0x41 => Command::MaskedWrite(masked_write(d)?),
        0x42 => Command::Read(sequence::<InformationFieldName>(d)?),
        0x43 => Command::Update(update(d)?),
        0x44 => Command::Locate(locate(d)?),
        0x45 => Command::VariablePlay(speed(d)?),
        0x46 => Command::Search(speed(d)?),
        0x47 => Command::Shuttle(speed(d)?),
        0x48 => Command::Step(match *d {
            [byte] => Step::from_wire(U7::new(byte)?),
            _ => return None,
        }),
        0x49 => Command::AssignSystemMaster(match *d {
            [0x7F] => SystemMaster::Nobody,
            [id] => SystemMaster::Device(DeviceId::new(id)?),
            _ => return None,
        }),
        0x4A => Command::GeneratorCommand(single_byte(d, generator::Action::new)?),
        0x4B => Command::MidiTimeCodeCommand(single_byte(d, mtc::Action::new)?),
        0x4C => {
            let (destination, source) = names_pair(d)?;
            Command::Move(Move {
                destination,
                source,
            })
        }
        0x4D | 0x4E => {
            let arithmetic = within(d, |input: &mut &[u8]| {
                Ok(Arithmetic {
                    destination: name(input)?,
                    first: name(input)?,
                    second: name(input)?,
                })
            })?;
            if code == 0x4D {
                Command::Add(arithmetic)
            } else {
                Command::Subtract(arithmetic)
            }
        }
        0x4F => Command::DropFrameAdjust(within(d, name)?),
        0x50 => Command::Procedure(procedure(d)?),
        0x51 => Command::Event(event(d)?),
        0x52 => Command::Group(group(d)?),
        0x53 => Command::CommandSegment(segment(d)?),
        0x54 => Command::DeferredVariablePlay(speed(d)?),
        0x55 => Command::RecordStrobeVariable(speed(d)?),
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

/// One command.
pub(crate) fn command(input: &mut &[u8]) -> ReadResult<Command> {
    let name = name(input)?;
    let code = name.code().get();
    let base = name.extension() == Extension::Base;
    let reserved = |data: &[u8]| {
        fragment(data).map_or_else(bad, |data| {
            Ok(Command::Reserved(ReservedCommand { name, data }))
        })
    };
    if let Shape::Counted = shape(code) {
        let data = counted(input)?;
        if base && (0x40..=0x55).contains(&code) {
            return counted_command(code, data).map_or_else(bad, Ok);
        }
        return reserved(data);
    }
    match unit_command(code).filter(|_| base) {
        Some(command) => Ok(command),
        None => reserved(&[]),
    }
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

/// The bytes after `07`: one or more information fields.
pub(crate) fn fields(rest: &[u8]) -> ReadResult<Sequence<InformationField>> {
    message(rest)
}
