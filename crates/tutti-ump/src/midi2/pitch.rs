//! The Q7.25 pitch of a Registered Per-Note Controller and a Note On attribute
//! (M2-104 section 7.4.15).

use tutti_midi1::channel_voice::NoteNumber;
use tutti_units::Semitones;

/// An unsigned fixed-point pitch: a MIDI note number with a fraction of a
/// semitone, stored as Q7.25 (7 integer bits, 25 fractional bits). Note On
/// Attribute #3 carries it as Q7.9 (section 7.4.15.3) and Registered Per-Note
/// Controller #3 as Q7.25 (section 7.4.15.2). Q7.9 widens by zero extension, which is
/// exact (M2-115 section 4), so one type holds both.
///
/// # Examples
///
/// ```
/// use tutti_ump::midi1::channel_voice::NoteNumber;
/// use tutti_ump::midi2::Pitch;
///
/// let pitch = Pitch::from(NoteNumber::new(60).unwrap());
/// assert_eq!(pitch.to_semitones().get(), 60.0);
/// assert_eq!(pitch.q7_9(), 60 << 9);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct Pitch(u32);

/// The pitch of a whole note number: `note << 25` in Q7.25.
impl From<NoteNumber> for Pitch {
    #[inline]
    fn from(note: NoteNumber) -> Self {
        Self(u32::from(note.get()) << 25)
    }
}

impl Pitch {
    /// The pitch of a Q7.9 word.
    #[inline]
    #[must_use]
    pub const fn from_q7_9(bits: u16) -> Self {
        Self((bits as u32) << 16)
    }

    /// The pitch of a Q7.25 word.
    #[inline]
    #[must_use]
    pub const fn from_q7_25(bits: u32) -> Self {
        Self(bits)
    }

    /// The Q7.25 word.
    #[inline]
    #[must_use]
    pub const fn q7_25(self) -> u32 {
        self.0
    }

    /// The Q7.9 word: the fraction below 9 bits is truncated, not rounded, so
    /// the word is the nearest one below the Q7.25 value.
    #[inline]
    #[must_use]
    pub const fn q7_9(self) -> u16 {
        (self.0 >> 16) as u16
    }

    /// The fractional MIDI note number as semitones above note 0: 69 is A4, and 0.5 above
    /// is a quarter tone up.
    #[inline]
    #[must_use]
    pub fn to_semitones(self) -> Semitones {
        Semitones::new(f64::from(self.0) / f64::from(1u32 << 25))
    }

    /// The pitch `offset` above this one (below it, for a negative one), rounded to the nearest
    /// Q7.25 step. It stops at either end of the word instead of wrapping.
    ///
    /// ```
    /// use tutti_ump::midi2::Pitch;
    /// use tutti_ump::midi1::channel_voice::NoteNumber;
    /// use tutti_ump::tutti_units::Semitones;
    ///
    /// let middle_c = Pitch::from(NoteNumber::new(60).unwrap());
    /// assert_eq!(middle_c.offset_by(Semitones::new(-0.5)).to_semitones().get(), 59.5);
    /// assert_eq!(middle_c.offset_by(Semitones::new(-96.0)).q7_25(), 0);
    /// ```
    #[must_use]
    pub fn offset_by(self, offset: Semitones) -> Self {
        let word = libm::round(f64::from(self.0) + offset.get() * f64::from(1u32 << 25));
        // Clamped to the word's ends, so the cast keeps the value.
        Self(word.clamp(0.0, f64::from(u32::MAX)) as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::Pitch;
    use tutti_midi1::channel_voice::NoteNumber;

    #[test]
    fn q7_9_is_widened_by_zero_extension() {
        for bits in [0u16, 1, 0x0200, 0x8C30, 0xFE00, 0xFFFF] {
            let p = Pitch::from_q7_9(bits);
            assert_eq!(p.q7_25(), u32::from(bits) << 16);
            assert_eq!(p.q7_9(), bits);
        }
    }

    #[test]
    fn the_note_number_is_the_integer_part_plus_the_fraction() {
        assert_eq!(Pitch::from_q7_9(60 << 9).to_semitones().get(), 60.0);
        assert_eq!(Pitch::from_q7_9((60 << 9) | 256).to_semitones().get(), 60.5);
        assert_eq!(Pitch::from_q7_25(69 << 25).to_semitones().get(), 69.0);
        assert_eq!(Pitch::from_q7_25(1 << 24).to_semitones().get(), 0.5);
        assert_eq!(Pitch::from_q7_25(127 << 25).to_semitones().get(), 127.0);
        assert_eq!(
            Pitch::from(NoteNumber::new(127).unwrap()),
            Pitch::from_q7_25(127 << 25)
        );
    }
}
