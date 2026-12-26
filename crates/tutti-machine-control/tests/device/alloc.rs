//! Taking and answering commands allocates nothing, run under `assert_no_alloc`, which aborts the
//! test on an allocation.

use assert_no_alloc::assert_no_alloc;
use tutti_machine_control::ControlledDevice;
use tutti_ump::Group;
use tutti_universal_sysex::machine_control::{Speed, StandardTrackBitmap, Track};
use tutti_universal_sysex::mtc::{Moment, Rate};

use crate::rig::{ID, at, config, message_to};

#[test]
fn a_device_takes_and_answers_commands_allocating_nothing() {
    let tracks = [Track::Video, Track::TimeCode]
        .into_iter()
        .fold(StandardTrackBitmap::NONE, StandardTrackBitmap::with);
    let mut device = ControlledDevice::new(
        config()
            .with_tracks(tracks)
            .with_procedures(2)
            .with_events(2)
            .with_generator()
            .with_time_code_output(Group::MIN),
    );
    let messages = [
        message_to(ID, &[0x52, 0x03, 0x00, 0x70, ID]),
        message_to(ID, &[0x42, 0x04, 0x40, 0x43, 0x44, 0x01]),
        message_to(ID, &[0x40, 0x03, 0x44, 0x01, 0x7E]),
        // UPDATE BEGIN of SELECTED TIME CODE and REQUESTED OFFSET, then ADD.
        message_to(ID, &[0x43, 0x03, 0x00, 0x01, 0x03]),
        message_to(ID, &[0x4D, 0x03, 0x08, 0x01, 0x03]),
        message_to(ID, &[0x7D]),
        // A procedure and an event on GP0, then executed, tested and read back.
        message_to(ID, &[0x50, 0x03, 0x00, 0x01, 0x02]),
        message_to(ID, &[0x40, 0x06, 0x08, 0x60, 0x00, 0x00, 0x00, 0x00]),
        message_to(ID, &[0x51, 0x06, 0x00, 0x01, 0x52, 0x01, 0x08, 0x01]),
        message_to(ID, &[0x50, 0x02, 0x03, 0x01, 0x51, 0x02, 0x03, 0x01]),
        message_to(ID, &[0x50, 0x02, 0x02, 0x7F, 0x51, 0x02, 0x02, 0x7F]),
        message_to(ID, &[0x42, 0x02, 0x60, 0x61]),
        // RECORD MODE, a ready track, MASKED WRITE, PLAY, both strobes, PAUSE and RECORD EXIT.
        message_to(ID, &[0x40, 0x06, 0x4C, 0x01, 0x01, 0x4F, 0x01, 0x01]),
        message_to(ID, &[0x41, 0x04, 0x62, 0x00, 0x05, 0x05]),
        message_to(ID, &[0x02, 0x06, 0x55, 0x03, 0x00, 0x40, 0x00, 0x09, 0x07]),
        message_to(ID, &[0x43, 0x03, 0x00, 0x4D, 0x4E]),
        // Copy/jam, run, follow the generator and send its user bits, then read the tallies.
        message_to(ID, &[0x40, 0x04, 0x5F, 0x02, 0x15, 0x06]),
        message_to(ID, &[0x4A, 0x01, 0x02, 0x4A, 0x01, 0x01, 0x4B, 0x01, 0x02]),
        message_to(ID, &[0x42, 0x04, 0x5B, 0x5D, 0x5E, 0x5F]),
        message_to(ID, &[0x0D]),
    ];
    let mut outputs = 0;
    let position = Moment::wrapping(Rate::Fps30, 0.0);
    assert_no_alloc(|| {
        for message in &messages {
            device.receive(message, at(0)).unwrap();
            while device.poll().is_some() {
                outputs += 1;
            }
        }
        device.set_position(position, Speed::PLAY, at(1));
        while device.poll().is_some() {}
        // The quarter frames of a generator and then of a master, for a second each.
        for message in &messages[messages.len() - 4..messages.len() - 1] {
            device.receive(message, at(2)).unwrap();
            while device.poll().is_some() {}
        }
        device.set_master(position, at(3));
        device.set_time_code_input(position, at(3));
        while let Some(due) = device.deadline().filter(|due| *due <= at(1_000_000)) {
            device.on_timeout(due);
            while device.poll().is_some() {
                outputs += 1;
            }
        }
    });
    // The quarter frames of most of a second were among them.
    assert!(outputs >= 100);
}
