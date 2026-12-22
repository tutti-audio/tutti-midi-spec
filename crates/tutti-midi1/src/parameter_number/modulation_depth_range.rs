//! The data of Modulation Depth Range, RPN 5 (CA-026; General MIDI 2 section 3.4.4).

use tutti_units::Cents;

use super::DataEntry;
use crate::U7;

/// The range the data carries: the MSB in semitones and the LSB in steps of 100/128 cent.
#[must_use]
pub fn read(data: DataEntry) -> Cents {
    let (semitones, steps) = (f64::from(data.msb().get()), f64::from(data.lsb().get()));
    Cents::new(semitones * 100.0 + steps * 100.0 / 128.0)
}

/// The data nearest `range`, clamped to what the data carries.
#[must_use]
pub fn data(range: Cents) -> DataEntry {
    let cents = range.get().clamp(0.0, 12_700.0);
    let semitones = libm::floor(cents / 100.0);
    let steps = libm::round((cents - semitones * 100.0) * 128.0 / 100.0).min(127.0);
    DataEntry::new(U7::masked(semitones as u8), U7::masked(steps as u8))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// General MIDI 2 section 3.4.4: the default is 00H/40H, +/-50 cents, MSB 00H with LSB 08H
    /// is 6.25 cents, and MSB 01H with LSB 00H is a semitone.
    /// Spec: gm2/rx/modulation-depth-range, ca-026/rx/modulation-depth-range
    #[test]
    fn the_modulation_depth_range_follows_gm2() {
        let data_entry =
            |msb: u8, lsb: u8| DataEntry::new(U7::new(msb).unwrap(), U7::new(lsb).unwrap());
        assert_eq!(
            crate::gm2::DEFAULT_MODULATION_RANGE,
            read(data_entry(0, 0x40))
        );
        assert_eq!(read(data_entry(0, 8)), Cents::new(6.25));
        assert_eq!(read(data_entry(1, 0)), Cents::new(100.0));
        assert_eq!(data(Cents::new(6.25)), data_entry(0, 8));
    }
}
