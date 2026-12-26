//! The Machine Control encoder: every command and information field as the bytes
//! the grammar in `read` takes back.

use super::command::{
    Arithmetic, Command, Event, Group, Locate, MaskedWrite, Move, Procedure, SystemMaster, Update,
};
use super::field::*;
use super::values::{
    Extension, InformationFieldName, Position, Selection, Slot, StandardShortTimeCode,
    StandardTimeCode, UserBits,
};
use super::{Bytes, BytesError};
use crate::device_id::Recipient;
use tutti_midi1::U7;

type Out<'a> = &'a mut Bytes;
type Done = Result<(), BytesError>;

pub(crate) fn name(name: InformationFieldName, out: Out<'_>) -> Done {
    match name.extension() {
        Extension::Base => {}
        Extension::First => out.push(0)?,
        Extension::Second => out.extend(&[0, 0])?,
    }
    out.push(name.code().get())
}

pub(crate) fn recipient(destination: Recipient, out: Out<'_>) -> Done {
    out.push(match destination {
        Recipient::AllCall => 0x7F,
        Recipient::Device(device) => device.get(),
    })
}

/// `code`, a count and what `body` writes.
fn counted(code: u8, out: Out<'_>, body: impl FnOnce(Out<'_>) -> Done) -> Done {
    let mut inner = Bytes::EMPTY;
    body(&mut inner)?;
    out.push(code)?;
    out.push(inner.len())?;
    out.extend_seven(inner.as_slice())
}

fn time_code(code: StandardTimeCode, out: Out<'_>) -> Done {
    out.extend(&code.to_wire().map(U7::get))
}

fn position(position: Position, out: Out<'_>) -> Done {
    time_code(position.into(), out)
}

fn short_time_code(code: StandardShortTimeCode, out: Out<'_>) -> Done {
    out.extend(&code.wire().map(U7::get))
}

fn user_bits(bits: UserBits, out: Out<'_>) -> Done {
    for group in bits.groups {
        out.push(group.get())?;
    }
    out.push(bits.flags.wire().get())
}

fn selection(selection: Selection) -> u8 {
    match selection {
        Selection::One(slot) => slot.get(),
        Selection::All => 0x7F,
    }
}

fn slot(slot: Slot) -> u8 {
    slot.get()
}

fn event_flags(flags: EventFlags) -> u8 {
    flags.wire().get()
}

fn names(names: &super::Sequence<InformationFieldName>, out: Out<'_>) -> Done {
    out.extend_seven(names.as_slice())
}

fn motion_tally(t: MotionControlTally, out: Out<'_>) -> Done {
    out.push(t.state.get())?;
    out.push(t.process.get())?;
    out.push(t.status().get())
}

fn command_error(e: ErrorReport, out: Out<'_>) -> Done {
    let f = e.flags;
    out.push(f.wire().get())?;
    out.push(e.level.get())?;
    match e.error {
        ErrorCode::Kind(kind) => out.push(kind.get())?,
        ErrorCode::Extended(code) => name(code, out)?,
    }
    match e.command {
        None => out.push(0),
        Some(c) => {
            out.push(c.command.len() + 1)?;
            out.push(c.offset.get())?;
            out.extend_seven(c.command.as_slice())
        }
    }
}

/// One information field.
pub(crate) fn info_field(field: &InformationField, out: Out<'_>) -> Done {
    let one = |code: u8, out: Out<'_>, byte: u8| counted(code, out, |b| b.push(byte));
    let tracks = |code: u8, out: Out<'_>, t: &super::values::StandardTrackBitmap| {
        counted(code, out, |b| b.extend_seven(t.as_slice()))
    };
    match *field {
        InformationField::TimeCode(which, code) => {
            out.push(which.get())?;
            time_code(code, out)
        }
        InformationField::ShortTimeCode(which, code) => {
            out.push(which.get() + 0x20)?;
            short_time_code(code, out)
        }
        InformationField::Signature(s) => counted(0x40, out, |b| {
            b.extend(&[s.major.get(), s.minor.get(), 0, 0])?;
            b.push(s.commands.len())?;
            b.extend_seven(s.commands.as_slice())?;
            b.push(s.fields.len())?;
            b.extend_seven(s.fields.as_slice())
        }),
        InformationField::UpdateRate(v) => one(0x41, out, v.get()),
        InformationField::ResponseError(n) => counted(0x42, out, |b| names(&n, b)),
        InformationField::CommandError(e) => counted(0x43, out, |b| command_error(e, b)),
        InformationField::CommandErrorLevel(v) => one(0x44, out, v.get()),
        InformationField::TimeStandard(t) => one(0x45, out, t.hours_byte(0).get()),
        InformationField::SelectedTimeCodeSource(v) => one(0x46, out, v.get()),
        InformationField::SelectedTimeCodeUserbits(u) => counted(0x47, out, |b| user_bits(u, b)),
        InformationField::MotionControlTally(t) => counted(0x48, out, |b| motion_tally(t, b)),
        InformationField::VelocityTally(s) => {
            counted(0x49, out, |b| b.extend(&s.wire().map(U7::get)))
        }
        InformationField::StopMode(v) => one(0x4A, out, v.get()),
        InformationField::FastMode(v) => one(0x4B, out, v.get()),
        InformationField::RecordMode(v) => one(0x4C, out, v.get()),
        InformationField::RecordStatus(s) => one(0x4D, out, s.wire().get()),
        InformationField::TrackRecordStatus(t) => tracks(0x4E, out, &t),
        InformationField::TrackRecordReady(t) => tracks(0x4F, out, &t),
        InformationField::GlobalMonitor(v) => one(0x50, out, v.get()),
        InformationField::RecordMonitor(v) => one(0x51, out, v.get()),
        InformationField::TrackSyncMonitor(t) => tracks(0x52, out, &t),
        InformationField::TrackInputMonitor(t) => tracks(0x53, out, &t),
        InformationField::StepLength(v) => one(0x54, out, v.get()),
        InformationField::PlaySpeedReference(v) => one(0x55, out, v.get()),
        InformationField::FixedSpeed(v) => one(0x56, out, v.get()),
        InformationField::LifterDefeat(v) => one(0x57, out, v.get()),
        InformationField::ControlDisable(v) => one(0x58, out, v.get()),
        InformationField::ResolvedPlayMode(v) => one(0x59, out, v.get()),
        InformationField::ChaseMode(v) => one(0x5A, out, v.get()),
        InformationField::GeneratorCommandTally(t) => counted(0x5B, out, |b| {
            b.push(t.command.get())?;
            b.push(t.status().get())
        }),
        InformationField::GeneratorSetUp(s) => counted(0x5C, out, |b| {
            b.push(s.reference().get())?;
            name(s.source, b)?;
            b.push(s.mode.get())
        }),
        InformationField::GeneratorUserBits(u) => counted(0x5D, out, |b| user_bits(u, b)),
        InformationField::MtcCommandTally(t) => counted(0x5E, out, |b| {
            b.push(t.command.get())?;
            b.push(t.success.get())
        }),
        InformationField::MtcSetUp(s) => counted(0x5F, out, |b| {
            let f = s.flags;
            b.push(f.wire().get())?;
            name(s.source, b)
        }),
        InformationField::ProcedureResponse(p) => counted(0x60, out, |b| match p {
            ProcedureResponse::Invalid => b.push(0x7F),
            ProcedureResponse::Procedure {
                procedure,
                commands,
            } => {
                b.push(slot(procedure))?;
                b.extend_seven(commands.as_slice())
            }
        }),
        InformationField::EventResponse(e) => counted(0x61, out, |b| match e {
            EventResponse::Invalid => b.push(0x7F),
            EventResponse::Event {
                event,
                flags,
                trigger_source,
                time,
                command,
            } => {
                b.push(slot(event))?;
                b.push(event_flags(flags))?;
                name(trigger_source.into(), b)?;
                position(time, b)?;
                b.extend_seven(command.as_slice())
            }
        }),
        InformationField::TrackMute(t) => tracks(0x62, out, &t),
        InformationField::VitcInsertEnable(v) => counted(0x63, out, |b| {
            let first = v.first_line().map_or(0x7F, VitcFirstLine::get);
            let second = v.second_line().map_or(0x7F, VitcSecondLine::get);
            b.extend(&[v.control().get(), first, second])
        }),
        InformationField::ResponseSegment(s) => counted(0x64, out, |b| segment(s, b)),
        InformationField::Failure(text) => counted(0x65, out, |b| b.extend_seven(text.as_slice())),
        InformationField::Wait => out.push(0x7C),
        InformationField::Resume => out.push(0x7F),
        InformationField::Other(other) => {
            name(other.name, out)?;
            if (0x40..=0x77).contains(&other.name.code().get()) {
                out.push(other.data.len())?;
            }
            out.extend_seven(other.data.as_slice())
        }
    }
}

fn segment(s: Segment, out: Out<'_>) -> Done {
    out.push(s.id().get())?;
    out.extend_seven(s.bytes().as_slice())
}

fn speed(code: u8, s: super::values::Speed, out: Out<'_>) -> Done {
    counted(code, out, |b| b.extend(&s.wire().map(U7::get)))
}

/// One command.
pub(crate) fn command(command: &Command, out: Out<'_>) -> Done {
    let unit = |code: u8, out: Out<'_>| out.push(code);
    match *command {
        Command::Stop => unit(0x01, out),
        Command::Play => unit(0x02, out),
        Command::DeferredPlay => unit(0x03, out),
        Command::FastForward => unit(0x04, out),
        Command::Rewind => unit(0x05, out),
        Command::RecordStrobe => unit(0x06, out),
        Command::RecordExit => unit(0x07, out),
        Command::RecordPause => unit(0x08, out),
        Command::Pause => unit(0x09, out),
        Command::Eject => unit(0x0A, out),
        Command::Chase => unit(0x0B, out),
        Command::CommandErrorReset => unit(0x0C, out),
        Command::MmcReset => unit(0x0D, out),
        Command::Write(fields) => counted(0x40, out, |b| b.extend_seven(fields.as_slice())),
        Command::MaskedWrite(MaskedWrite {
            field,
            byte,
            mask,
            data,
        }) => counted(0x41, out, |b| {
            name(field, b)?;
            b.extend(&[byte.get(), mask.get(), data.get()])
        }),
        Command::Read(n) => counted(0x42, out, |b| names(&n, b)),
        Command::Update(Update::Begin(n)) => counted(0x43, out, |b| {
            b.push(0)?;
            names(&n, b)
        }),
        Command::Update(Update::End(n)) => counted(0x43, out, |b| {
            b.push(1)?;
            names(&n, b)
        }),
        Command::Locate(Locate::Field(field)) => counted(0x44, out, |b| {
            b.push(0)?;
            name(field, b)
        }),
        Command::Locate(Locate::Target(target)) => counted(0x44, out, |b| {
            b.push(1)?;
            position(target, b)
        }),
        Command::VariablePlay(s) => speed(0x45, s, out),
        Command::Search(s) => speed(0x46, s, out),
        Command::Shuttle(s) => speed(0x47, s, out),
        Command::Step(step) => counted(0x48, out, |b| b.push(step.wire().get())),
        Command::AssignSystemMaster(master) => counted(0x49, out, |b| {
            b.push(match master {
                SystemMaster::Nobody => 0x7F,
                SystemMaster::Device(device) => device.get(),
            })
        }),
        Command::GeneratorCommand(a) => counted(0x4A, out, |b| b.push(a.get())),
        Command::MidiTimeCodeCommand(a) => counted(0x4B, out, |b| b.push(a.get())),
        Command::Move(Move {
            destination,
            source,
        }) => counted(0x4C, out, |b| {
            name(destination, b)?;
            name(source, b)
        }),
        Command::Add(a) => arithmetic(0x4D, a, out),
        Command::Subtract(a) => arithmetic(0x4E, a, out),
        Command::DropFrameAdjust(field) => counted(0x4F, out, |b| name(field, b)),
        Command::Procedure(p) => counted(0x50, out, |b| match p {
            Procedure::Assemble {
                procedure,
                commands,
            } => {
                b.extend(&[0, slot(procedure)])?;
                b.extend_seven(commands.as_slice())
            }
            Procedure::Delete(s) => b.extend(&[1, selection(s)]),
            Procedure::Set(s) => b.extend(&[2, selection(s)]),
            Procedure::Execute(s) => b.extend(&[3, slot(s)]),
        }),
        Command::Event(e) => counted(0x51, out, |b| match e {
            Event::Define {
                event,
                flags,
                trigger_source,
                time,
                command,
            } => {
                b.extend(&[0, slot(event), event_flags(flags)])?;
                name(trigger_source.into(), b)?;
                name(time.into(), b)?;
                b.extend_seven(command.as_slice())
            }
            Event::Delete(s) => b.extend(&[1, selection(s)]),
            Event::Set(s) => b.extend(&[2, selection(s)]),
            Event::Test(s) => b.extend(&[3, slot(s)]),
        }),
        Command::Group(g) => counted(0x52, out, |b| match g {
            Group::Assign { group, devices } => {
                b.extend(&[0, group.get()])?;
                b.extend_seven(devices.as_slice())
            }
            Group::DisAssign { group, devices } => {
                b.push(1)?;
                recipient(group, b)?;
                b.extend_seven(devices.as_slice())
            }
        }),
        Command::CommandSegment(s) => counted(0x53, out, |b| segment(s, b)),
        Command::DeferredVariablePlay(s) => speed(0x54, s, out),
        Command::RecordStrobeVariable(s) => speed(0x55, s, out),
        Command::Wait => unit(0x7C, out),
        Command::Resume => unit(0x7F, out),
        Command::Reserved(r) => {
            name(r.name, out)?;
            if let 0x40..=0x77 = r.name.code().get() {
                out.push(r.data.len())?;
            }
            out.extend_seven(r.data.as_slice())
        }
    }
}

fn arithmetic(code: u8, a: Arithmetic, out: Out<'_>) -> Done {
    counted(code, out, |b| {
        name(a.destination, b)?;
        name(a.first, b)?;
        name(a.second, b)
    })
}
