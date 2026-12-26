//! Track bitmaps as a device changes them (RP-013 pp.11 and 26).

use tutti_midi1::U7;
use tutti_universal_sysex::machine_control::{AudioTrack, StandardTrackBitmap, Track};

fn bitmap(bytes: &[u8]) -> StandardTrackBitmap {
    let bytes: Vec<U7> = bytes.iter().map(|&byte| U7::new(byte).unwrap()).collect();
    StandardTrackBitmap::new(&bytes).unwrap()
}

fn bytes(bitmap: StandardTrackBitmap) -> Vec<u8> {
    bitmap.as_slice().iter().map(|byte| byte.get()).collect()
}

fn masked(start: &[u8], byte: u8, mask: u8, data: u8) -> Vec<u8> {
    let [byte, mask, data] = [byte, mask, data].map(|value| U7::new(value).unwrap());
    bytes(bitmap(start).masked(byte, mask, data))
}

/// MASKED WRITE changes the bits of the mask alone, in the one byte, lengthening the bitmap to
/// reach it; the reserved bit of the first byte stays zero.
///
/// Spec: rp-013/p.26#4
#[test]
fn a_mask_says_which_bits_change() {
    assert_eq!(masked(&[0x25, 0x11], 1, 0x0F, 0x06), [0x25, 0x16]);
    assert_eq!(masked(&[0x25], 2, 0x7F, 0x01), [0x25, 0x00, 0x01]);
    assert_eq!(masked(&[0x00], 0, 0x7F, 0x7F), [0x7D]);
    // The last byte a bitmap has, and one past it.
    assert_eq!(masked(&[], 45, 0x01, 0x01).len(), 46);
    assert_eq!(masked(&[0x01], 46, 0x01, 0x01), [0x01]);
}

/// The tracks two bitmaps share, and none for a bitmap of zero bytes.
#[test]
fn the_tracks_in_both() {
    let track = |number| Track::Audio(AudioTrack::new(number).unwrap());
    let has = bitmap(&[0x21, 0x03]);
    let asked = bitmap(&[0x65, 0x02, 0x7F]);
    let both = asked.common(has);
    assert!(both.contains(track(1)) && both.contains(track(4)));
    assert!(!both.contains(track(2)) && !both.contains(track(3)));
    assert_eq!(bytes(both), [0x21, 0x02, 0x00]);
    assert!(!both.is_empty());
    assert!(asked.common(StandardTrackBitmap::NONE).is_empty());
    assert!(bitmap(&[0, 0]).is_empty());
}
