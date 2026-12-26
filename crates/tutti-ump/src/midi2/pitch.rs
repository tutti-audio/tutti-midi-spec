//! The exact pitch of a note, as sent by MIDI 2.0 (M2-104 section 7.4.15).

use tutti_midi1::channel_voice::NoteNumber;
use tutti_units::Semitones;

/// An exact pitch: a note number plus a fraction of a semitone.
///
/// Note number 69 is the A above middle C, and 69.5 is a quarter tone above it. The value is
/// *Q7.25*: 7 bits for the whole note and 25 for the fraction.
///
/// Two messages carry a pitch. The Note On attribute sends it in 16 bits, Q7.9 (section
/// 7.4.15.3). Registered Per-Note Controller #3 sends it in 32 bits (section 7.4.15.2). Q7.9
/// widens exactly by adding zero bits (M2-115 section 4), so this one type covers both.
///
/// # Examples
///
/// ```
/// use tutti_ump::midi1::channel_voice::NoteNumber;
/// use tutti_ump::midi2::Pitch;
///
/// let middle_c = Pitch::from(NoteNumber::new(60).unwrap());
/// assert_eq!(middle_c.to_semitones().get(), 60.0);
/// assert_eq!(middle_c.q7_9(), 60 << 9);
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
    /// Creates a pitch from the 16-bit Q7.9 form.
    ///
    /// # Examples
    ///
    /// Half a semitone is bit 8:
    ///
    /// ```
    /// use tutti_ump::midi2::Pitch;
    ///
    /// let pitch = Pitch::from_q7_9((60 << 9) | 256);
    /// assert_eq!(pitch.to_semitones().get(), 60.5);
    /// ```
    #[inline]
    #[must_use]
    pub const fn from_q7_9(bits: u16) -> Self {
        Self((bits as u32) << 16)
    }

    /// Creates a pitch from the 32-bit Q7.25 form.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi2::Pitch;
    ///
    /// assert_eq!(Pitch::from_q7_25(69 << 25).to_semitones().get(), 69.0);
    /// ```
    #[inline]
    #[must_use]
    pub const fn from_q7_25(bits: u32) -> Self {
        Self(bits)
    }

    /// Returns the 32-bit Q7.25 form.
    ///
    /// See the example on [`from_q7_25`](Self::from_q7_25).
    #[inline]
    #[must_use]
    pub const fn q7_25(self) -> u32 {
        self.0
    }

    /// Returns the 16-bit Q7.9 form, rounded down.
    ///
    /// The fraction below 9 bits is cut off, so the result is never above the true pitch.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi2::Pitch;
    ///
    /// // The lowest 16 bits are lost.
    /// assert_eq!(Pitch::from_q7_25((60 << 25) + 0xFFFF).q7_9(), 60 << 9);
    /// ```
    #[inline]
    #[must_use]
    pub const fn q7_9(self) -> u16 {
        (self.0 >> 16) as u16
    }

    /// Returns the pitch in semitones above note 0.
    ///
    /// 69 is the A above middle C, and 69.5 is a quarter tone higher.
    ///
    /// # Examples
    ///
    /// See the example on [`Pitch`].
    #[inline]
    #[must_use]
    pub fn to_semitones(self) -> Semitones {
        Semitones::new(f64::from(self.0) / f64::from(1u32 << 25))
    }

    /// Returns this pitch moved by `semitones` whole notes, or `None` if it leaves the range.
    ///
    /// Use it when a note is moved to another key: the fraction of a semitone stays. Unlike
    /// [`offset_by`](Self::offset_by) it is exact and does not stop at the ends.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi2::Pitch;
    ///
    /// let quarter_sharp = Pitch::from_q7_9((60 << 9) | 256);
    /// assert_eq!(quarter_sharp.transposed(12), Some(Pitch::from_q7_9((72 << 9) | 256)));
    /// assert_eq!(quarter_sharp.transposed(-61), None);
    /// ```
    #[must_use]
    pub fn transposed(self, semitones: i8) -> Option<Self> {
        u32::try_from(i64::from(self.0) + (i64::from(semitones) << 25))
            .ok()
            .map(Self)
    }

    /// Returns the pitch moved by `offset` semitones, rounded to the nearest step.
    ///
    /// It stops at either end of the range instead of wrapping around.
    ///
    /// # Examples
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
