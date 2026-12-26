//! Reading a device's answer about the optional parts of a Profile.
//!
//! A device can be asked what a Profile's optional features are, or how many Channels it uses. Its
//! answer is a *Reply to Profile Details Inquiry* (M2-101 section 7.7), a few bytes with no label
//! of their own. What they mean follows from the Profile Id and the *Inquiry Target*, the number
//! that said which detail was asked (section 7.6). [`Reply::decode`] reads the bytes by that pair,
//! never by their length.

use crate::common::{Levels, Profile};
use crate::mpe;

use crate::note_on_orchestral_articulation::{
    self, DetailsError, ManufacturerSpecificSounds, NoteOn,
};
use crate::{drawbar_organ, drum_note_map};
use tutti_midi_ci::profile_configuration::details::InquiryTarget;
use tutti_midi_ci::profile_configuration::details::NumberOfMidiChannels;
use tutti_midi_ci::profile_configuration::id;
use tutti_midi_ci::seven_bit::SevenBitData;
use tutti_midi1::U14;

pub use crate::data::DataError;

/// The answer of a device about a detail of a Profile, as typed data.
///
/// It is the data of a Reply to Profile Details Inquiry (M2-101 section 7.7, Table 23). Use
/// [`Reply::decode`] to get one.
///
/// # Examples
///
/// See [`Reply::decode`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Reply {
    /// `Number of MIDI Channels` (M2-102 §2.5.1), the Registered Target of any
    /// Profile.
    NumberOfMidiChannels(NumberOfMidiChannels),
    /// The Drawbar Organ Profile's optional features (M2-121 §4.2).
    DrawbarOrgan(drawbar_organ::Features),
    /// The Default Drum Note Map Profile's optional features and sounds
    /// (M2-125 §7.1.3).
    DefaultDrumNoteMap(drum_note_map::Features),
    /// The Note On Orchestral Articulation Profile's features and Variations
    /// (M2-123 §9.1).
    NoteOnOrchestralArticulation(note_on_orchestral_articulation::OptionalFeaturesSupported),
    /// The Articulation Profile's custom sounds (M2-123 §9.2).
    ManufacturerSpecificSounds(ManufacturerSpecificSounds),
    /// The MPE Profile's optional features (M2-120 §3.7, Table 8).
    Mpe(mpe::Features),
}

/// Why the answer to a detail question could not be read.
///
/// [`Reply::decode`] returns it for data that answers a Reply to Profile Details Inquiry (M2-101
/// section 7.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// This crate has no type for this Profile and Inquiry Target.
    #[error("Inquiry Target {target:?} of Profile {profile:?} has no typed data")]
    Unsupported {
        /// The Profile Id of the reply.
        profile: id::Id,
        /// The Inquiry Target of the reply.
        target: InquiryTarget,
    },
    /// The data is not what the Profile defines for the Inquiry Target.
    #[error(transparent)]
    Data(#[from] DataError),
    /// The data is not what the Articulation Profile defines for the Inquiry Target.
    #[error(transparent)]
    NoteOnOrchestralArticulation(#[from] DetailsError),
}

impl Reply {
    /// Decodes the data of a reply to an inquiry for `target` of `profile`.
    ///
    /// It covers the Registered Target `Number of MIDI Channels` of any Profile,
    /// the Drawbar Organ (M2-121), Default Drum Note Map (M2-125) and Note On
    /// Orchestral Articulation (M2-123) Profiles, and the MPE Profile's
    /// Optional Features (M2-120).
    ///
    /// # Errors
    ///
    /// [`Error::Unsupported`] when the pair names no typed data here, and the
    /// Profile's own error when the data is not well-formed for it.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::seven_bit::SevenBitData;
    /// use tutti_midi_ci_profiles::common::Levels;
    /// use tutti_midi_ci_profiles::drawbar_organ::{Features, Level};
    /// use tutti_midi_ci_profiles::profile_details::{Error, Reply};
    /// use tutti_midi_ci::profile_configuration::details::InquiryTarget;
    /// use tutti_midi1::U14;
    ///
    /// // The data of an Optional Features reply with only the Soft Pedal bit set.
    /// let data = SevenBitData::<U14>::try_from(vec![0b1]).unwrap();
    /// let profile = Level::ExtendedFeatureSet.profile_id();
    /// let decoded = Reply::decode(&data, profile, Features::INQUIRY_TARGET);
    /// let expected = Features { soft_pedal: true, ..Features::default() };
    /// assert_eq!(decoded, Ok(Reply::DrawbarOrgan(expected)));
    ///
    /// // An Inquiry Target this crate has no type for is an error.
    /// let other = InquiryTarget::new(tutti_midi1::U7::new(0x55).unwrap());
    /// assert!(matches!(
    ///     Reply::decode(&data, profile, other),
    ///     Err(Error::Unsupported { .. })
    /// ));
    /// ```
    pub fn decode(
        data: &SevenBitData<U14>,
        profile: id::Id,
        target: InquiryTarget,
    ) -> Result<Self, Error> {
        if target == InquiryTarget::NUMBER_OF_CHANNELS {
            return data
                .as_number_of_midi_channels()
                .map(Self::NumberOfMidiChannels)
                .ok_or_else(|| {
                    DataError::Length {
                        expected: 4,
                        got: data.as_bytes().len(),
                    }
                    .into()
                });
        }
        let bytes = data.as_bytes();
        if drawbar_organ::Level::from_profile_id(profile).is_some()
            && target == drawbar_organ::Features::INQUIRY_TARGET
        {
            Ok(Self::DrawbarOrgan(drawbar_organ::Features::from_data(
                bytes,
            )?))
        } else if drum_note_map::Level::from_profile_id(profile).is_some()
            && target == drum_note_map::Features::INQUIRY_TARGET
        {
            Ok(Self::DefaultDrumNoteMap(
                drum_note_map::Features::from_data(bytes)?,
            ))
        } else if profile == mpe::Zone::PROFILE_ID && target == mpe::Features::INQUIRY_TARGET {
            Ok(Self::Mpe(mpe::Features::from_data(bytes)?))
        } else if profile == NoteOn::PROFILE_ID
            && target == note_on_orchestral_articulation::OptionalFeaturesSupported::INQUIRY_TARGET
        {
            Ok(Self::NoteOnOrchestralArticulation(
                note_on_orchestral_articulation::OptionalFeaturesSupported::from_data(bytes)?,
            ))
        } else if profile == NoteOn::PROFILE_ID
            && target == ManufacturerSpecificSounds::INQUIRY_TARGET
        {
            Ok(Self::ManufacturerSpecificSounds(
                ManufacturerSpecificSounds::from_data(bytes)?,
            ))
        } else {
            Err(Error::Unsupported { profile, target })
        }
    }
}

#[cfg(test)]
mod tests;
