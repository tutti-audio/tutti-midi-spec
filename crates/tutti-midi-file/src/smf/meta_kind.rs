//! Types for the meta event fields that are more than a plain number.

use tutti_midi1::U7;
use tutti_music::SmpteTimecode;
use tutti_universal_sysex::mtc;

use crate::smf::MetaType;
use crate::smf::meta::TextType;
use tutti_units::{Bpm, Seconds, Unit};

/// The length of a quarter note in microseconds, as a Set Tempo event stores
/// it: 0 to 16,777,215 (SMF 1.0 section 3.3).
///
/// Zero is not a usable tempo but is accepted so a file writes back unchanged.
/// [`bpm`](Self::bpm) gives beats per minute.
///
/// SMF 1.0 section 3.3, `FF 51 03 tttttt` Set Tempo: the tempo in microseconds per quarter-note.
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
            .then(|| Bpm::from_beat_period(Seconds::new(f64::from(self.0) / 1_000_000.0)))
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

/// The fractional part of an SMPTE Offset's frame, from 0 to 99 hundredths of a
/// frame (the `ff` field of SMF 1.0 section 3.3, `FF 54 05 hr mn se fr ff`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(what = "within 0..=99", valid = |raw| raw <= 99))]
pub struct SmpteFractionalFrames(u8);

/// The SMPTE time at which a track starts: hours, minutes, seconds, frames and
/// hundredths of a frame (SMF 1.0 section 3.3, `FF 54 05 hr mn se fr ff`).
///
/// The hour byte also carries the frame rate, as MIDI Time Code encodes it, so
/// the rate is one of MTC's four: [`new`](Self::new) returns `None` for any
/// other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SmpteOffset {
    time: mtc::TimeCode,
    fractional_frames: SmpteFractionalFrames,
}

impl SmpteOffset {
    /// Creates an offset of `time` plus `fractional_frames` hundredths of a frame, or
    /// returns `None` if the frame rate of `time` is not one that MIDI Time
    /// Code can encode (24, 25, 29.97 drop-frame or 30).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::smf::meta::{SmpteFractionalFrames, SmpteOffset};
    /// use tutti_music::{SmpteFrameRate, SmpteTimecode};
    ///
    /// let time = SmpteTimecode::new(1, 2, 3, 4, SmpteFrameRate::Fps25).unwrap();
    /// let offset = SmpteOffset::new(time, SmpteFractionalFrames::new(50).unwrap()).unwrap();
    /// assert_eq!(offset.time(), time);
    /// ```
    #[must_use]
    pub fn new(time: SmpteTimecode, fractional_frames: SmpteFractionalFrames) -> Option<Self> {
        let time = mtc::TimeCode::try_from(time).ok()?;
        Some(Self {
            time,
            fractional_frames,
        })
    }

    /// The hours, minutes, seconds and frames, at the rate the hour byte names.
    #[must_use]
    pub const fn time(self) -> SmpteTimecode {
        self.time.timecode()
    }

    /// The fractional frames, in 100ths of a frame.
    #[must_use]
    pub const fn fractional_frames(self) -> SmpteFractionalFrames {
        self.fractional_frames
    }

    /// The offset of the five data bytes, `None` for a byte that is out of its
    /// range: the hour byte's top bit, an hour past 23, a minute or second past
    /// 59, a frame past the rate's count, a fraction past 99.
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
            fractional_frames: SmpteFractionalFrames::new(fraction)?,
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

/// The type byte (0 to 127) of a meta event this crate has no named variant for
/// ([`Event::Other`](crate::smf::meta::Event::Unknown)).
///
/// Type bytes that have a variant are refused, so the same event never has two
/// representations.
///
/// SMF 1.0 section 3.3, the `type` byte of `FF <type> <length> <bytes>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(
    what = "a meta type byte below 128 that has no Meta variant",
    valid = |raw| raw < 0x80 && !is_typed(raw)
))]
pub struct Type(u8);

/// A meta event of a known type whose data is invalid for that type, for
/// example a Set Tempo with fewer than three data bytes, a Key Signature whose
/// mode is neither 0 nor 1, a Channel Prefix past channel 15, or a type byte
/// with its top bit set (SMF 1.0 section 3.3).
///
/// A read keeps it unchanged, so the rest of the file is still read and the
/// file writes back exactly. Building a file never produces one.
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

    /// The type byte as the file has it.
    #[must_use]
    pub const fn event_type(&self) -> u8 {
        self.event_type
    }

    /// The data as the file has it, without its length.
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
