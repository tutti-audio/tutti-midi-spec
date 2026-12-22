//! Song Position Pointer as a value of time (M1 p.27).

use tutti_midi1::U14;
use tutti_midi1::system;
use tutti_units::Beat;

/// M1 p.27: a Song Position counts the MIDI beats, each a sixteenth note, that
/// have elapsed, so a quarter note is 4, beat 2.0 is 8, and a position inside
/// a sixteenth is the count before it, never the one to come.
///
/// Spec: m1/song-position-pointer
#[test]
fn a_song_position_counts_the_sixteenths_that_have_elapsed() {
    let song_position = |beat: f64| system::Message::song_position(Beat::new(beat)).map(U14::get);
    assert_eq!(song_position(0.0), Some(0));
    assert_eq!(song_position(2.0), Some(8));
    assert_eq!(song_position(0.24), Some(0));
    assert_eq!(song_position(0.25), Some(1));
    assert_eq!(song_position(0.49), Some(1));
    assert_eq!(song_position(1.99), Some(7));
}

/// The pointer is 14 bits, 0 to 16383 sixteenths: the first and the last fit.
#[test]
fn a_song_position_is_some_at_both_edges_of_the_field() {
    assert_eq!(
        system::Message::song_position(Beat::ZERO),
        Some(U14::new(0).unwrap())
    );
    assert_eq!(
        system::Message::song_position(Beat::new(16_383.0 / 4.0)),
        Some(U14::MAX)
    );
    assert_eq!(U14::MAX.get(), 16_383);
    // Inside the last sixteenth the field holds, its count has elapsed.
    assert_eq!(
        system::Message::song_position(Beat::new(16_384.0 / 4.0 - 0.01)),
        Some(U14::MAX)
    );
}

/// A beat the 14-bit field cannot hold has no pointer: past the last
/// sixteenth, before the start, NaN and infinite, none clamped.
#[test]
fn a_song_position_is_none_past_the_field_before_zero_and_for_nan() {
    assert_eq!(system::Message::song_position(Beat::new(4096.0)), None);
    assert_eq!(system::Message::song_position(Beat::new(1.0e9)), None);
    assert_eq!(system::Message::song_position(Beat::new(-3.0)), None);
    assert_eq!(system::Message::song_position(Beat::new(-0.01)), None);
    assert_eq!(system::Message::song_position(Beat::new(f64::NAN)), None);
    assert_eq!(
        system::Message::song_position(Beat::new(f64::INFINITY)),
        None
    );
    assert_eq!(
        system::Message::song_position(Beat::new(f64::NEG_INFINITY)),
        None
    );
}
