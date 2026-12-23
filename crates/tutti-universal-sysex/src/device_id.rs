//! A device's own Universal System Exclusive id, and who a message's header names (M1 p.40).

use tutti_midi1::U7;
use tutti_units::Unit;

/// The ID of one device, `0x00` to `0x7E`, that a Universal System Exclusive message can be sent
/// to. `0x7F` is not a device ID: it means "every device" (M1 p.40), see [`Recipient::AllCall`],
/// so [`new`](Self::new) refuses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(
    what = "a device's own id (00 to 7E, not the all-call 7F)",
    valid = |raw| raw <= 0x7E
))]
pub struct DeviceId(u8);

impl DeviceId {
    /// The id a device that has none set takes: `00`.
    pub const DEFAULT: Self = Self::new(0).unwrap();
}

/// Who a message is for: all devices, or one device.
///
/// Specification: M1 p.40, the "all call" device ID `7F`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Recipient {
    /// The all-call, `7F` (M1 p.40).
    AllCall,
    /// The device with this id.
    Device(DeviceId),
}

impl Recipient {
    /// The Device ID byte a message to this recipient carries: `7F` for the
    /// all-call.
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
