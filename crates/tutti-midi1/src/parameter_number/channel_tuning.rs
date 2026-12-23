//! The data of Channel Fine and Coarse Tuning, RPN 1 and 2 (RP-022; MIDI 1.0 Detailed
//! Specification, Registered Parameter Numbers).

use tutti_units::Semitones;

use super::DataEntry;
use crate::{U7, U14};

/// The displacement Channel Fine Tuning data carries: 14 bits centred at `0x2000`, a semitone
/// over the half range.
#[must_use]
pub fn fine_from_data_entry(data: DataEntry) -> Semitones {
    Semitones::new(f64::from(data.to_u14().get()) / 8192.0 - 1.0)
}

/// The Channel Fine Tuning data nearest `tuning`, clamped to the data's range.
#[must_use]
pub fn fine_to_data_entry(tuning: Semitones) -> DataEntry {
    let fourteen = libm::round((tuning.get() + 1.0) * 8192.0).clamp(0.0, 16_383.0);
    DataEntry::from_u14(U14::masked(fourteen as u16))
}

/// The displacement Channel Coarse Tuning data carries: whole semitones, the MSB centred at
/// 64. The LSB is not used.
#[must_use]
pub fn coarse_from_data_entry(data: DataEntry) -> Semitones {
    Semitones::new(f64::from(data.msb().get()) - 64.0)
}

/// The Channel Coarse Tuning data nearest `tuning`, clamped to the data's range.
#[must_use]
pub fn coarse_to_data_entry(tuning: Semitones) -> DataEntry {
    let msb = libm::round(tuning.get() + 64.0).clamp(0.0, 127.0);
    DataEntry::new(U7::masked(msb as u8), U7::MIN)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RPN 1: `0x2000` is no displacement, 0 a semitone down. RPN 2: the MSB 64 is none.
    /// Spec: rp-022/rx/tuning-data
    #[test]
    fn the_tunings_are_centred_and_read_back() {
        assert_eq!(
            fine_from_data_entry(DataEntry::from_u14(U14::CENTER)),
            Semitones::new(0.0)
        );
        assert_eq!(
            fine_from_data_entry(DataEntry::from_u14(U14::MIN)),
            Semitones::new(-1.0)
        );
        let up_two = DataEntry::new(U7::new(66).unwrap(), U7::new(9).unwrap());
        assert_eq!(coarse_from_data_entry(up_two), Semitones::new(2.0));
        assert_eq!(coarse_to_data_entry(Semitones::new(2.0)).msb().get(), 66);
        let half = Semitones::new(0.5);
        assert_eq!(fine_from_data_entry(fine_to_data_entry(half)), half);
    }
}
