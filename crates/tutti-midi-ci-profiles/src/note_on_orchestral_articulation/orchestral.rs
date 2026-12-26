//! The mute and playing position controls of the articulation Profile (M2-123 section 8).
//!
//! A *mute* dampens an instrument's sound. [`MuteType`] chooses which mute and [`MuteAmount`] how
//! far it is closed; [`MuteState`] is a receiver's current choice. [`PlayingPosition`] says where
//! on the instrument a note sounds. Choosing a Mute Type also closes the mute fully, and only the
//! amount changes it afterwards (M2-123 sections 8.1.1 and 8.1.2). A reserved Mute Type value is
//! refused, never read as a default.

use tutti_midi_derive::WireEnum;
use tutti_midi1::U7;
use tutti_midi1::{channel_voice::NoteNumber, parameter_number::Rpn};
use tutti_ump::midi2;
use tutti_ump::midi2::ControlValue;
use tutti_ump::midi2::RegisteredPerNoteController;
use tutti_ump::reserved::MaybeReserved;

/// Registered Controller `0x20/0x22`, **Orchestral Mute Type** (M2-123 §8.1.1):
/// the subrange of the value selects the mute.
pub const MUTE_TYPE: Rpn = registered(0x20, 0x22);

/// Registered Controller `0x20/0x23`, **Orchestral Mute Amount** (M2-123 §8.1.2):
/// from fully open to fully closed.
pub const MUTE_AMOUNT: Rpn = registered(0x20, 0x23);

/// The address of the literal `bank` and `index`, which a constant checks at
/// compile time.
const fn registered(bank: u8, index: u8) -> Rpn {
    Rpn::new(U7::new(bank).unwrap(), U7::new(index).unwrap())
}

/// Registered Per-Note Controller 12, Playing Position (M2-123 §8.2). M2-104's
/// Table 22 reserves it, so the decoder reads it as a reserved controller.
const PLAYING_POSITION: u8 = 12;

/// Where on the instrument a note sounds, from the bridge to the nut.
///
/// It is the 32-bit value of the Registered Per-Note Controller `0x0C` (M2-123 section 8.2, Table
/// 20). Each instrument has its normal position at [`NORMAL`](Self::NORMAL).
///
/// # Examples
///
/// See [`PlayingPosition::to_voice`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PlayingPosition(ControlValue);

impl PlayingPosition {
    /// `0x00000000`: at the bridge for a bowed or plucked instrument, at the
    /// center for drums and cymbals.
    pub const BRIDGE: Self = Self(ControlValue::MIN);
    /// `0x80000000`, the default: where the instrument is ordinarily played.
    pub const NORMAL: Self = Self(ControlValue::CENTER);
    /// `0xFFFFFFFF`: at the nut for a bowed or plucked instrument, at the rim
    /// for drums and cymbals.
    pub const NUT: Self = Self(ControlValue::MAX);

    /// Creates a position from its 32-bit value; every value is one.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::note_on_orchestral_articulation::PlayingPosition;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// let middle = PlayingPosition::new(ControlValue::CENTER);
    /// assert_eq!(middle, PlayingPosition::NORMAL);
    /// assert_eq!(middle.get(), ControlValue::CENTER);
    /// ```
    #[must_use]
    pub const fn new(value: ControlValue) -> Self {
        Self(value)
    }

    /// Returns the 32-bit value.
    ///
    /// # Examples
    ///
    /// See the example on [`new`](Self::new).
    #[must_use]
    pub const fn get(self) -> ControlValue {
        self.0
    }

    /// Returns the Registered Per-Note Controller message that sets the position of
    /// `note`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::channel_voice::NoteNumber;
    /// use tutti_midi_ci_profiles::note_on_orchestral_articulation::PlayingPosition;
    ///
    /// let note = NoteNumber::new(60).unwrap();
    /// let message = PlayingPosition::BRIDGE.to_voice(note);
    /// assert_eq!(PlayingPosition::from_voice(&message), Some((note, PlayingPosition::BRIDGE)));
    /// ```
    #[must_use]
    pub fn to_voice(self, note: NoteNumber) -> midi2::ChannelVoice {
        midi2::ChannelVoice::RegisteredPerNoteController {
            note,
            controller: MaybeReserved::<RegisteredPerNoteController>::from_raw(PLAYING_POSITION),
            value: self.0,
        }
    }

    /// Returns the note and position that a Registered Per-Note Controller message sets, or
    /// `None` for any other message.
    ///
    /// # Examples
    ///
    /// See the example on [`to_voice`](Self::to_voice).
    #[must_use]
    pub const fn from_voice(message: &midi2::ChannelVoice) -> Option<(NoteNumber, Self)> {
        match message {
            midi2::ChannelVoice::RegisteredPerNoteController {
                note,
                controller: MaybeReserved::Reserved(controller),
                value,
            } if controller.get() == PLAYING_POSITION => Some((*note, Self(*value))),
            _ => None,
        }
    }
}

impl Default for PlayingPosition {
    fn default() -> Self {
        Self::NORMAL
    }
}

/// The subrange number of a 32-bit value of Table 19: the top five bits, each subrange 2^27 values
/// wide. The one place the position of the field is.
struct Subrange(u8);

impl Subrange {
    /// The shift of the subrange number in the value.
    const SHIFT: u32 = 27;

    /// The first value of the subrange.
    const fn first_value(self) -> u32 {
        (self.0 as u32) << Self::SHIFT
    }
}

/// The subrange `value` is in.
impl From<ControlValue> for Subrange {
    fn from(value: ControlValue) -> Self {
        // The top five bits of a 32-bit value are at most 31.
        Self((value.get() >> Self::SHIFT) as u8)
    }
}

/// Which mute is on, such as a cup or a practice mute.
///
/// The 32-bit value of Registered Controller `0x20/0x22` is split into 32 equal ranges, and each
/// range is one type (M2-123 section 8.1.1, Table 19). Every value in a range means the same. The
/// first 16 are named, the next 10 are reserved and the last 6 belong to the maker.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::note_on_orchestral_articulation::MuteType;
/// use tutti_ump::midi2::ControlValue;
///
/// assert_eq!(MuteType::try_from(ControlValue::MIN), Ok(MuteType::NoMute));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, WireEnum)]
pub enum MuteType {
    /// Subrange 0, `0x00000000..=0x07FFFFFF`: no mute, the default.
    #[default]
    #[wire(0)]
    NoMute,
    /// Subrange 1: for brass the straight mute, for strings and the rest the usual one.
    #[wire(1)]
    Straight,
    /// Subrange 2: practice mute.
    #[wire(2)]
    Practice,
    /// Subrange 3: cup mute.
    #[wire(3)]
    Cup,
    /// Subrange 4: wah-wah or Harmon mute, stem in.
    #[wire(4)]
    WahStemIn,
    /// Subrange 5: wah-wah or Harmon mute, stem extended.
    #[wire(5)]
    WahStemExtended,
    /// Subrange 6: wah-wah or Harmon mute, stem removed.
    #[wire(6)]
    WahStemRemoved,
    /// Subrange 7: plunger mute.
    #[wire(7)]
    Plunger,
    /// Subrange 8: bucket mute.
    #[wire(8)]
    Bucket,
    /// Subrange 9: mica mute.
    #[wire(9)]
    Mica,
    /// Subrange 10: solotone mute.
    #[wire(10)]
    Solotone,
    /// Subrange 11: whispa or whisper mute.
    #[wire(11)]
    Whispa,
    /// Subrange 12: hat.
    #[wire(12)]
    Hat,
    /// Subrange 13: hand.
    #[wire(13)]
    Hand,
    /// Subrange 14: stopped (transposing mute).
    #[wire(14)]
    Stopped,
    /// Subrange 15: into the stand.
    #[wire(15)]
    IntoTheStand,
    /// Subrange 26, `0xD0000000..=0xD7FFFFFF`: manufacturer specific mute 1.
    #[wire(26)]
    ManufacturerSpecificMute1,
    /// Subrange 27: manufacturer specific mute 2.
    #[wire(27)]
    ManufacturerSpecificMute2,
    /// Subrange 28: manufacturer specific mute 3.
    #[wire(28)]
    ManufacturerSpecificMute3,
    /// Subrange 29: manufacturer specific mute 4.
    #[wire(29)]
    ManufacturerSpecificMute4,
    /// Subrange 30: manufacturer specific mute 5.
    #[wire(30)]
    ManufacturerSpecificMute5,
    /// Subrange 31, `0xF8000000..=0xFFFFFFFF`: manufacturer specific mute 6.
    #[wire(31)]
    ManufacturerSpecificMute6,
}

/// A Mute Type value in one of the ten subranges Table 19 reserves,
/// `0x80000000..=0xCFFFFFFF`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("the mute type value {:#010x} is in a reserved subrange", .0.get())]
pub struct MuteTypeError(ControlValue);

impl MuteTypeError {
    /// The refused 32-bit value.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::note_on_orchestral_articulation::MuteType;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// let error = MuteType::try_from(ControlValue::new(0x8000_0000)).unwrap_err();
    /// assert_eq!(error.value(), ControlValue::new(0x8000_0000));
    /// ```
    #[must_use]
    pub const fn value(self) -> ControlValue {
        self.0
    }
}

/// Why a Registered Controller message is not a mute message (M2-123 §8.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum MuteError {
    /// The message is not Registered Controller `0x20/0x22` or `0x20/0x23`.
    #[error("the message is not an Orchestral Mute Type or Mute Amount")]
    NotAMuteMessage,
    /// The Mute Type value is in a reserved subrange.
    #[error(transparent)]
    Reserved(MuteTypeError),
}

impl MuteType {
    /// The first value of the subrange: what a sender writes, since every value
    /// of a subrange means the same.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::note_on_orchestral_articulation::MuteType;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// // Subrange 3 starts at 3 * 2^27.
    /// assert_eq!(MuteType::Cup.value(), ControlValue::new(0x1800_0000));
    /// ```
    #[must_use]
    pub const fn value(self) -> ControlValue {
        ControlValue::new(Subrange(self.get()).first_value())
    }
}

impl TryFrom<ControlValue> for MuteType {
    type Error = MuteTypeError;

    /// The Mute Type of a 32-bit value.
    ///
    /// # Errors
    ///
    /// [`MuteTypeError`] for a value in a reserved subrange.
    fn try_from(value: ControlValue) -> Result<Self, MuteTypeError> {
        Self::new(Subrange::from(value).0).ok_or(MuteTypeError(value))
    }
}

/// How far a mute is closed, from fully open to fully closed (M2-123 section 8.1.2, Figure 4).
///
/// A mute with only one position of use is [`CLOSED`](Self::CLOSED).
///
/// # Examples
///
/// See [`MuteAmount::new`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MuteAmount(ControlValue);

impl MuteAmount {
    /// `0x00000000`: fully open, off.
    pub const OPEN: Self = Self(ControlValue::MIN);
    /// `0xFFFFFFFF`: fully closed, muted or dampened. The default.
    pub const CLOSED: Self = Self(ControlValue::MAX);

    /// An amount from its 32-bit value; every value is one.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::note_on_orchestral_articulation::MuteAmount;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// let closed = MuteAmount::new(ControlValue::MAX);
    /// assert_eq!(closed, MuteAmount::CLOSED);
    /// assert_eq!(closed.get(), ControlValue::MAX);
    /// ```
    #[must_use]
    pub const fn new(value: ControlValue) -> Self {
        Self(value)
    }

    /// The 32-bit value.
    ///
    /// # Examples
    ///
    /// See the example on [`new`](Self::new).
    #[must_use]
    pub const fn get(self) -> ControlValue {
        self.0
    }
}

impl Default for MuteAmount {
    fn default() -> Self {
        Self::CLOSED
    }
}

/// A Registered Controller message of the mute controls (M2-123 §8.1.1, §8.1.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MuteMessage {
    /// Registered Controller `0x20/0x22`.
    Type(MuteType),
    /// Registered Controller `0x20/0x23`.
    Amount(MuteAmount),
}

impl MuteMessage {
    /// Returns the Registered Controller message.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::note_on_orchestral_articulation::{MuteMessage, MuteType};
    ///
    /// let message = MuteMessage::Type(MuteType::NoMute);
    /// assert_eq!(MuteMessage::try_from(&message.to_voice()), Ok(message));
    /// ```
    #[must_use]
    pub const fn to_voice(self) -> midi2::ChannelVoice {
        let (rc, value) = match self {
            Self::Type(kind) => (MUTE_TYPE, kind.value()),
            Self::Amount(amount) => (MUTE_AMOUNT, amount.get()),
        };
        midi2::ChannelVoice::RegisteredController {
            controller: rc,
            value,
        }
    }
}

impl TryFrom<&midi2::ChannelVoice> for MuteMessage {
    type Error = MuteError;

    /// Reads the mute message that a Registered Controller carries.
    ///
    /// # Errors
    ///
    /// [`MuteError::NotAMuteMessage`] for any other message, and
    /// [`MuteError::Reserved`] for a Mute Type whose value is in a reserved
    /// subrange; a caller that applies messages to a [`MuteState`] leaves it
    /// unchanged on either.
    fn try_from(message: &midi2::ChannelVoice) -> Result<Self, MuteError> {
        let midi2::ChannelVoice::RegisteredController { controller, value } = message else {
            return Err(MuteError::NotAMuteMessage);
        };
        if controller.bank() != MUTE_TYPE.bank() {
            return Err(MuteError::NotAMuteMessage);
        }
        match controller.index() {
            i if i == MUTE_TYPE.index() => match MuteType::try_from(*value) {
                Ok(kind) => Ok(Self::Type(kind)),
                Err(error) => Err(MuteError::Reserved(error)),
            },
            i if i == MUTE_AMOUNT.index() => Ok(Self::Amount(MuteAmount(*value))),
            _ => Err(MuteError::NotAMuteMessage),
        }
    }
}

/// The mute a receiver currently has, and how far it is closed (M2-123 section 8.1).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::note_on_orchestral_articulation::{MuteState, MuteType};
///
/// assert_eq!(MuteState::default().mute_type, MuteType::NoMute);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct MuteState {
    /// The Mute Type, [`MuteType::NoMute`] by default.
    pub mute_type: MuteType,
    /// The Mute Amount, [`MuteAmount::CLOSED`] by default.
    pub amount: MuteAmount,
}

impl MuteState {
    /// Returns the state after applying `message`. A Mute Type message also sets the Amount to
    /// fully closed ([`MuteAmount::CLOSED`], M2-123 §8.1.1); an Amount message sets only itself.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::note_on_orchestral_articulation::{MuteAmount, MuteMessage, MuteState, MuteType};
    ///
    /// let open = MuteState::default().apply(MuteMessage::Amount(MuteAmount::OPEN));
    /// assert_eq!(open.amount, MuteAmount::OPEN);
    /// // Choosing a mute closes it again.
    /// assert_eq!(open.apply(MuteMessage::Type(MuteType::Cup)).amount, MuteAmount::CLOSED);
    /// ```
    #[must_use]
    pub const fn apply(self, message: MuteMessage) -> Self {
        match message {
            MuteMessage::Type(mute_type) => Self {
                mute_type,
                amount: MuteAmount::CLOSED,
            },
            MuteMessage::Amount(amount) => Self { amount, ..self },
        }
    }
}
