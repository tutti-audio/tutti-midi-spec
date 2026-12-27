//! General MIDI Lite files: what a player of them takes (RP-033 section 5).

use thiserror::Error;
use tutti_universal_sysex::{Read, Recipient, Universal, gm, universal::NonRealTime};

use super::header::Division;
use super::read;
use super::track::{Event, Track};
use super::{meta, read_gm_lite, sysex};
use crate::smf::Sequence;
use crate::{Smf, Tick};

/// A Standard MIDI File as a General MIDI Lite player takes it (RP-033 section 5.1).
///
/// It is read more loosely than an [`Smf`] in one way and more strictly in another, so it is a
/// type of its own. Bytes before, between and after the two chunks are skipped, and so are bytes
/// of the track chunk past its End of Track. The header has to be one of 6 bytes, of format 0,
/// one track and ticks per quarter note.
///
/// # Examples
///
/// A file wrapped in other bytes:
///
/// ```
/// use tutti_midi_file::smf::gm_lite;
/// use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
/// use tutti_midi_file::smf::track::Track;
/// use tutti_midi_file::Smf;
///
/// let division = Division::per_quarter_note(96);
/// let file = Smf::new(division, Format::Format0(FirstTrack::new(Track::new())))?;
/// let mut bytes = b"RIFF".to_vec();
/// bytes.extend(file.to_bytes());
///
/// assert!(Smf::from_bytes(&bytes).is_err());
/// let lite = gm_lite::File::from_bytes(&bytes)?;
/// assert_eq!(lite.as_smf().division(), division);
/// assert_eq!(lite.set_up_bar(), None);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct File {
    smf: Smf,
    set_up_bar: Option<SetUpBar>,
}

impl File {
    /// Reads a General MIDI Lite file.
    ///
    /// What [`Smf::from_bytes`] corrects is corrected here too, and listed in the
    /// [`read_changes`](Smf::read_changes) of [`as_smf`](Self::as_smf).
    ///
    /// # Errors
    ///
    /// A [`ReadError`] naming what was refused.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ReadError> {
        let smf = Smf::build(read_gm_lite(bytes)?).map_err(read::ReadError::from)?;
        let set_up_bar = match (smf.division(), smf.tracks()) {
            (Division::Metrical(ticks), [track]) => SetUpBar::find(track, ticks.get()),
            _ => None,
        };
        Ok(Self { smf, set_up_bar })
    }

    /// Returns the file.
    #[must_use]
    pub fn as_smf(&self) -> &Smf {
        &self.smf
    }

    /// Returns the one sequence of the file.
    #[must_use]
    pub fn sequence(&self) -> Sequence<'_> {
        self.smf.first_sequence()
    }

    /// Returns the Set-Up Bar the file starts with, or `None`.
    #[must_use]
    pub fn set_up_bar(&self) -> Option<SetUpBar> {
        self.set_up_bar
    }
}

/// The silent first bar that sets up the sound module (RP-033 sections 4.1.7 and 5.3.1).
///
/// A file has one where its first tick holds a Time Signature of 1/4, a Set Tempo of 240 beats
/// per minute and GM1 System On, in any order. The bar is then one quarter note long, and the
/// music starts after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SetUpBar {
    end: Tick,
}

impl SetUpBar {
    /// Returns the tick the bar after it starts on: the events before it are the Set-Up Bar's.
    #[must_use]
    pub fn end(self) -> Tick {
        self.end
    }

    /// The Set-Up Bar of `track`, whose quarter note has `ticks` ticks.
    fn find(track: &Track, ticks: u16) -> Option<Self> {
        // 240 beats per minute, in microseconds for a quarter note.
        const TEMPO: u32 = 250_000;
        let (mut meter, mut tempo, mut system_on) = (false, false, false);
        let at_start = track
            .events()
            .iter()
            .take_while(|(tick, _)| *tick == Tick::new(0));
        for (_, event) in at_start {
            match event {
                Event::Meta(meta::Event::TimeSignature(signature)) => {
                    meter |= signature.numerator == 1 && signature.denominator_power == 2;
                }
                Event::Meta(meta::Event::SetTempo(set)) => {
                    tempo |= set.microseconds_per_quarter_note.get() == TEMPO;
                }
                Event::SysEx(sysex::Event::Complete(data)) => {
                    system_on |= is_gm1_system_on(data);
                }
                _ => {}
            }
        }
        (meter && tempo && system_on).then(|| Self {
            end: Tick::new(u64::from(ticks)),
        })
    }
}

/// Whether the System Exclusive data `data` is GM1 System On to every device (`7E 7F 09 01`).
fn is_gm1_system_on(data: &[tutti_midi1::U7]) -> bool {
    matches!(
        tutti_universal_sysex::read(data),
        Read::Universal(addressed)
            if addressed.device_id == Recipient::AllCall
                && matches!(
                    addressed.message,
                    Universal::NonRealTime(NonRealTime::GeneralMidi(gm::Mode::SystemOn))
                )
    )
}

/// Why bytes are no General MIDI Lite file.
///
/// Returned by [`File::from_bytes`].
#[derive(Error, Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ReadError {
    /// The bytes are no Standard MIDI File, or end too soon.
    #[error(transparent)]
    Smf(#[from] read::ReadError),
    /// The header chunk is not 6 bytes long (section 5.1.2).
    #[error("the header chunk is {length} bytes long, not 6")]
    HeaderLength {
        /// The length it has.
        length: usize,
    },
    /// The file is not of format 0 (section 5.1.2).
    #[error("the file is of format {format}, not 0")]
    Format {
        /// The format its header states.
        format: u16,
    },
    /// The header declares another number of tracks than one (section 5.1.2).
    #[error("the header declares {tracks} tracks, not 1")]
    TrackCount {
        /// The number it declares.
        tracks: u16,
    },
    /// The file counts its time in video frames (section 5.1.2.1).
    #[error("the file counts time in video frames, not in ticks per quarter note")]
    SmpteDivision,
}
