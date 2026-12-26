//! The 32-bit values that carry MIDI 1.0 data: a setting's data (M2-104 section 7.4.7.1) and the
//! channel count of Mono Mode On (section 7.4.6.1).

use tutti_midi1::U7;
use tutti_midi1::channel_mode::NumberOfChannels;
use tutti_midi1::parameter_number::DataEntry;

use super::ControlValue;

/// Converts the two data bytes of a standard setting (an RPN) into a 32-bit value.
///
/// The first byte (MSB) goes into the top 7 bits and the second (LSB) into the 7 below. The 18
/// bits under them are zero (M2-104 section 7.4.7.1, M2-115 section 4.1).
///
/// Some settings have the MSB alone: Coarse Tuning, Tuning Program Change, Tuning Bank Select
/// and the MPE member count. Use `DataEntry::new(msb, U7::MIN)`. The specification puts the MSB
/// "in the most significant 7 bits" and calls the bits below "undefined and shall be ignored",
/// so a sender writes zeros.
///
/// ```
/// use tutti_ump::midi1::U7;
/// use tutti_ump::midi1::parameter_number::DataEntry;
/// use tutti_ump::midi2::ControlValue;
///
/// // Coarse Tuning of 64 is the MSB alone: 0x40 << 25.
/// let coarse = DataEntry::new(U7::new(0x40).unwrap(), U7::MIN);
/// assert_eq!(ControlValue::from(coarse), ControlValue::CENTER);
/// ```
impl From<DataEntry> for ControlValue {
    #[inline]
    fn from(data: DataEntry) -> Self {
        Self::new(u32::from(data.msb().get()) << 25 | u32::from(data.lsb().get()) << 18)
    }
}

/// Reads the two data bytes from the top 14 bits of a 32-bit value. The 18 bits below them are
/// ignored.
impl From<ControlValue> for DataEntry {
    #[inline]
    fn from(value: ControlValue) -> Self {
        Self::new(
            value.to_u7(),
            U7::masked(u8::try_from(value.get() >> 18 & 0x7F).unwrap_or(0)),
        )
    }
}

/// Puts a channel count in the top 7 bits of a Control Change 126 value. The other 25 are zero.
impl From<NumberOfChannels> for ControlValue {
    #[inline]
    fn from(channels: NumberOfChannels) -> Self {
        DataEntry::new(channels.to_data_byte(), U7::MIN).into()
    }
}

/// Reads the channel count from the top 7 bits of a MIDI 2.0 Control Change 126.
///
/// The other 25 bits are ignored (M2-104 section 7.4.6.1). A count past 16 is refused, since
/// MIDI 1.0 defines none beyond it, and the error is the value itself.
impl TryFrom<ControlValue> for NumberOfChannels {
    type Error = ControlValue;

    #[inline]
    fn try_from(value: ControlValue) -> Result<Self, ControlValue> {
        Self::from_data_byte(value.to_u7()).ok_or(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two fields are the top 14 bits, and the 18 bits under them are ignored.
    /// Spec: m2-104/7.4.7.1#1
    #[test]
    fn registered_data_reads_the_top_fourteen_bits() {
        let data = DataEntry::from(ControlValue::new(0xFFFF_FFFF));
        assert_eq!((data.msb().get(), data.lsb().get()), (127, 127));
        assert_eq!(
            ControlValue::from(DataEntry::from_u14(tutti_midi1::U14::new(0x2001).unwrap())).get(),
            0x2001 << 18
        );
        assert_eq!(
            ControlValue::from(DataEntry::from(ControlValue::new(0x0003_FFFF))).get(),
            0
        );
    }

    /// The MSB sits in the top 7 bits and the LSB in the 7 below, the rest zero.
    /// Spec: m2-104/7.4.7.1#2
    #[test]
    fn registered_data_is_a_control_value_in_the_top_fourteen_bits() {
        let u7 = |v| U7::new(v).unwrap();
        // Pitch Bend Range of 12 semitones: "HCUs in the most significant 7 bits".
        assert_eq!(
            ControlValue::from(DataEntry::new(u7(12), U7::MIN)).get(),
            0x1800_0000
        );
        // Then cents in the next 7 bits.
        assert_eq!(
            ControlValue::from(DataEntry::new(u7(0), u7(1))).get(),
            0x0004_0000
        );
        assert_eq!(
            ControlValue::from(DataEntry::new(U7::MAX, U7::MAX)).get(),
            0xFFFC_0000
        );
    }
}
