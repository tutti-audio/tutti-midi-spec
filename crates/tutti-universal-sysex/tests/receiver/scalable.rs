//! When a MIP message takes effect (SP-MIDI section 3.1).

use tutti_ump::{Form, sysex7};
use tutti_universal_sysex::DeviceId;
use tutti_universal_sysex::scalable_polyphony::MipValue;
use tutti_universal_sysex::universal::{Reader, Received};

use super::*;

/// The tables change only once the whole message has arrived, to its end: a message that is
/// several packets changes nothing until the last, and one a later message cuts off changes
/// nothing at all.
///
/// Spec: spmidi-1.0b/3.1#1
#[test]
fn a_mip_message_takes_effect_with_its_last_packet() {
    // Channel 0 needs 8 voices, channel 1 16 with it, and channel 2 24.
    let table = [0x7F, 0x7F, 0x0B, 0x01, 0, 8, 1, 16, 2, 24].map(|byte| U7::new(byte).unwrap());
    let packets: Vec<_> = sysex7::Packets::from_part(Group::MIN, &table, Form::Complete).collect();
    assert!(packets.len() > 1, "the message spans packets");
    let mut rig = Rig::new(Config {
        polyphony: MipValue::new(8).unwrap(),
        ..config(poly(16))
    });
    let mut reader = Reader::new(Group::MIN, DeviceId::DEFAULT);
    let mut feed = |rig: &mut Rig, packet| {
        if let Some(Received::Message(heard)) = reader.push(packet) {
            rig.receiver.receive_universal(heard);
        }
    };
    let muted = |rig: &Rig| [0, 1, 2].map(|on| rig.receiver.is_muted(channel(on)));
    let last = packets.len() - 1;
    // Cut off before its end by the same message starting again.
    for &packet in &packets[..last] {
        feed(&mut rig, packet);
        assert_eq!(muted(&rig), [false; 3]);
    }
    for &packet in &packets[..last] {
        feed(&mut rig, packet);
        assert_eq!(muted(&rig), [false; 3]);
    }
    feed(&mut rig, packets[last]);
    assert_eq!(muted(&rig), [false, true, true]);
}
