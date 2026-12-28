//! The device ID in a Universal message: a device's own number, or "every device" (M1 p.40).

use tutti_midi1::U7;
use tutti_units::Unit;

/// The number of one device, `0x00` to `0x7E`.
///
/// Every Universal message names who it is for, so that several devices on one cable can be told
/// apart. `0x7F` is not a device's number: it means "every device" (M1 p.40,
/// [`Recipient::AllCall`]), so [`new`](Self::new) refuses it.
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::DeviceId;
///
/// assert!(DeviceId::new(0x7E).is_some());
/// assert!(DeviceId::new(0x7F).is_none());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(
    what = "a device's own id (00 to 7E, not the all-call 7F)",
    valid = |raw| raw <= 0x7E
))]
pub struct DeviceId(u8);

impl DeviceId {
    /// The ID of a device that has none set: `00`.
    pub const DEFAULT: Self = Self::new(0).unwrap();
}

/// Who a message is for: every device, or one.
///
/// Specification: M1 p.40, the "all call" device ID `7F`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Recipient {
    /// Every device (the "all call", `7F`, M1 p.40).
    AllCall,
    /// The device with this ID.
    Device(DeviceId),
}

impl Recipient {
    /// Returns the byte a message to this recipient carries: `7F` for all devices.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::{DeviceId, Recipient};
    ///
    /// assert_eq!(Recipient::AllCall.device_byte().get(), 0x7F);
    /// assert_eq!(Recipient::Device(DeviceId::DEFAULT).device_byte().get(), 0);
    /// ```
    #[must_use]
    pub const fn device_byte(self) -> U7 {
        match self {
            Self::AllCall => U7::MAX,
            Self::Device(device) => U7::masked(device.get()),
        }
    }
}

impl From<U7> for Recipient {
    /// The recipient a header byte names: `7F` is the all-call.
    fn from(id: U7) -> Self {
        match DeviceId::new(id.get()) {
            Some(device) => Self::Device(device),
            None => Self::AllCall,
        }
    }
}

impl From<DeviceId> for Recipient {
    /// The one device `id` names.
    fn from(id: DeviceId) -> Self {
        Self::Device(id)
    }
}
