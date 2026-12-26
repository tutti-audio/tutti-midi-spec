//! A controller with the ID 9, devices with the IDs 1 and 2, and what passes between them.

use core::time::Duration;

use tutti_midi1::U7;
use tutti_show_control::{CommitController, Config, ControllerOutput, RequestId};
use tutti_ump::{Instant, sysex7};
use tutti_universal_sysex::show_control::{
    Command, CommandFormat, Cue, Message, SequenceNumber, StandardTimeSpecification, StatusCode,
};
use tutti_universal_sysex::universal::{Payload, RealTime};
use tutti_universal_sysex::{Addressed, DeviceId, Read, Recipient, Universal, read};

pub(crate) const FORMAT: CommandFormat = CommandFormat::Machinery;

pub(crate) fn id(raw: u8) -> DeviceId {
    DeviceId::new(raw).unwrap()
}

pub(crate) fn config() -> Config {
    Config::new(id(9), FORMAT)
}

pub(crate) fn controller() -> CommitController {
    CommitController::new(config())
}

/// `millis` after the start of a test.
pub(crate) fn at(millis: u64) -> Instant {
    Instant::from_micros(millis * 1000)
}

pub(crate) fn secs(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

pub(crate) fn cue(number: &str) -> Cue {
    Cue::new(number).unwrap()
}

pub(crate) fn seq(raw: u16) -> SequenceNumber {
    SequenceNumber::new(raw).unwrap()
}

pub(crate) fn data(values: [u8; 4]) -> [U7; 4] {
    values.map(|value| U7::new(value).unwrap())
}

fn arrive(payload: Payload<126>, damage: impl FnOnce(&mut [u8])) -> Read {
    let mut bytes: Vec<u8> = payload.as_slice().iter().map(|byte| byte.get()).collect();
    damage(&mut bytes);
    bytes.insert(0, 0xF0);
    bytes.push(0xF7);
    read(sysex7::Message::try_from(&bytes[..]).unwrap())
}

/// The command of a message the controller sends, and the device it goes to.
pub(crate) fn sent(payload: Payload<126>) -> (DeviceId, Command) {
    let Read::Universal(Addressed {
        device_id: Recipient::Device(to),
        message: Universal::RealTime(RealTime::ShowControl(message)),
    }) = arrive(payload, |_| {})
    else {
        panic!("not a Show Control message to a device");
    };
    assert_eq!(message.format(), FORMAT);
    (to, message.command())
}

/// The sequence number of a message the controller sends.
pub(crate) fn number(payload: Payload<126>) -> SequenceNumber {
    match sent(payload).1 {
        Command::Standby { sequence, .. }
        | Command::Go2pc { sequence, .. }
        | Command::Cancel { sequence, .. } => sequence,
        other => panic!("not a request: {other:?}"),
    }
}

fn payload_of(command: Command) -> Payload<126> {
    let message = Message::new(FORMAT, command).unwrap();
    message.payload(Recipient::Device(id(9)))
}

/// An answer to the controller.
pub(crate) fn answer(command: Command) -> Read {
    arrive(payload_of(command), |_| {})
}

/// An answer with a bit of its last byte turned on the way.
pub(crate) fn damaged(command: Command) -> Read {
    arrive(payload_of(command), |bytes| {
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
    })
}

pub(crate) fn time(seconds: u64) -> StandardTimeSpecification {
    StandardTimeSpecification::rounded_up(secs(seconds)).unwrap()
}

pub(crate) fn standing_by(sequence: SequenceNumber, max_time: u64) -> Command {
    Command::StandingBy {
        sequence,
        max_time: time(max_time),
        cue: None,
    }
}

pub(crate) fn complete(sequence: SequenceNumber) -> Command {
    Command::Complete {
        sequence,
        cue: None,
    }
}

pub(crate) fn cancelled(sequence: SequenceNumber, status: StatusCode) -> Command {
    Command::Cancelled { status, sequence }
}

pub(crate) fn abort(sequence: SequenceNumber, status: StatusCode) -> Command {
    Command::Abort { status, sequence }
}

pub(crate) fn drain(controller: &mut CommitController) -> Vec<ControllerOutput> {
    core::iter::from_fn(|| controller.poll()).collect()
}

/// Gives the controller `command` at `millis` and returns what it reports.
pub(crate) fn hear(
    controller: &mut CommitController,
    command: Command,
    millis: u64,
) -> Vec<ControllerOutput> {
    controller.receive(&answer(command), at(millis)).unwrap();
    drain(controller)
}

/// Sends a STANDBY to device 1 at 0.
pub(crate) fn asked(
    controller: &mut CommitController,
    cue_number: &str,
) -> (RequestId, SequenceNumber) {
    let (request, payload) = controller
        .standby(id(1), FORMAT, cue(cue_number), None, at(0))
        .unwrap();
    (request, number(payload))
}

/// A cue that device 1 is standing by for, with `max_time` seconds to run.
pub(crate) fn standing(
    controller: &mut CommitController,
    cue_number: &str,
    max_time: u64,
) -> RequestId {
    let (request, sequence) = asked(controller, cue_number);
    hear(controller, standing_by(sequence, max_time), 0);
    request
}

/// A cue whose GO_2PC is sent at 0.
pub(crate) fn running(
    controller: &mut CommitController,
    cue_number: &str,
    max_time: u64,
) -> (RequestId, SequenceNumber) {
    let request = standing(controller, cue_number, max_time);
    let go = controller.go(request, at(0)).unwrap();
    (request, number(go))
}

/// The messages among `outputs`, which are all to be sent.
pub(crate) fn messages(outputs: Vec<ControllerOutput>) -> Vec<(DeviceId, Command)> {
    let payload = |output| match output {
        ControllerOutput::Send(payload) => sent(payload),
        other => panic!("not a message: {other:?}"),
    };
    outputs.into_iter().map(payload).collect()
}
