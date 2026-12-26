//! Time codes as numbers: signed hundredths of a frame, the short form and the day.

use tutti_universal_sysex::machine_control::{
    Position, Sign, StandardShortTimeCode, StandardTimeCode, Subframes,
};
use tutti_universal_sysex::mtc::Rate;

/// An hour, a minute, a second, two frames and 3 hundredths at 25 frames a second is
/// `(3600 + 60 + 1) * 25 + 2` frames.
///
/// Spec: rp-013/p.8#2
#[test]
fn a_position_is_a_signed_count_of_hundredths_of_a_frame() {
    let size = ((3600 + 60 + 1) * 25 + 2) * 100 + 3;
    for (value, sign) in [(size, Sign::Positive), (-size, Sign::Negative)] {
        let at = Position::from_hundredths(value, Rate::Fps25);
        let time = at.label.time_code().timecode();
        assert_eq!(
            (time.hours(), time.minutes(), time.seconds(), time.frames()),
            (1, 1, 1, 2)
        );
        assert_eq!((at.subframes.get(), at.label.sign()), (3, sign));
        assert_eq!(at.to_hundredths(), value);
    }
}

#[test]
fn a_day_or_more_wraps_and_zero_is_positive() {
    let day = 24 * 3600 * 30 * 100;
    let at = Position::from_hundredths(-day, Rate::Fps30);
    assert_eq!((at.to_hundredths(), at.label.sign()), (0, Sign::Positive));
    let next = Position::from_hundredths(day + 7, Rate::Fps30);
    assert_eq!(next.to_hundredths(), 7);
}

/// Drop frame skips frame numbers 0 and 1 of minute 1, so 00:01:00:02 is frame 1800.
///
/// Spec: rp-013/p.10#1
#[test]
fn drop_frame_hundredths_count_the_frames_that_pass() {
    let at = Position::from_hundredths(1800 * 100, Rate::Fps30DropFrame);
    let time = at.label.time_code().timecode();
    assert_eq!((time.minutes(), time.seconds(), time.frames()), (1, 0, 2));
}

/// Spec: rp-013/p.8#2
#[test]
fn the_short_form_keeps_the_frames_the_sign_and_the_last_byte() {
    let code = StandardTimeCode::from(Position::from_hundredths(-(27 * 100 + 5), Rate::Fps30));
    let short = StandardShortTimeCode::from(code);
    assert_eq!(short.frames().get(), 27);
    assert_eq!(short.sign(), Sign::Negative);
    assert_eq!(short.tail(), code.tail);
    assert_eq!(Subframes::ZERO.get(), 0);
}
