//! Wire-width integers: a value of a stated range, so a field cannot hold one
//! the packet cannot carry.
//!
//! The public constructor refuses a value out of range, and no constructor
//! stores one. The codec builds a bit-width field from bits it has just masked,
//! through `masked`; a bounded value out of range it reads as a `Field::Reserved`.

mod attribute;
mod bend_value;
mod bounded_text;
pub(crate) mod ci_version;
mod control_value;
mod controller_number;
mod form;
mod jr_ticks;
mod manufacturer;
mod mono_channels;
mod note_velocity;
mod pitch_bend_sensitivity;
mod protocol;
mod reserved;
mod reset_all;
mod rpn;
pub(crate) mod scale;
mod septets;

pub use attribute::{Attribute, OtherAttribute, OtherAttributeError};
pub use bend_value::BendValue;
pub use bounded_text::{BoundedText, BoundedTextError};
pub use ci_version::CiVersion;
pub use control_value::ControlValue;
pub use controller_number::ControllerNumber;
pub use form::Form;
pub use jr_ticks::JrTicks;
pub use manufacturer::{ManufacturerBytesError, ManufacturerId};
pub use mono_channels::MonoChannels;
pub use note_velocity::NoteVelocity;
pub use pitch_bend_sensitivity::{BendCents, PitchBendSensitivity};
pub use protocol::Protocol;
pub use reserved::{Field, Reserved};
pub use reset_all::{ControllerReset, ResetAllControllers};
pub use rpn::{Nrpn, RegisteredData, Rpn};
pub use septets::{fits_in_septets, le7_bytes, le7_value, pack_word, unpack_word};

use tutti_music::Note;
use tutti_units::Unit;

/// A 4-bit value: an MDS id, a chord degree.
#[derive(Clone, Copy, Debug, PartialEq, Default, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 4))]
pub struct U4(u8);

/// A 7-bit data byte (`0..=127`): a velocity, a pressure, a program, a
/// controller value, a SysEx byte.
#[repr(transparent)]
#[derive(
    Clone, Copy, Debug, PartialEq, Default, Eq, PartialOrd, Ord, Hash, bytemuck::NoUninit, Unit,
)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 7))]
pub struct U7(u8);

/// A 14-bit value (`0..=16383`): a MIDI 1.0 pitch bend, a song position.
#[derive(Clone, Copy, Debug, PartialEq, Default, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 14))]
pub struct U14(u16);

/// A 21-bit value (`0..=0x1F_FFFF`): three 7-bit data bytes, as a MIDI Tuning
/// frequency, a Sample Dump period, length or loop point, or a channel mask
/// carries one (M1).
#[derive(Clone, Copy, Debug, PartialEq, Default, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 21))]
pub struct U21(u32);

/// A 28-bit value (`0..=0x0FFF_FFFF`): a MIDI-CI MUID, a 28-bit size.
#[derive(Clone, Copy, Debug, PartialEq, Default, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 28))]
pub struct U28(u32);

/// A MIDI note number on the wire (`0..=127`), not a musical pitch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 7))]
pub struct NoteNumber(u8);

/// The error converting a [`Note`] outside MIDI's `0..=127` note numbers to a
/// [`NoteNumber`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
#[error("{0} has no MIDI note number")]
pub struct NoteNumberError(pub Note);

/// MIDI's note-number encoding of a pitch: number 0 is C-1 and 69 is A4.
///
/// A [`Note`] is an absolute pitch (a class and a scientific-pitch octave, A4 =
/// 440 Hz), and M2-104 section 7.4.15.2 anchors note number 69 to A = 440 in a
/// 12-tone equal-tempered scale. The conversion is that anchor and a count of
/// semitones, so it depends on no manufacturer's octave naming (which of C3,
/// C4 is note 60).
impl From<NoteNumber> for Note {
    /// Every note number names a note, so this cannot fail.
    fn from(number: NoteNumber) -> Self {
        Note::from_semitones_above_c0(i32::from(number.get()) - MIDI_C0_OFFSET)
    }
}

impl TryFrom<Note> for NoteNumber {
    type Error = NoteNumberError;

    /// A note above G9 or below C-1 has no number and is refused.
    fn try_from(note: Note) -> Result<Self, Self::Error> {
        u8::try_from(note.semitones_above_c0() + MIDI_C0_OFFSET)
            .ok()
            .and_then(NoteNumber::new)
            .ok_or(NoteNumberError(note))
    }
}

/// MIDI note 0 is C-1, twelve semitones below C0.
const MIDI_C0_OFFSET: i32 = 12;
impl U14 {
    /// `0x2000`, a pitch bend at rest (M1).
    pub const CENTER: Self = Self::new(0x2000).unwrap();

    /// The value whose upper seven bits are `msb` and lower seven `lsb`: the
    /// inverse of [`msb`](Self::msb) and [`lsb`](Self::lsb).
    #[inline]
    #[must_use]
    pub const fn from_halves(msb: U7, lsb: U7) -> Self {
        Self((msb.get() as u16) << 7 | lsb.get() as u16)
    }

    /// The upper seven bits: the second data byte of a pitch bend or a song
    /// position.
    #[inline]
    #[must_use]
    pub const fn msb(self) -> U7 {
        U7::masked((self.0 >> 7) as u8)
    }

    /// The lower seven bits: the first data byte.
    #[inline]
    #[must_use]
    pub const fn lsb(self) -> U7 {
        U7::masked((self.0 & 0x7F) as u8)
    }

    /// The two 7-bit wire bytes, least significant first (the MIDI-CI and
    /// MIDI Tuning order).
    #[inline]
    #[must_use]
    pub const fn to_le7(self) -> [u8; 2] {
        [self.lsb().get(), self.msb().get()]
    }

    /// The value of a length, or `None` above 14 bits.
    #[inline]
    #[must_use]
    pub const fn from_len(len: usize) -> Option<Self> {
        if len <= Self::MAX.0 as usize {
            Some(Self(len as u16))
        } else {
            None
        }
    }

    /// The value of two 7-bit wire bytes, least significant first, or `None`
    /// when a byte has its top bit set.
    #[inline]
    #[must_use]
    pub const fn from_le7(bytes: [u8; 2]) -> Option<Self> {
        match (U7::new(bytes[0]), U7::new(bytes[1])) {
            (Some(lsb), Some(msb)) => Some(Self::from_halves(msb, lsb)),
            _ => None,
        }
    }
}

impl U21 {
    /// The three 7-bit wire bytes, least significant first (the order of the
    /// Sample Dump Standard's `ff ff ff`, "LSB first", M1 p.36).
    #[inline]
    #[must_use]
    pub const fn to_le7(self) -> [u8; 3] {
        [
            (self.0 & 0x7F) as u8,
            ((self.0 >> 7) & 0x7F) as u8,
            (self.0 >> 14) as u8,
        ]
    }

    /// The three 7-bit wire bytes, most significant first (the order of MIDI
    /// Tuning's frequency data `xx yy zz` and channel mask `ff gg hh`, M1
    /// p.47).
    #[inline]
    #[must_use]
    pub const fn to_be7(self) -> [u8; 3] {
        let [lsb, mid, msb] = self.to_le7();
        [msb, mid, lsb]
    }

    /// The value of three 7-bit wire bytes, least significant first, or `None`
    /// when a byte has its top bit set.
    #[inline]
    #[must_use]
    pub const fn from_le7(bytes: [u8; 3]) -> Option<Self> {
        if (bytes[0] | bytes[1] | bytes[2]) & 0x80 != 0 {
            return None;
        }
        Some(Self(
            (bytes[0] as u32) | (bytes[1] as u32) << 7 | (bytes[2] as u32) << 14,
        ))
    }

    /// The value of three 7-bit wire bytes, most significant first, or `None`
    /// when a byte has its top bit set.
    #[inline]
    #[must_use]
    pub const fn from_be7(bytes: [u8; 3]) -> Option<Self> {
        Self::from_le7([bytes[2], bytes[1], bytes[0]])
    }
}

impl U28 {
    /// The four 7-bit wire bytes, least significant first.
    #[inline]
    #[must_use]
    pub const fn to_le7(self) -> [u8; 4] {
        [
            (self.0 & 0x7F) as u8,
            ((self.0 >> 7) & 0x7F) as u8,
            ((self.0 >> 14) & 0x7F) as u8,
            (self.0 >> 21) as u8,
        ]
    }

    /// The value of a length, or `None` above 28 bits.
    #[inline]
    #[must_use]
    pub const fn from_len(len: usize) -> Option<Self> {
        if len <= Self::MAX.0 as usize {
            Some(Self(len as u32))
        } else {
            None
        }
    }

    /// The value of four 7-bit wire bytes, least significant first, or `None`
    /// when a byte has its top bit set.
    #[inline]
    #[must_use]
    pub const fn from_le7(bytes: [u8; 4]) -> Option<Self> {
        if (bytes[0] | bytes[1] | bytes[2] | bytes[3]) & 0x80 != 0 {
            return None;
        }
        Some(Self(
            (bytes[0] as u32)
                | (bytes[1] as u32) << 7
                | (bytes[2] as u32) << 14
                | (bytes[3] as u32) << 21,
        ))
    }
}

/// An unsigned fixed-point pitch: a MIDI note number with a fraction of a
/// semitone, stored as Q7.25 (7 integer bits, 25 fractional bits). Note On
/// Attribute #3 carries it as Q7.9 (§7.4.15.3) and Registered Per-Note
/// Controller #3 as Q7.25 (§7.4.15.2). Q7.9 widens by zero extension, which is
/// exact (M2-115 §4), so one type holds both.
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

    /// The fractional MIDI note number: 69.0 is A4, and 0.5 above is a
    /// quarter tone up.
    #[inline]
    #[must_use]
    pub fn note_number(self) -> f64 {
        f64::from(self.0) / f64::from(1u32 << 25)
    }
}

#[cfg(test)]
mod tests {
    use super::{Pitch, U14, U21, U28};

    #[test]
    fn a_u14_is_two_seven_bit_bytes_least_significant_first() {
        assert_eq!(U14::new(0x2001).unwrap().to_le7(), [0x01, 0x40]);
        assert_eq!(U14::new(0x3FFF).unwrap().to_le7(), [0x7F, 0x7F]);
        assert_eq!(U14::from_le7([0x01, 0x40]), Some(U14::new(0x2001).unwrap()));
        assert_eq!(U14::from_le7([0x80, 0]), None);
        assert_eq!(U14::from_le7([0, 0x80]), None);
    }

    /// M1 p.47, frequency data `0xxxxxxx 0abcdefg 0hijklmn`: three septets, most
    /// significant first, with `43 00 00` (A-440) and `42 7F 7F` (439.9984 Hz) in its examples.
    #[test]
    fn a_u21_is_three_seven_bit_bytes_most_significant_first() {
        assert_eq!(U21::from_be7([0x43, 0, 0]).map(U21::get), Some(0x43 << 14));
        assert_eq!(
            U21::from_be7([0x42, 0x7F, 0x7F]).map(U21::get),
            Some((0x43 << 14) - 1)
        );
        assert_eq!(U21::from_be7([0x7F; 3]), Some(U21::MAX));
        assert_eq!(U21::MAX.get(), 0x1F_FFFF);
        assert_eq!(U21::new(0x43 << 14 | 1).unwrap().to_be7(), [0x43, 0, 1]);
    }

    /// M1 p.36, Dump Header `ff ff ff`: the sample period in nanoseconds, "LSB first".
    /// A 44.1 kHz sample is 22 675 ns, `13 31 01`.
    #[test]
    fn a_u21_is_three_seven_bit_bytes_least_significant_first() {
        assert_eq!(U21::new(22_675).unwrap().to_le7(), [0x13, 0x31, 0x01]);
        assert_eq!(U21::from_le7([0x13, 0x31, 0x01]), U21::new(22_675));
        assert_eq!(U21::from_le7([0x7F; 3]), Some(U21::MAX));
        assert_eq!(U21::new(1 << 14).unwrap().to_le7(), [0, 0, 1]);
        for at in 0..3 {
            let mut bytes = [0u8; 3];
            bytes[at] = 0x80;
            assert_eq!(U21::from_le7(bytes), None);
            assert_eq!(U21::from_be7(bytes), None);
        }
        assert_eq!(U21::new(0x20_0000), None);
    }

    #[test]
    fn a_u28_is_four_seven_bit_bytes_least_significant_first() {
        assert_eq!(U28::new(0x0FFF_FFFF).unwrap().to_le7(), [0x7F; 4]);
        assert_eq!(U28::new(1 << 21).unwrap().to_le7(), [0, 0, 0, 1]);
        assert_eq!(
            U28::from_le7([1, 2, 3, 4]),
            Some(U28::new(1 | 2 << 7 | 3 << 14 | 4 << 21).unwrap())
        );
        assert_eq!(U28::new(0x1000_0000), None);
        for at in 0..4 {
            let mut bytes = [0u8; 4];
            bytes[at] = 0x80;
            assert_eq!(U28::from_le7(bytes), None);
        }
    }

    #[test]
    fn a_length_is_refused_above_the_width() {
        assert_eq!(U14::from_len(0x3FFF), Some(U14::MAX));
        assert_eq!(U14::from_len(0x4000), None);
        assert_eq!(U28::from_len(0x0FFF_FFFF), Some(U28::MAX));
        assert_eq!(U28::from_len(0x1000_0000), None);
    }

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
        assert_eq!(Pitch::from_q7_9(60 << 9).note_number(), 60.0);
        assert_eq!(Pitch::from_q7_9((60 << 9) | 256).note_number(), 60.5);
        assert_eq!(Pitch::from_q7_25(69 << 25).note_number(), 69.0);
        assert_eq!(Pitch::from_q7_25(1 << 24).note_number(), 0.5);
        assert_eq!(Pitch::from_q7_25(127 << 25).note_number(), 127.0);
        assert_eq!(
            Pitch::from(crate::NoteNumber::new(127).unwrap()),
            Pitch::from_q7_25(127 << 25)
        );
    }
}
