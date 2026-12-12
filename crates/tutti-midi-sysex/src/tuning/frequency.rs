//! [`TuningFrequency`]: one frequency data word of MTS.

use tutti_ump::{NoteNumber, U7, U14};
use tutti_units::{Real, Semitones, Unit};

/// Steps of a [`TuningFrequency`] in a semitone: the 14-bit fraction.
pub(super) const FRACTION_STEPS: u32 = 1 << 14;

/// One frequency data word of MTS: 21 bits, the semitone (7 bits) over the
/// fraction of a semitone (14 bits). See the frequency data format in the module docs.
///
/// `new` refuses a raw with a bit above the 21st; the raw is `semitone << 14 |
/// fraction`. [`NO_CHANGE`](Self::NO_CHANGE) (`7F 7F 7F`, the raw `0x1F_FFFF`)
/// is a value like any other; [`pitch`](Self::pitch) is `None` for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(
    what = "frequency data (21 bits)",
    valid = |raw| raw <= 0x1F_FFFF
))]
pub struct TuningFrequency(u32);

impl TuningFrequency {
    /// `7F 7F 7F`: no change (the instrument keeps what it has for the key).
    pub const NO_CHANGE: Self = Self(0x1F_FFFF);
    /// `7F 7F 7E`: the top of the range, the highest frequency a word names.
    pub const TOP: Self = Self(0x1F_FFFE);

    /// The word of `semitone` and `fraction` of a semitone above it.
    #[must_use]
    pub const fn from_parts(semitone: U7, fraction: U14) -> Self {
        Self((semitone.get() as u32) << 14 | fraction.get() as u32)
    }

    /// The equal-tempered semitone below (the first byte).
    #[must_use]
    pub const fn semitone(self) -> U7 {
        U7::masked((self.0 >> 14) as u8)
    }

    /// The fraction of a semitone above it, in `1/16384`ths (the other two
    /// bytes, 0.0061 cents each).
    #[must_use]
    pub const fn fraction(self) -> U14 {
        U14::masked((self.0 & 0x3FFF) as u16)
    }

    /// Equal temperament's word for `key`: the key itself, no fraction.
    #[must_use]
    pub const fn equal(key: NoteNumber) -> Self {
        Self((key.get() as u32) << 14)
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

    /// The word nearest `pitch` (semitones above note 0), saturating at note 0
    /// and at [`TOP`](Self::TOP); a NaN is note 0. Never
    /// [`NO_CHANGE`](Self::NO_CHANGE).
    #[must_use]
    pub fn nearest(pitch: Semitones) -> Self {
        let steps = Real::round(pitch.get() * f64::from(FRACTION_STEPS));
        if steps.is_nan() || steps <= 0.0 {
            Self(0)
        } else if steps >= f64::from(Self::TOP.0) {
            Self::TOP
        } else {
            Self(steps as u32)
        }
    }
}
