//! Types for the meta event fields that are more than a plain number.

use super::meta::MICROS_PER_SECOND;
use alloc::boxed::Box;
use alloc::vec::Vec;
use tutti_midi1::U7;
use tutti_music::SmpteTimecode;
use tutti_universal_sysex::machine_control::Subframes;
use tutti_universal_sysex::mtc;

use crate::smf::MetaType;
use crate::smf::meta::TextType;
use tutti_units::{Bpm, Seconds, Unit};

/// How long a quarter note lasts, in microseconds: a file's tempo.
///
/// The range is 0 to 16,777,215. Zero is no usable tempo but is accepted, so a file writes back
/// unchanged.
///
/// SMF 1.0 section 3.3, `FF 51 03 tttttt` Set Tempo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(
    what = "within 0..=16777215",
    valid = |raw| raw <= 0xFF_FFFF
))]
pub struct MicrosecondsPerQuarterNote(u32);

impl MicrosecondsPerQuarterNote {
    /// Returns the tempo in beats per minute, or `None` for zero.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::smf::meta::MicrosecondsPerQuarterNote;
    ///
    /// let half_second = MicrosecondsPerQuarterNote::new(500_000).unwrap();
    /// assert_eq!(half_second.bpm().unwrap().get(), 120.0);
    /// assert!(MicrosecondsPerQuarterNote::new(0).unwrap().bpm().is_none());
    /// ```
    #[must_use]
    pub fn bpm(self) -> Option<Bpm> {
        (self.0 != 0)
            .then(|| Bpm::from_beat_period(Seconds::new(f64::from(self.0) / MICROS_PER_SECOND)))
            .flatten()
    }

    /// The value of a Set Tempo's three data bytes, most significant first.
    pub(crate) const fn from_wire(bytes: [u8; 3]) -> Self {
        Self(u32::from_be_bytes([0, bytes[0], bytes[1], bytes[2]]))
    }

    /// The three data bytes of a Set Tempo, most significant first.
    pub(crate) const fn to_wire(self) -> [u8; 3] {
        let [_, a, b, c] = self.0.to_be_bytes();
        [a, b, c]
    }
}

/// The clock time a track starts at, as video equipment counts it.
///
/// It is hours, minutes, seconds, frames and hundredths of a frame (SMF 1.0 section 3.3,
/// `FF 54 05 hr mn se fr ff`).
///
/// The hour byte also carries the frame rate, as MIDI Time Code (MTC) does, so only MTC's four
/// rates exist here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SmpteOffset {
    time: mtc::TimeCode,
    fractional_frames: Subframes,
}

impl SmpteOffset {
    /// Creates an offset of `time` plus `fractional_frames` hundredths of a frame.
    ///
    /// Returns `None` if `time` is no [`mtc::TimeCode`]: its frame rate is none of 24, 25, 29.97
    /// drop-frame and 30, or drop-frame counting skips its label.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::smf::meta::SmpteOffset;
    /// use tutti_universal_sysex::machine_control::Subframes;
    /// use tutti_music::{SmpteFrameRate, SmpteTimecode};
    ///
    /// let time = SmpteTimecode::new(1, 2, 3, 4, SmpteFrameRate::Fps25).unwrap();
    /// let offset = SmpteOffset::new(time, Subframes::new(50).unwrap()).unwrap();
    /// assert_eq!(offset.time(), time);
    /// assert_eq!(offset.fractional_frames().get(), 50);
    /// ```
    #[must_use]
    pub fn new(time: SmpteTimecode, fractional_frames: Subframes) -> Option<Self> {
        let time = mtc::TimeCode::try_from(time).ok()?;
        Some(Self {
            time,
            fractional_frames,
        })
    }

    /// Returns the hours, minutes, seconds and frames.
    ///
    /// See [`SmpteOffset::new`](Self::new) for an example.
    #[must_use]
    pub const fn time(self) -> SmpteTimecode {
        self.time.timecode()
    }

    /// Returns the hundredths of a frame.
    ///
    /// See [`SmpteOffset::new`](Self::new) for an example.
    #[must_use]
    pub const fn fractional_frames(self) -> Subframes {
        self.fractional_frames
    }

    /// The offset of the five data bytes, `None` for a byte that is out of its
    /// range: the hour byte's top bit, an hour past 23, a minute or second past
    /// 59, a frame past the rate's count or one that drop-frame counting skips, a
    /// fraction past 99.
    pub(crate) fn from_wire([hours, minutes, seconds, frames, fraction]: [u8; 5]) -> Option<Self> {
        let (rate, hours) = mtc::Rate::from_hours_byte(U7::new(hours)?);
        let time = mtc::TimeCode::new(
            rate,
            mtc::Labels {
                hours,
                minutes,
                seconds,
                frames,
            },
        )?;
        Some(Self {
            time,
            fractional_frames: Subframes::new(fraction)?,
        })
    }

    /// The five data bytes: the hour byte carries the rate's MTC code.
    pub(crate) fn to_wire(self) -> [u8; 5] {
        [
            self.time.hours_byte().get(),
            self.time().minutes(),
            self.time().seconds(),
            self.time().frames(),
            self.fractional_frames.get(),
        ]
    }
}

/// Whether `kind` is a meta event type the model types: Sequence Number `00`,
/// the text events `01` to `09`, MIDI Channel Prefix `20`, End of Track `2F`
/// (a track's `end`), Set Tempo `51`, SMPTE Offset `54`, Time Signature `58`,
/// Key Signature `59` and Sequencer-Specific `7F`.
const fn is_typed(kind: u8) -> bool {
    TextType::new(kind).is_some() || MetaType::new(kind).is_some()
}

/// The type byte of a meta event with no variant of its own.
///
/// It is 0 to 127. Types that have a variant in [`Event`](crate::smf::meta::Event::Unknown) are
/// refused, so no event has two forms.
///
/// SMF 1.0 section 3.3, the `type` byte of `FF <type> <length> <bytes>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(
    what = "a meta type byte below 128 that has no Meta variant",
    valid = |raw| raw < 0x80 && !is_typed(raw)
))]
pub struct Type(u8);

/// A meta event of a known type whose data is wrong for it.
///
/// Examples are a tempo of fewer than three bytes, or a type byte with its top bit set (SMF 1.0
/// section 3.3).
///
/// A read keeps it unchanged, so the rest of the file is read and it writes back exactly. Building
/// a file never makes one.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Malformed {
    event_type: u8,
    data: Box<[u8]>,
}

impl Malformed {
    /// The event the reader found: its type byte and data.
    pub(crate) fn new(event_type: u8, data: &[u8]) -> Self {
        Self {
            event_type,
            data: data.into(),
        }
    }

    /// Returns the type byte as the file has it.
    #[must_use]
    pub const fn event_type(&self) -> u8 {
        self.event_type
    }

    /// Returns the data as the file has it, without its length.
    #[must_use]
    pub fn data(&self) -> &[u8] {
        &self.data
    }
}

/// The first `N` bytes of a meta event's data and the rest, which a program
/// ignores (SMF 1.0 section 3.3): `None` when the data is shorter than `N`.
pub(crate) fn split_extra<const N: usize>(data: &[u8]) -> Option<([u8; N], Box<[u8]>)> {
    let (fixed, extra) = data.split_first_chunk::<N>()?;
    Some((*fixed, extra.into()))
}

/// The data of a meta event: its `fixed` bytes, then the `extra` it was read with.
pub(crate) fn with_extra(fixed: &[u8], extra: &[u8]) -> Vec<u8> {
    [fixed, extra].concat()
}
