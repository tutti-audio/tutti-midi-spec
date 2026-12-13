//! [`NumberOfChannels`]: the channel count of Mono Mode On (Table IV).

use tutti_units::Unit;

use crate::U7;

/// How many channels a Mono Mode On message (controller 126,
/// [`ControllerNumber::MONO_MODE_ON`](crate::control_change::ControllerNumber::MONO_MODE_ON)) asks a
/// device to use, counting up from the Basic Channel: 1 to 16, or 0 for one channel per voice, as
/// many as the device has, up to Channel 16 (MIDI 1.0 Detailed Specification, Channel Mode
/// Messages, Table IV and Omni-Off/Mono: "M, where M is the number of channels").
///
/// ```
/// use tutti_midi1::channel_mode::NumberOfChannels;
/// use tutti_midi1::U7;
///
/// let four = NumberOfChannels::new(4).unwrap();
/// assert_eq!(NumberOfChannels::from_data_byte(four.to_data_byte()), Some(four));
/// assert_eq!(four.to_data_byte(), U7::new(4).unwrap());
/// assert_eq!(NumberOfChannels::new(17), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(min = 0, max = 16))]
pub struct NumberOfChannels(u8);

impl NumberOfChannels {
    /// `0`: "the number of channels equals the number of voices in the receiver" (Table IV).
    pub const NUMBER_OF_VOICES: Self = Self(0);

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
