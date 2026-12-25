//! [`FrequencyData`]: one frequency data word of MTS.

use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::{U7, U14, data_types::U21};
use tutti_units::{Real, Semitones, Unit};

/// Steps of a [`FrequencyData`] in a semitone: the 14-bit fraction.
pub(super) const FRACTION_STEPS: u32 = U14::MAX.get() as u32 + 1;

/// One frequency data word of MTS: 21 bits, the semitone (7 bits) over the
/// fraction of a semitone (14 bits). See the frequency data format in the module docs.
///
/// `new` refuses a raw with a bit above the 21st; the raw is `semitone << 14 |
/// fraction`. [`NO_CHANGE`](Self::NO_CHANGE) (`7F 7F 7F`, the raw `0x1F_FFFF`)
/// is a value like any other; [`pitch`](Self::pitch) is `None` for it.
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
    /// `7F 7F 7F`: no change (the instrument keeps what it has for the key).
    pub const NO_CHANGE: Self = Self(0x1F_FFFF);
    /// `7F 7F 7E`: the top of the range, the highest frequency a word names.
    pub const TOP: Self = Self(0x1F_FFFE);

    /// The word of `semitone` and `fraction` of a semitone above it.
    #[must_use]
    pub const fn from_parts(semitone: U7, fraction: U14) -> Self {
        match U21::from_be_bytes([semitone.get(), fraction.msb().get(), fraction.lsb().get()]) {
            Some(word) => Self(word.get()),
            None => Self(0),
        }
    }

    /// The equal-tempered semitone below (the first byte).
    #[must_use]
    pub const fn semitone(self) -> U7 {
        self.bytes()[0]
    }

    /// The fraction of a semitone above it, in `1/16384`ths (the other two
    /// bytes, 0.0061 cents each).
    #[must_use]
    pub const fn fraction(self) -> U14 {
        let [_, msb, lsb] = self.bytes();
        U14::from_msb_lsb(msb, lsb)
    }

    /// Equal temperament's word for `key`: the key itself, no fraction.
    #[must_use]
    pub const fn equal_tempered(key: NoteNumber) -> Self {
        Self::from_parts(U7::masked(key.get()), U14::MIN)
    }

    /// The three data bytes `xx yy zz`, most significant first.
    const fn bytes(self) -> [U7; 3] {
        let [semitone, msb, lsb] = U21::masked(self.0).to_be_bytes();
        [U7::masked(semitone), U7::masked(msb), U7::masked(lsb)]
    }

    /// Whether this is [`NO_CHANGE`](Self::NO_CHANGE).
    #[must_use]
    pub const fn is_no_change(self) -> bool {
        self.0 == Self::NO_CHANGE.0
    }

    /// The pitch the word names, in semitones above MIDI note 0 (note 69, `45
    /// 00 00`, is 69, A440 at master tuning's centre); `None` for no change.
    #[must_use]
    pub fn pitch(self) -> Option<Semitones> {
        (!self.is_no_change())
            .then(|| Semitones::new(f64::from(self.0) / f64::from(FRACTION_STEPS)))
    }

    /// The word nearest `pitch` (semitones above note 0), or `None` where no word
    /// names it: the nearest step of 1/16384 semitone is below note 0 or above
    /// [`TOP`](Self::TOP), or the pitch is a NaN. Never
    /// [`NO_CHANGE`](Self::NO_CHANGE); nothing is saturated, as
    /// [`nearest`](Self::nearest) does.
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

    /// The word nearest `pitch` (semitones above note 0), saturating at note 0
    /// and at [`TOP`](Self::TOP); a NaN is note 0. Never
    /// [`NO_CHANGE`](Self::NO_CHANGE).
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
