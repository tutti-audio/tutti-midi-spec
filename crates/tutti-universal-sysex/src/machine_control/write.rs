//! The Machine Control encoder: every command and information field as the bytes
//! the grammar in `read` takes back.

use super::command::{
    MmcArithmetic, MmcCommand, MmcEvent, MmcGroup, MmcLocate, MmcMaskedWrite, MmcMove,
    MmcProcedure, MmcSystemMaster, MmcUpdate,
};
use super::field::*;
use super::values::{
    MmcExtension, MmcName, MmcPosition, MmcSelection, MmcShortTimeCode, MmcSlot, MmcTimeCode,
    MmcUserBits,
};
use super::{MmcBytes, MmcBytesError};
use crate::device_id::Recipient;
use tutti_midi1::U7;

type Out<'a> = &'a mut MmcBytes;
type Done = Result<(), MmcBytesError>;

pub(crate) fn name(name: MmcName, out: Out<'_>) -> Done {
    match name.extension() {
        MmcExtension::Base => {}
        MmcExtension::First => out.push(0)?,
        MmcExtension::Second => out.extend(&[0, 0])?,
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
    let mut inner = MmcBytes::EMPTY;
    body(&mut inner)?;
    out.push(code)?;
    out.push(inner.len())?;
    out.extend_seven(inner.as_slice())
}

fn time_code(code: MmcTimeCode, out: Out<'_>) -> Done {
    out.extend(&code.to_wire().map(U7::get))
}

fn position(position: MmcPosition, out: Out<'_>) -> Done {
    time_code(position.into(), out)
}

fn short_time_code(code: MmcShortTimeCode, out: Out<'_>) -> Done {
    out.extend(&code.wire().map(U7::get))
}

fn user_bits(bits: MmcUserBits, out: Out<'_>) -> Done {
    for group in bits.groups {
        out.push(group.get())?;
    }
    out.push(bits.flags.wire().get())
}

fn selection(selection: MmcSelection) -> u8 {
    match selection {
        MmcSelection::One(slot) => slot.get(),
        MmcSelection::All => 0x7F,
    }
}

fn slot(slot: MmcSlot) -> u8 {
    slot.get()
}

fn event_flags(flags: MmcEventFlags) -> u8 {
    flags.wire().get()
}

fn names(names: &super::MmcSequence<MmcName>, out: Out<'_>) -> Done {
    out.extend_seven(names.as_slice())
}

fn motion_tally(t: MotionControlTally, out: Out<'_>) -> Done {
    out.push(t.state.get())?;
    out.push(t.process.get())?;
    out.push(t.status().get())
}

fn command_error(e: MmcErrorReport, out: Out<'_>) -> Done {
    let f = e.flags;
    out.push(f.wire().get())?;
    out.push(e.level.get())?;
    match e.error {
        MmcErrorCode::Kind(kind) => out.push(kind.get())?,
        MmcErrorCode::Extended(code) => name(code, out)?,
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
pub(crate) fn info_field(field: &MmcInfoField, out: Out<'_>) -> Done {
    let one = |code: u8, out: Out<'_>, byte: u8| counted(code, out, |b| b.push(byte));
    let tracks = |code: u8, out: Out<'_>, t: &super::values::MmcTrackBitmap| {
        counted(code, out, |b| b.extend_seven(t.as_slice()))
    };
    match *field {
        MmcInfoField::TimeCode(which, code) => {
            out.push(which.get())?;
            time_code(code, out)
        }
        MmcInfoField::ShortTimeCode(which, code) => {
            out.push(which.get() + 0x20)?;
            short_time_code(code, out)
        }
        MmcInfoField::Signature(s) => counted(0x40, out, |b| {
            b.extend(&[s.major.get(), s.minor.get(), 0, 0])?;
            b.push(s.commands.len())?;
            b.extend_seven(s.commands.as_slice())?;
            b.push(s.fields.len())?;
            b.extend_seven(s.fields.as_slice())
        }),
        MmcInfoField::UpdateRate(v) => one(0x41, out, v.get()),
        MmcInfoField::ResponseError(n) => counted(0x42, out, |b| names(&n, b)),
        MmcInfoField::CommandError(e) => counted(0x43, out, |b| command_error(e, b)),
        MmcInfoField::CommandErrorLevel(v) => one(0x44, out, v.get()),
        MmcInfoField::TimeStandard(t) => one(0x45, out, t.hours_byte(0).get()),
        MmcInfoField::TimeCodeSource(v) => one(0x46, out, v.get()),
        MmcInfoField::TimeCodeUserBits(u) => counted(0x47, out, |b| user_bits(u, b)),
        MmcInfoField::MotionControlTally(t) => counted(0x48, out, |b| motion_tally(t, b)),
        MmcInfoField::VelocityTally(s) => counted(0x49, out, |b| b.extend(&s.wire().map(U7::get))),
        MmcInfoField::StopMode(v) => one(0x4A, out, v.get()),
        MmcInfoField::FastMode(v) => one(0x4B, out, v.get()),
        MmcInfoField::RecordMode(v) => one(0x4C, out, v.get()),
        MmcInfoField::RecordStatus(s) => one(0x4D, out, s.wire().get()),
        MmcInfoField::TrackRecordStatus(t) => tracks(0x4E, out, &t),
        MmcInfoField::TrackRecordReady(t) => tracks(0x4F, out, &t),
        MmcInfoField::GlobalMonitor(v) => one(0x50, out, v.get()),
        MmcInfoField::RecordMonitor(v) => one(0x51, out, v.get()),
        MmcInfoField::TrackSyncMonitor(t) => tracks(0x52, out, &t),
        MmcInfoField::TrackInputMonitor(t) => tracks(0x53, out, &t),
        MmcInfoField::StepLength(v) => one(0x54, out, v.get()),
        MmcInfoField::PlaySpeedReference(v) => one(0x55, out, v.get()),
        MmcInfoField::FixedSpeed(v) => one(0x56, out, v.get()),
        MmcInfoField::LifterDefeat(v) => one(0x57, out, v.get()),
        MmcInfoField::ControlDisable(v) => one(0x58, out, v.get()),
        MmcInfoField::ResolvedPlayMode(v) => one(0x59, out, v.get()),
        MmcInfoField::ChaseMode(v) => one(0x5A, out, v.get()),
        MmcInfoField::GeneratorCommandTally(t) => counted(0x5B, out, |b| {
            b.push(t.command.get())?;
            b.push(t.status().get())
        }),
        MmcInfoField::GeneratorSetUp(s) => counted(0x5C, out, |b| {
            b.push(s.reference().get())?;
            name(s.source, b)?;
            b.push(s.mode.get())
        }),
        MmcInfoField::GeneratorUserBits(u) => counted(0x5D, out, |b| user_bits(u, b)),
        MmcInfoField::MtcCommandTally(t) => counted(0x5E, out, |b| {
            b.push(t.command.get())?;
            b.push(t.success.get())
        }),
        MmcInfoField::MtcSetUp(s) => counted(0x5F, out, |b| {
            let f = s.flags;
            b.push(f.wire().get())?;
            name(s.source, b)
        }),
        MmcInfoField::ProcedureResponse(p) => counted(0x60, out, |b| match p {
            MmcProcedureResponse::Invalid => b.push(0x7F),
            MmcProcedureResponse::Procedure {
                procedure,
                commands,
            } => {
                b.push(slot(procedure))?;
                b.extend_seven(commands.as_slice())
            }
        }),
        MmcInfoField::EventResponse(e) => counted(0x61, out, |b| match e {
            MmcEventResponse::Invalid => b.push(0x7F),
            MmcEventResponse::Event {
                event,
                flags,
                trigger_source,
                time,
                command,
            } => {
                b.push(slot(event))?;
                b.push(event_flags(flags))?;
                name(trigger_source, b)?;
                position(time, b)?;
                b.extend_seven(command.as_slice())
            }
        }),
        MmcInfoField::TrackMute(t) => tracks(0x62, out, &t),
        MmcInfoField::VitcInsertEnable(v) => counted(0x63, out, |b| {
            b.extend(&[v.control.get(), v.first_line.get(), v.second_line.get()])
        }),
        MmcInfoField::ResponseSegment(s) => counted(0x64, out, |b| segment(s, b)),
        MmcInfoField::Failure(text) => counted(0x65, out, |b| b.extend_seven(text.as_slice())),
        MmcInfoField::Wait => out.push(0x7C),
        MmcInfoField::Resume => out.push(0x7F),
        MmcInfoField::Other(other) => {
            name(other.name, out)?;
            if (0x40..=0x77).contains(&other.name.code().get()) {
                out.push(other.data.len())?;
            }
            out.extend_seven(other.data.as_slice())
        }
    }
}

fn segment(s: MmcSegment, out: Out<'_>) -> Done {
    out.push(s.id().get())?;
    out.extend_seven(s.bytes().as_slice())
}

fn speed(code: u8, s: super::values::MmcSpeed, out: Out<'_>) -> Done {
    counted(code, out, |b| b.extend(&s.wire().map(U7::get)))
}

/// One command.
pub(crate) fn command(command: &MmcCommand, out: Out<'_>) -> Done {
    let unit = |code: u8, out: Out<'_>| out.push(code);
    match *command {
        MmcCommand::Stop => unit(0x01, out),
        MmcCommand::Play => unit(0x02, out),
        MmcCommand::DeferredPlay => unit(0x03, out),
        MmcCommand::FastForward => unit(0x04, out),
        MmcCommand::Rewind => unit(0x05, out),
        MmcCommand::RecordStrobe => unit(0x06, out),
        MmcCommand::RecordExit => unit(0x07, out),
        MmcCommand::RecordPause => unit(0x08, out),
        MmcCommand::Pause => unit(0x09, out),
        MmcCommand::Eject => unit(0x0A, out),
        MmcCommand::Chase => unit(0x0B, out),
        MmcCommand::CommandErrorReset => unit(0x0C, out),
        MmcCommand::MmcReset => unit(0x0D, out),
        MmcCommand::Write(fields) => counted(0x40, out, |b| b.extend_seven(fields.as_slice())),
        MmcCommand::MaskedWrite(MmcMaskedWrite {
            field,
            byte,
            mask,
            data,
        }) => counted(0x41, out, |b| {
            name(field, b)?;
            b.extend(&[byte.get(), mask.get(), data.get()])
        }),
        MmcCommand::Read(n) => counted(0x42, out, |b| names(&n, b)),
        MmcCommand::Update(MmcUpdate::Begin(n)) => counted(0x43, out, |b| {
            b.push(0)?;
            names(&n, b)
        }),
        MmcCommand::Update(MmcUpdate::End(n)) => counted(0x43, out, |b| {
            b.push(1)?;
            names(&n, b)
        }),
        MmcCommand::Locate(MmcLocate::Field(field)) => counted(0x44, out, |b| {
            b.push(0)?;
            name(field, b)
        }),
        MmcCommand::Locate(MmcLocate::Target(target)) => counted(0x44, out, |b| {
            b.push(1)?;
            position(target, b)
        }),
        MmcCommand::VariablePlay(s) => speed(0x45, s, out),
        MmcCommand::Search(s) => speed(0x46, s, out),
        MmcCommand::Shuttle(s) => speed(0x47, s, out),
        MmcCommand::Step(step) => counted(0x48, out, |b| b.push(step.wire().get())),
        MmcCommand::AssignSystemMaster(master) => counted(0x49, out, |b| {
            b.push(match master {
                MmcSystemMaster::Nobody => 0x7F,
                MmcSystemMaster::Device(device) => device.get(),
            })
        }),
        MmcCommand::GeneratorCommand(a) => counted(0x4A, out, |b| b.push(a.get())),
        MmcCommand::MtcCommand(a) => counted(0x4B, out, |b| b.push(a.get())),
        MmcCommand::Move(MmcMove {
            destination,
            source,
        }) => counted(0x4C, out, |b| {
            name(destination, b)?;
            name(source, b)
        }),
        MmcCommand::Add(a) => arithmetic(0x4D, a, out),
        MmcCommand::Subtract(a) => arithmetic(0x4E, a, out),
        MmcCommand::DropFrameAdjust(field) => counted(0x4F, out, |b| name(field, b)),
        MmcCommand::Procedure(p) => counted(0x50, out, |b| match p {
            MmcProcedure::Assemble {
                procedure,
                commands,
            } => {
                b.extend(&[0, slot(procedure)])?;
                b.extend_seven(commands.as_slice())
            }
            MmcProcedure::Delete(s) => b.extend(&[1, selection(s)]),
            MmcProcedure::Set(s) => b.extend(&[2, selection(s)]),
            MmcProcedure::Execute(s) => b.extend(&[3, slot(s)]),
        }),
        MmcCommand::Event(e) => counted(0x51, out, |b| match e {
            MmcEvent::Define {
                event,
                flags,
                trigger_source,
                time,
                command,
            } => {
                b.extend(&[0, slot(event), event_flags(flags)])?;
                name(trigger_source, b)?;
                name(time, b)?;
                b.extend_seven(command.as_slice())
            }
            MmcEvent::Delete(s) => b.extend(&[1, selection(s)]),
            MmcEvent::Set(s) => b.extend(&[2, selection(s)]),
            MmcEvent::Test(s) => b.extend(&[3, slot(s)]),
        }),
        MmcCommand::Group(g) => counted(0x52, out, |b| match g {
            MmcGroup::Assign { group, devices } => {
                b.extend(&[0, group.get()])?;
                b.extend_seven(devices.as_slice())
            }
            MmcGroup::DisAssign { group, devices } => {
                b.push(1)?;
                recipient(group, b)?;
                b.extend_seven(devices.as_slice())
            }
        }),
        MmcCommand::CommandSegment(s) => counted(0x53, out, |b| segment(s, b)),
        MmcCommand::DeferredVariablePlay(s) => speed(0x54, s, out),
        MmcCommand::RecordStrobeVariable(s) => speed(0x55, s, out),
        MmcCommand::Wait => unit(0x7C, out),
        MmcCommand::Resume => unit(0x7F, out),
        MmcCommand::Reserved(r) => {
            name(r.name, out)?;
            if let 0x40..=0x77 = r.name.code().get() {
                out.push(r.data.len())?;
            }
            out.extend_seven(r.data.as_slice())
        }
    }
}

fn arithmetic(code: u8, a: MmcArithmetic, out: Out<'_>) -> Done {
    counted(code, out, |b| {
        name(a.destination, b)?;
        name(a.first, b)?;
        name(a.second, b)
    })
}
