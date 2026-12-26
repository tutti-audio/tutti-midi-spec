//! READ and UPDATE: what is sent, and when.

use tutti_machine_control::ControlledDevice;
use tutti_universal_sysex::mtc::{Moment, Rate};

use crate::rig::{ask, at, config, device, responses, send, still};

const SELECTED: u8 = 0x01;
/// The short form of SELECTED TIME CODE.
const SHORT: u8 = 0x21;
/// A frame of 25, in microseconds.
const FRAME: u64 = 40_000;

/// UPDATE BEGIN is `43 <count> 00 <name..>`, UPDATE END `43 <count> 01 <name..>`.
fn begin(name: u8) -> [u8; 4] {
    [0x43, 0x02, 0x00, name]
}

fn counter() -> ControlledDevice {
    ControlledDevice::new(config().with_time_standard(Rate::Fps25))
}

fn moved(device: &mut ControlledDevice, frames: f64, now: u64) -> Vec<Vec<u8>> {
    device.set_position(Moment::wrapping(Rate::Fps25, frames), still(), at(now));
    responses(device)
}

/// The first response is the five byte form; later ones `21 fr st` while only the frames change.
///
/// Spec: rp-013/p.27#1, rp-013/p.27#2, rp-013/p.27#6, rp-013/p.27#10
#[test]
fn an_update_sends_at_once_and_then_each_change() {
    for name in [SELECTED, SHORT] {
        let mut device = counter();
        assert_eq!(
            ask(&mut device, &begin(name)),
            [vec![0x01, 0x20, 0x00, 0x40, 0x20, 0x08]]
        );
        let first = moved(&mut device, 1.0, FRAME);
        // The blank bit cleared: the full form.
        assert_eq!(first, [vec![0x01, 0x20, 0x00, 0x00, 0x21, 0x08]]);
        assert_eq!(moved(&mut device, 2.0, 2 * FRAME), [vec![0x21, 0x22, 0x08]]);
        assert_eq!(
            moved(&mut device, 25.0, 3 * FRAME),
            [vec![0x01, 0x20, 0x00, 0x01, 0x20, 0x08]]
        );
    }
}

/// UPDATE RATE `41 01` is in frames, one by default.
///
/// Spec: rp-013/p.27#4, rp-013/p.27#8, rp-013/p.50#2
#[test]
fn updates_come_no_more_often_than_the_rate() {
    let mut device = counter();
    assert_eq!(
        ask(&mut device, &[0x42, 0x01, 0x41]),
        [vec![0x41, 0x01, 0x01]]
    );
    send(&mut device, &[0x40, 0x03, 0x41, 0x01, 0x03]).unwrap();
    let _ = ask(&mut device, &begin(SELECTED));
    assert_eq!(device.deadline(), None, "nothing has changed");
    // Two changes before three frames have passed.
    assert!(moved(&mut device, 1.0, FRAME).is_empty());
    assert!(moved(&mut device, 2.0, 2 * FRAME).is_empty());
    assert_eq!(device.deadline(), Some(at(3 * FRAME)));
    device.on_timeout(at(3 * FRAME));
    // Only the latest.
    assert_eq!(
        responses(&mut device),
        [vec![0x01, 0x20, 0x00, 0x00, 0x22, 0x08]]
    );
    assert_eq!(device.deadline(), None);
}

/// A READ between does not count as what UPDATE last sent.
///
/// Spec: rp-013/p.27#3
#[test]
fn only_a_difference_from_the_last_update_is_sent() {
    let mut device = counter();
    let _ = moved(&mut device, 1.0, 0);
    let _ = ask(&mut device, &begin(SELECTED));
    assert!(moved(&mut device, 1.0, FRAME).is_empty());
    let mut device = counter();
    let _ = moved(&mut device, 1.0, 0);
    let _ = ask(&mut device, &[0x40, 0x03, 0x41, 0x01, 0x03]);
    let _ = ask(&mut device, &begin(SELECTED));
    // There and back within the interval.
    assert!(moved(&mut device, 2.0, FRAME).is_empty());
    assert!(moved(&mut device, 1.0, 2 * FRAME).is_empty());
    device.on_timeout(at(4 * FRAME));
    assert!(responses(&mut device).is_empty());
}

/// Spec: rp-013/p.27#7, rp-013/p.28#3, rp-013/p.28#4, rp-013/p.25#6
#[test]
fn end_and_reset_take_fields_off_the_list() {
    let mut device = counter();
    let _ = ask(&mut device, &begin(SELECTED));
    // Listed already: sent at once, and still one entry.
    assert_eq!(ask(&mut device, &begin(SELECTED)).len(), 1);
    assert!(ask(&mut device, &[0x43, 0x02, 0x01, SELECTED]).is_empty());
    assert!(moved(&mut device, 1.0, FRAME).is_empty());
    // Not listed: no error.
    assert!(ask(&mut device, &[0x43, 0x02, 0x01, SELECTED]).is_empty());
    let no_error = [0x43, 0x04, 0x00, 0x00, 0x7F, 0x00];
    assert_eq!(ask(&mut device, &[0x42, 0x01, 0x43]), [no_error.to_vec()]);

    // END with `7F`, and MMC RESET, empty the list.
    for empties in [&[0x43, 0x02, 0x01, 0x7F][..], &[0x0D]] {
        let _ = ask(&mut device, &begin(SELECTED));
        let _ = ask(&mut device, empties);
        assert!(moved(&mut device, 7.0, 10 * FRAME).is_empty());
    }
}

/// RESPONSE ERROR is `42 <count> <name..>`.
///
/// Spec: rp-013/p.27#5, rp-013/p.6#7, rp-013/p.50#3, rp-013/p.50#4, rp-013/p.26#6
#[test]
fn an_unsupported_name_is_answered_once_and_the_rest_are_listed() {
    let mut device = counter();
    let sent = ask(&mut device, &[0x43, 0x03, 0x00, 0x1F, SELECTED]);
    assert_eq!(sent[0], [0x42, 0x01, 0x1F]);
    assert_eq!(sent[1][0], 0x01);
    assert_eq!(moved(&mut device, 1.0, FRAME).len(), 1);
    assert_eq!(
        ask(&mut device, &[0x42, 0x02, 0x1F, 0x44]),
        [vec![0x42, 0x01, 0x1F], vec![0x44, 0x01, 0x00]]
    );
}

/// The list holds any field, and a long answer goes in more than one message.
#[test]
fn a_read_of_many_fields_is_answered_in_full() {
    let mut device = device();
    let mut read = vec![0x42, 0x0F];
    read.extend(0x01..=0x0F);
    let sent = ask(&mut device, &read);
    assert!(sent.len() > 1);
    let names: Vec<u8> = sent
        .iter()
        .flat_map(|response| response.chunks(6).map(|field| field[0]))
        .collect();
    assert_eq!(names, (0x01..=0x0F).collect::<Vec<u8>>());
}
