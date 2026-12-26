//! The Machine Control encoder: every command and information field as the bytes
//! the grammar in `read` takes back.

use super::command::{
    Arithmetic, Command, Event, Group, Locate, MaskedWrite, Move, Procedure, SystemMaster, Update,
};
use super::field::*;
use super::names::InformationFieldName;
use super::values::{
    Extension, Position, Selection, Slot, StandardShortTimeCode, StandardTimeCode, UserBits,
};
use super::{Bytes, BytesError};
use crate::device_id::Recipient;
use tutti_midi1::U7;

type Out<'a> = &'a mut Bytes;
type Done = Result<(), BytesError>;

pub(crate) fn name(name: InformationFieldName, out: Out<'_>) -> Done {
    set_and_code(name.extension(), name.code(), out)
}

/// The `00` bytes of the set, then the code.
fn set_and_code(extension: Extension, code: U7, out: Out<'_>) -> Done {
    match extension {
        Extension::Base => {}
        Extension::First => out.push(0)?,
        Extension::Second => out.extend(&[0, 0])?,
    }
    out.push(code.get())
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
    let code = field.name().code().get();
    let one = |out: Out<'_>, byte: u8| counted(code, out, |b| b.push(byte));
    let tracks = |out: Out<'_>, t: &super::values::StandardTrackBitmap| {
        counted(code, out, |b| b.extend_seven(t.as_slice()))
    };
    match *field {
        InformationField::TimeCode(_, time) => {
            out.push(code)?;
            time_code(time, out)
        }
        InformationField::ShortTimeCode(_, time) => {
            out.push(code)?;
            short_time_code(time, out)
        }
        InformationField::Signature(s) => counted(code, out, |b| {
            b.extend(&[s.major.get(), s.minor.get(), 0, 0])?;
            b.push(s.commands.len())?;
            b.extend_seven(s.commands.as_slice())?;
            b.push(s.fields.len())?;
            b.extend_seven(s.fields.as_slice())
        }),
        InformationField::UpdateRate(v) => one(out, v.get()),
        InformationField::ResponseError(n) => counted(code, out, |b| names(&n, b)),
        InformationField::CommandError(e) => counted(code, out, |b| command_error(e, b)),
        InformationField::CommandErrorLevel(v) => one(out, v.get()),
        InformationField::TimeStandard(t) => one(out, t.hours_byte(0).get()),
        InformationField::SelectedTimeCodeSource(v) => one(out, v.get()),
        InformationField::SelectedTimeCodeUserbits(u) => counted(code, out, |b| user_bits(u, b)),
        InformationField::MotionControlTally(t) => counted(code, out, |b| motion_tally(t, b)),
        InformationField::VelocityTally(s) => {
            counted(code, out, |b| b.extend(&s.wire().map(U7::get)))
        }
        InformationField::StopMode(v) => one(out, v.get()),
        InformationField::FastMode(v) => one(out, v.get()),
        InformationField::RecordMode(v) => one(out, v.get()),
        InformationField::RecordStatus(s) => one(out, s.wire().get()),
        InformationField::TrackRecordStatus(t) => tracks(out, &t),
        InformationField::TrackRecordReady(t) => tracks(out, &t),
        InformationField::GlobalMonitor(v) => one(out, v.get()),
        InformationField::RecordMonitor(v) => one(out, v.get()),
        InformationField::TrackSyncMonitor(t) => tracks(out, &t),
        InformationField::TrackInputMonitor(t) => tracks(out, &t),
        InformationField::StepLength(v) => one(out, v.get()),
        InformationField::PlaySpeedReference(v) => one(out, v.get()),
        InformationField::FixedSpeed(v) => one(out, v.get()),
        InformationField::LifterDefeat(v) => one(out, v.get()),
        InformationField::ControlDisable(v) => one(out, v.get()),
        InformationField::ResolvedPlayMode(v) => one(out, v.get()),
        InformationField::ChaseMode(v) => one(out, v.get()),
        InformationField::GeneratorCommandTally(t) => counted(code, out, |b| {
            b.push(t.command.get())?;
            b.push(t.status().get())
        }),
        InformationField::GeneratorSetUp(s) => counted(code, out, |b| {
            b.push(s.reference().get())?;
            name(s.source, b)?;
            b.push(s.mode.get())
        }),
        InformationField::GeneratorUserBits(u) => counted(code, out, |b| user_bits(u, b)),
        InformationField::MtcCommandTally(t) => counted(code, out, |b| {
            b.push(t.command.get())?;
            b.push(t.success.get())
        }),
        InformationField::MtcSetUp(s) => counted(code, out, |b| {
            let f = s.flags;
            b.push(f.wire().get())?;
            name(s.source, b)
        }),
        InformationField::ProcedureResponse(p) => counted(code, out, |b| match p {
            ProcedureResponse::Invalid => b.push(0x7F),
            ProcedureResponse::Procedure {
                procedure,
                commands,
            } => {
                b.push(slot(procedure))?;
                b.extend_seven(commands.as_slice())
            }
        }),
        InformationField::EventResponse(e) => counted(code, out, |b| match e {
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
        InformationField::TrackMute(t) => tracks(out, &t),
        InformationField::VitcInsertEnable(v) => counted(code, out, |b| {
            let first = v.first_line().map_or(0x7F, VitcFirstLine::get);
            let second = v.second_line().map_or(0x7F, VitcSecondLine::get);
            b.extend(&[v.control().get(), first, second])
        }),
        InformationField::ResponseSegment(s) => counted(code, out, |b| segment(s, b)),
        InformationField::Failure(text) => counted(code, out, |b| b.extend_seven(text.as_slice())),
        InformationField::Wait => out.push(code),
        InformationField::Resume => out.push(code),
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
    let code = command.name().code().get();
    let unit = |out: Out<'_>| out.push(code);
    match *command {
        Command::Stop => unit(out),
        Command::Play => unit(out),
        Command::DeferredPlay => unit(out),
        Command::FastForward => unit(out),
        Command::Rewind => unit(out),
        Command::RecordStrobe => unit(out),
        Command::RecordExit => unit(out),
        Command::RecordPause => unit(out),
        Command::Pause => unit(out),
        Command::Eject => unit(out),
        Command::Chase => unit(out),
        Command::CommandErrorReset => unit(out),
        Command::MmcReset => unit(out),
        Command::Write(fields) => counted(code, out, |b| b.extend_seven(fields.as_slice())),
        Command::MaskedWrite(MaskedWrite {
            field,
            byte,
            mask,
            data,
        }) => counted(code, out, |b| {
            name(field, b)?;
            b.extend(&[byte.get(), mask.get(), data.get()])
        }),
        Command::Read(n) => counted(code, out, |b| names(&n, b)),
        Command::Update(Update::Begin(n)) => counted(code, out, |b| {
            b.push(0)?;
            names(&n, b)
        }),
        Command::Update(Update::End(n)) => counted(code, out, |b| {
            b.push(1)?;
            names(&n, b)
        }),
        Command::Locate(Locate::Field(field)) => counted(code, out, |b| {
            b.push(0)?;
            name(field, b)
        }),
        Command::Locate(Locate::Target(target)) => counted(code, out, |b| {
            b.push(1)?;
            position(target, b)
        }),
        Command::VariablePlay(s) => speed(code, s, out),
        Command::Search(s) => speed(code, s, out),
        Command::Shuttle(s) => speed(code, s, out),
        Command::Step(step) => counted(code, out, |b| b.push(step.wire().get())),
        Command::AssignSystemMaster(master) => counted(code, out, |b| {
            b.push(match master {
                SystemMaster::Nobody => 0x7F,
                SystemMaster::Device(device) => device.get(),
            })
        }),
        Command::GeneratorCommand(a) => counted(code, out, |b| b.push(a.get())),
        Command::MidiTimeCodeCommand(a) => counted(code, out, |b| b.push(a.get())),
        Command::Move(Move {
            destination,
            source,
        }) => counted(code, out, |b| {
            name(destination, b)?;
            name(source, b)
        }),
        Command::Add(a) => arithmetic(code, a, out),
        Command::Subtract(a) => arithmetic(code, a, out),
        Command::DropFrameAdjust(field) => counted(code, out, |b| name(field, b)),
        Command::Procedure(p) => counted(code, out, |b| match p {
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
        Command::Event(e) => counted(code, out, |b| match e {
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
        Command::Group(g) => counted(code, out, |b| match g {
            Group::Assign { group, devices } => {
                b.extend(&[0, group.get()])?;
                b.extend_seven(devices.as_slice())
            }
            Group::Disassign { group, devices } => {
                b.push(1)?;
                recipient(group, b)?;
                b.extend_seven(devices.as_slice())
            }
        }),
        Command::CommandSegment(s) => counted(code, out, |b| segment(s, b)),
        Command::DeferredVariablePlay(s) => speed(code, s, out),
        Command::RecordStrobeVariable(s) => speed(code, s, out),
        Command::Wait => unit(out),
        Command::Resume => unit(out),
        Command::Reserved(r) => {
            set_and_code(r.name.extension(), r.name.code(), out)?;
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
