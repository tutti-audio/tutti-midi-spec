//! The data of Channel Fine and Coarse Tuning, RPN 0/1 and 0/2 (RP-022; MIDI 1.0 Registered
//! Parameter Numbers).

use tutti_units::Semitones;

use super::DataEntry;
use crate::{U7, U14};

/// Returns how far Channel Fine Tuning data moves the pitch.
///
/// It is 14 bits centred at `0x2000`, one semitone either way.
///
/// # Examples
///
/// ```
/// use tutti_midi1::{U14, parameter_number::{DataEntry, channel_tuning}};
/// use tutti_units::Semitones;
///
/// let centre = DataEntry::from_u14(U14::CENTER);
/// assert_eq!(channel_tuning::fine_from_data_entry(centre), Semitones::new(0.0));
/// let lowest = DataEntry::from_u14(U14::MIN);
/// assert_eq!(channel_tuning::fine_from_data_entry(lowest), Semitones::new(-1.0));
/// ```
#[must_use]
pub fn fine_from_data_entry(data: DataEntry) -> Semitones {
    Semitones::new(f64::from(data.to_u14().get()) / 8192.0 - 1.0)
}

/// Returns the Channel Fine Tuning data nearest `tuning`, clamped to the data's range.
///
/// # Examples
///
/// A quarter tone up, then back:
///
/// ```
/// use tutti_midi1::parameter_number::channel_tuning;
/// use tutti_units::Semitones;
///
/// let data = channel_tuning::fine_to_data_entry(Semitones::new(0.5));
/// assert_eq!(channel_tuning::fine_from_data_entry(data), Semitones::new(0.5));
/// ```
#[must_use]
pub fn fine_to_data_entry(tuning: Semitones) -> DataEntry {
    let fourteen = libm::round((tuning.get() + 1.0) * 8192.0).clamp(0.0, 16_383.0);
    DataEntry::from_u14(U14::masked(fourteen as u16))
}

/// Returns how far Channel Coarse Tuning data moves the pitch, in whole semitones.
///
/// The high byte is centred at 64 and the low byte is not used.
///
/// # Examples
///
/// ```
/// use tutti_midi1::parameter_number::channel_tuning;
/// use tutti_units::Semitones;
///
/// let up_two = channel_tuning::coarse_to_data_entry(Semitones::new(2.0));
/// assert_eq!(up_two.msb().get(), 66);
/// assert_eq!(channel_tuning::coarse_from_data_entry(up_two), Semitones::new(2.0));
/// ```
#[must_use]
pub fn coarse_from_data_entry(data: DataEntry) -> Semitones {
    Semitones::new(f64::from(data.msb().get()) - 64.0)
}

/// Returns the Channel Coarse Tuning data nearest `tuning`, clamped to the data's range.
///
/// See [`coarse_from_data_entry`] for an example.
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
