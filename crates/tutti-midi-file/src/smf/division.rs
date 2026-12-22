use tutti_midi_derive::WireEnum;
use tutti_music::SmpteFrameRate;
use tutti_units::Unit;

use crate::smf::read::ParseError;

/// The number of ticks in a quarter note, from 1 to 32767: the resolution of a
/// file whose division is metrical.
///
/// SMF 1.0 section 2.1, ticks per quarter-note in the division word of the header chunk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(
    what = "within 1..=32767",
    valid = |raw| raw >= 1 && raw <= 0x7FFF
))]
pub struct TicksPerQuarterNote(u16);

/// The number of ticks in one SMPTE frame, from 1 to 255: the resolution of a
/// file whose division is SMPTE.
///
/// SMF 1.0 section 2.1, the division word of the header chunk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(what = "within 1..=255", valid = |raw| raw >= 1))]
pub struct TicksPerFrame(u8);

impl From<TicksPerQuarterNote> for tutti_ump::utility::TicksPerQuarterNote {
    fn from(ticks: TicksPerQuarterNote) -> Self {
        // This type's range lies inside the DCTPQ's (1..=65535).
        tutti_ump::utility::TicksPerQuarterNote::new(ticks.get()).unwrap()
    }
}

/// The frame rate of an SMPTE-timed file: 24, 25, 29.97 (drop-frame) or 30
/// frames per second.
///
/// The file header stores it as a negative number (-24, -25, -29, -30);
/// [`get`](Self::get) and [`new`](Self::new) convert to and from that stored
/// byte (`0xE8`, `0xE7`, `0xE3`, `0xE2`). SMF 1.0 section 2.1 says "-29
/// corresponds to 30 drop frame", the 30000/1001 rate.
///
/// These are the four values the SMF header allows, which is why the type is the header's own
/// and not [`tutti_music::SmpteFrameRate`], the frame rates of SMPTE timecode in general
/// (which `From<FrameRate>` converts to).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum FrameRate {
    /// 24 frames per second (stored as -24).
    #[wire(0xE8)]
    Fps24,
    /// 25 frames per second (stored as -25).
    #[wire(0xE7)]
    Fps25,
    /// 29.97 frames per second, drop-frame, exactly 30000/1001 (stored as -29).
    #[wire(0xE3)]
    Fps2997Df,
    /// 30 frames per second, non-drop (stored as -30).
    #[wire(0xE2)]
    Fps30,
}

impl From<FrameRate> for SmpteFrameRate {
    fn from(rate: FrameRate) -> Self {
        match rate {
            FrameRate::Fps24 => Self::Fps24,
            FrameRate::Fps25 => Self::Fps25,
            FrameRate::Fps2997Df => Self::Fps2997Df,
            FrameRate::Fps30 => Self::Fps30,
        }
    }
}

/// What a tick means in a Standard MIDI File: a fraction of a quarter note
/// ([`Metrical`](Self::Metrical)) or a fraction of a second at an SMPTE frame
/// rate ([`Smpte`](Self::Smpte)).
///
/// A metrical file has beats, a tempo map and a meter. An SMPTE file has none
/// of them, because its ticks are fixed lengths of time. Most files are
/// metrical, with 96 to 960 ticks per quarter note. The header stores the
/// division as one 16-bit word: with the top bit clear it is the ticks per
/// quarter note, and with it set the high byte is the frame rate as a negative
/// number and the low byte the ticks per frame (SMF 1.0 section 2.1).
///
/// ```
/// use tutti_midi_file::smf::header::{Division, FrameRate, TicksPerFrame};
///
/// // The specification's millisecond file: 25 frames a second, 40 ticks a frame.
/// let millis = Division::Smpte { frames_per_second: FrameRate::Fps25, ticks_per_frame: TicksPerFrame::new(40).unwrap() };
/// assert_eq!(millis.word(), 0xE728);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Division {
    /// Ticks per quarter note.
    Metrical(TicksPerQuarterNote),
    /// SMPTE time: a frame rate and ticks per frame. The rate is one of the
    /// four the header names ([`FrameRate`]).
    Smpte {
        /// Frames per second.
        frames_per_second: FrameRate,
        /// The resolution within a frame.
        ticks_per_frame: TicksPerFrame,
    },
}

impl Division {
    /// Creates a metrical division with `ticks_per_quarter` ticks per quarter
    /// note, for literals and constants.
    ///
    /// Use [`TicksPerQuarterNote::new`] for a value that may be out of range.
    ///
    /// # Panics
    ///
    /// Panics if `ticks_per_quarter` is not from 1 to 32767.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::smf::header::Division;
    ///
    /// assert_eq!(Division::per_quarter_note(480).word(), 480);
    /// ```
    #[must_use]
    #[track_caller]
    pub const fn per_quarter_note(ticks_per_quarter: u16) -> Self {
        Self::Metrical(TicksPerQuarterNote::new(ticks_per_quarter).unwrap())
    }

    /// The division the header word names.
    ///
    /// # Errors
    ///
    /// [`ParseError::ZeroTicksPerQuarterNote`] for the word 0,
    /// [`ParseError::InvalidFrameRate`] for a top bit set over a high byte
    /// that is none of -24, -25, -29 and -30, and
    /// [`ParseError::ZeroTicksPerFrame`] for an SMPTE division of no
    /// resolution.
    pub(crate) fn from_word(word: u16) -> Result<Self, ParseError> {
        let [high, low] = word.to_be_bytes();
        if word & 0x8000 == 0 {
            return TicksPerQuarterNote::new(word)
                .map(Self::Metrical)
                .ok_or(ParseError::ZeroTicksPerQuarterNote);
        }
        let frames_per_second = FrameRate::new(high).ok_or(ParseError::InvalidFrameRate)?;
        let ticks_per_frame = TicksPerFrame::new(low).ok_or(ParseError::ZeroTicksPerFrame)?;
        Ok(Self::Smpte {
            frames_per_second,
            ticks_per_frame,
        })
    }

    /// Returns the 16-bit division word as it is stored in the file header.
    #[must_use]
    pub const fn word(self) -> u16 {
        match self {
            Self::Metrical(ticks) => ticks.get(),
            Self::Smpte {
                frames_per_second,
                ticks_per_frame,
            } => u16::from_be_bytes([frames_per_second.get(), ticks_per_frame.get()]),
        }
    }
}
