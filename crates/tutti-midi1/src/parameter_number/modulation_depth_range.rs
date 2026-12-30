//! The data of Modulation Depth Range, RPN 0/5 (CA-026; General MIDI 2 section 3.4.4).

use tutti_units::Cents;

use super::DataEntry;
use crate::U7;

/// Returns the range the data carries: semitones in the high byte, 100/128 cent steps in the low.
///
/// # Examples
///
/// The General MIDI 2 default is 50 cents:
///
/// ```
/// use tutti_midi1::{U7, parameter_number::{DataEntry, modulation_depth_range}};
/// use tutti_units::Cents;
///
/// let [high, low] = U7::array([0, 0x40]).unwrap();
/// let range = modulation_depth_range::from_data_entry(DataEntry::new(high, low));
/// assert_eq!(range, Cents::new(50.0));
/// assert_eq!(modulation_depth_range::to_data_entry(range), DataEntry::new(high, low));
/// ```
#[must_use]
pub fn from_data_entry(data: DataEntry) -> Cents {
    let (semitones, steps) = (f64::from(data.msb().get()), f64::from(data.lsb().get()));
    Cents::new(semitones * 100.0 + steps * 100.0 / 128.0)
}

/// Returns the data nearest `range`, clamped to what the data can carry.
///
/// See [`from_data_entry`] for an example.
#[must_use]
pub fn to_data_entry(range: Cents) -> DataEntry {
    // 127 semitones and 127 steps of 100/128 cents.
    let most = from_data_entry(DataEntry::new(U7::MAX, U7::MAX));
    let cents = range.get().clamp(0.0, most.get());
    let semitones = libm::floor(cents / 100.0);
    let steps = libm::round((cents - semitones * 100.0) * 128.0 / 100.0).min(127.0);
    DataEntry::new(U7::masked(semitones as u8), U7::masked(steps as u8))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// General MIDI 2 section 3.4.4: the default is 00H/40H, +/-50 cents, MSB 00H with LSB 08H
    /// is 6.25 cents, and MSB 01H with LSB 00H is a semitone.
    /// Spec: ca-026/rx/modulation-depth-range
    #[test]
    fn the_modulation_depth_range_follows_gm2() {
        let data_entry =
            |msb: u8, lsb: u8| DataEntry::new(U7::new(msb).unwrap(), U7::new(lsb).unwrap());
        assert_eq!(from_data_entry(data_entry(0, 0x40)), Cents::new(50.0));
        assert_eq!(from_data_entry(data_entry(0, 8)), Cents::new(6.25));
        assert_eq!(from_data_entry(data_entry(1, 0)), Cents::new(100.0));
        assert_eq!(to_data_entry(Cents::new(6.25)), data_entry(0, 8));
    }

    /// Every range the data carries comes back as the same data, the widest among them.
    #[test]
    fn a_range_is_written_as_the_data_it_was_read_from() {
        for msb in 0..=127 {
            for lsb in 0..=127 {
                let data = DataEntry::new(U7::masked(msb), U7::masked(lsb));
                assert_eq!(to_data_entry(from_data_entry(data)), data);
            }
        }
    }
}
