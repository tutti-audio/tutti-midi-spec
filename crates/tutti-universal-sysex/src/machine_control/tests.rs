use super::*;
use crate::mtc;
use tutti_midi1::U7;
use tutti_music::SmpteFrameRate;
use tutti_units::Seconds;

/// **The transport commands are their RP-013 codes**: STOP `01`, PLAY `02`.
///
/// Spec: rp-013/p.2#1
#[test]
fn stop_and_play_are_their_command_codes() {
    assert_eq!(
        Sequence::<Command>::stop().as_slice(),
        [U7::new(0x01).unwrap()]
    );
    assert_eq!(
        Sequence::<Command>::play().as_slice(),
        [U7::new(0x02).unwrap()]
    );
}

/// **LOCATE (target) is `44 06 01` and a time code** (RP-013 p.29): 1:01:01
/// and 15 frames at 30 fps is `61 01 01 0F 00` (the rate code in the hours
/// byte, no subframes), and DEFERRED PLAY `03` follows when the device is to
/// play once it has got there.
///
/// Spec: rp-013/p.28#1
#[test]
fn locate_is_the_target_time_code_and_then_deferred_play() {
    let rate = mtc::Rate::Fps30;
    let (whole, fraction) = SmpteFrameRate::from(rate)
        .to_frames(Seconds::new(3661.5))
        .split()
        .expect("a time of day");
    let target = Position::from_frames(whole, fraction, rate).expect("a frame of the day");
    let locate = [0x44, 0x06, 0x01, 0x61, 0x01, 0x01, 0x0F, 0x00];
    let seven = |wire: &[u8]| wire.iter().map(|&b| U7::masked(b)).collect::<Vec<_>>();
    assert_eq!(
        Sequence::<Command>::locate(target, false).as_slice(),
        seven(&locate)
    );
    let mut played = locate.to_vec();
    played.push(0x03);
    assert_eq!(
        Sequence::<Command>::locate(target, true).as_slice(),
        seven(&played)
    );
}

/// **A message holds at most 48 data bytes of seven bits (RP-013 p.1)**: a byte
/// past the 48th is `TooLong`, a byte above 127 is `NotSevenBit`, and neither
/// changes the list.
///
/// Spec: rp-013/p.2#2
#[test]
fn a_list_refuses_the_49th_byte_and_a_byte_above_127_by_name() {
    let mut list = Sequence::<Command>::new();
    for _ in 0..MAX_DATA {
        list.push(&Command::Play).unwrap();
    }
    assert_eq!(
        list.push(&Command::Play),
        Err(BytesError::TooLong { max: MAX_DATA })
    );
    assert_eq!(list.as_slice().len(), MAX_DATA);

    let mut bytes = Bytes::EMPTY;
    assert_eq!(bytes.extend(&[0x01, 0x80]), Err(BytesError::NotSevenBit));
    assert_eq!(bytes.len(), 0);
    assert_eq!(
        bytes.extend(&[0x7F; MAX_DATA + 1]),
        Err(BytesError::TooLong { max: MAX_DATA })
    );
    assert_eq!(bytes.extend(&[0x7F; MAX_DATA]), Ok(()));
}

/// Every frame of a day is its own label at 25, 30 and 30000/1001 fps, and
/// a count before zero or at a day or more is no position: the day's last
/// frame is the last label, and one frame past it is refused.
///
/// Spec: rp-013/p.8#8
#[test]
fn from_frames_labels_every_frame_of_the_day_once_and_refuses_the_rest() {
    use tutti_units::TimecodeFrames;
    for rate in [
        mtc::Rate::Fps25,
        mtc::Rate::Fps30,
        mtc::Rate::Fps30DropFrame,
    ] {
        let day = i64::try_from(SmpteFrameRate::from(rate).frames_per_day()).unwrap();
        let none = TimecodeFrames::ZERO;
        for whole in 0..day {
            let position = Position::from_frames(whole, none, rate).expect("in the day");
            let label = position.label.time_code().timecode();
            assert!(label.hours() <= 23 && label.minutes() <= 59);
            assert!(label.seconds() <= 59 && label.frames() <= 29);
            assert_eq!(
                i64::try_from(label.frame_count()).unwrap(),
                whole,
                "{rate:?}"
            );
        }
        for whole in [-1, i64::MIN, day, day + 1, i64::MAX] {
            assert_eq!(
                Position::from_frames(whole, none, rate),
                None,
                "{rate:?} {whole}"
            );
        }
    }
}
