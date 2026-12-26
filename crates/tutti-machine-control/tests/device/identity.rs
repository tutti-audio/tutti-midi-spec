//! SIGNATURE, the fields a device does not have, and Device Inquiry.

use tutti_machine_control::{ControlledDevice, Output};
use tutti_midi1::device_inquiry::IdentityReply;
use tutti_ump::sysex7;
use tutti_universal_sysex::read;

use crate::rig::{ID, ask, at, config, device, read_field};

/// Version `01 00`, two bytes `00 00`, then the command bitmap and the field bitmap, each with
/// its count. Seven names to a byte, five bytes to 32 names.
///
/// Spec: rp-013/p.14#3, rp-013/p.48#1, rp-013/p.48#2, rp-013/p.49#3, rp-013/p.49#4
#[test]
fn the_signature_says_what_is_supported() {
    let signature = read_field(&mut device(), 0x40);
    assert_eq!(
        signature[..2],
        [0x40, u8::try_from(signature.len() - 2).unwrap()]
    );
    assert_eq!(signature[2..6], [0x01, 0x00, 0x00, 0x00]);
    let commands = &signature[7..7 + usize::from(signature[6])];
    // Byte 0 is the names 00 to 06: the extension `00`.
    assert_eq!(commands[0] & 0x01, 0x01);
    // Byte 1 is 07 to 0D: PAUSE 09 to MMC RESET 0D are its bits 2 to 6.
    assert_eq!(commands[1], 0x7C);
    // Byte 10 is 40 to 46: WRITE 40 is supported, MASKED WRITE 41 is not yet.
    assert_eq!(commands[10] & 0x03, 0x01);
    // STOP to REWIND are 01 to 05; RECORD STROBE 06 is not supported.
    assert_eq!(commands[0], 0x3F);
    let fields = &signature[8 + commands.len()..];
    assert_eq!(usize::from(signature[7 + commands.len()]), fields.len());
    // The time codes 01 to 0F, and no field `00`.
    assert_eq!(fields[..5], [0x7E, 0x7F, 0x03, 0, 0]);
    // Their short forms 21 to 2F.
    assert_eq!(fields[5..10], [0x7E, 0x7F, 0x03, 0, 0]);
    // 40 to 46 without the RESPONSE ERROR 42; 47 to 49; 54; 56 to 58.
    assert_eq!(fields[10..14], [0x7B, 0x07, 0x40, 0x0E]);
}

/// A device has the Identity Request answered when it was given a reply, to its own ID or to
/// all (`7F`).
///
/// Spec: rp-013/p.49#2
#[test]
fn an_identity_request_is_answered() {
    let reply = IdentityReply::from_bytes([
        0x7D, 0x00, 0x00, 0x01, 0x00, 0x02, 0x00, 0x01, 0x00, 0x00, 0x00,
    ])
    .unwrap();
    let mut device = ControlledDevice::new(config().with_identity(reply));
    for (to, answered) in [(ID, true), (0x7F, true), (ID + 1, false)] {
        let bytes = [0xF0, 0x7E, to, 0x06, 0x01, 0xF7];
        let request = read(sysex7::Message::try_from(&bytes[..]).unwrap());
        device.receive(&request, at(0)).unwrap();
        assert_eq!(
            device.poll(),
            answered.then_some(Output::SendIdentity(reply)),
            "{to:#x}"
        );
    }
    assert_eq!(ask(&mut device, &[0x42, 0x01, 0x44]).len(), 1);
}
