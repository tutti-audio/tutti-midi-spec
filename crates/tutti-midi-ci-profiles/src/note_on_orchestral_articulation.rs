//! The Note On Orchestral Articulation Profile: saying how a note is played.
//!
//! An *articulation* is the way a note is played, such as plucked, short or with a mute. While this
//! Profile is on for a Channel, the extra field of a Note On, its *attribute*, carries one.
//! [`NoteOn`] types it, and [`NoteOn::read`] reads it only then: with the Profile off, the Profile
//! defines nothing and the receiver chooses (M2-123 section 5.1). [`NoteOff`] says how a note ends.
//!
//! The Profile has one Channel per Profile and one level (M2-123 sections 3.1 and 3.2.2).
//! [`NoteOn::is_enabled_on`](crate::common::Profile::is_enabled_on) says whether another device has
//! it on.
//!
//! # Telling what a device can play
//!
//! A device answers two questions about its sounds (M2-123 section 9).
//! [`OptionalFeaturesSupported`] is the answer for Inquiry Target `0x01`: its optional features and
//! the *Variations* (alternative recordings) of each articulation of the eight standard
//! *Classifications* (families). [`ManufacturerSpecificSounds`] is the answer for Target `0x40`:
//! the six families a maker defines. [`SoundSet`] combines the two and picks a substitute for a
//! sound the device does not have (section 6.1).
//!
//! # Mutes and playing position
//!
//! [`MuteMessage`] and [`MuteState`] handle the mute controls, and [`PlayingPosition`] says where
//! on the instrument a note sounds (section 8).

use tutti_midi1::data_types::U4;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::midi2;
use tutti_units::Unit;

mod note;
mod orchestral;
pub mod subclass;

pub use note::{
    Articulation, Classification, CustomClassification, DeclaredEnding, Direction, Error, NoteOff,
    NoteOffSubclass, NoteOn, StringAssignment,
};
pub use orchestral::{
    MUTE_AMOUNT, MUTE_TYPE, MuteAmount, MuteError, MuteMessage, MuteState, MuteType, MuteTypeError,
    PlayingPosition,
};

use tutti_midi_ci::profile_configuration::details::InquiryTarget;
use tutti_midi_ci::profile_configuration::id;
use tutti_midi_ci::profile_configuration::initiator as ci_profile_initiator;

use crate::common::Profile;
use crate::common::level_one;
use crate::data::Bitmap;
use crate::profile_details::DataError;

/// The Profile Number Bank (M2-123 Table 4).
const BANK: U7 = U7::new(0x21).unwrap();
/// The Profile Number.
const NUMBER: U7 = U7::new(0x01).unwrap();

impl Profile for NoteOn {
    /// The Profile Id (M2-123 §3.2, Table 4): bank `0x21`, number `0x01`, version
    /// `0x01`, level `0x01`, the one Level §3.2.2 defines. The Profile works per channel
    /// (§3.1), so only a channel address counts.
    const PROFILE_ID: id::Id = level_one(BANK, NUMBER);
}

impl NoteOn {
    /// The articulation of a Note On received on `channel`.
    ///
    /// The outer `Option` is the Profile: `None` when it is not enabled on the
    /// channel, because the attribute is then the receiver's to interpret
    /// (§5.1). The inner `Result` is the attribute: the articulation, or why it
    /// is not one.
    ///
    /// # Errors
    ///
    /// When the Profile is enabled, the inner [`Error`] of
    /// [`NoteOn::try_from`]: the message is not a Note On, the
    /// attribute type is not an articulation's (a Sender with no articulation
    /// sends `0x00`, §5.1), or the attribute names a reserved Classification,
    /// Subclass or stroke or sets a reserved bit.
    #[must_use]
    pub fn read(
        table: &ci_profile_initiator::Table,
        channel: MidiChannel,
        note_on: &midi2::ChannelVoice,
    ) -> Option<Result<Self, Error>> {
        Self::is_enabled_on(table, channel).then(|| Self::try_from(note_on))
    }
}

/// How many Variations a device has of one articulation, from 0 to 16.
///
/// Zero means it has no sound for it (M2-123 Tables 23 and 25).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::note_on_orchestral_articulation::VariationCount;
///
/// assert_eq!(VariationCount::new(16).map(|count| count.get()), Some(16));
/// assert_eq!(VariationCount::new(17), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Default, Eq, PartialOrd, Ord, Hash, Unit)]
#[unit(range(
    what = "a Variation count within 0..=16",
    valid = |raw| raw <= 16
))]
pub struct VariationCount(u8);

/// The Variation counts of the 16 Subclasses of one family of articulations.
///
/// A *Subclass* is one articulation within a family (M2-123 Tables 23 and 25).
///
/// # Examples
///
/// See [`Declaration::set`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Declaration([VariationCount; 16]);

impl Declaration {
    /// Creates the counts from an array indexed by Subclass number: index 0 is Subclass `0x0`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::note_on_orchestral_articulation::{Declaration, VariationCount};
    /// use tutti_midi1::data_types::U4;
    ///
    /// let counts = Declaration::new([VariationCount::default(); 16]);
    /// assert_eq!(counts, Declaration::default());
    /// ```
    #[must_use]
    pub const fn new(counts: [VariationCount; 16]) -> Self {
        Self(counts)
    }

    /// Returns the count of one Subclass.
    ///
    /// # Examples
    ///
    /// See the example on [`set`](Self::set).
    #[must_use]
    pub const fn get(&self, subclass: U4) -> VariationCount {
        self.0[subclass.get() as usize]
    }

    /// Sets the count of one Subclass.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::note_on_orchestral_articulation::{Declaration, VariationCount};
    /// use tutti_midi1::data_types::U4;
    ///
    /// let mut counts = Declaration::default();
    /// counts.set(U4::masked(3), VariationCount::new(2).unwrap());
    /// assert_eq!(counts.get(U4::masked(3)).get(), 2);
    /// assert_eq!(counts.get(U4::masked(4)).get(), 0);
    /// ```
    pub const fn set(&mut self, subclass: U4, count: VariationCount) {
        self.0[subclass.get() as usize] = count;
    }
}

/// Why a device's answer about its articulations could not be read (M2-123 sections 9.1 and 9.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum DetailsError {
    /// The data is not the length the Inquiry Target defines, or sets a bit M2-123 Table 21
    /// reserves (D5 to D13).
    #[error(transparent)]
    Data(#[from] DataError),
    /// A Variation count is above 16.
    #[error("the Variation count {value} at byte {index} is above 16")]
    Count {
        /// The byte, from 0 in the data.
        index: usize,
        /// Its value.
        value: u8,
    },
}

/// The optional features of the Note On Orchestral Articulation Profile that a receiver supports
/// (M2-123 Table 21). The bitmap is 14 bits in two 7-bit bytes, D0 the least significant bit of
/// the first (Figure 7).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Features {
    /// D0: Registered Controller `0x20/0x22`, Orchestral Mute Type.
    pub mute_type: bool,
    /// D1: Registered Controller `0x20/0x23`, Orchestral Mute Amount.
    pub mute_amount: bool,
    /// D2: Registered Per-Note Controller `0x0C`, Playing Position.
    pub playing_position: bool,
    /// D3: the Note Off velocity sets the release time.
    pub note_off_velocity: bool,
    /// D4: the custom Classifications are discoverable by Inquiry Target `0x40`.
    pub manufacturer_specific_sounds_discovery: bool,
}

impl Features {
    /// D0 to D4; D5 to D13 are reserved.
    const DEFINED: u64 = 0x1F;

    fn to_bitmap(self) -> Bitmap {
        Bitmap::from([
            self.mute_type,
            self.mute_amount,
            self.playing_position,
            self.note_off_velocity,
            self.manufacturer_specific_sounds_discovery,
        ])
    }
}

impl From<Bitmap> for Features {
    fn from(bitmap: Bitmap) -> Self {
        Self {
            mute_type: bitmap.is_set(0),
            mute_amount: bitmap.is_set(1),
            playing_position: bitmap.is_set(2),
            note_off_velocity: bitmap.is_set(3),
            manufacturer_specific_sounds_discovery: bitmap.is_set(4),
        }
    }
}

/// A device's optional features and its sounds for the eight standard families.
///
/// It is the answer to Inquiry Target `0x01`, 130 bytes long (M2-123 section 9.1).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::note_on_orchestral_articulation::OptionalFeaturesSupported;
///
/// let data = OptionalFeaturesSupported::default().to_data();
/// assert_eq!(data.len(), OptionalFeaturesSupported::DATA_LEN);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct OptionalFeaturesSupported {
    /// The optional features supported.
    pub features: Features,
    sounds: [Declaration; 8],
}

/// Reads `N` Classification declarations of 16 count bytes each from `bytes`,
/// whose first byte is byte `base` of the Target Data.
fn read_counts<const N: usize>(
    bytes: &[u8],
    base: usize,
) -> Result<[Declaration; N], DetailsError> {
    let mut out = [Declaration::default(); N];
    let (declarations, _) = bytes.as_chunks::<16>();
    for (class, (counts, chunk)) in out.iter_mut().zip(declarations).enumerate() {
        for (subclass, &value) in chunk.iter().enumerate() {
            counts.0[subclass] = VariationCount::new(value).ok_or(DetailsError::Count {
                index: base + class * 16 + subclass,
                value,
            })?;
        }
    }
    Ok(out)
}

impl OptionalFeaturesSupported {
    /// Inquiry Target `0x01`, Profile Optional Features Supported (M2-123
    /// §9.1.1).
    pub const INQUIRY_TARGET: InquiryTarget = InquiryTarget::new(U7::new(0x01).unwrap());

    /// The Target Data length: the two bitmap bytes and 16 counts for each of
    /// eight Classifications.
    pub const DATA_LEN: usize = 2 + 8 * 16;

    /// Reads the Inquiry Target Data (§9.1.2, Tables 21 and 22).
    ///
    /// # Errors
    ///
    /// [`DetailsError`] for data that is not [`DATA_LEN`](Self::DATA_LEN)
    /// bytes, sets a reserved feature bit, or has a count above 16.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::note_on_orchestral_articulation::OptionalFeaturesSupported;
    ///
    /// let reply = OptionalFeaturesSupported::default();
    /// assert_eq!(OptionalFeaturesSupported::from_data(&reply.to_data()), Ok(reply));
    /// ```
    pub fn from_data(data: &[u8]) -> Result<Self, DetailsError> {
        let (bitmap, counts) = data
            .split_first_chunk::<2>()
            .filter(|_| data.len() == Self::DATA_LEN)
            .ok_or(DataError::Length {
                expected: Self::DATA_LEN,
                got: data.len(),
            })?;
        let features = Bitmap::read::<2>(bitmap, Features::DEFINED)?;
        Ok(Self {
            features: Features::from(features),
            sounds: read_counts(counts, 2)?,
        })
    }

    /// Creates the declaration of the features and the Variations of each Subclass of
    /// the Classifications `0x10` to `0x17`, in that order.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::note_on_orchestral_articulation::{
    ///     Classification, Declaration, Features, OptionalFeaturesSupported,
    /// };
    ///
    /// let reply = OptionalFeaturesSupported::new(Features::default(), [Declaration::default(); 8]);
    /// assert!(reply.counts(Classification::Core).is_some());
    /// ```
    #[must_use]
    pub const fn new(features: Features, sounds: [Declaration; 8]) -> Self {
        Self { features, sounds }
    }

    /// Returns the counts of a defined Classification (`0x10` to `0x17`), or `None` for
    /// a custom one, which [`ManufacturerSpecificSounds`] declares.
    ///
    /// # Examples
    ///
    /// See the example on [`new`](Self::new).
    #[must_use]
    pub const fn counts(&self, classification: Classification) -> Option<&Declaration> {
        match classification {
            Classification::Custom(_) => None,
            other => Some(&self.sounds[(other.attribute_type() - 0x10) as usize]),
        }
    }

    /// The Target Data of the reply (§9.1.2, Tables 21 and 22).
    ///
    /// ```
    /// use tutti_midi_ci_profiles::note_on_orchestral_articulation::OptionalFeaturesSupported;
    ///
    /// // The bitmap and 16 counts for each of eight Classifications.
    /// let data = OptionalFeaturesSupported::default().to_data();
    /// assert_eq!(data.len(), OptionalFeaturesSupported::DATA_LEN);
    /// assert_eq!(OptionalFeaturesSupported::DATA_LEN, 130);
    /// ```
    #[must_use]
    pub fn to_data(self) -> [u8; Self::DATA_LEN] {
        let mut out = [0; Self::DATA_LEN];
        let (bitmap, counts) = out.split_at_mut(2);
        bitmap.copy_from_slice(&self.features.to_bitmap().to_bytes::<2>());
        write_counts(&self.sounds, counts);
        out
    }
}

/// Writes the 16 count bytes of each of `classes` into `out`.
fn write_counts(classes: &[Declaration], out: &mut [u8]) {
    for (bytes, counts) in out.as_chunks_mut::<16>().0.iter_mut().zip(classes) {
        for (byte, count) in bytes.iter_mut().zip(counts.0) {
            *byte = count.get();
        }
    }
}

/// A device's sounds for the six families its maker defines, `0x1A` to `0x1F`.
///
/// It is the answer to Inquiry Target `0x40`, 96 bytes long (M2-123 section 9.2).
///
/// # Examples
///
/// See [`ManufacturerSpecificSounds::new`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ManufacturerSpecificSounds([Declaration; 6]);

impl ManufacturerSpecificSounds {
    /// Inquiry Target `0x40`, Profile Specific, Discover Manufacturer Specific
    /// Sounds (M2-123 §9.2.1).
    pub const INQUIRY_TARGET: InquiryTarget = InquiryTarget::new(U7::new(0x40).unwrap());

    /// The Target Data length: 16 counts for each of six Classifications.
    pub const DATA_LEN: usize = 6 * 16;

    /// Reads the Inquiry Target Data (§9.2.2, Tables 24 and 25).
    ///
    /// # Errors
    ///
    /// [`DetailsError`] for data that is not [`DATA_LEN`](Self::DATA_LEN) bytes or
    /// has a count above 16.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::note_on_orchestral_articulation::ManufacturerSpecificSounds;
    ///
    /// let reply = ManufacturerSpecificSounds::default();
    /// assert_eq!(ManufacturerSpecificSounds::from_data(&reply.to_data()), Ok(reply));
    /// ```
    pub fn from_data(data: &[u8]) -> Result<Self, DetailsError> {
        if data.len() != Self::DATA_LEN {
            return Err(DataError::Length {
                expected: Self::DATA_LEN,
                got: data.len(),
            }
            .into());
        }
        Ok(Self(read_counts(data, 0)?))
    }

    /// Creates the declaration for the Classifications `0x1A` to `0x1F`, in that order.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::note_on_orchestral_articulation::{
    ///     CustomClassification, Declaration, ManufacturerSpecificSounds,
    /// };
    ///
    /// let reply = ManufacturerSpecificSounds::new([Declaration::default(); 6]);
    /// assert_eq!(reply.counts(CustomClassification::Number11), &Declaration::default());
    /// ```
    #[must_use]
    pub const fn new(sounds: [Declaration; 6]) -> Self {
        Self(sounds)
    }

    /// Returns the counts of a custom Classification.
    ///
    /// # Examples
    ///
    /// See the example on [`new`](Self::new).
    #[must_use]
    pub const fn counts(&self, classification: CustomClassification) -> &Declaration {
        &self.0[(classification.get() - 0x1A) as usize]
    }

    /// The Target Data of the reply (§9.2.2, Tables 24 and 25).
    ///
    /// # Examples
    ///
    /// See the example on [`from_data`](Self::from_data).
    #[must_use]
    pub fn to_data(self) -> [u8; Self::DATA_LEN] {
        let mut out = [0; Self::DATA_LEN];
        write_counts(&self.0, &mut out);
        out
    }
}

/// One sound of a receiver: an articulation and the Variation of it (M2-123 §6.1, Table 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Sound {
    /// The Classification and Subclass.
    pub articulation: Articulation,
    /// The Variation within the Subclass.
    pub variation: U4,
}

/// The sounds a device has, with a substitute for one it does not have (M2-123 section 6.1).
///
/// # Examples
///
/// See [`SoundSet::fallback`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct SoundSet {
    details: OptionalFeaturesSupported,
    custom: ManufacturerSpecificSounds,
}

impl SoundSet {
    /// The sounds of a receiver. A receiver that does not declare its custom
    /// Classifications is [`ManufacturerSpecificSounds::default`]: it has none.
    #[must_use]
    pub const fn new(
        details: OptionalFeaturesSupported,
        custom: ManufacturerSpecificSounds,
    ) -> Self {
        Self { details, custom }
    }

    /// Returns how many Variations the receiver has of an articulation's Subclass.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::note_on_orchestral_articulation::{Articulation, SoundSet};
    ///
    /// // A receiver that declared nothing has no Variation of anything.
    /// assert_eq!(SoundSet::default().variations(Articulation::NORMAL).get(), 0);
    /// ```
    #[must_use]
    pub fn variations(&self, articulation: Articulation) -> VariationCount {
        let subclass = articulation.subclass();
        match articulation.classification() {
            Classification::Custom(custom) => self.custom.counts(custom).get(subclass),
            standard => self
                .details
                .counts(standard)
                .map_or_else(VariationCount::default, |counts| counts.get(subclass)),
        }
    }

    /// Returns the sound a receiver plays for a requested one (M2-123 §6.1), or `None` if it
    /// has not even the Normal sustain the Profile requires (§5.2.1).
    ///
    /// The first of these that the receiver has is used:
    ///
    /// 1. The requested Variation of the requested Subclass.
    /// 2. The first Variation of the same Subclass (§6.1 leaves the choice).
    /// 3. The same two steps for Subclass `0x0` of the same Classification.
    /// 4. The same two steps for Subclass `0x0` of Classification `0x10`, which the
    ///    specification calls Classification 1 (§4.1).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::note_on_orchestral_articulation::{
    ///     Articulation, ManufacturerSpecificSounds, OptionalFeaturesSupported, Features, Sound, SoundSet, Declaration,
    ///     VariationCount,
    /// };
    /// use tutti_midi1::data_types::U4;
    ///
    /// // A receiver with two Variations of the Normal sustain and nothing else.
    /// let mut counts = Declaration::default();
    /// counts.set(U4::masked(0), VariationCount::new(2).unwrap());
    /// let mut classes = [Declaration::default(); 8];
    /// classes[0] = counts;
    /// let set = SoundSet::new(OptionalFeaturesSupported::new(Features::default(), classes), ManufacturerSpecificSounds::default());
    ///
    /// // Variation 5 does not exist, so the first Variation plays.
    /// let wanted = Sound { articulation: Articulation::NORMAL, variation: U4::masked(5) };
    /// let played = set.fallback(wanted).unwrap();
    /// assert_eq!(played.variation, U4::masked(0));
    ///
    /// // A receiver that declares nothing has no Normal sustain, so nothing plays.
    /// assert_eq!(SoundSet::default().fallback(wanted), None);
    /// ```
    #[must_use]
    pub fn fallback(&self, wanted: Sound) -> Option<Sound> {
        let class = wanted.articulation.classification();
        let subclass_zero = Articulation::from_parts(class, U4::masked(0)).ok()?;
        [wanted.articulation, subclass_zero, Articulation::NORMAL]
            .into_iter()
            .find_map(|articulation| {
                let count = self.variations(articulation).get();
                (count > 0).then(|| Sound {
                    articulation,
                    variation: if wanted.variation.get() < count {
                        wanted.variation
                    } else {
                        U4::masked(0)
                    },
                })
            })
    }
}

#[cfg(test)]
mod tests;
