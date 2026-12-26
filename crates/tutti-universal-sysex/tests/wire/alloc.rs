//! Reading and writing the Universal System Exclusive messages allocates nothing, run under
//! `assert_no_alloc`, which aborts the test on an allocation.

use assert_no_alloc::assert_no_alloc;
use tutti_ump::sysex7;
use tutti_universal_sysex::universal;

/// Reading and writing the Show Control (a two-phase commit message with its checksum included),
/// Sample Dump, notation_information::Message, MTC cueing, File Dump and MTC User Bits messages
/// allocates nothing: a payload is inline and a parse builds values on the stack. Each is Universal
/// System Exclusive, `F0 <ID> <device ID> <sub-ID#1> <sub-ID#2> .. F7` (M1 p.35), the Identity
/// Request `06 01` of Device Inquiry among them (M1 p.40), and is written back as it came.
///
/// Spec: m1/p.35#1, m1/p.40#1
#[test]
fn universal_capability_messages_read_and_write_allocating_nothing() {
    use tutti_universal_sysex::{Addressed, Recipient, read};

    let inputs: [&[u8]; 10] = [
        // Identity Request (M1 p.40).
        &[0xF0, 0x7E, 0x7F, 0x06, 0x01, 0xF7],
        &[
            0xF0, 0x7F, 0x7F, 0x02, 0x01, 0x01, 0x32, 0x2E, 0x31, 0x00, 0x33, 0xF7,
        ],
        &[0xF0, 0x7E, 0x7F, 0x05, 0x04, 0x01, 0x00, 0xF7],
        &[
            0xF0, 0x7F, 0x7F, 0x03, 0x02, 0x04, 0x06, 0x03, 0x24, 0x08, 0xF7,
        ],
        &[
            0xF0, 0x7E, 0x7F, 0x04, 0x07, 0x2A, 0x3B, 0x1E, 0x18, 0x63, 0x2C, 0x02, 0x01, 0x09,
            0xF7,
        ],
        &[0xF0, 0x7F, 0x7F, 0x05, 0x00, 0x04, 0x00, 0xF7],
        // An ABORT of status `80 24` for sequence 7: checksum `10 66` by MSC section 6.5.
        &[
            0xF0, 0x7F, 0x7F, 0x02, 0x01, 0x26, 0x10, 0x66, 0x09, 0x40, 0x07, 0x00, 0xF7,
        ],
        // A File Dump data packet of `81 02 FF`.
        &[
            0xF0, 0x7E, 0x7F, 0x07, 0x02, 0x00, 0x03, 0x50, 0x01, 0x02, 0x7F, 0x2B, 0xF7,
        ],
        &[
            0xF0, 0x7E, 0x7F, 0x07, 0x03, 0x02, 0x54, 0x45, 0x58, 0x54, 0x61, 0xF7,
        ],
        &[
            0xF0, 0x7F, 0x7F, 0x01, 0x02, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x03,
            0xF7,
        ],
    ];
    let messages: Vec<sysex7::Message> = inputs
        .iter()
        .map(|bytes| sysex7::Message::try_from(*bytes).unwrap())
        .collect();
    let mut written = 0;
    assert_no_alloc(|| {
        for (input, message) in inputs.iter().zip(&messages) {
            let universal::Read::Universal(Addressed { device_id, message }) = read(*message)
            else {
                panic!("read");
            };
            let payload = Addressed { device_id, message }.payload();
            written += payload.as_slice().iter().count();
            let between = &input[1..input.len() - 1];
            assert!(
                payload
                    .as_slice()
                    .iter()
                    .map(|byte| byte.get())
                    .eq(between.iter().copied())
            );
            assert_eq!(device_id, Recipient::AllCall);
        }
    });
    assert!(written > 0);
}

/// A peer chooses what arrives, so a message that does not parse costs the reader no allocation
/// either: a Master Volume cut after its low byte or one byte too long, every other way a message
/// is malformed, and every cut and extended form of the messages above them. Each is counted.
#[test]
fn malformed_messages_are_read_allocating_nothing() {
    use tutti_ump::Group;
    use tutti_units::Losses;
    use tutti_universal_sysex::universal::{MalformedError, Reader};
    use tutti_universal_sysex::{DeviceId, read};

    let classified: [(&[u8], MalformedError); 6] = [
        // Master Volume (M1 p.57): no MSB, then one byte past it.
        (
            &[0xF0, 0x7F, 0x7F, 0x04, 0x01, 0x7F, 0xF7],
            MalformedError::Truncated,
        ),
        (
            &[0xF0, 0x7F, 0x7F, 0x04, 0x01, 0x7F, 0x7F, 0x00, 0xF7],
            MalformedError::TrailingBytes,
        ),
        // An Identity Reply cut inside its fields, and a message that ends at its Device ID.
        (
            &[0xF0, 0x7E, 0x7F, 0x06, 0x02, 0x41, 0xF7],
            MalformedError::Truncated,
        ),
        (&[0xF0, 0x7E, 0x7F, 0xF7], MalformedError::Truncated),
        // A MIDI Time Code whose hours byte is past 23, and a Machine Control message with no
        // command.
        (
            &[0xF0, 0x7F, 0x7F, 0x01, 0x01, 0x1F, 0x00, 0x00, 0x00, 0xF7],
            MalformedError::Field,
        ),
        (&[0xF0, 0x7F, 0x7F, 0x06, 0xF7], MalformedError::Truncated),
    ];
    let whole: [&[u8]; 6] = [
        &[0xF0, 0x7F, 0x7F, 0x04, 0x01, 0x7F, 0x7F, 0xF7],
        &[
            0xF0, 0x7E, 0x7F, 0x06, 0x02, 0x41, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08,
            0xF7,
        ],
        &[
            0xF0, 0x7F, 0x7F, 0x02, 0x01, 0x01, 0x32, 0x2E, 0x31, 0x00, 0x33, 0xF7,
        ],
        &[0xF0, 0x7F, 0x7F, 0x0B, 0x01, 0x00, 0x00, 0x03, 0x7F, 0xF7],
        &[
            0xF0, 0x7E, 0x7F, 0x0C, 0x01, 0x10, 0x00, 0x00, 0x01, 0x6F, 0xF7,
        ],
        &[
            0xF0, 0x7E, 0x7F, 0x0B, 0x03, 0x01, 0x00, 0x0A, 0x00, 0x44, 0x4C, 0x53, 0x20, 0x00,
            0xF7,
        ],
    ];
    let mut inputs: Vec<Vec<u8>> = classified.iter().map(|(bytes, _)| bytes.to_vec()).collect();
    // A Machine Control command cut short, which is delivered with its error.
    inputs.push(vec![0xF0, 0x7F, 0x7F, 0x06, 0x40, 0x05, 0xF7]);
    for bytes in whole {
        let body = &bytes[1..bytes.len() - 1];
        for cut in 1..=body.len() {
            inputs.push([&[0xF0], &body[..cut], &[0xF7]].concat());
        }
        inputs.push([&[0xF0], body, &[0x00, 0xF7]].concat());
    }
    for (bytes, expected) in classified {
        let message = sysex7::Message::try_from(bytes).unwrap();
        assert!(
            matches!(
                read(message),
                universal::Read::Malformed { error, .. } if error == expected
            ),
            "{bytes:02X?}"
        );
    }

    let group = Group::new(0).unwrap();
    let packets: Vec<_> = inputs
        .iter()
        .map(|bytes| {
            let message = sysex7::Message::try_from(bytes.as_slice()).unwrap();
            message.packets(group).collect::<Vec<_>>()
        })
        .collect();
    let mut reader = Reader::new(group, DeviceId::new(0).unwrap());
    let mut delivered = 0;
    assert_no_alloc(|| {
        for message in &packets {
            for &packet in message {
                delivered += usize::from(reader.push(packet).is_some());
            }
        }
    });
    assert!(delivered >= whole.len(), "{delivered}");
    assert_ne!(reader.losses(), Losses::ZERO);
}
