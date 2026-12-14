//! The Profile Details Inquiry's Inquiry Target and the Registered Target Data Number of MIDI
//! Channels (M2-101 §7.6.1; M2-102 §2.5.1).

use tutti_midi1::{U7, U14};

use super::NumberOfChannels;
use crate::seven_bit::SevenBitData;

/// The Inquiry Target of the Profile Details Inquiry and its reply (M2-101 §7.6.1, Tables 22 and
/// 23): `0x00` to `0x3F` is Registered Target Data, `0x40` to `0x7F` Profile Specific Target
/// Data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InquiryTarget(U7);

impl InquiryTarget {
    /// `Number of MIDI Channels`, the one Registered Target of M2-102 §2.5.1.
    pub const NUMBER_OF_CHANNELS: Self = Self(U7::MIN);

    /// A target: any 7-bit value is one.
    #[must_use]
    pub const fn new(raw: U7) -> Self {
        Self(raw)
    }

    /// The target byte.
    #[must_use]
    pub const fn get(self) -> U7 {
        self.0
    }

    /// Whether it is Registered Target Data (`0x00` to `0x3F`), whose format is
    /// the same for every Profile.
    #[must_use]
    pub const fn is_registered(self) -> bool {
        self.0.get() < 0x40
    }
}

/// The Registered Target Data `Number of MIDI Channels` (M2-102 §2.5.1, Table 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NumberOfMidiChannels {
    /// The number of Channels currently in use by this Profile, 0 when it is
    /// not enabled.
    pub in_use: NumberOfChannels,
    /// The Maximum Number of Channels available for use by this Profile.
    pub maximum: NumberOfChannels,
}

impl NumberOfMidiChannels {
    /// The data of a reply to [`InquiryTarget::NUMBER_OF_CHANNELS`]: length 4.
    #[must_use]
    pub fn to_data(self) -> SevenBitData<U14> {
        let (in_use, maximum) = (U14::from(self.in_use), U14::from(self.maximum));
        SevenBitData::from([in_use.lsb(), in_use.msb(), maximum.lsb(), maximum.msb()])
    }
}

impl SevenBitData<U14> {
    /// The data read as [`NumberOfMidiChannels`], or `None` when it is not four bytes.
    /// It means that only for a reply to [`InquiryTarget::NUMBER_OF_CHANNELS`].
    #[must_use]
    pub fn as_number_of_midi_channels(&self) -> Option<NumberOfMidiChannels> {
        let [a, b, c, d] = self.as_bytes()[..] else {
            return None;
        };
        // The bytes are 7-bit: `SevenBitData::<U14>::try_from` refused any other.
        let count = |lsb: u8, msb: u8| U14::from_le_bytes([lsb, msb]).map(NumberOfChannels::from);
        Some(NumberOfMidiChannels {
            in_use: count(a, b)?,
            maximum: count(c, d)?,
        })
    }
}
