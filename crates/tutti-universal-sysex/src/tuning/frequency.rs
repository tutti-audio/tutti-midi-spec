//! [`FrequencyData`], one pitch of the MIDI Tuning Standard.

use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::{U7, U14, data_types::U21};
use tutti_units::{Real, Semitones, Unit};

/// Steps of a [`FrequencyData`] in a semitone: the 14-bit fraction.
pub(super) const FRACTION_STEPS: u32 = U14::MAX.get() as u32 + 1;

/// The pitch a key is tuned to, as MTS sends it: a semitone and a fraction above it.
///
/// The range runs from MIDI note 0 to just under note 128, in steps of about 0.0061 cents (a cent
/// is a hundredth of a semitone). One value, [`NO_CHANGE`](Self::NO_CHANGE) (`7F 7F 7F`, the raw
/// `0x1F_FFFF`), means "leave this key alone"; its [`pitch`](Self::pitch) is `None`.
///
/// The raw number is `semitone << 14 | fraction`, and `new` refuses a bit above the 21st.
///
/// # Examples
///
/// Note 69 is the A above middle C, 440 Hz at standard tuning:
///
/// ```
/// use tutti_universal_sysex::tuning::FrequencyData;
/// use tutti_units::Semitones;
///
/// let a = FrequencyData::checked_nearest(Semitones::new(69.0)).unwrap();
/// assert_eq!(a.semitone().get(), 69);
/// assert_eq!(a.fraction().get(), 0);
/// // Half a semitone higher is half the 14-bit fraction.
/// let quarter_tone = FrequencyData::nearest(Semitones::new(69.5));
/// assert_eq!(quarter_tone.fraction().get(), 0x2000);
/// assert_eq!(FrequencyData::NO_CHANGE.pitch(), None);
///
/// // Half way from note 69 to note 70.
/// use tutti_midi1::channel_voice::NoteNumber;
/// use tutti_midi1::{U7, U14};
/// let a = U7::new(69).unwrap();
/// let sharp = FrequencyData::from_parts(a, U14::CENTER);
/// assert_eq!((sharp.semitone(), sharp.fraction()), (a, U14::CENTER));
/// assert_eq!(sharp.pitch().unwrap().get(), 69.5);
/// let plain = FrequencyData::equal_tempered(NoteNumber::new(69).unwrap());
/// assert!(!plain.is_no_change());
/// assert!(FrequencyData::NO_CHANGE.is_no_change());
/// ```
///
/// Specification: MIDI Tuning Updated Specification, section "Frequency Data Format".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(
    what = "frequency data (21 bits)",
    valid = |raw| raw <= 0x1F_FFFF
))]
pub struct FrequencyData(u32);

impl FrequencyData {
    /// "No change" (`7F 7F 7F`): the instrument keeps what it has for the key.
    pub const NO_CHANGE: Self = Self(0x1F_FFFF);
    /// The highest pitch there is (`7F 7F 7E`).
    pub const TOP: Self = Self(0x1F_FFFE);

    /// Creates the pitch `fraction` of a semitone above `semitone`.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn from_parts(semitone: U7, fraction: U14) -> Self {
        match U21::from_be_bytes([semitone.get(), fraction.msb().get(), fraction.lsb().get()]) {
            Some(word) => Self(word.get()),
            None => Self(0),
        }
    }

    /// Returns the semitone below the pitch (the first byte).
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn semitone(self) -> U7 {
        self.bytes()[0]
    }

    /// Returns how far above that semitone, in 16384ths (0.0061 cents each).
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn fraction(self) -> U14 {
        let [_, msb, lsb] = self.bytes();
        U14::from_msb_lsb(msb, lsb)
    }

    /// Returns the standard pitch of `key`: the key itself, with no fraction.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn equal_tempered(key: NoteNumber) -> Self {
        Self::from_parts(U7::masked(key.get()), U14::MIN)
    }

    /// The three data bytes `xx yy zz`, most significant first.
    const fn bytes(self) -> [U7; 3] {
        let [semitone, msb, lsb] = U21::masked(self.0).to_be_bytes();
        [U7::masked(semitone), U7::masked(msb), U7::masked(lsb)]
    }

    /// Returns whether this is [`NO_CHANGE`](Self::NO_CHANGE).
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn is_no_change(self) -> bool {
        self.0 == Self::NO_CHANGE.0
    }

    /// Returns the pitch in semitones above MIDI note 0, or `None` for "no change".
    ///
    /// Note 69 (`45 00 00`) is 69, the A at 440 Hz when the Master Tuning is at its centre.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn pitch(self) -> Option<Semitones> {
        (!self.is_no_change())
            .then(|| Semitones::new(f64::from(self.0) / f64::from(FRACTION_STEPS)))
    }

    /// Returns the value nearest `pitch` (semitones above note 0), or `None` if there is none.
    ///
    /// There is none when the nearest step is below note 0 or above [`TOP`](Self::TOP), or `pitch`
    /// is a NaN. It never returns [`NO_CHANGE`](Self::NO_CHANGE). Unlike
    /// [`nearest`](Self::nearest), it does not clamp.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::tuning::FrequencyData;
    /// use tutti_units::Semitones;
    ///
    /// let a = FrequencyData::checked_nearest(Semitones::new(69.0));
    /// assert_eq!(a.and_then(FrequencyData::pitch), Some(Semitones::new(69.0)));
    /// assert_eq!(FrequencyData::checked_nearest(Semitones::new(-1.0)), None);
    /// assert_eq!(FrequencyData::checked_nearest(Semitones::new(128.0)), None);
    /// ```
    #[must_use]
    pub fn checked_nearest(pitch: Semitones) -> Option<Self> {
        let steps = Real::round(pitch.get() * f64::from(FRACTION_STEPS));
        // `steps` is a whole number in 0..=TOP where it is kept: the cast is exact.
        (0.0..=f64::from(Self::TOP.0))
            .contains(&steps)
            .then_some(Self(steps as u32))
    }

    /// Returns the value nearest `pitch`, clamped to note 0 and [`TOP`](Self::TOP).
    ///
    /// A NaN gives note 0. It never returns [`NO_CHANGE`](Self::NO_CHANGE).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::tuning::FrequencyData;
    /// use tutti_units::Semitones;
    ///
    /// assert_eq!(FrequencyData::nearest(Semitones::new(200.0)), FrequencyData::TOP);
    /// ```
    #[must_use]
    pub fn nearest(pitch: Semitones) -> Self {
        // Where no word names the pitch it is past one end, or a NaN.
        let end = if pitch.get() > 0.0 {
            Self::TOP
        } else {
            Self(0)
        };
        Self::checked_nearest(pitch).unwrap_or(end)
    }
}
