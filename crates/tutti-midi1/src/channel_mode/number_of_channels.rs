//! [`NumberOfChannels`]: how many channels Mono Mode On asks for (Table IV).

use tutti_units::Unit;

use crate::U7;

/// How many channels a Mono Mode On message asks a device to use, 0 to 16.
///
/// The channels count up from the *Basic Channel*, the one the device is set to. 0 means one
/// channel per voice, as many as the device has, up to Channel 16 (Table IV, "M, where M is the
/// number of channels"). The message is controller 126,
/// [`ControllerNumber::MONO_MODE_ON`](crate::control_change::ControllerNumber::MONO_MODE_ON).
///
/// # Examples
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
    /// 0: "the number of channels equals the number of voices in the receiver" (Table IV).
    pub const NUMBER_OF_VOICES: Self = Self(0);

    /// Returns the count in the data byte of a Control Change 126, or `None` above 16.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::{U7, channel_mode::NumberOfChannels};
    ///
    /// assert_eq!(NumberOfChannels::from_data_byte(U7::new(17).unwrap()), None);
    /// ```
    #[must_use]
    pub const fn from_data_byte(byte: U7) -> Option<Self> {
        Self::new(byte.get())
    }

    /// Returns the data byte of a Control Change 126 that carries this count.
    ///
    /// See [`NumberOfChannels`] for an example.
    #[must_use]
    pub const fn to_data_byte(self) -> U7 {
        U7::masked(self.0)
    }
}
