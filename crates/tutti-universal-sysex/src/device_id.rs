//! A device's own Universal System Exclusive id, and who a message's header names (M1 p.40).

use tutti_midi1::U7;
use tutti_units::Unit;

/// A device's own Universal System Exclusive id: `00` to `7E`. `7F` is the
/// all-call (M1 p.40), which every device answers and none has as its own, so
/// [`new`](Self::new) refuses it; a message's header is a [`Recipient`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(
    what = "a device's own id (00 to 7E, not the all-call 7F)",
    valid = |raw| raw <= 0x7E
))]
pub struct SysexDeviceId(u8);

impl SysexDeviceId {
    /// The id a device that has none set takes: `00`.
    pub const DEFAULT: Self = Self::new(0).unwrap();
}

/// Who a Universal message's header names: every device (`7F`) or one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Recipient {
    /// The all-call, `7F` (M1 p.40).
    AllCall,
    /// The device with this id.
    Device(SysexDeviceId),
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
        match SysexDeviceId::new(id.get()) {
            Some(device) => Self::Device(device),
            None => Self::AllCall,
        }
    }
}

/// Who a message was addressed to, as the receiver sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Addressee {
    /// The all-call (`7F`).
    AllCall,
    /// The receiver's own id.
    Own,
}
