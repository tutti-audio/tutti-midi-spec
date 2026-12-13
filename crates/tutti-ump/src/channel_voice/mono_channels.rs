//! [`MonoChannels`]: the channel count of Mono Mode On.

use tutti_units::Unit;

use super::{ControlValue, RegisteredData};
use tutti_midi1::U7;

/// The channel count M of Mono Mode On, Control Change 126
/// ([`ControllerNumber::MONO_MODE_ON`](crate::channel_voice::ControllerNumber::MONO_MODE_ON); MIDI 1.0 Detailed Specification, Channel Mode
/// Messages, Omni-Off/Mono): `1..=16` channels from the Basic Channel, or `0`, which
/// assigns every voice the receiver has one channel each, up to Channel 16. The MIDI 2.0
/// Protocol carries it in the top 7 bits of the Control Change's 32-bit value (M2-104
/// §7.4.6.1).
///
/// ```
/// use tutti_ump::channel_voice::{ControlValue, MonoChannels};
/// use tutti_midi1::U7;
///
/// let four = MonoChannels::new(4).unwrap();
/// assert_eq!(four.to_value(), ControlValue::new(4 << 25));
/// assert_eq!(MonoChannels::from_value(four.to_value()), Some(four));
/// assert_eq!(four.to_data_byte(), U7::new(4).unwrap());
/// assert_eq!(MonoChannels::new(17), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(min = 0, max = 16))]
pub struct MonoChannels(u8);

impl MonoChannels {
    /// `0`: one channel for each voice of the receiver.
    pub const ALL_VOICES: Self = Self(0);

    /// The count in a MIDI 2.0 Control Change 126's value: its top 7 bits, the other 25
    /// ignored (M2-104 §7.4.6.1). `None` for a count past 16, which the MIDI 1.0
    /// specification does not define.
    #[must_use]
    pub fn from_value(value: ControlValue) -> Option<Self> {
        Self::new(value.to_u7().get())
    }

    /// The value that carries this count: the count in the top 7 bits, the other 25 zero.
    #[must_use]
    pub fn to_value(self) -> ControlValue {
        RegisteredData::new(self.to_data_byte(), U7::MIN).into()
    }

    /// The count in a MIDI 1.0 Control Change 126's data byte, or `None` for a count past
    /// 16.
    #[must_use]
    pub const fn from_data_byte(byte: U7) -> Option<Self> {
        Self::new(byte.get())
    }

    /// The data byte of a MIDI 1.0 Control Change 126 that carries this count.
    #[must_use]
    pub const fn to_data_byte(self) -> U7 {
        U7::masked(self.0)
    }
}
