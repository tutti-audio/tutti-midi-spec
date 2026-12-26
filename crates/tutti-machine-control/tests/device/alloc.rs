//! Taking and answering commands allocates nothing, run under `assert_no_alloc`, which aborts the
//! test on an allocation.

use assert_no_alloc::assert_no_alloc;
use tutti_machine_control::ControlledDevice;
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
            .with_events(2),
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
    });
    assert!(outputs >= 3);
}
