use super::default_tempo;
use crate::smf::meta;
use crate::smf::meta::MicrosecondsPerQuarterNote;

/// SMF 1.0 section 2.2's default of 120 BPM is 500 000 us per quarter
/// (section 3.3: `FF 51 03 07 A1 20`).
#[test]
fn the_default_set_tempo_is_500_000_micros_per_quarter() {
    assert_eq!(
        default_tempo(),
        meta::Event::SetTempo(crate::smf::meta::SetTempo {
            microseconds_per_quarter_note: MicrosecondsPerQuarterNote::new(500_000).unwrap(),
            extra: Box::default(),
        })
    );
}

/// Two ticks the `f64` beat cannot tell apart (past 2^53) are refused as a tempo
/// map, not merged: the map's points are strictly increasing beats.
#[test]
fn tempo_changes_on_ticks_that_share_a_beat_are_not_a_tempo_map() {
    use super::tempo_map_of;
    use crate::Tick;
    use tutti_tempo::TempoError;
    use tutti_ump::utility::TicksPerQuarterNote;
    use tutti_units::Bpm;

    let tpq = TicksPerQuarterNote::new(1).unwrap();
    let bpm = Bpm::new(90.0).unwrap();
    let at = Tick::new(1 << 60);
    let changes = vec![(at, bpm), (at.checked_add(1).unwrap(), bpm)];
    assert_eq!(
        tempo_map_of(tpq, changes).err(),
        Some(TempoError::BadOrder(2))
    );
}
