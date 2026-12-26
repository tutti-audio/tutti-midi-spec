//! A lighting device with the ID 1, and messages to it.

use tutti_show_control::{Config, CueDevice, CueKind, Output};
use tutti_ump::{Instant, sysex7};
use tutti_universal_sysex::show_control::{CommandFormat, Cue};
use tutti_universal_sysex::{DeviceId, Read, read};

pub(crate) const ID: u8 = 0x01;
pub(crate) const ALL_CALL: u8 = 0x7F;
pub(crate) const LIGHTING: u8 = 0x01;
pub(crate) const SOUND: u8 = 0x10;
pub(crate) const ALL_TYPES: u8 = 0x7F;
pub(crate) const GO: u8 = 0x01;

pub(crate) fn config() -> Config {
    Config::new(DeviceId::new(ID).unwrap(), CommandFormat::Lighting)
}

/// The message `F0 7F <to> 02 <format> <command> <data> F7`.
pub(crate) fn message_from(to: u8, format: u8, command: u8, data: &[u8]) -> Read {
    let mut bytes = vec![0xF0, 0x7F, to, 0x02, format, command];
    bytes.extend_from_slice(data);
    bytes.push(0xF7);
    read(sysex7::Message::try_from(&bytes[..]).unwrap())
}

/// A command to the device itself.
pub(crate) fn message(command: u8, data: &[u8]) -> Read {
    message_from(ID, LIGHTING, command, data)
}

/// The data of a command that names a cue: number, list and path as text, `00` between.
pub(crate) fn names(fields: &[&str]) -> Vec<u8> {
    fields.join("\0").into_bytes()
}

/// The cue numbered by the first field, in the list and on the path of the others.
pub(crate) fn cue(fields: &[&str]) -> Cue {
    let mut cue = Cue::new(fields[0]).unwrap();
    if let Some(list) = fields.get(1) {
        cue = cue.with_list(list).unwrap();
    }
    if let Some(path) = fields.get(2) {
        cue = cue.with_path(path).unwrap();
    }
    cue
}

pub(crate) fn add(device: &mut CueDevice, fields: &[&str]) {
    device.add_cue(cue(fields), CueKind::Manual).unwrap();
}

/// `seconds` after the start of a test.
pub(crate) fn at(seconds: u64) -> Instant {
    Instant::from_micros(seconds * 1_000_000)
}

/// A device made with `config` that has `cues`.
pub(crate) fn device_with(config: Config, cues: &[&[&str]]) -> CueDevice {
    let mut device = CueDevice::new(config);
    for fields in cues {
        add(&mut device, fields);
    }
    device
}

pub(crate) fn device(cues: &[&[&str]]) -> CueDevice {
    device_with(config(), cues)
}

/// Gives the device a command and returns what it asks.
pub(crate) fn send(device: &mut CueDevice, message: &Read) -> Vec<Output> {
    send_at(device, message, at(0))
}

/// Gives the device a command at `now` and returns what it asks.
pub(crate) fn send_at(device: &mut CueDevice, message: &Read, now: Instant) -> Vec<Output> {
    device.receive(message, now).unwrap();
    drain(device)
}

pub(crate) fn drain(device: &mut CueDevice) -> Vec<Output> {
    core::iter::from_fn(|| device.poll()).collect()
}

/// The outputs of starting each cue for its own time.
pub(crate) fn starts(cues: &[&[&str]]) -> Vec<Output> {
    cues.iter()
        .map(|fields| Output::Start {
            cue: cue(fields),
            duration: None,
        })
        .collect()
}
