//! Messages written as their bytes, and the device's outputs read back as bytes.

use tutti_machine_control::{Config, ControlledDevice, Output, QueueFull};
use tutti_ump::{Instant, sysex7};
use tutti_universal_sysex::machine_control::{Direction, Mantissa, Shift, Speed};
use tutti_universal_sysex::{DeviceId, Read, read};

/// The ID of the device under test.
pub(crate) const ID: u8 = 5;

pub(crate) fn device_id(id: u8) -> DeviceId {
    DeviceId::new(id).unwrap()
}

pub(crate) fn config() -> Config {
    Config::new(device_id(ID))
}

pub(crate) fn device() -> ControlledDevice {
    ControlledDevice::new(config())
}

/// The command string `commands` sent to the device ID `to`: `F0 7F <to> 06 .. F7`.
pub(crate) fn message_to(to: u8, commands: &[u8]) -> Read {
    let mut bytes = vec![0xF0, 0x7F, to, 0x06];
    bytes.extend_from_slice(commands);
    bytes.push(0xF7);
    read(sysex7::Message::try_from(&bytes[..]).unwrap())
}

pub(crate) fn send(device: &mut ControlledDevice, commands: &[u8]) -> Result<(), QueueFull> {
    device.receive(&message_to(ID, commands), at(0))
}

/// No speed.
pub(crate) fn still() -> Speed {
    speed(Direction::Forward, 0)
}

/// A speed with `mantissa`, of which `0x4000` is play speed.
pub(crate) fn speed(direction: Direction, mantissa: u32) -> Speed {
    Speed::new(
        direction,
        Shift::new(0).unwrap(),
        Mantissa::new(mantissa).unwrap(),
    )
}

/// The instant `micros` after the start.
pub(crate) fn at(micros: u64) -> Instant {
    Instant::from_micros(micros)
}

pub(crate) fn outputs(device: &mut ControlledDevice) -> Vec<Output> {
    core::iter::from_fn(|| device.poll()).collect()
}

/// The response strings the device has to send: each payload's bytes after `7F <id> 07`.
pub(crate) fn responses(device: &mut ControlledDevice) -> Vec<Vec<u8>> {
    outputs(device)
        .iter()
        .filter_map(|output| match output {
            Output::Send(payload) => {
                let bytes = payload.as_bytes();
                assert_eq!(bytes[..3], [0x7F, ID, 0x07]);
                Some(bytes[3..].to_vec())
            }
            _ => None,
        })
        .collect()
}

/// Sends `commands` and returns the responses.
pub(crate) fn ask(device: &mut ControlledDevice, commands: &[u8]) -> Vec<Vec<u8>> {
    send(device, commands).unwrap();
    responses(device)
}

/// READ of one information field.
pub(crate) fn read_field(device: &mut ControlledDevice, name: u8) -> Vec<u8> {
    let mut answers = ask(device, &[0x42, 0x01, name]);
    assert_eq!(answers.len(), 1, "one response to one READ");
    answers.remove(0)
}

/// WRITE of the COMMAND ERROR LEVEL.
pub(crate) fn set_level(device: &mut ControlledDevice, level: u8) {
    assert_eq!(
        ask(device, &[0x40, 0x03, 0x44, 0x01, level]),
        Vec::<Vec<u8>>::new()
    );
}

/// The error code of a COMMAND ERROR response: `43 <count> <flags> <level> <error> ..`.
pub(crate) fn error_code(response: &[u8]) -> u8 {
    assert_eq!(response[0], 0x43);
    response[4]
}
