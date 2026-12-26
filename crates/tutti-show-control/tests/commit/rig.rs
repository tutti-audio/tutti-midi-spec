//! A machinery device with the ID 1, a controller with the ID 9, and what passes between them.

use core::time::Duration;

use tutti_midi1::U7;
use tutti_show_control::{CommitDevice, CommitOutput, Config, ExchangeId};
use tutti_ump::{Instant, sysex7};
use tutti_universal_sysex::show_control::{
    Command, CommandFormat, Cue, Message, SequenceNumber, StatusCode,
};
use tutti_universal_sysex::universal::{Payload, RealTime};
use tutti_universal_sysex::{Addressed, DeviceId, Read, Recipient, Universal, read};

pub(crate) const FORMAT: CommandFormat = CommandFormat::Machinery;

pub(crate) fn id(raw: u8) -> DeviceId {
    DeviceId::new(raw).unwrap()
}

pub(crate) fn controller() -> Recipient {
    Recipient::Device(id(9))
}

pub(crate) fn config() -> Config {
    Config::new(id(1), FORMAT).with_controller(controller())
}

pub(crate) fn device() -> CommitDevice {
    CommitDevice::new(config())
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

pub(crate) fn standby(sequence: u16, number: &str) -> Command {
    Command::Standby {
        sequence: seq(sequence),
        data: data([0; 4]),
        cue: cue(number),
    }
}

pub(crate) fn go(sequence: u16, number: &str) -> Command {
    Command::Go2pc {
        sequence: seq(sequence),
        data: data([0; 4]),
        cue: cue(number),
    }
}

pub(crate) fn cancel(sequence: u16, number: &str) -> Command {
    Command::Cancel {
        sequence: seq(sequence),
        cue: cue(number),
    }
}

/// `payload` as it arrives, with `damage` done to its bytes between `F0` and `F7`.
pub(crate) fn arrive(payload: Payload<126>, damage: impl FnOnce(&mut [u8])) -> Read {
    let mut bytes: Vec<u8> = payload.as_slice().iter().map(|byte| byte.get()).collect();
    damage(&mut bytes);
    bytes.insert(0, 0xF0);
    bytes.push(0xF7);
    read(sysex7::Message::try_from(&bytes[..]).unwrap())
}

/// `command` from the controller to the device.
pub(crate) fn message(command: Command) -> Read {
    let message = Message::new(FORMAT, command).unwrap();
    arrive(message.payload(Recipient::Device(id(1))), |_| {})
}

/// `command` with one bit of its cue number turned on the way.
pub(crate) fn damaged(command: Command) -> Read {
    let message = Message::new(FORMAT, command).unwrap();
    arrive(message.payload(Recipient::Device(id(1))), |bytes| {
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
    })
}

/// The command of a response, which goes to the controller.
pub(crate) fn sent(output: CommitOutput) -> Command {
    let CommitOutput::Send(payload) = output else {
        panic!("not a response: {output:?}");
    };
    let Read::Universal(Addressed {
        device_id,
        message: Universal::RealTime(RealTime::ShowControl(message)),
    }) = arrive(payload, |_| {})
    else {
        panic!("not a Show Control message");
    };
    assert_eq!((device_id, message.format()), (controller(), FORMAT));
    message.command()
}

pub(crate) fn drain(device: &mut CommitDevice) -> Vec<CommitOutput> {
    core::iter::from_fn(|| device.poll()).collect()
}

/// The responses among what the device asks now, which is nothing else.
pub(crate) fn responses(device: &mut CommitDevice) -> Vec<Command> {
    drain(device).into_iter().map(sent).collect()
}

/// Gives the device `command` at `millis` and returns what it asks.
pub(crate) fn give(device: &mut CommitDevice, command: Command, millis: u64) -> Vec<CommitOutput> {
    device.receive(&message(command), at(millis)).unwrap();
    drain(device)
}

/// Gives the device `command` at `millis`, which it answers by itself.
pub(crate) fn answered(device: &mut CommitDevice, command: Command, millis: u64) -> Vec<Command> {
    give(device, command, millis)
        .into_iter()
        .map(sent)
        .collect()
}

/// A STANDBY that the device asks about.
pub(crate) fn asked(device: &mut CommitDevice, sequence: u16, number: &str) -> ExchangeId {
    let outputs = give(device, standby(sequence, number), 0);
    let [CommitOutput::Ready { exchange, .. }] = outputs[..] else {
        panic!("not asked: {outputs:?}");
    };
    exchange
}

/// A cue that is standing by, with `max_time` seconds to run.
pub(crate) fn standing(device: &mut CommitDevice, number: &str, max_time: u64) -> ExchangeId {
    let exchange = asked(device, 1, number);
    device.ready(exchange, secs(max_time), at(0)).unwrap();
    drain(device);
    exchange
}

/// A cue that is running, started at 0 with the sequence number 2.
pub(crate) fn running(device: &mut CommitDevice, number: &str, max_time: u64) -> ExchangeId {
    let exchange = standing(device, number, max_time);
    give(device, go(2, number), 0);
    exchange
}

pub(crate) fn abort(sequence: u16, status: StatusCode) -> Command {
    Command::Abort {
        status,
        sequence: seq(sequence),
    }
}

pub(crate) fn cancelled(sequence: u16, status: StatusCode) -> Command {
    Command::Cancelled {
        status,
        sequence: seq(sequence),
    }
}
