//! The question about one detail of a Profile, and its answer (M2-101 §7.6.1; M2-102 §2.5.1).

use tutti_midi1::{U7, U14};

use super::NumberOfChannels;
use crate::seven_bit::SevenBitData;

/// Which detail a Profile Details Inquiry asks for.
///
/// `0x00` to `0x3F` mean the same for every Profile (Registered Target Data). `0x40` to `0x7F`
/// are the Profile's own (M2-101 §7.6.1, Tables 22 and 23).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::profile_configuration::details::InquiryTarget;
/// use tutti_midi1::U7;
///
/// assert!(InquiryTarget::NUMBER_OF_CHANNELS.is_registered());
/// let own = InquiryTarget::new(U7::new(0x40).unwrap());
/// assert!(!own.is_registered());
/// assert_eq!(own.get().get(), 0x40);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InquiryTarget(U7);

impl InquiryTarget {
    /// "How many MIDI Channels?", the one detail M2-102 §2.5.1 defines for every Profile.
    pub const NUMBER_OF_CHANNELS: Self = Self(U7::MIN);

    /// Creates a target. Any 7-bit value is one.
    ///
    /// See the [`InquiryTarget`] example.
    #[must_use]
    pub const fn new(raw: U7) -> Self {
        Self(raw)
    }

    /// Returns the target byte.
    ///
    /// See the [`InquiryTarget`] example.
    #[must_use]
    pub const fn get(self) -> U7 {
        self.0
    }

    /// Returns `true` for `0x00` to `0x3F`, whose meaning is the same for every Profile.
    ///
    /// See the [`InquiryTarget`] example.
    #[must_use]
    pub const fn is_registered(self) -> bool {
        self.0.get() < 0x40
    }
}

/// The answer to "how many MIDI Channels?" (M2-102 §2.5.1, Table 8).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::profile_configuration::NumberOfChannels;
/// use tutti_midi_ci::profile_configuration::details::NumberOfMidiChannels;
///
/// let answer = NumberOfMidiChannels {
///     in_use: NumberOfChannels::new(2).unwrap(),
///     maximum: NumberOfChannels::new(4).unwrap(),
/// };
/// let data = answer.to_data();
/// assert_eq!(data.as_bytes().len(), 4);
/// assert_eq!(data.as_number_of_midi_channels(), Some(answer));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NumberOfMidiChannels {
    /// Channels the Profile is using now, 0 when it is off.
    pub in_use: NumberOfChannels,
    /// The most it can use.
    pub maximum: NumberOfChannels,
}

impl NumberOfMidiChannels {
    /// Returns the answer as the four bytes of a reply to [`InquiryTarget::NUMBER_OF_CHANNELS`].
    ///
    /// See the [`NumberOfMidiChannels`] example.
    #[must_use]
    pub fn to_data(self) -> SevenBitData<U14> {
        let (in_use, maximum) = (U14::from(self.in_use), U14::from(self.maximum));
        SevenBitData::from([in_use.lsb(), in_use.msb(), maximum.lsb(), maximum.msb()])
    }
}

impl SevenBitData<U14> {
    /// Reads the bytes as [`NumberOfMidiChannels`], or `None` if there are not four.
    ///
    /// Only a reply to [`InquiryTarget::NUMBER_OF_CHANNELS`] means that.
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
