use super::default_tempo;
use crate::{Meta, MicrosPerQuarter};

/// SMF 1.0 section 2.2's default of 120 BPM is 500 000 us per quarter
/// (section 3.3: `FF 51 03 07 A1 20`).
#[test]
fn the_default_set_tempo_is_500_000_micros_per_quarter() {
    assert_eq!(
        default_tempo(),
        Meta::Tempo {
            micros_per_quarter: MicrosPerQuarter::new(500_000).unwrap(),
            extra: Box::default(),
        }
    );
}
