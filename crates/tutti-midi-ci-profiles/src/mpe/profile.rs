//! The Profile Specific Data value of the MIDI-CI MPE Profile (M2-120) a receiver
//! declares: its [`MpeFeatures`], with the support values they hold.
//!
//! The zone the Profile enables is a [`ProfileZone`](crate::ProfileZone), and a
//! Group's zones together [`ZoneSet`](crate::ZoneSet).

use tutti_midi_ci::InquiryTarget;
use tutti_midi_derive::WireEnum;
use tutti_midi1::U7;

use crate::DataError;
use crate::data::Bitmap;

/// What a receiver supports of one of the two controls MPE can send at higher
/// resolution (M2-120 Table 8): Channel Pressure or the Third Dimension of
/// Control.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ControllerSupport {
    /// The control is not used.
    #[wire(0x00)]
    Unsupported,
    /// The Control Change form only: Channel Pressure, or Control Change 74.
    #[wire(0x01)]
    ControlChange,
    /// The bipolar Registered Controller form (M2-120 section 4.8).
    #[wire(0x02)]
    Bipolar,
}

/// What a receiver supports of Pitch Bend (M2-120 Table 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PitchBendSupport {
    /// Pitch Bend is not used.
    #[wire(0x00)]
    Unsupported,
    /// Pitch Bend is used.
    #[wire(0x01)]
    Supported,
}

/// The optional features a receiver declares in its Reply to a Profile
/// Details Inquiry for the Profile's Optional Features target (M2-120 section
/// 3.7, Table 8): the four-byte Inquiry Target Data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MpeFeatures {
    /// Whether the receiver responds to the Channel Response Type
    /// Notification ([`ChannelResponse`](crate::ChannelResponse)).
    pub channel_response_notification: bool,
    /// Pitch Bend.
    pub pitch_bend: PitchBendSupport,
    /// Channel Pressure.
    pub channel_pressure: ControllerSupport,
    /// The Third Dimension of Control.
    pub third_dimension: ControllerSupport,
}

impl Default for MpeFeatures {
    /// What a receiver that did not answer is taken to support: Pitch Bend,
    /// and Channel Pressure and the Third Dimension of Control in their
    /// Control Change forms (M2-120 section 4.8: MPE uses these three by
    /// default), and no Channel Response notification.
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl MpeFeatures {
    /// [`Default::default`], for a `const` context.
    pub(crate) const DEFAULT: Self = Self {
        channel_response_notification: false,
        pitch_bend: PitchBendSupport::Supported,
        channel_pressure: ControllerSupport::ControlChange,
        third_dimension: ControllerSupport::ControlChange,
    };

    /// The Inquiry Target of the Optional Features Details message (M2-120 Table 8).
    pub const INQUIRY_TARGET: InquiryTarget = InquiryTarget::new(U7::new(0x01).unwrap());

    /// The Target Data length: the bitmap byte and three enumerators.
    pub const DATA_LEN: usize = 4;

    /// `D0` of byte 1, the Channel Response Type Notification; the others are reserved.
    const FLAG_BITS: u64 = 0b1;

    /// Reads the Inquiry Target Data.
    ///
    /// # Errors
    ///
    /// [`DataError`] for anything but four bytes of defined values: a reserved bit in the
    /// bitmap or an undefined enumerator is refused, not read as the nearest feature.
    pub fn from_data(data: &[u8]) -> Result<Self, DataError> {
        let [flags, pitch_bend, pressure, third] = *data else {
            return Err(DataError::Length {
                expected: Self::DATA_LEN,
                got: data.len(),
            });
        };
        let flags = Bitmap::read::<1>(&[flags], Self::FLAG_BITS)?;
        let undefined = |index, value| DataError::Undefined { index, value };
        Ok(Self {
            channel_response_notification: flags.flag(0),
            pitch_bend: PitchBendSupport::new(pitch_bend).ok_or(undefined(1, pitch_bend))?,
            channel_pressure: ControllerSupport::new(pressure).ok_or(undefined(2, pressure))?,
            third_dimension: ControllerSupport::new(third).ok_or(undefined(3, third))?,
        })
    }
}

impl MpeFeatures {
    /// The Inquiry Target Data. The reserved bits of the bitmap are zero.
    #[must_use]
    pub fn to_data(self) -> [u8; Self::DATA_LEN] {
        let [flags] = Bitmap::of_flags([self.channel_response_notification]).to_bytes();
        [
            flags,
            self.pitch_bend.get(),
            self.channel_pressure.get(),
            self.third_dimension.get(),
        ]
    }
}

#[cfg(test)]
mod tests;
