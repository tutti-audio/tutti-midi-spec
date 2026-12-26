//! MIDI Show Control: messages that run lights, sound, stage machinery and effects from a show
//! computer.
//!
//! A theatre's show computer sends "GO cue 25" to the lighting desk, and the desk starts that
//! lighting change. The message travels as MIDI System Exclusive (SysEx, MIDI's container for
//! longer data). The specification is MSC 1.1.1 (RP-002/RP-014).
//!
//! A [`Message`] is a [`CommandFormat`] (which kind of equipment, section 4.1) and a
//! [`Command`] (what to do, sections 4.3 to 4.5 and 5). Its data is typed: a [`Cue`] (section
//! 3.1), a [`StandardTimeSpecification`] (section 3.2.1) or a [`StatusCode`] (section 6.7).
//!
//! On the wire it is `F0 7F <device_ID> 02 <command_format> <command> <data> F7`, a Universal
//! Real Time message with sub-ID#1 `02`. [`read()`](fn@crate::read) gives it as
//! [`ShowControl`](crate::universal::RealTime::ShowControl), and
//! [`payload`](crate::Addressed::payload) writes it back.
//!
//! # How long a message can be
//!
//! A message is at most 128 bytes, `F0` and `F7` included (section 2.1 note 2: "The total
//! number of bytes in a Show Control message should not exceed 128"; section 3.1: the cue data
//! "must not cause the total length of the MIDI Show Control message to exceed 128 bytes").
//!
//! The limit is on the message, so how long a cue may be depends on the command. A GO takes a
//! cue of [`MAX_CUE_BYTES`] bytes and a STANDING_BY one of 112. A [`Cue`] or [`CueField`] on
//! its own can be up to [`MAX_CUE_BYTES`].
//!
//! [`Message::new`] refuses a longer message with [`Error::TooLong`], so every [`Message`] can
//! be written. A longer message read is
//! [`Read::Malformed`](crate::universal::Read::Malformed).
//!
//! # Two-phase commit
//!
//! For equipment that can hurt someone, such as a lift, the controller first asks the device to
//! stand by and only then to go. The seven commands of this exchange (`20` to `26`) carry a
//! checksum (section 6.5). The writer computes it and the reader checks it, so no [`Command`]
//! stores it.
//!
//! The checksum takes `<command_format> <command> <data>` as two-byte values, the first byte of
//! each pair the low one. A zero is appended when the count is odd, and the checksum's own two
//! bytes count as zero. The values are summed ignoring overflow, `<device_ID>` is added and the
//! sum is ANDed with `7F7F`.
//!
//! The text does not say which byte of a pair is the high one for the sum. This crate takes the
//! order the checksum itself is sent in, "LSB first".
//!
//! A wrong checksum reads as
//! [`Read::BadShowControlChecksum`](crate::universal::Read::BadShowControlChecksum), which keeps
//! the message as it arrived: a receiver answers it with an ABORT of status
//! [`StatusCode::CHECKSUM_ERROR`] and the message's sequence number. That number may itself be the
//! damaged part.
//!
//! # What is not read
//!
//! `command_format 00` and `command 00` are the reserved extension sets (sections 2.3 to 2.5;
//! none is defined). They, and codes the index lists leave undefined, read as
//! [`Read::Unrecognized`](crate::universal::Read::Unrecognized).

mod read;
mod status;
mod usage;
mod write;

pub use status::{Disposition, Refusal, StatusRange};
pub use usage::{GoLevel, LightingFunction, Switch, SwitchAction};

use core::time::Duration;

use crate::machine_control;
use crate::mtc::{Rate, TimeCode};
use tutti_midi_derive::WireEnum;
use tutti_midi1::{U7, U14};
use tutti_music::SmpteFrameRate;
use tutti_units::Unit;

use crate::inline_list::InlineList;

pub(crate) use read::parse;

/// The most bytes between `F0` and `F7` of a Show Control message.
///
/// That is 128 less the two framing bytes (MSC section 2.1 note 2).
pub const MAX_PAYLOAD: usize = 126;

/// The most bytes a [`Cue`] or [`CueField`] takes in a message, delimiters included.
///
/// This is 121, what a GO with no other data has room for. A command with data of its own
/// before the cue has room for less ([`Message::new`]).
pub const MAX_CUE_BYTES: usize = MAX_PAYLOAD - 5;

/// The bytes of a Standard Time Specification.
const TIME_BYTES: usize = 5;

/// The bytes of a two-phase commit's checksum, and of its sequence number.
const SYNC_BYTES: usize = 2;

/// The kind of equipment a command is for, such as lighting or sound (MSC section 4.1).
///
/// A general category ends in 0 (lighting is `01`), and the formats after it are its specific
/// kinds. `00` is reserved for extensions and has no variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum CommandFormat {
    /// `01`: Lighting (general category).
    #[wire(0x01)]
    Lighting,
    /// `02`: Moving Lights.
    #[wire(0x02)]
    MovingLights,
    /// `03`: Color Changers.
    #[wire(0x03)]
    ColorChangers,
    /// `04`: Strobes.
    #[wire(0x04)]
    Strobes,
    /// `05`: Lasers.
    #[wire(0x05)]
    Lasers,
    /// `06`: Chasers.
    #[wire(0x06)]
    Chasers,
    /// `10`: Sound (general category).
    #[wire(0x10)]
    Sound,
    /// `11`: Music.
    #[wire(0x11)]
    Music,
    /// `12`: CD Players.
    #[wire(0x12)]
    CdPlayers,
    /// `13`: EPROM Playback.
    #[wire(0x13)]
    EpromPlayback,
    /// `14`: Audio Tape Machines.
    #[wire(0x14)]
    AudioTapeMachines,
    /// `15`: Intercoms.
    #[wire(0x15)]
    Intercoms,
    /// `16`: Amplifiers.
    #[wire(0x16)]
    Amplifiers,
    /// `17`: Audio Effects Devices.
    #[wire(0x17)]
    AudioEffectsDevices,
    /// `18`: Equalizers.
    #[wire(0x18)]
    Equalizers,
    /// `20`: Machinery (general category).
    #[wire(0x20)]
    Machinery,
    /// `21`: Rigging.
    #[wire(0x21)]
    Rigging,
    /// `22`: Flys.
    #[wire(0x22)]
    Flys,
    /// `23`: Lifts.
    #[wire(0x23)]
    Lifts,
    /// `24`: Turntables.
    #[wire(0x24)]
    Turntables,
    /// `25`: Trusses.
    #[wire(0x25)]
    Trusses,
    /// `26`: Robots.
    #[wire(0x26)]
    Robots,
    /// `27`: Animation.
    #[wire(0x27)]
    Animation,
    /// `28`: Floats.
    #[wire(0x28)]
    Floats,
    /// `29`: Breakaways.
    #[wire(0x29)]
    Breakaways,
    /// `2A`: Barges.
    #[wire(0x2A)]
    Barges,
    /// `30`: Video (general category).
    #[wire(0x30)]
    Video,
    /// `31`: Video Tape Machines.
    #[wire(0x31)]
    VideoTapeMachines,
    /// `32`: Video Cassette Machines.
    #[wire(0x32)]
    VideoCassetteMachines,
    /// `33`: Video Disc Players.
    #[wire(0x33)]
    VideoDiscPlayers,
    /// `34`: Video Switchers.
    #[wire(0x34)]
    VideoSwitchers,
    /// `35`: Video Effects.
    #[wire(0x35)]
    VideoEffects,
    /// `36`: Video Character Generators.
    #[wire(0x36)]
    VideoCharacterGenerators,
    /// `37`: Video Still Stores.
    #[wire(0x37)]
    VideoStillStores,
    /// `38`: Video Monitors.
    #[wire(0x38)]
    VideoMonitors,
    /// `40`: Projection (general category).
    #[wire(0x40)]
    Projection,
    /// `41`: Film Projectors.
    #[wire(0x41)]
    FilmProjectors,
    /// `42`: Slide Projectors.
    #[wire(0x42)]
    SlideProjectors,
    /// `43`: Video Projectors.
    #[wire(0x43)]
    VideoProjectors,
    /// `44`: Dissolvers.
    #[wire(0x44)]
    Dissolvers,
    /// `45`: Shutter Controls.
    #[wire(0x45)]
    ShutterControls,
    /// `50`: Process Control (general category).
    #[wire(0x50)]
    ProcessControl,
    /// `51`: Hydraulic Oil.
    #[wire(0x51)]
    HydraulicOil,
    /// `52`: H2O.
    #[wire(0x52)]
    H2o,
    /// `53`: CO2.
    #[wire(0x53)]
    Co2,
    /// `54`: Compressed Air.
    #[wire(0x54)]
    CompressedAir,
    /// `55`: Natural Gas.
    #[wire(0x55)]
    NaturalGas,
    /// `56`: Fog.
    #[wire(0x56)]
    Fog,
    /// `57`: Smoke.
    #[wire(0x57)]
    Smoke,
    /// `58`: Cracked Haze.
    #[wire(0x58)]
    CrackedHaze,
    /// `60`: Pyro (general category).
    #[wire(0x60)]
    Pyro,
    /// `61`: Fireworks.
    #[wire(0x61)]
    Fireworks,
    /// `62`: Explosions.
    #[wire(0x62)]
    Explosions,
    /// `63`: Flame.
    #[wire(0x63)]
    Flame,
    /// `64`: Smoke pots.
    #[wire(0x64)]
    SmokePots,
    /// `7F`: All-types, a broadcast to the devices of every format.
    #[wire(0x7F)]
    AllTypes,
}

/// Why a cue number, list or path is refused (MSC section 3.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum CueError {
    /// A field with no characters: a number, list or path that is sent has some.
    #[error("a cue number, list or path has at least one character")]
    Empty,
    /// A byte that is no ASCII digit `0` to `9` (`30` to `39`) and no decimal point (`2E`).
    #[error("a cue number, list or path holds ASCII digits and decimal points only")]
    NotNumber,
    /// More than [`MAX_CUE_BYTES`] bytes with the delimiters.
    #[error("a cue is at most {MAX_CUE_BYTES} bytes with its delimiters")]
    TooLong,
    /// Two decimal points with no digit between them, which a sender does not write (section
    /// 3.1).
    #[error("a cue number, list or path has a digit between two decimal points")]
    DoublePoint,
    /// A path without a list: the list is required if the path is sent (section 3.1).
    #[error("a cue path is sent with a cue list")]
    PathWithoutList,
}

/// One part of a cue: its number, list or path.
///
/// It is ASCII digits, with decimal points marking subsections, as in `235.6` (MSC section 3.1).
/// It has at least one character. A field read from a message may have two points together, as
/// the specification asks receivers to accept; [`new`](Self::new) refuses them, as it asks of a
/// sender. A [`Cue`] shows these in use.
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::show_control::{CueError, CueField};
///
/// assert_eq!(CueField::new("235.6").unwrap().as_str(), "235.6");
/// assert_eq!(CueField::new("act 1"), Err(CueError::NotNumber));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CueField(InlineList<u8, MAX_CUE_BYTES>);

impl CueField {
    /// Creates a field from `text`, such as `"235.6"`.
    ///
    /// See [the type's example](Self#examples).
    ///
    /// # Errors
    ///
    /// [`CueError::Empty`], [`CueError::NotNumber`], [`CueError::DoublePoint`] or
    /// [`CueError::TooLong`].
    pub fn new(text: &str) -> Result<Self, CueError> {
        let field = Self::from_bytes(text.as_bytes())?;
        if text.contains("..") {
            return Err(CueError::DoublePoint);
        }
        Ok(field)
    }

    /// Compares two fields as the numbers of cues are ordered (MSC section 5, SEQUENCE_+).
    ///
    /// The part before the first point is a whole number, and each part after it is compared as a
    /// decimal fraction, digit by digit: `29.325` comes before `29.4`. Two points together count
    /// as one, and what only adds zeros at the end changes nothing, so `37.`, `37.0` and `37` are
    /// one number. This is a reading of the specification, which gives the order by example.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::cmp::Ordering;
    /// use tutti_universal_sysex::show_control::CueField;
    ///
    /// let field = |text| CueField::new(text).unwrap();
    /// assert_eq!(field("29.325").cmp_numbers(&field("29.4")), Ordering::Less);
    /// assert_eq!(field("29.4").cmp_numbers(&field("29.40")), Ordering::Equal);
    /// assert_eq!(field("9").cmp_numbers(&field("100")), Ordering::Less);
    /// ```
    #[must_use]
    pub fn cmp_numbers(&self, other: &Self) -> core::cmp::Ordering {
        let (parent, rest) = self.parts();
        let (other_parent, other_rest) = other.parts();
        // Without leading zeros, the longer whole number is the greater.
        parent
            .len()
            .cmp(&other_parent.len())
            .then_with(|| parent.cmp(other_parent))
            .then_with(|| rest.cmp(other_rest))
    }

    /// Returns the whole number before the first point, without leading zeros: the parent of
    /// SEQUENCE_+ and SEQUENCE_- (MSC section 5).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::show_control::CueField;
    ///
    /// assert_eq!(CueField::new("036.7.832").unwrap().parent(), "36");
    /// ```
    #[must_use]
    pub fn parent(&self) -> &str {
        let text = self.as_str();
        let whole = text.split('.').next().unwrap_or("");
        whole.trim_start_matches('0')
    }

    /// The parent, and the subsections up to the last with a value, each without trailing zeros.
    fn parts(&self) -> (&str, impl Iterator<Item = &str>) {
        let mut sections = self.as_str().split('.');
        let parent = sections.next().unwrap_or("").trim_start_matches('0');
        let rest = sections
            .filter(|section| !section.is_empty())
            .map(|section| section.trim_end_matches('0'));
        let kept = rest
            .clone()
            .enumerate()
            .filter(|(_, section)| !section.is_empty())
            .last()
            .map_or(0, |(at, _)| at + 1);
        (parent, rest.take(kept))
    }

    pub(crate) fn from_bytes(bytes: &[u8]) -> Result<Self, CueError> {
        if bytes.is_empty() {
            return Err(CueError::Empty);
        }
        if !bytes.iter().all(|b| b.is_ascii_digit() || *b == b'.') {
            return Err(CueError::NotNumber);
        }
        InlineList::from_slice(bytes)
            .map(Self)
            .ok_or(CueError::TooLong)
    }

    /// The characters.
    ///
    /// # Panics
    ///
    /// Never: the bytes are ASCII digits and decimal points.
    #[must_use]
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(self.as_bytes()).expect("a cue field is ASCII")
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        self.0.as_slice()
    }
}

/// A cue: the numbered step of a show that a command acts on.
///
/// On the wire it is `<Q_number> 00 <Q_list> 00 <Q_path>` (MSC section 3.1). The number is
/// required. A list is optional, and a path is optional but needs a list. All three together take
/// at most [`MAX_CUE_BYTES`] bytes, and less in a command with data before it ([`Message::new`]).
///
/// # Examples
///
/// A cue with all three parts:
///
/// ```
/// use tutti_universal_sysex::show_control::Cue;
///
/// // Cue 235.6 in list 36.6 on path 59: `32 33 35 2E 36 00 33 36 2E 36 00 35 39`.
/// let cue = Cue::new("235.6").unwrap().with_list("36.6").unwrap().with_path("59").unwrap();
/// assert_eq!(cue.number().as_str(), "235.6");
/// assert_eq!(cue.list().map(|list| list.as_str()), Some("36.6"));
/// assert_eq!(cue.path().map(|path| path.as_str()), Some("59"));
/// ```
///
/// A path without a list is refused, and so is a letter:
///
/// ```
/// use tutti_universal_sysex::show_control::{Cue, CueError};
///
/// let cue = Cue::new("1").unwrap();
/// assert_eq!(cue.with_path("59"), Err(CueError::PathWithoutList));
/// assert_eq!(Cue::new("1a"), Err(CueError::NotNumber));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Cue {
    number: CueField,
    list: Option<CueField>,
    path: Option<CueField>,
}

impl Cue {
    /// Creates a cue with a number only.
    ///
    /// See [the type's example](Self#examples).
    ///
    /// # Errors
    ///
    /// The field's own: [`CueError::Empty`], [`CueError::NotNumber`] or
    /// [`CueError::TooLong`].
    pub fn new(number: &str) -> Result<Self, CueError> {
        Ok(Self {
            number: CueField::new(number)?,
            list: None,
            path: None,
        })
    }

    /// Returns this cue in the cue list `list`.
    ///
    /// See [the type's example](Self#examples).
    ///
    /// # Errors
    ///
    /// The field's own, or [`CueError::TooLong`] when the cue no longer fits.
    pub fn with_list(self, list: &str) -> Result<Self, CueError> {
        Self::checked(Self {
            list: Some(CueField::new(list)?),
            ..self
        })
    }

    /// Returns this cue on the cue path `path`. The cue must already have a list.
    ///
    /// See [the type's example](Self#examples).
    ///
    /// # Errors
    ///
    /// The field's own, [`CueError::PathWithoutList`] when the cue has no list, or
    /// [`CueError::TooLong`] when the cue no longer fits.
    pub fn with_path(self, path: &str) -> Result<Self, CueError> {
        let path = CueField::new(path)?;
        if self.list.is_none() {
            return Err(CueError::PathWithoutList);
        }
        Self::checked(Self {
            path: Some(path),
            ..self
        })
    }

    /// The cue of the three fields as the wire sends them, `list` and `path` empty when not
    /// sent.
    pub(crate) fn from_wire(number: &[u8], list: &[u8], path: &[u8]) -> Result<Self, CueError> {
        let optional = |bytes: &[u8]| (!bytes.is_empty()).then(|| CueField::from_bytes(bytes));
        let cue = Self {
            number: CueField::from_bytes(number)?,
            list: optional(list).transpose()?,
            path: optional(path).transpose()?,
        };
        if cue.path.is_some() && cue.list.is_none() {
            return Err(CueError::PathWithoutList);
        }
        Self::checked(cue)
    }

    fn checked(cue: Self) -> Result<Self, CueError> {
        if cue.wire_len() > MAX_CUE_BYTES {
            return Err(CueError::TooLong);
        }
        Ok(cue)
    }

    /// The bytes the cue is on the wire, delimiters included.
    pub(crate) fn wire_len(&self) -> usize {
        let field = |field: &Option<CueField>| field.map_or(0, |f| 1 + f.as_bytes().len());
        self.number.as_bytes().len() + field(&self.list) + field(&self.path)
    }

    /// The `Q_number`.
    #[must_use]
    pub fn number(&self) -> &CueField {
        &self.number
    }

    /// The `Q_list`, if the cue names one.
    #[must_use]
    pub fn list(&self) -> Option<&CueField> {
        self.list.as_ref()
    }

    /// The `Q_path`, if the cue names one.
    #[must_use]
    pub fn path(&self) -> Option<&CueField> {
        self.path.as_ref()
    }
}

/// A time of hours, minutes, seconds and frames, as used by timed commands.
///
/// It is the five bytes `hr mn sc fr` and either subframes `ff` (hundredths of a frame) or a
/// status `st` (MSC section 3.2.1). This is the time code of RP-013 p.8, a
/// [`machine_control::StandardTimeCode`].
///
/// Show Control reserves two of that code's flags as zero: "blank" and "no time code".
///
/// A label that drop-frame counting skips reads as the next one that exists. `00:22:00:00` is
/// `00:22:00:02` (MSC section 3.2.1, "Drop Frame Notes", note 2).
///
/// # Examples
///
/// Ten seconds into the show, at 30 frames per second:
///
/// ```
/// use tutti_universal_sysex::machine_control::{
///     StandardTimeCode, Subframes, TimeLabel, TimeTail,
/// };
/// use tutti_universal_sysex::mtc::{Rate, TimeCode};
/// use tutti_universal_sysex::show_control::StandardTimeSpecification;
///
/// let label = TimeLabel::new(TimeCode::from_frame_count(300, Rate::Fps30));
/// let tail = TimeTail::Subframes(Subframes::new(0).unwrap());
/// let time = StandardTimeSpecification::new(StandardTimeCode { label, tail }).unwrap();
/// assert_eq!(time.time_code().label, label);
///
/// // A blank label is refused.
/// let blank = TimeLabel::blank(Rate::Fps30);
/// assert!(StandardTimeSpecification::new(StandardTimeCode { label: blank, tail }).is_none());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StandardTimeSpecification(machine_control::StandardTimeCode);

impl StandardTimeSpecification {
    /// Returns the time `code`, or `None` for a blank label or a status with the "no time code"
    /// bit (`n`) set. Machine Control uses those; Show Control reserves them.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn new(code: machine_control::StandardTimeCode) -> Option<Self> {
        let status_n = matches!(
            code.tail,
            machine_control::TimeTail::Status(machine_control::CodeStatus {
                no_time_code: true,
                ..
            })
        );
        (!code.label.is_blank() && !status_n).then_some(Self(code))
    }

    /// The time code.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn time_code(self) -> machine_control::StandardTimeCode {
        self.0
    }

    /// Returns how long the time is, where it states how long something takes (the time of
    /// TIMED_GO and SET, and the maximum time of STANDING_BY), or `None` if it is negative.
    ///
    /// The frames are counted as the rate and its drop-frame numbering say, and a subframe is a
    /// hundredth of a frame (section 3.2.1).
    ///
    /// # Examples
    ///
    /// ```
    /// use core::time::Duration;
    /// use tutti_universal_sysex::machine_control::{
    ///     StandardTimeCode, Subframes, TimeLabel, TimeTail,
    /// };
    /// use tutti_universal_sysex::mtc::{Rate, TimeCode};
    /// use tutti_universal_sysex::show_control::StandardTimeSpecification;
    ///
    /// // 30 frames at 25 a second.
    /// let code = StandardTimeCode {
    ///     label: TimeLabel::new(TimeCode::from_frame_count(30, Rate::Fps25)),
    ///     tail: TimeTail::Subframes(Subframes::new(0).unwrap()),
    /// };
    /// let time = StandardTimeSpecification::new(code).unwrap();
    /// assert_eq!(time.duration(), Some(Duration::from_millis(1200)));
    /// ```
    #[must_use]
    pub fn duration(self) -> Option<Duration> {
        let machine_control::StandardTimeCode { label, tail } = self.0;
        if label.sign() == machine_control::Sign::Negative {
            return None;
        }
        let time = label.time_code();
        let subframes = match tail {
            machine_control::TimeTail::Subframes(count) => count.get(),
            machine_control::TimeTail::Status(_) => 0,
        };
        let hundredths = time.frame_count() * 100 + u64::from(subframes);
        let (frames, seconds) = SmpteFrameRate::from(time.rate()).ratio();
        // A day of hundredths, times 1001 and ten million, is within a u64.
        Some(Duration::from_nanos(
            hundredths * seconds * 10_000_000 / frames,
        ))
    }

    /// Returns the shortest time the form can say that is no less than `duration`, as a
    /// maximum time of STANDING_BY must not be (section 5, STANDING_BY), or `None` if
    /// `duration` is a day or more. It is written at 25 frames a second, in hundredths of a
    /// frame.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::time::Duration;
    /// use tutti_universal_sysex::show_control::StandardTimeSpecification;
    ///
    /// let time = StandardTimeSpecification::rounded_up(Duration::from_nanos(1)).unwrap();
    /// assert_eq!(time.duration(), Some(Duration::from_micros(400)));
    /// ```
    #[must_use]
    pub fn rounded_up(duration: Duration) -> Option<Self> {
        // A hundredth of a frame at 25 a second.
        const HUNDREDTH: u128 = 400_000;
        let hundredths = u64::try_from(duration.as_nanos().div_ceil(HUNDREDTH)).ok()?;
        if hundredths >= 24 * 60 * 60 * 25 * 100 {
            return None;
        }
        let time = TimeCode::from_frame_count(hundredths / 100, Rate::Fps25);
        let subframes = machine_control::Subframes::new(u8::try_from(hundredths % 100).ok()?)?;
        Self::new(machine_control::StandardTimeCode {
            label: machine_control::TimeLabel::new(time),
            tail: machine_control::TimeTail::Subframes(subframes),
        })
    }

    pub(crate) fn from_wire(bytes: [U7; 5]) -> Option<Self> {
        Self::new(machine_control::StandardTimeCode::from_wire(bytes)?)
    }

    pub(crate) fn to_wire(self) -> [U7; 5] {
        self.0.to_wire()
    }
}

/// Why a two-phase commit command was cancelled or failed (MSC section 6.7).
///
/// It is a 16-bit value whose low two bits are zero, sent as two bytes `s1 s2` with
/// `status = (s1 * 4) + (s2 * 512)`. The constants are the standard codes.
///
/// Codes `8000` and above mean the same for every command format. `1000` to `7FFC` depend on the
/// format, and `0004` to `0FFC` on the manufacturer too.
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::show_control::StatusCode;
///
/// // 80 24, "not standing by", is sent as `09 40`.
/// let bytes = StatusCode::NOT_STANDING_BY.to_bytes();
/// assert_eq!(bytes.map(|b| b.get()), [0x09, 0x40]);
/// assert_eq!(StatusCode::from_bytes(bytes[0], bytes[1]), StatusCode::NOT_STANDING_BY);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(what = "a status code (a multiple of 4)", valid = |raw| raw & 3 == 0))]
pub struct StatusCode(u16);

impl StatusCode {
    /// `00 00`: unknown or undefined error (ABORT).
    pub const UNKNOWN: Self = Self(0x0000);
    /// `80 04`: completing (CANCELLED).
    pub const COMPLETING: Self = Self(0x8004);
    /// `80 08`: paused (CANCELLED).
    pub const PAUSED: Self = Self(0x8008);
    /// `80 0C`: terminated (CANCELLED).
    pub const TERMINATED: Self = Self(0x800C);
    /// `80 10`: reversed (CANCELLED).
    pub const REVERSED: Self = Self(0x8010);
    /// `80 00`: checksum error (ABORT).
    pub const CHECKSUM_ERROR: Self = Self(0x8000);
    /// `80 20`: timeout; only a controller's internal reading, never transmitted (ABORT).
    pub const TIMEOUT: Self = Self(0x8020);
    /// `80 24`: not standing by (CANCELLED and ABORT).
    pub const NOT_STANDING_BY: Self = Self(0x8024);
    /// `80 28`: manual override initiated (ABORT), and manual override in progress
    /// (CANCELLED).
    pub const MANUAL_OVERRIDE: Self = Self(0x8028);
    /// `80 30`: manual override in progress (ABORT).
    pub const MANUAL_OVERRIDE_IN_PROGRESS: Self = Self(0x8030);
    /// `80 40`: deadman interlock not established (ABORT).
    pub const DEADMAN_INTERLOCK_NOT_ESTABLISHED: Self = Self(0x8040);
    /// `80 44`: required safety interlock not established (ABORT).
    pub const SAFETY_INTERLOCK_NOT_ESTABLISHED: Self = Self(0x8044);
    /// `80 50`: unknown `Q_number` (ABORT).
    pub const UNKNOWN_Q_NUMBER: Self = Self(0x8050);
    /// `80 54`: unknown `Q_list` (ABORT).
    pub const UNKNOWN_Q_LIST: Self = Self(0x8054);
    /// `80 58`: unknown `Q_path` (ABORT).
    pub const UNKNOWN_Q_PATH: Self = Self(0x8058);
    /// `80 5C`: too many cues active (ABORT).
    pub const TOO_MANY_CUES_ACTIVE: Self = Self(0x805C);
    /// `80 60`: cue out of sequence (ABORT).
    pub const CUE_OUT_OF_SEQUENCE: Self = Self(0x8060);
    /// `80 64`: invalid d1 cue data value (ABORT).
    pub const INVALID_D1: Self = Self(0x8064);
    /// `80 68`: invalid d2 cue data value (ABORT).
    pub const INVALID_D2: Self = Self(0x8068);
    /// `80 6C`: invalid d3 cue data value (ABORT).
    pub const INVALID_D3: Self = Self(0x806C);
    /// `80 70`: invalid d4 cue data value (ABORT).
    pub const INVALID_D4: Self = Self(0x8070);
    /// `80 90`: manual cueing of playback medium required (ABORT).
    pub const MANUAL_CUEING_REQUIRED: Self = Self(0x8090);
    /// `80 A0`: power failure in controlled device subsystem (ABORT).
    pub const POWER_FAILURE: Self = Self(0x80A0);
    /// `80 B0`: reading new show cues from disk (ABORT).
    pub const READING_NEW_CUES: Self = Self(0x80B0);

    /// The status of the data bytes `s1 s2`: `(s1 * 4) + (s2 * 512)`.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn from_bytes(s1: U7, s2: U7) -> Self {
        Self(U14::from_msb_lsb(s2, s1).get() * 4)
    }

    /// The data bytes `s1 s2`: `(status / 4) & 7F` and `(status / 512) & 7F`.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn to_bytes(self) -> [U7; 2] {
        let number = U14::masked(self.0 / 4);
        [number.lsb(), number.msb()]
    }
}

/// The checksum of a two-phase commit message: two 7-bit bytes, the low one first (MSC section
/// 6.5).
///
/// It is not a [`U14`]: the two bytes are those of the sum ANDed with `7F7F`, not the halves of a
/// 14-bit number. You meet it in a [`Read::BadChecksum`](crate::universal::Read::BadChecksum).
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::show_control::Checksum;
/// use tutti_midi1::U7;
///
/// let checksum = Checksum::from_bytes(U7::new(0x69).unwrap(), U7::new(0x44).unwrap());
/// assert_eq!(checksum.to_bytes().map(|b| b.get()), [0x69, 0x44]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Checksum([U7; 2]);

impl Checksum {
    /// Where the checksum's two bytes sit in `<command_format> <command> <data>`: after the
    /// two bytes that precede the data.
    pub(crate) const POSITION: core::ops::Range<usize> = 2..4;

    /// The checksum of the bytes `first` (the low one) and `second`.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn from_bytes(first: U7, second: U7) -> Self {
        Self([first, second])
    }

    /// The two bytes as sent: the low one first.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn to_bytes(self) -> [U7; 2] {
        self.0
    }

    /// The checksum of `body`, the bytes `<command_format> <command> <data>` of a message to
    /// `device` (its own two checksum bytes counted as zero, whatever they hold).
    pub(crate) fn new(device: U7, body: impl IntoIterator<Item = u8>) -> Self {
        let mut bytes = body.into_iter().enumerate().map(|(at, byte)| {
            if Self::POSITION.contains(&at) {
                0
            } else {
                byte
            }
        });
        let mut sum = u16::from(device.get());
        while let Some(low) = bytes.next() {
            let high = bytes.next().unwrap_or(0);
            sum = sum.wrapping_add(u16::from_le_bytes([low, high]));
        }
        let [low, high] = sum.to_le_bytes();
        Self([U7::masked(low), U7::masked(high)])
    }
}

/// The number that ties a response to the two-phase commit message it answers, `1` to `16383`
/// (MSC section 6.6). `0` is reserved and cannot be made; a message that carries it reads as
/// [`Read::Unrecognized`](crate::universal::Read::Unrecognized).
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::show_control::SequenceNumber;
///
/// assert!(SequenceNumber::new(0).is_none());
/// assert_eq!(SequenceNumber::new(16_383).unwrap().get(), 16_383);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(
    what = "a sequence number (1 to 16383)",
    valid = |raw| raw != 0 && raw <= 0x3FFF
))]
pub struct SequenceNumber(u16);

impl SequenceNumber {
    /// The two bytes of the number on the wire are those of this.
    pub(crate) const fn to_u14(self) -> U14 {
        U14::masked(self.get())
    }
}

/// What a controller asks a device to do, or what the device answers, with its data (MSC
/// sections 4.3 to 4.5 and 5).
///
/// Where the specification calls a cue optional, it is an `Option<Cue>`. With `None`, the
/// command's own rule applies, such as "the next cue goes" or "all running transitions stop".
///
/// `sequence` numbers a two-phase commit exchange (section 6.6). The checksum (section 6.5) is
/// added on writing and checked on reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    /// `01` GO: starts a transition or fade to a cue.
    Go(Option<Cue>),
    /// `02` STOP: halts the running transition of a cue, or all of them.
    Stop(Option<Cue>),
    /// `03` RESUME: continues the stopped transition of a cue, or all of them.
    Resume(Option<Cue>),
    /// `04` TIMED_GO: a transition of the given time (with subframes, type `{ff}`) to a cue.
    TimedGo {
        /// The transition time.
        time: StandardTimeSpecification,
        /// The cue; none is the next one.
        cue: Option<Cue>,
    },
    /// `05` LOAD: places a cue into a standby position.
    Load(Cue),
    /// `06` SET: the value of a generic control, with the time it takes to reach it, if sent.
    Set {
        /// The generic control number (LSB first on the wire).
        control: U14,
        /// The generic control value (LSB first on the wire).
        value: U14,
        /// The time to reach the value.
        time: Option<StandardTimeSpecification>,
    },
    /// `07` FIRE: triggers the macro with this number.
    Fire(U7),
    /// `08` ALL_OFF: turns every function and output off.
    AllOff,
    /// `09` RESTORE: reestablishes the status from before ALL_OFF.
    Restore,
    /// `0A` RESET: stops the show and loads its top to standby.
    Reset,
    /// `0B` GO_OFF: starts a transition of a cue to the off state.
    GoOff(Option<Cue>),
    /// `10` GO/JAM_CLOCK: GO, and the clock of the cue list jams to the cue's time.
    GoJamClock(Option<Cue>),
    /// `11` STANDBY_+: the next cue after the standby one goes to standby; the list, if sent.
    StandbyPlus(Option<CueField>),
    /// `12` STANDBY_-: the previous cue goes to standby; the list, if sent.
    StandbyMinus(Option<CueField>),
    /// `13` SEQUENCE_+: the next parent cue goes to standby; the list, if sent.
    SequencePlus(Option<CueField>),
    /// `14` SEQUENCE_-: the previous parent cue goes to standby; the list, if sent.
    SequenceMinus(Option<CueField>),
    /// `15` START_CLOCK: starts the Auto Follow clock; the list, if sent.
    StartClock(Option<CueField>),
    /// `16` STOP_CLOCK: stops the clock; the list, if sent.
    StopClock(Option<CueField>),
    /// `17` ZERO_CLOCK: sets the clock to `00:00:00:00.00`; the list, if sent.
    ZeroClock(Option<CueField>),
    /// `18` SET_CLOCK: sets the clock to a time; the list, if sent.
    SetClock {
        /// The time.
        time: StandardTimeSpecification,
        /// The cue list.
        list: Option<CueField>,
    },
    /// `19` MTC_CHASE_ON: the clock follows incoming MIDI Time Code; the list, if sent.
    MtcChaseOn(Option<CueField>),
    /// `1A` MTC_CHASE_OFF: the clock stops following MIDI Time Code; the list, if sent.
    MtcChaseOff(Option<CueField>),
    /// `1B` OPEN_CUE_LIST: makes a cue list available.
    OpenCueList(CueField),
    /// `1C` CLOSE_CUE_LIST: makes a cue list unavailable.
    CloseCueList(CueField),
    /// `1D` OPEN_CUE_PATH: makes a cue path available.
    OpenCuePath(CueField),
    /// `1E` CLOSE_CUE_PATH: makes a cue path unavailable.
    CloseCuePath(CueField),
    /// `20` STANDBY (two-phase commit, controller to device): places the cue in a ready state.
    Standby {
        /// The sequence number.
        sequence: SequenceNumber,
        /// The four cue data values `d1` to `d4` (zeros when unknown).
        data: [U7; 4],
        /// The cue.
        cue: Cue,
    },
    /// `21` STANDING_BY (device to controller): the cue is ready.
    StandingBy {
        /// The sequence number of the STANDBY it answers.
        sequence: SequenceNumber,
        /// The most time the cue takes to execute.
        max_time: StandardTimeSpecification,
        /// The cue, optionally.
        cue: Option<Cue>,
    },
    /// `22` GO_2PC (controller to device): starts the cue.
    Go2pc {
        /// The sequence number.
        sequence: SequenceNumber,
        /// The four cue data values `d1` to `d4`, the STANDBY's.
        data: [U7; 4],
        /// The cue.
        cue: Cue,
    },
    /// `23` COMPLETE (device to controller): the cue has completed.
    Complete {
        /// The sequence number of the GO_2PC it answers.
        sequence: SequenceNumber,
        /// The cue, optionally.
        cue: Option<Cue>,
    },
    /// `24` CANCEL (controller to device): the cue operation is to end.
    Cancel {
        /// The sequence number.
        sequence: SequenceNumber,
        /// The cue.
        cue: Cue,
    },
    /// `25` CANCELLED (device to controller): the CANCEL was honored.
    Cancelled {
        /// What became of the cue.
        status: StatusCode,
        /// The sequence number of the CANCEL it answers.
        sequence: SequenceNumber,
    },
    /// `26` ABORT (device to controller): a STANDBY, GO_2PC or CANCEL failed.
    Abort {
        /// Why.
        status: StatusCode,
        /// The sequence number of the message that failed.
        sequence: SequenceNumber,
    },
}

/// A Show Control message: which equipment it is for, and the command.
///
/// It is `<command_format> <command> <data>` (MSC section 2.1). Who receives it is set in
/// [`Addressed`](crate::Addressed): `00` to `6F` are single devices, `70` to `7E` groups and `7F`
/// all devices.
///
/// # Examples
///
/// Telling every lighting desk to run cue 25:
///
/// ```
/// use tutti_universal_sysex::show_control::{Command, CommandFormat, Cue, Message};
/// use tutti_universal_sysex::universal::RealTime;
/// use tutti_universal_sysex::{Addressed, Recipient, Universal};
///
/// let go = Command::Go(Some(Cue::new("25").unwrap()));
/// let message = Message::new(CommandFormat::Lighting, go).unwrap();
/// let addressed = Addressed {
///     device_id: Recipient::AllCall,
///     message: Universal::RealTime(RealTime::ShowControl(message)),
/// };
/// let bytes: Vec<u8> = addressed.payload().as_slice().iter().map(|b| b.get()).collect();
/// // Real Time, all devices, Show Control, lighting, GO, then "25" in ASCII.
/// assert_eq!(bytes, [0x7F, 0x7F, 0x02, 0x01, 0x01, b'2', b'5']);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Message {
    format: CommandFormat,
    command: Command,
}

/// Why a [`Message`] is refused.
///
/// Specification: MSC 1.1.1 section 2.1, note 2 (the length of a message).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The message is more than 128 bytes with `F0` and `F7` (section 2.1 note 2).
    #[error("a Show Control message is at most 128 bytes with F0 and F7, this one is {length}")]
    TooLong {
        /// The bytes the message takes, `F0` and `F7` included.
        length: usize,
    },
    /// A status that is not sent in the response given: a CANCELLED carries the six of a
    /// [`Disposition`], an ABORT those of a [`Refusal`] (sections 5 and 6.7).
    #[error("the status {status:?} is not sent in this response")]
    Status {
        /// The status.
        status: StatusCode,
    },
}

impl Message {
    /// The bytes before a command's data: `F0 7F <device_ID> 02 <command_format> <command>` and
    /// the closing `F7`.
    const FRAMING_BYTES: usize = 7;

    /// Creates a message that sends `command` to equipment of kind `format`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::TooLong`] if the message takes more than 128 bytes with `F0` and `F7`,
    /// and [`Error::Status`] for a CANCELLED or an ABORT whose status it does not carry.
    ///
    /// # Examples
    ///
    /// A cue that fits a GO may not fit a STANDBY, which has eight bytes before the cue:
    ///
    /// ```
    /// use tutti_midi1::{U7, U14};
    /// use tutti_universal_sysex::show_control::{
    ///     Command, CommandFormat, Cue, Error, MAX_CUE_BYTES, Message, SequenceNumber,
    /// };
    ///
    /// let cue = Cue::new(&"1".repeat(MAX_CUE_BYTES)).unwrap();
    /// assert!(Message::new(CommandFormat::Lighting, Command::Go(Some(cue))).is_ok());
    ///
    /// let standby = Command::Standby {
    ///     sequence: SequenceNumber::new(1).unwrap(),
    ///     data: [U7::MIN; 4],
    ///     cue,
    /// };
    /// assert_eq!(
    ///     Message::new(CommandFormat::Lighting, standby),
    ///     Err(Error::TooLong { length: 136 })
    /// );
    /// ```
    pub fn new(format: CommandFormat, command: Command) -> Result<Self, Error> {
        let length = Self::FRAMING_BYTES + command.data_len();
        if length > MAX_PAYLOAD + 2 {
            return Err(Error::TooLong { length });
        }
        match command {
            Command::Cancelled { status, .. } if Disposition::try_from(status).is_err() => {
                return Err(Error::Status { status });
            }
            Command::Abort { status, .. } if Refusal::new(status).is_none() => {
                return Err(Error::Status { status });
            }
            _ => {}
        }
        Ok(Self { format, command })
    }

    /// The kind of equipment.
    #[must_use]
    pub const fn format(&self) -> CommandFormat {
        self.format
    }

    /// Returns the message to `to` as bytes, ready to go between `F0` and `F7`.
    ///
    /// It does not allocate.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::Recipient;
    /// use tutti_universal_sysex::show_control::{Command, CommandFormat, Message};
    ///
    /// let reset = Message::new(CommandFormat::Sound, Command::Reset)?;
    /// let payload = reset.payload(Recipient::AllCall);
    /// let bytes: Vec<u8> = payload.as_slice().iter().map(|byte| byte.get()).collect();
    /// assert_eq!(bytes, [0x7F, 0x7F, 0x02, 0x10, 0x0A]);
    /// # Ok::<(), tutti_universal_sysex::show_control::Error>(())
    /// ```
    #[must_use]
    pub fn payload(&self, to: crate::Recipient) -> crate::universal::Payload<MAX_PAYLOAD> {
        // No message is made longer than `MAX_PAYLOAD`.
        crate::Addressed {
            device_id: to,
            message: crate::Universal::RealTime(crate::universal::RealTime::ShowControl(*self)),
        }
        .payload()
        .resized()
    }

    /// The command.
    #[must_use]
    pub const fn command(&self) -> Command {
        self.command
    }
}

impl Command {
    /// Whether the command is one of the two-phase commit messages (`20` to `26`), which carry
    /// a checksum.
    const fn has_checksum(&self) -> bool {
        matches!(
            self,
            Self::Standby { .. }
                | Self::StandingBy { .. }
                | Self::Go2pc { .. }
                | Self::Complete { .. }
                | Self::Cancel { .. }
                | Self::Cancelled { .. }
                | Self::Abort { .. }
        )
    }

    /// The bytes of the command's data, after the command byte: the checksum and the
    /// sequence number of a two-phase commit message included.
    fn data_len(&self) -> usize {
        let cue = |cue: &Option<Cue>| cue.as_ref().map_or(0, Cue::wire_len);
        let list = |field: &Option<CueField>| field.as_ref().map_or(0, |f| f.as_bytes().len());
        let time = |time: &Option<StandardTimeSpecification>| time.map_or(0, |_| TIME_BYTES);
        match self {
            Self::Go(c)
            | Self::Stop(c)
            | Self::Resume(c)
            | Self::GoOff(c)
            | Self::GoJamClock(c) => cue(c),
            Self::TimedGo { cue: c, .. } => TIME_BYTES + cue(c),
            Self::Load(c) => c.wire_len(),
            Self::Set { time: t, .. } => 2 * SYNC_BYTES + time(t),
            Self::Fire(_) => 1,
            Self::AllOff | Self::Restore | Self::Reset => 0,
            Self::StandbyPlus(f)
            | Self::StandbyMinus(f)
            | Self::SequencePlus(f)
            | Self::SequenceMinus(f)
            | Self::StartClock(f)
            | Self::StopClock(f)
            | Self::ZeroClock(f)
            | Self::MtcChaseOn(f)
            | Self::MtcChaseOff(f) => list(f),
            Self::SetClock { list: f, .. } => TIME_BYTES + list(f),
            Self::OpenCueList(f)
            | Self::CloseCueList(f)
            | Self::OpenCuePath(f)
            | Self::CloseCuePath(f) => f.as_bytes().len(),
            Self::Standby { cue: c, .. } | Self::Go2pc { cue: c, .. } => {
                2 * SYNC_BYTES + 4 + c.wire_len()
            }
            Self::StandingBy { cue: c, .. } => 2 * SYNC_BYTES + TIME_BYTES + cue(c),
            Self::Complete { cue: c, .. } => 2 * SYNC_BYTES + cue(c),
            Self::Cancel { cue: c, .. } => 2 * SYNC_BYTES + c.wire_len(),
            Self::Cancelled { .. } | Self::Abort { .. } => 3 * SYNC_BYTES,
        }
    }
}

impl AsRef<str> for CueField {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl core::fmt::Display for CueField {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl core::str::FromStr for CueField {
    type Err = CueError;

    /// As [`new`](CueField::new).
    fn from_str(text: &str) -> Result<Self, CueError> {
        Self::new(text)
    }
}
