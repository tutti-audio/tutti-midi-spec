//! The values that commands and information fields are made of: time code, speeds, track bitmaps,
//! user bits and names (RP-013 pp.8 to 12).

use crate::mtc;
use tutti_midi_derive::WireEnum;
use tutti_midi1::data_types::U4;
use tutti_midi1::{U7, U14};

use super::{Bytes, BytesError};
use tutti_music::SmpteFrameRate;
use tutti_units::{Real, TimecodeFrames, Unit};

use crate::bits::{Bits, join_fourteen, split_fourteen};

/// Which way a speed or a step goes (the `g` bit, RP-013 pp.11 and 30).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum Direction {
    /// `0`: forward.
    #[wire(0)]
    Forward,
    /// `1`: reverse.
    #[wire(1)]
    Reverse,
}

/// Whether a time code is below zero, as a time offset can be (the `g` bit of the frames byte,
/// RP-013 pp.8 and 9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum Sign {
    /// `0`: zero or above.
    #[wire(0)]
    Positive,
    /// `1`: below zero, where the field permits signed time code.
    #[wire(1)]
    Negative,
}

/// A fraction of a frame in hundredths, `0` to `99` (RP-013 p.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(what = "a subframe count (0 to 99)", valid = |raw| raw < 100))]
pub struct Subframes(u8);

impl Subframes {
    /// On the frame: no hundredths past it.
    pub const ZERO: Self = Self(0);
}

/// A time written as hours, minutes, seconds and frames, with the flags stored beside it (RP-013
/// p.8).
///
/// The time and its frame rate (frames per second) are an [`mtc::TimeCode`]. A message carries the
/// rate as a two-bit code in the hours byte. A **blank** label stands
/// for time code never loaded and reads as all zeroes.
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::machine_control::{Sign, TimeLabel};
/// use tutti_universal_sysex::mtc::{Rate, TimeCode};
///
/// let time = TimeCode::from_frame_count(30, Rate::Fps30);
/// let label = TimeLabel::new(time).with_sign(Sign::Negative).with_color_frame(true);
/// assert_eq!(label.time_code(), time);
/// assert_eq!(label.sign(), Sign::Negative);
/// assert!(label.is_color_frame());
/// assert!(!label.is_blank());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TimeLabel {
    time_code: mtc::TimeCode,
    color_frame: bool,
    blank: bool,
    sign: Sign,
}

impl TimeLabel {
    /// Creates the label of `time_code`: positive, not color framed.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::{Sign, TimeLabel};
    /// use tutti_universal_sysex::mtc::{Rate, TimeCode};
    ///
    /// // Frame 30 at 30 frames a second is one second in.
    /// let label = TimeLabel::new(TimeCode::from_frame_count(30, Rate::Fps30));
    /// assert_eq!(label.time_code().timecode().seconds(), 1);
    /// assert_eq!(label.sign(), Sign::Positive);
    /// assert!(!label.is_blank());
    /// ```
    #[must_use]
    pub const fn new(time_code: mtc::TimeCode) -> Self {
        Self {
            time_code,
            color_frame: false,
            blank: false,
            sign: Sign::Positive,
        }
    }

    /// Creates the blank label at `rate`: time code never loaded, `00:00:00:00`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::TimeLabel;
    /// use tutti_universal_sysex::mtc::Rate;
    ///
    /// assert!(TimeLabel::blank(Rate::Fps25).is_blank());
    /// ```
    #[must_use]
    pub fn blank(rate: mtc::Rate) -> Self {
        Self {
            time_code: mtc::TimeCode::from_frame_count(0, rate),
            color_frame: false,
            blank: true,
            sign: Sign::Positive,
        }
    }

    /// Returns this label with the color frame flag (a video signal property) set to `color_frame`.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn with_color_frame(self, color_frame: bool) -> Self {
        Self {
            color_frame,
            ..self
        }
    }

    /// Returns this label with `sign`. Use [`Sign::Negative`] only where the field permits signed
    /// time code.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn with_sign(self, sign: Sign) -> Self {
        Self { sign, ..self }
    }

    /// Returns the time and its frame rate.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn time_code(self) -> mtc::TimeCode {
        self.time_code
    }

    /// Returns `true` if the code is color framed.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn is_color_frame(self) -> bool {
        self.color_frame
    }

    /// Returns `true` if time code was never loaded into the field.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn is_blank(self) -> bool {
        self.blank
    }

    /// Returns the sign of the value.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn sign(self) -> Sign {
        self.sign
    }

    /// The four bytes `hr mn sc fr`, the last with the final-byte flag `status`: whether the
    /// time code's last byte is status and not subframes.
    pub(super) fn head(self, status: bool) -> [U7; 4] {
        let p = self.time_code;
        let number = |flag: bool, number: u8| {
            Bits::zero()
                .with_flag(FLAG_BIT, flag)
                .with_field(0, 6, number)
                .byte()
        };
        [
            p.hours_byte(),
            number(self.color_frame, p.timecode().minutes()),
            number(self.blank, p.timecode().seconds()),
            Bits::zero()
                .with_field(SIGN_BIT, 1, self.sign.get())
                .with_flag(STATUS_BIT, status)
                .with_field(0, 5, p.timecode().frames())
                .byte(),
        ]
    }

    /// The label of four data bytes and whether the last said status;
    /// `None` for a field out of range, or a blank label with numbers in it.
    /// A label that drop-frame counting skips is the next one that exists
    /// (RP-013 p.10, note 2; RP-002 section 3.2.1, note 2, for Show Control).
    pub(super) fn from_head([hr, mn, sc, fr]: [U7; 4]) -> Option<(Self, bool)> {
        let (rate, labels) = labels_of([hr, mn, sc, fr]);
        let [mn, sc, fr] = [mn, sc, fr].map(Bits::new);
        let label = if sc.is_set(FLAG_BIT) {
            let mtc::Labels {
                hours: h,
                minutes: m,
                seconds: s,
                frames: f,
            } = labels;
            if h | m | s | f != 0 {
                return None;
            }
            Self::blank(rate)
        } else {
            Self::new(mtc::TimeCode::next_valid(rate, labels)?)
        };
        let label = label
            .with_color_frame(mn.is_set(FLAG_BIT))
            .with_sign(sign_of(fr));
        Some((label, fr.is_set(STATUS_BIT)))
    }
}

/// The rate and the labels that `hr mn sc fr` name, their flag bits left out and their ranges
/// not yet checked.
pub(super) fn labels_of([hr, mn, sc, fr]: [U7; 4]) -> (mtc::Rate, mtc::Labels) {
    let (rate, hours) = mtc::Rate::from_hours_byte(hr);
    let labels = mtc::Labels {
        hours,
        minutes: Bits::new(mn).field(0, 6),
        seconds: Bits::new(sc).field(0, 6),
        frames: Bits::new(fr).field(0, 5),
    };
    (rate, labels)
}

/// The bit of a minutes or seconds byte that flags colour framing or a blank label.
const FLAG_BIT: u8 = 6;
/// The bit of a frames byte, a speed or a step that is its sign or direction.
const SIGN_BIT: u8 = 6;
/// The bit of a frames byte that says the time code's last byte is status.
const STATUS_BIT: u8 = 5;

/// Where a time code came from and whether to trust it (RP-013 p.8).
///
/// It takes the place of the subframes byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CodeStatus {
    /// `e`: estimated from tape movement (tach or control track), not read from time code.
    pub estimated: bool,
    /// `v`: the number cannot be confirmed (ignored if `estimated`).
    pub invalid: bool,
    /// `d`: the first frame of a four or eight field video sequence.
    pub field_one: bool,
    /// `n`: the field has had no time code read into it since power up or an MMC RESET.
    pub no_time_code: bool,
}

impl CodeStatus {
    /// Returns whether the number could not be confirmed as valid.
    ///
    /// The `invalid` flag says nothing when the code is estimated, and is then ignored (RP-013
    /// p.9).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::CodeStatus;
    ///
    /// let status = |estimated| CodeStatus {
    ///     estimated,
    ///     invalid: true,
    ///     field_one: false,
    ///     no_time_code: false,
    /// };
    /// assert!(status(false).is_unconfirmed());
    /// assert!(!status(true).is_unconfirmed());
    /// ```
    #[must_use]
    pub const fn is_unconfirmed(self) -> bool {
        self.invalid && !self.estimated
    }

    pub(super) fn wire(self) -> U7 {
        Bits::zero()
            .with_flag(6, self.estimated)
            .with_flag(5, self.invalid)
            .with_flag(4, self.field_one)
            .with_flag(3, self.no_time_code)
            .byte()
    }

    /// `None` when a reserved bit is set.
    pub(super) const fn from_wire(byte: U7) -> Option<Self> {
        let bits = Bits::new(byte);
        if bits.any(0, 3) {
            return None;
        }
        Some(Self {
            estimated: bits.is_set(6),
            invalid: bits.is_set(5),
            field_one: bits.is_set(4),
            no_time_code: bits.is_set(3),
        })
    }
}

/// The last byte of a time code: subframes, or status in their place (RP-013 p.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TimeTail {
    /// Fractions of a frame, type `{ff}`.
    Subframes(Subframes),
    /// Code status, type `{st}`.
    Status(CodeStatus),
}

impl TimeTail {
    pub(super) fn wire(self) -> (bool, U7) {
        match self {
            Self::Subframes(count) => (false, U7::masked(count.get())),
            Self::Status(status) => (true, status.wire()),
        }
    }

    pub(super) fn from_wire(is_status: bool, byte: U7) -> Option<Self> {
        if is_status {
            CodeStatus::from_wire(byte).map(Self::Status)
        } else {
            Subframes::new(byte.get()).map(Self::Subframes)
        }
    }
}

/// The direction in bit 6 of `bits`.
pub(super) const fn direction_of(bits: Bits) -> Direction {
    if bits.is_set(SIGN_BIT) {
        Direction::Reverse
    } else {
        Direction::Forward
    }
}

/// The sign in bit 6 of `bits`.
pub(super) const fn sign_of(bits: Bits) -> Sign {
    if bits.is_set(SIGN_BIT) {
        Sign::Negative
    } else {
        Sign::Positive
    }
}

/// A time code as a time code field carries it: five bytes (RP-013 p.8).
///
/// *Drop frame* counting skips some frame numbers to keep pace with 29.97 frames a second. A
/// skipped label read from a message becomes the next one that exists (p.10, "Drop Frame Notes",
/// note 2), with its subframes or status as sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StandardTimeCode {
    /// The hours, minutes, seconds and frames.
    pub label: TimeLabel,
    /// Subframes or status.
    pub tail: TimeTail,
}

impl StandardTimeCode {
    /// Returns the time in hundredths of a frame from zero, negative with its sign.
    ///
    /// A time code with a status byte has no subframes. Frames are counted as they pass, so the
    /// numbers drop-frame counting skips are not counted (p.10).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::{Position, StandardTimeCode, Subframes};
    /// use tutti_universal_sysex::mtc::Rate;
    ///
    /// let at = Position::from_hundredths(-2550, Rate::Fps25);
    /// assert_eq!(StandardTimeCode::from(at).to_hundredths(), -2550);
    /// ```
    #[must_use]
    pub fn to_hundredths(self) -> i64 {
        // A day has 2 592 000 frames at the most.
        let frames = i64::try_from(self.label.time_code().frame_count()).unwrap_or(0);
        let rest = match self.tail {
            TimeTail::Subframes(count) => i64::from(count.get()),
            TimeTail::Status(_) => 0,
        };
        let size = frames * 100 + rest;
        match self.label.sign() {
            Sign::Positive => size,
            Sign::Negative => -size,
        }
    }

    /// The five data bytes `hr mn sc fr` and the tail, the final-byte flag set in `fr` for
    /// status.
    pub(crate) fn to_wire(self) -> [U7; 5] {
        let (status, last) = self.tail.wire();
        let [hr, mn, sc, fr] = self.label.head(status);
        [hr, mn, sc, fr, last]
    }

    /// The time code of five data bytes; `None` for a field out of range or a reserved bit set.
    pub(crate) fn from_wire([hr, mn, sc, fr, last]: [U7; 5]) -> Option<Self> {
        let (label, status) = TimeLabel::from_head([hr, mn, sc, fr])?;
        Some(Self {
            label,
            tail: TimeTail::from_wire(status, last)?,
        })
    }
}

/// A point in time down to a hundredth of a frame, as a LOCATE target uses it.
///
/// It is a time code whose last byte is subframes (type `{ff}`), which is also what a general
/// purpose register holds. A [`StandardTimeCode`] converts into it with `try_from`.
///
/// Specification: RP-013 section "Standard Time Code" (p.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Position {
    /// The hours, minutes, seconds and frames.
    pub label: TimeLabel,
    /// The fraction of a frame.
    pub subframes: Subframes,
}

impl Position {
    /// Returns the position in hundredths of a frame from zero, negative with its sign.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::Position;
    /// use tutti_universal_sysex::mtc::Rate;
    ///
    /// // One second and a quarter frame at 25 frames a second.
    /// let at = Position::from_hundredths(2525, Rate::Fps25);
    /// assert_eq!(at.label.time_code().timecode().seconds(), 1);
    /// assert_eq!(at.subframes.get(), 25);
    /// assert_eq!(at.to_hundredths(), 2525);
    /// ```
    #[must_use]
    pub fn to_hundredths(self) -> i64 {
        StandardTimeCode::from(self).to_hundredths()
    }

    /// Creates the position `value` hundredths of a frame from zero at `rate`, with the sign of
    /// `value`. Whole days are left out.
    ///
    /// See [`to_hundredths`](Self::to_hundredths) for an example.
    #[must_use]
    pub fn from_hundredths(value: i64, rate: mtc::Rate) -> Self {
        let size = value.unsigned_abs() % (u64::from(rate.frames_per_day()) * 100);
        let label = TimeLabel::new(mtc::TimeCode::from_frame_count(size / 100, rate));
        let sign = if value < 0 && size != 0 {
            Sign::Negative
        } else {
            Sign::Positive
        };
        Self {
            label: label.with_sign(sign),
            // A remainder of 100 is a subframe count.
            subframes: u8::try_from(size % 100)
                .ok()
                .and_then(Subframes::new)
                .unwrap_or(Subframes::ZERO),
        }
    }

    /// Creates the position `whole` frames plus `fraction` of a frame after `00:00:00:00` at
    /// `rate`.
    ///
    /// Returns `None` if `whole` is not a frame of the day: below zero, or `24:00:00:00` and later,
    /// since a locate there would name another time of day. The fraction is cut to whole hundredths
    /// and clamped to `0` to `99`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::Position;
    /// use tutti_universal_sysex::mtc::Rate;
    /// use tutti_units::TimecodeFrames;
    ///
    /// // 75 and a half frames at 25 frames a second: 00:00:03:00, subframe 50.
    /// let at = Position::from_frames(75, TimecodeFrames::new(0.5), Rate::Fps25).unwrap();
    /// assert_eq!(at.label.time_code().timecode().seconds(), 3);
    /// assert_eq!(at.subframes.get(), 50);
    /// assert!(Position::from_frames(-1, TimecodeFrames::ZERO, Rate::Fps25).is_none());
    /// ```
    #[must_use]
    pub fn from_frames(whole: i64, fraction: TimecodeFrames, rate: mtc::Rate) -> Option<Self> {
        let count = u64::try_from(whole)
            .ok()
            .filter(|count| *count < SmpteFrameRate::from(rate).frames_per_day())?;
        let hundredths = Real::floor(fraction.get() * 100.0).clamp(0.0, 99.0);
        Some(Self {
            label: TimeLabel::new(mtc::TimeCode::from_frame_count(count, rate)),
            // `hundredths` is a whole number in 0..=99 (a NaN reads 0).
            subframes: Subframes::new(hundredths as u8).unwrap_or(Subframes::ZERO),
        })
    }
}

/// The error for turning a time code that carries status, not subframes, into a [`Position`].
///
/// It holds the time code.
///
/// Specification: RP-013 section "Standard Time Code" (p.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("the time code carries status, not subframes")]
pub struct PositionError(pub StandardTimeCode);

impl From<Position> for StandardTimeCode {
    fn from(position: Position) -> Self {
        Self {
            label: position.label,
            tail: TimeTail::Subframes(position.subframes),
        }
    }
}

impl TryFrom<StandardTimeCode> for Position {
    type Error = PositionError;

    fn try_from(code: StandardTimeCode) -> Result<Self, PositionError> {
        match code.tail {
            TimeTail::Subframes(subframes) => Ok(Self {
                label: code.label,
                subframes,
            }),
            TimeTail::Status(_) => Err(PositionError(code)),
        }
    }
}

/// The frames of a short time code, `0` to `29` (RP-013 p.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(what = "a short time code's frames (0 to 29)", valid = |raw| raw < 30))]
pub struct ShortFrames(u8);

/// A time code cut down to two bytes: frames, and subframes or status (RP-013 p.9).
///
/// Hours, minutes and seconds are left out until they change.
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::machine_control::{
///     ShortFrames, Sign, StandardShortTimeCode, Subframes, TimeTail,
/// };
///
/// let frames = ShortFrames::new(12).unwrap();
/// let tail = TimeTail::Subframes(Subframes::new(50).unwrap());
/// let code = StandardShortTimeCode::new(frames, Sign::Positive, tail);
/// assert_eq!(code.frames(), frames);
/// assert_eq!(code.sign(), Sign::Positive);
/// assert_eq!(code.tail(), tail);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StandardShortTimeCode {
    frames: ShortFrames,
    sign: Sign,
    tail: TimeTail,
}

/// The short form of a time code: its frames, sign and last byte.
impl From<StandardTimeCode> for StandardShortTimeCode {
    fn from(code: StandardTimeCode) -> Self {
        // A time code's frames are below 30.
        let frames = ShortFrames(code.label.time_code().labels().frames);
        Self::new(frames, code.label.sign(), code.tail)
    }
}

impl StandardShortTimeCode {
    /// Creates the short code of `frames`, `sign` and `tail`.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn new(frames: ShortFrames, sign: Sign, tail: TimeTail) -> Self {
        Self { frames, sign, tail }
    }

    /// Returns the frames, `0` to `29`.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn frames(self) -> ShortFrames {
        self.frames
    }

    /// Returns the sign of the value.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn sign(self) -> Sign {
        self.sign
    }

    /// Returns the subframes or status.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn tail(self) -> TimeTail {
        self.tail
    }

    /// The two bytes `fr` and the tail, the final-byte flag set in `fr` for status.
    pub(super) fn wire(self) -> [U7; 2] {
        let (status, last) = self.tail.wire();
        let fr = Bits::zero()
            .with_field(SIGN_BIT, 1, self.sign.get())
            .with_flag(STATUS_BIT, status)
            .with_field(0, 5, self.frames.get())
            .byte();
        [fr, last]
    }

    /// The short time code of two data bytes; `None` for frames out of range or a reserved bit
    /// set in the tail.
    pub(super) fn from_wire(fr: U7, last: U7) -> Option<Self> {
        let bits = Bits::new(fr);
        Some(Self::new(
            ShortFrames::new(bits.field(0, 5))?,
            sign_of(bits),
            TimeTail::from_wire(bits.is_set(STATUS_BIT), last)?,
        ))
    }
}

/// The shift count of a [`Speed`], `0` to `7`: each step doubles the speed (RP-013 p.11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(bits = 3))]
pub struct Shift(u8);

/// The 17 bit number of a [`Speed`], `0` to `0x1_FFFF` (RP-013 p.11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(bits = 17))]
pub struct Mantissa(u32);

/// A speed and direction, as a multiple of normal play speed (RP-013 p.11).
///
/// The value is `mantissa / 2^(14 - shift)`. It goes on the wire as three bytes: a 17 bit mantissa
/// with its binary point `3 + shift` bits from the top.
///
/// # Examples
///
/// Half speed, backwards:
///
/// ```
/// use tutti_universal_sysex::machine_control::{Direction, Mantissa, Shift, Speed};
///
/// let half = Speed::new(Direction::Reverse, Shift::new(0).unwrap(), Mantissa::new(0x2000).unwrap());
/// let times = f64::from(half.mantissa().get()) / f64::from(1u32 << half.fraction_bits());
/// assert_eq!(times, 0.5);
/// assert_eq!(half.direction(), Direction::Reverse);
/// assert_eq!(half.shift().get(), 0);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Speed {
    direction: Direction,
    shift: Shift,
    mantissa: Mantissa,
}

impl Speed {
    /// Normal play speed, forward.
    pub const PLAY: Self = Self {
        direction: Direction::Forward,
        shift: Shift::new(0).unwrap(),
        mantissa: Mantissa::new(0x4000).unwrap(),
    };

    /// No speed: a transport that stands.
    pub const STOPPED: Self = Self {
        direction: Direction::Forward,
        shift: Shift::new(0).unwrap(),
        mantissa: Mantissa::new(0).unwrap(),
    };

    /// Returns `true` if the speed is zero, in either direction and at any shift.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::Speed;
    ///
    /// assert!(Speed::STOPPED.is_stopped());
    /// assert!(!Speed::PLAY.is_stopped());
    /// ```
    #[must_use]
    pub const fn is_stopped(self) -> bool {
        self.mantissa.get() == 0
    }

    /// Creates the speed `mantissa / 2^(14 - shift)` in `direction`.
    ///
    /// The [type's example](Self#examples) shows one.
    #[must_use]
    pub const fn new(direction: Direction, shift: Shift, mantissa: Mantissa) -> Self {
        Self {
            direction,
            shift,
            mantissa,
        }
    }

    /// Returns the direction.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn direction(self) -> Direction {
        self.direction
    }

    /// Returns the shift count.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn shift(self) -> Shift {
        self.shift
    }

    /// Returns the mantissa.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn mantissa(self) -> Mantissa {
        self.mantissa
    }

    /// Returns the speed as a multiple of play speed, negative in reverse.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::Speed;
    ///
    /// assert_eq!(Speed::PLAY.to_ratio(), 1.0);
    /// assert_eq!(Speed::STOPPED.to_ratio(), 0.0);
    /// ```
    #[must_use]
    pub fn to_ratio(self) -> f64 {
        // At most 14 bits of fraction.
        let value =
            f64::from(self.mantissa.get()) / f64::from(2_u16.pow(u32::from(self.fraction_bits())));
        match self.direction {
            Direction::Forward => value,
            Direction::Reverse => -value,
        }
    }

    /// Returns how many bits of the mantissa are the fraction: `14 - shift`.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn fraction_bits(self) -> u8 {
        14 - self.shift.get()
    }

    /// The three bytes `sh sm sl`: the direction, the shift and the top three bits of the
    /// mantissa, then its low 14 bits as a most significant and a least significant byte.
    pub(super) fn wire(self) -> [U7; 3] {
        let (top, low) = split_fourteen(self.mantissa.get());
        let high = Bits::zero()
            .with_field(SIGN_BIT, 1, self.direction.get())
            .with_field(3, 3, self.shift.get())
            .with_field(0, 3, top);
        [high.byte(), low.msb(), low.lsb()]
    }

    pub(super) fn from_wire([sh, sm, sl]: [U7; 3]) -> Self {
        let sh = Bits::new(sh);
        let low = U14::from_msb_lsb(sm, sl);
        Self::new(
            direction_of(sh),
            Shift::masked(sh.field(3, 3)),
            Mantissa::masked(join_fourteen(sh.field(0, 3), low)),
        )
    }
}

/// A number of step lengths, `0` to `63` (RP-013 p.30).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(bits = 6))]
pub struct StepCount(u8);

/// How far the STEP command moves: a number of step lengths, forwards or back (RP-013 p.30).
///
/// The STEP LENGTH field sets how long one step is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Step {
    direction: Direction,
    count: StepCount,
}

impl Step {
    /// Creates a move of `count` step lengths in `direction`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::{Direction, Step, StepCount};
    ///
    /// let back = Step::new(Direction::Reverse, StepCount::new(2).unwrap());
    /// assert_eq!(back.count().get(), 2);
    /// assert!(StepCount::new(64).is_none());
    /// assert_eq!(back.direction(), Direction::Reverse);
    /// ```
    #[must_use]
    pub const fn new(direction: Direction, count: StepCount) -> Self {
        Self { direction, count }
    }

    /// Returns the direction.
    ///
    /// See the example of [`new`](Self::new).
    #[must_use]
    pub const fn direction(self) -> Direction {
        self.direction
    }

    /// Returns the number of step lengths.
    ///
    /// See the example of [`new`](Self::new).
    #[must_use]
    pub const fn count(self) -> StepCount {
        self.count
    }

    pub(super) fn wire(self) -> U7 {
        Bits::zero()
            .with_field(SIGN_BIT, 1, self.direction.get())
            .with_field(0, 6, self.count.get())
            .byte()
    }

    pub(super) const fn from_wire(byte: U7) -> Self {
        let bits = Bits::new(byte);
        Self {
            direction: direction_of(bits),
            count: StepCount::masked(bits.field(0, 6)),
        }
    }
}

/// An audio track number, counted from 1: `1` to `317` (RP-013 p.11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(
    what = "an audio track (1 to 317)",
    valid = |raw| raw >= 1 && raw <= 317
))]
pub struct AudioTrack(u16);

/// One track of a device (RP-013 p.11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Track {
    /// The video track.
    Video,
    /// The dedicated time code track.
    TimeCode,
    /// Auxiliary track A.
    AuxA,
    /// Auxiliary track B.
    AuxB,
    /// An audio track.
    Audio(AudioTrack),
}

/// The most bytes a track bitmap takes: enough for 317 audio tracks.
pub const MAX_TRACK_BITMAP_BYTES: usize = 46;

/// A set of tracks, such as those armed for recording, one bit per track (RP-013 p.11).
///
/// Each byte holds seven bits, and zero bytes at the end can be left off. A track past the bytes is
/// not in the set.
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::machine_control::{AudioTrack, StandardTrackBitmap, Track};
///
/// let one = Track::Audio(AudioTrack::new(1).unwrap());
/// let three = Track::Audio(AudioTrack::new(3).unwrap());
/// let armed = StandardTrackBitmap::NONE.with(one);
/// assert!(armed.contains(one));
/// assert!(!armed.contains(three));
/// assert_eq!(armed.as_slice().len(), 1);
/// // Audio track 3 is the first bit of the second byte.
/// assert_eq!(armed.with(three).as_slice().len(), 2);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StandardTrackBitmap(Fragment);

impl StandardTrackBitmap {
    /// The set with no tracks.
    pub const NONE: Self = Self(Fragment(Bytes::EMPTY));

    /// Creates the bitmap from its bytes, or returns `None` for a reserved bit set or more than
    /// [`MAX_TRACK_BITMAP_BYTES`] bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_universal_sysex::machine_control::StandardTrackBitmap;
    ///
    /// assert!(StandardTrackBitmap::new(&[U7::MIN; 2]).is_some());
    /// ```
    #[must_use]
    pub fn new(bits: &[U7]) -> Option<Self> {
        Fragment::new(bits).and_then(Self::checked)
    }

    /// The bitmap of wire bytes, `None` for a byte over 127, a reserved bit set
    /// or too many bytes.
    pub(super) fn from_wire(wire: &[u8]) -> Option<Self> {
        Fragment::try_from(wire).ok().and_then(Self::checked)
    }

    /// `bitmap` unless its first byte sets the reserved bit.
    fn checked(bitmap: Fragment) -> Option<Self> {
        let reserved = bitmap
            .as_slice()
            .first()
            .is_some_and(|&b| Bits::new(b).is_set(1));
        (!reserved).then_some(Self(bitmap))
    }

    /// Returns the bitmap's bytes.
    #[must_use]
    pub fn as_slice(&self) -> &[U7] {
        self.0.as_slice()
    }

    /// Returns `true` if no track is in the set.
    ///
    /// The [type's example](Self#examples) shows the sets this is asked of.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.as_slice().iter().all(|&byte| byte == U7::MIN)
    }

    /// Returns the tracks that are in this set and in `other`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::{AudioTrack, StandardTrackBitmap, Track};
    ///
    /// let one = Track::Audio(AudioTrack::new(1).unwrap());
    /// let has = StandardTrackBitmap::NONE.with(one);
    /// let asked = has.with(Track::Video);
    /// assert_eq!(asked.common(has), has);
    /// ```
    #[must_use]
    pub fn common(mut self, other: Self) -> Self {
        let theirs = other.as_slice();
        for (byte, slot) in self.0.0.buffer.iter_mut().enumerate() {
            let other = Bits::new(theirs.get(byte).copied().unwrap_or(U7::MIN));
            let mine = Bits::new(*slot);
            *slot = (0..7)
                .fold(Bits::zero(), |kept, bit| {
                    kept.with_flag(bit, mine.is_set(bit) && other.is_set(bit))
                })
                .byte();
        }
        self
    }

    /// Returns this set as a MASKED WRITE leaves it: in byte `byte` of the bitmap, each bit that
    /// is one in `mask` takes the bit of `data` (RP-013 p.26). A byte past
    /// [`MAX_TRACK_BITMAP_BYTES`] changes nothing, and neither does the reserved bit.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_universal_sysex::machine_control::{StandardTrackBitmap, Track};
    ///
    /// let video = U7::new(0x01).unwrap();
    /// let armed = StandardTrackBitmap::NONE.masked(U7::MIN, video, video);
    /// assert!(armed.contains(Track::Video));
    /// ```
    #[must_use]
    pub fn masked(mut self, byte: U7, mask: U7, data: U7) -> Self {
        let byte = usize::from(byte.get());
        if byte >= MAX_TRACK_BITMAP_BYTES {
            return self;
        }
        // A byte index is below 46, so the end always fits a `u8`.
        let Ok(end) = u8::try_from(byte + 1) else {
            return self;
        };
        let length = self.0.len();
        let slot = &mut self.0.0.buffer[byte];
        let (old, mask, data) = (Bits::new(*slot), Bits::new(mask), Bits::new(data));
        *slot = (0..7)
            .fold(Bits::zero(), |new, bit| {
                let reserved = byte == 0 && bit == 1;
                let from = if mask.is_set(bit) && !reserved {
                    data
                } else {
                    old
                };
                new.with_flag(bit, from.is_set(bit))
            })
            .byte();
        self.0.0.len = length.max(end);
        self
    }

    /// The byte and bit of `track`.
    fn place(track: Track) -> (usize, u8) {
        match track {
            Track::Video => (0, 0),
            Track::TimeCode => (0, 2),
            Track::AuxA => (0, 3),
            Track::AuxB => (0, 4),
            Track::Audio(n) => match n.get() {
                1 => (0, 5),
                2 => (0, 6),
                n => {
                    let k = n - 3;
                    let bit = u8::try_from(k % 7).expect("a remainder of 7 is below 256");
                    (1 + usize::from(k / 7), bit)
                }
            },
        }
    }

    /// Returns `true` if `track` is in the set.
    ///
    /// The [type's example](Self#examples) shows this.
    #[must_use]
    pub fn contains(&self, track: Track) -> bool {
        let (byte, bit) = Self::place(track);
        self.as_slice()
            .get(byte)
            .is_some_and(|&b| Bits::new(b).is_set(bit))
    }

    /// Returns this set with `track` added.
    ///
    /// The [type's example](Self#examples) shows this.
    #[must_use]
    pub fn with(mut self, track: Track) -> Self {
        let (byte, bit) = Self::place(track);
        // A byte index is below 46, so the end always fits a `u8`.
        if let Ok(end) = u8::try_from(byte + 1) {
            let slot = &mut self.0.0.buffer[byte];
            *slot = Bits::new(*slot).with_flag(bit, true).byte();
            self.0.0.len = self.0.len().max(end);
        }
        self
    }
}

/// The flags that go with the user bits (RP-013 p.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UserBitFlags {
    /// `t`: the user bits carry a second time code.
    pub secondary_time_code: bool,
    /// `j`: binary group flag 1.
    pub group_flag_1: bool,
    /// `i`: binary group flag 0.
    pub group_flag_0: bool,
}

/// The user bits of time code: spare data such as a reel number or date (RP-013 p.9).
///
/// They are eight groups of four bits, and flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UserBits {
    /// Binary groups 1 to 8, in order.
    pub groups: [U4; 8],
    /// The flags.
    pub flags: UserBitFlags,
}

impl UserBits {
    /// Returns the four 8-bit characters the eight groups carry, when they carry characters.
    ///
    /// The first is made of groups 8 and 7 and the last of groups 2 and 1, each with the higher
    /// group in its high bits (RP-013 p.10).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::data_types::U4;
    /// use tutti_universal_sysex::machine_control::{UserBitFlags, UserBits};
    ///
    /// // "REEL", group 1 first.
    /// let groups = [0xC, 4, 5, 4, 5, 4, 2, 5].map(|n| U4::new(n).unwrap());
    /// let flags = UserBitFlags {
    ///     secondary_time_code: false,
    ///     group_flag_1: false,
    ///     group_flag_0: false,
    /// };
    /// assert_eq!(&UserBits { groups, flags }.to_bytes(), b"REEL");
    /// ```
    #[must_use]
    pub fn to_bytes(&self) -> [u8; 4] {
        core::array::from_fn(|place| {
            let (high, low) = (7 - 2 * place, 6 - 2 * place);
            U4::join_byte(self.groups[low], self.groups[high])
        })
    }

    /// Returns the second time code the groups carry, or `None` when they carry none.
    ///
    /// They carry one when the `t` flag is set. Its digits are binary coded decimal, units then
    /// tens from group 1: frames, seconds, minutes and hours. The bits of a tens digit that are
    /// the flags of SMPTE time code are left out (RP-013 p.10). `None` also for groups that are
    /// no such number.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::data_types::U4;
    /// use tutti_universal_sysex::machine_control::{UserBitFlags, UserBits};
    /// use tutti_universal_sysex::mtc::Labels;
    ///
    /// // 12:34:56:23
    /// let groups = [3, 2, 6, 5, 4, 3, 2, 1].map(|n| U4::new(n).unwrap());
    /// let flags = UserBitFlags {
    ///     secondary_time_code: true,
    ///     group_flag_1: false,
    ///     group_flag_0: false,
    /// };
    /// let time = UserBits { groups, flags }.secondary_time_code();
    /// assert_eq!(time, Some(Labels { hours: 12, minutes: 34, seconds: 56, frames: 23 }));
    /// ```
    #[must_use]
    pub fn secondary_time_code(&self) -> Option<mtc::Labels> {
        if !self.flags.secondary_time_code {
            return None;
        }
        // The units digit of a pair, and the bits of its tens digit that are not flags.
        let number = |pair: usize, tens_mask: u8, last: u8| {
            let units = self.groups[2 * pair].get();
            let tens = self.groups[2 * pair + 1].get() & tens_mask;
            (units < 10)
                .then(|| 10 * tens + units)
                .filter(|&number| number <= last)
        };
        Some(mtc::Labels {
            frames: number(0, 0x3, 29)?,
            seconds: number(1, 0x7, 59)?,
            minutes: number(2, 0x7, 59)?,
            hours: number(3, 0x3, 23)?,
        })
    }
}

/// Which set a code belongs to: the number of `00` bytes before it (RP-013 p.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Extension {
    /// The base set.
    Base,
    /// `00 nn`: the first extension set.
    First,
    /// `00 00 nn`: the second extension set.
    Second,
}

/// The name of a stored procedure or event, `00` to `7E` (`7F` is reserved, RP-013 pp.34 to 38).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(
    what = "a procedure or event name (00 to 7E, 7F is reserved)",
    valid = |raw| raw <= 0x7E
))]
pub struct Slot(u8);

/// One stored procedure or event, or all of them (`7F`).
///
/// Specification: RP-013 pp.34 to 38 (PROCEDURE, EVENT and GROUP names).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Selection {
    /// The one named.
    One(Slot),
    /// Every one (`7F`).
    All,
}

/// Up to 46 bytes that are stored as they are, without being parsed.
///
/// It holds an error's offending command (possibly cut short), a failure's text, or the data of an
/// undefined command or field.
///
/// Specification: RP-013 section "Segmentation" (p.5) and information field `43` COMMAND ERROR.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Fragment(Bytes);

impl Fragment {
    /// The most bytes a fragment holds.
    pub const MAX: usize = MAX_TRACK_BITMAP_BYTES;

    /// Creates a fragment of `bytes`, or returns `None` for more than [`MAX`](Self::MAX) bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::Fragment;
    /// use tutti_midi1::U7;
    ///
    /// assert!(Fragment::new(&[U7::MIN; Fragment::MAX]).is_some());
    /// assert!(Fragment::new(&[U7::MIN; Fragment::MAX + 1]).is_none());
    /// ```
    #[must_use]
    pub fn new(bytes: &[U7]) -> Option<Self> {
        if bytes.len() > Self::MAX {
            return None;
        }
        Bytes::from_seven(bytes).ok().map(Self)
    }

    /// The fragment of no bytes.
    pub(super) const fn empty() -> Self {
        Self(Bytes::EMPTY)
    }

    /// Returns the bytes.
    #[must_use]
    pub fn as_slice(&self) -> &[U7] {
        self.0.as_slice()
    }

    /// The number of bytes, at most [`MAX`](Self::MAX).
    pub(super) const fn len(&self) -> u8 {
        self.0.len()
    }
}

impl TryFrom<&[u8]> for Fragment {
    type Error = BytesError;

    /// Creates a fragment from message bytes.
    ///
    /// # Errors
    ///
    /// - [`BytesError::NotSevenBit`] if a byte is over 127.
    /// - [`BytesError::TooLong`] if there are more than [`MAX`](Self::MAX) bytes.
    fn try_from(bytes: &[u8]) -> Result<Self, BytesError> {
        if bytes.len() > Self::MAX {
            return Err(BytesError::TooLong { max: Self::MAX });
        }
        Bytes::from_wire(bytes).map(Self)
    }
}

/// The most string bytes one segment carries.
///
/// A message holds 48 bytes, and three go to the segment's code, count and identification.
pub const SEGMENT_BYTES: usize = 45;

/// The string bytes of one [`Segment`](super::Segment), at most [`SEGMENT_BYTES`].
///
/// Each is below 128, so a segment always fits in one message.
///
/// Specification: RP-013 section "Segmentation" (p.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SegmentBytes(Bytes);

impl SegmentBytes {
    /// Creates the segment's bytes, or returns `None` for more than [`SEGMENT_BYTES`].
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::{SEGMENT_BYTES, SegmentBytes};
    /// use tutti_midi1::U7;
    ///
    /// assert!(SegmentBytes::new(&[U7::MIN; SEGMENT_BYTES]).is_some());
    /// assert!(SegmentBytes::new(&[U7::MIN; SEGMENT_BYTES + 1]).is_none());
    /// ```
    #[must_use]
    pub fn new(bytes: &[U7]) -> Option<Self> {
        if bytes.len() > SEGMENT_BYTES {
            return None;
        }
        Bytes::from_seven(bytes).ok().map(Self)
    }

    /// Returns the bytes.
    #[must_use]
    pub fn as_slice(&self) -> &[U7] {
        self.0.as_slice()
    }
}

impl TryFrom<&[u8]> for SegmentBytes {
    type Error = BytesError;

    /// Creates a segment's bytes from message bytes.
    ///
    /// # Errors
    ///
    /// - [`BytesError::NotSevenBit`] if a byte is over 127.
    /// - [`BytesError::TooLong`] if there are more than [`SEGMENT_BYTES`] bytes.
    fn try_from(bytes: &[u8]) -> Result<Self, BytesError> {
        if bytes.len() > SEGMENT_BYTES {
            return Err(BytesError::TooLong { max: SEGMENT_BYTES });
        }
        Bytes::from_wire(bytes).map(Self)
    }
}
