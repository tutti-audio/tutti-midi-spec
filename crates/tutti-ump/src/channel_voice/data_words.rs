//! The 32-bit Control Change values that carry MIDI 1.0 data bytes: a Registered Parameter's data
//! (M2-104 section 7.4.7.1) and the channel count of Mono Mode On (section 7.4.6.1).

use tutti_midi1::U7;
use tutti_midi1::channel_mode::MonoChannels;
use tutti_midi1::controller::RegisteredData;

use super::ControlValue;

/// Converts the data bytes of a Registered Controller (RPN) to the 32-bit value of its MIDI 2.0
/// message: the MSB in the top 7 bits, the LSB in the 7 below, and the 18 bits under them zero
/// (M2-104 section 7.4.7.1, M2-115 section 4.1).
///
/// A controller whose data is the MSB alone (Coarse Tuning, Tuning Program Change, Tuning Bank
/// Select, the MPE member count) is `RegisteredData::new(msb, U7::MIN)`: the spec has the MSB "in
/// the most significant 7 bits" and the bits below "undefined and shall be ignored", which a
/// sender writes as zeros.
///
/// ```
/// use tutti_ump::midi1::U7;
/// use tutti_ump::midi1::controller::RegisteredData;
/// use tutti_ump::channel_voice::ControlValue;
///
/// // Coarse Tuning of 64 is the MSB alone: 0x40 << 25.
/// let coarse = RegisteredData::new(U7::new(0x40).unwrap(), U7::MIN);
/// assert_eq!(ControlValue::from(coarse), ControlValue::CENTER);
/// ```
impl From<RegisteredData> for ControlValue {
    #[inline]
    fn from(data: RegisteredData) -> Self {
        Self::new(u32::from(data.msb().get()) << 25 | u32::from(data.lsb().get()) << 18)
    }
}

/// The two fields in the top 14 bits of a 32-bit value; the 18 bits below them are ignored.
impl From<ControlValue> for RegisteredData {
    #[inline]
    fn from(value: ControlValue) -> Self {
        Self::new(
            value.to_u7(),
            U7::masked(u8::try_from(value.get() >> 18 & 0x7F).unwrap_or(0)),
        )
    }
}

/// The channel count in the top 7 bits of a Control Change 126 value, the other 25 zero.
impl From<MonoChannels> for ControlValue {
    #[inline]
    fn from(channels: MonoChannels) -> Self {
        RegisteredData::new(channels.to_data_byte(), U7::MIN).into()
    }
}

/// The count in the top 7 bits of a MIDI 2.0 Control Change 126's value, the other 25 ignored
/// (M2-104 section 7.4.6.1); the value past 16 is refused, as the MIDI 1.0 specification defines
/// no count beyond it.
impl TryFrom<ControlValue> for MonoChannels {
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
        let data = RegisteredData::from(ControlValue::new(0xFFFF_FFFF));
        assert_eq!((data.msb().get(), data.lsb().get()), (127, 127));
        assert_eq!(
            ControlValue::from(RegisteredData::from_u14(
                tutti_midi1::U14::new(0x2001).unwrap()
            ))
            .get(),
            0x2001 << 18
        );
        assert_eq!(
            ControlValue::from(RegisteredData::from(ControlValue::new(0x0003_FFFF))).get(),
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
            ControlValue::from(RegisteredData::new(u7(12), U7::MIN)).get(),
            0x1800_0000
        );
        // Then cents in the next 7 bits.
        assert_eq!(
            ControlValue::from(RegisteredData::new(u7(0), u7(1))).get(),
            0x0004_0000
        );
        assert_eq!(
            ControlValue::from(RegisteredData::new(U7::MAX, U7::MAX)).get(),
            0xFFFC_0000
        );
    }
}
