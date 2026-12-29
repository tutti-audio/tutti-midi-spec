#![no_main]
//! Any 7-bit payload given to `read` must not panic, and a Universal message it reads
//! writes a payload that reads back as the same message. Only a Machine Control command
//! that goes to all devices is written so, whoever it was read for. A Machine Control
//! message in error names at least one error.

use libfuzzer_sys::fuzz_target;
use tutti_ump::sysex7;
use tutti_universal_sysex::machine_control::Command;
use tutti_universal_sysex::universal::RealTime;
use tutti_universal_sysex::{read, Read, Recipient, Universal};

fuzz_target!(|bytes: &[u8]| {
    let payload: Vec<u8> = bytes.iter().map(|byte| byte & 0x7F).collect();
    let payload = sysex7::Payload::try_from(&payload[..]).unwrap();
    let read_payload = read(payload);
    if let Read::MachineControlErrors { commands, .. } = read_payload {
        assert!(commands.iter().any(|command| command.is_err()));
    }
    if let Read::Universal(addressed) = read_payload {
        let written: Vec<u8> = addressed.payload().as_slice().iter().map(|byte| byte.get()).collect();
        let again = sysex7::Payload::try_from(&written[..]).unwrap();
        let mut expected = addressed;
        if let Universal::RealTime(RealTime::MachineControl(commands)) = &expected.message {
            let mut commands = commands.iter();
            if let (Some(Command::Wait | Command::Resume | Command::AssignSystemMaster(_)), None) =
                (commands.next(), commands.next())
            {
                expected.device_id = Recipient::AllCall;
            }
        }
        assert_eq!(read(again), Read::Universal(expected));
    }
});
