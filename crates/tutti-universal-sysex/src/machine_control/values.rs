//! The values MIDI Machine Control commands and information fields are made
//! of: time code, speeds, track bitmaps, user bits and names (RP-013 pp.8 to 12).

use crate::mtc;
use tutti_midi_derive::WireEnum;
use tutti_midi1::data_types::U4;
use tutti_midi1::{U7, U14};

use super::{Bytes, BytesError};
use tutti_music::SmpteFrameRate;
use tutti_units::{Real, TimecodeFrames, Unit};

use crate::bits::{Bits, join_fourteen, split_fourteen};

/// The direction of a speed or a step (RP-013 pp.11 and 30): the `g` bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum Direction {
    /// `0`: forward.
    #[wire(0)]
    Forward,
    /// `1`: reverse.
    #[wire(1)]
    Reverse,
}

/// The sign of a time code or short time code (RP-013 pp.8 and 9): the
/// `g` bit of the frames byte.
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

/// The hours, minutes, seconds and frames of a time code with the flags that
/// ride in their spare bits (RP-013 p.8).
///
/// The position and its frame rate are an [`mtc::TimeCode`]'s: the labels with
/// their ranges and the two-bit rate code in the hours byte. A **blank** label stands for time code never loaded and reads as all
/// zeroes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TimeLabel {
    time_code: mtc::TimeCode,
    color_frame: bool,
    blank: bool,
    sign: Sign,
}

impl TimeLabel {
    /// The label of `position`, positive and not colour framed.
    #[must_use]
    pub const fn new(time_code: mtc::TimeCode) -> Self {
        Self {
            time_code,
            color_frame: false,
            blank: false,
            sign: Sign::Positive,
        }
    }

    /// The blank label at `rate`: time code never loaded, `00:00:00:00`.
    #[must_use]
    pub fn blank(rate: mtc::Rate) -> Self {
        Self {
            time_code: mtc::TimeCode::from_frame_count(0, rate),
            color_frame: false,
            blank: true,
            sign: Sign::Positive,
        }
    }

    /// This label with the colour-frame flag set to `color_frame`.
    #[must_use]
    pub const fn with_color_frame(self, color_frame: bool) -> Self {
        Self {
            color_frame,
            ..self
        }
    }

    /// This label with `sign`, negative only where the field permits signed
    /// time code.
    #[must_use]
    pub const fn with_sign(self, sign: Sign) -> Self {
        Self { sign, ..self }
    }

    /// The labels and their frame rate.
    #[must_use]
    pub const fn time_code(self) -> mtc::TimeCode {
        self.time_code
    }

    /// Whether the code is colour framed.
    #[must_use]
    pub const fn is_color_frame(self) -> bool {
        self.color_frame
    }

    /// Whether time code was never loaded into the field.
    #[must_use]
    pub const fn is_blank(self) -> bool {
        self.blank
    }

    /// The sign of the value.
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

/// The status byte that stands in for subframes: where the code came from and
/// whether to trust it (RP-013 p.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CodeStatus {
    /// `e`: tach or control track updated code, not read time code.
    pub estimated: bool,
    /// `v`: the number's validity cannot be confirmed (ignored if `estimated`).
    pub invalid: bool,
    /// `d`: the first frame of a four or eight field video sequence.
    pub field_one: bool,
    /// `n`: no time code has been read since power up or an MMC RESET.
    pub no_time_code: bool,
}

impl CodeStatus {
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

/// The last byte of a time code: subframes, or status in their place
/// (RP-013 p.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TimeTail {
    /// Fractional frames, type `{ff}`.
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

/// The standard time code of five bytes, `hr mn sc fr` and subframes or
/// status (RP-013 p.8).
///
/// Read off the wire, a label that drop-frame counting skips is the next one that exists
/// (RP-013 p.10, "Drop Frame Notes", note 2), with its subframes or status as sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StandardTimeCode {
    /// The labels.
    pub label: TimeLabel,
    /// Subframes or status.
    pub tail: TimeTail,
}

impl StandardTimeCode {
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

/// A time code that carries subframes (type `{ff}`): what a locate target and
/// a general purpose register hold.
///
/// Specification: RP-013 section "Standard Time Code" (p.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Position {
    /// The labels.
    pub label: TimeLabel,
    /// The fraction of a frame.
    pub subframes: Subframes,
}

impl Position {
    /// The position `whole` frames and `fraction` of one after `00:00:00:00`
    /// at `rate`, or `None` when `whole` is not a frame of the day (before
    /// zero, or `24:00:00:00` and later): a locate there would name another
    /// time of day. The fraction is read as hundredths, `0` to `99`.
    ///
    /// # Panics
    ///
    /// Never: the subframe count is clamped to 0..=99 first.
    #[must_use]
    pub fn from_frames(whole: i64, fraction: TimecodeFrames, rate: mtc::Rate) -> Option<Self> {
        let count = u64::try_from(whole)
            .ok()
            .filter(|count| *count < SmpteFrameRate::from(rate).frames_per_day())?;
        let hundredths = Real::floor(fraction.get() * 100.0).clamp(0.0, 99.0);
        Some(Self {
            label: TimeLabel::new(mtc::TimeCode::from_frame_count(count, rate)),
            // `hundredths` is a whole number in 0..=99 (a NaN reads 0).
            subframes: Subframes::new(hundredths as u8).unwrap_or(Subframes::new(0).unwrap()),
        })
    }
}

/// A time code whose last byte is status, not subframes.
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

/// The two-byte short time code, frames and subframes or status
/// (RP-013 p.9): hours, minutes and seconds are left out until they change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StandardShortTimeCode {
    frames: ShortFrames,
    sign: Sign,
    tail: TimeTail,
}

impl StandardShortTimeCode {
    /// The short code of `frames` and `tail`.
    #[must_use]
    pub const fn new(frames: ShortFrames, sign: Sign, tail: TimeTail) -> Self {
        Self { frames, sign, tail }
    }

    /// Frames, 0..=29.
    #[must_use]
    pub const fn frames(self) -> ShortFrames {
        self.frames
    }

    /// The sign of the value.
    #[must_use]
    pub const fn sign(self) -> Sign {
        self.sign
    }

    /// Subframes or status.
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

/// The shift left count of a speed, `0` to `7`: three bits (RP-013 p.11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(bits = 3))]
pub struct Shift(u8);

/// The mantissa of a speed: 17 bits, `0` to `0x1_FFFF` (RP-013 p.11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(bits = 17))]
pub struct Mantissa(u32);

/// A speed and direction in the standard three bytes (RP-013 p.11): a 17 bit
/// mantissa with its binary point `3 + shift` bits from the top, so its value
/// is a multiple of play speed of `mantissa / 2^(14 - shift)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Speed {
    direction: Direction,
    shift: Shift,
    mantissa: Mantissa,
}

impl Speed {
    /// Forward play speed: one times, shift 0.
    pub const PLAY: Self = Self {
        direction: Direction::Forward,
        shift: Shift::new(0).unwrap(),
        mantissa: Mantissa::new(0x4000).unwrap(),
    };

    /// The speed of `mantissa` at `shift` in `direction`.
    #[must_use]
    pub const fn new(direction: Direction, shift: Shift, mantissa: Mantissa) -> Self {
        Self {
            direction,
            shift,
            mantissa,
        }
    }

    /// The direction.
    #[must_use]
    pub const fn direction(self) -> Direction {
        self.direction
    }

    /// The shift left count.
    #[must_use]
    pub const fn shift(self) -> Shift {
        self.shift
    }

    /// The 17 bit mantissa.
    #[must_use]
    pub const fn mantissa(self) -> Mantissa {
        self.mantissa
    }

    /// How many bits of the mantissa are fractional: `14 - shift`.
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

/// A count of step lengths, `0` to `63`: six bits (RP-013 p.30).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(bits = 6))]
pub struct StepCount(u8);

/// A signed count of step lengths for STEP (RP-013 p.30).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Step {
    direction: Direction,
    count: StepCount,
}

impl Step {
    /// `count` step lengths in `direction`.
    #[must_use]
    pub const fn new(direction: Direction, count: StepCount) -> Self {
        Self { direction, count }
    }

    /// The direction of the step.
    #[must_use]
    pub const fn direction(self) -> Direction {
        self.direction
    }

    /// The number of step lengths.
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

/// An audio track of the track bitmap, counted from 1: `1` to `317`
/// (RP-013 p.11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(
    what = "an audio track (1 to 317)",
    valid = |raw| raw >= 1 && raw <= 317
))]
pub struct AudioTrack(u16);

/// One track of the standard track bitmap (RP-013 p.11).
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

/// The most bitmap bytes a field holds in one message: 317 tracks.
pub const MAX_TRACK_BITMAP_BYTES: usize = 46;

/// The standard track bitmap (RP-013 p.11): a bit a track, seven to a byte,
/// trailing zero bytes left off. A track past the bytes is inactive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StandardTrackBitmap(Fragment);

impl StandardTrackBitmap {
    /// No track active.
    pub const NONE: Self = Self(Fragment(Bytes::EMPTY));

    /// The bitmap of `bits`, or `None` for a reserved bit set or more than
    /// [`MAX_TRACK_BITMAP_BYTES`].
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

    /// The bitmap's data bytes.
    #[must_use]
    pub fn as_slice(&self) -> &[U7] {
        self.0.as_slice()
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

    /// Whether `track` is active.
    #[must_use]
    pub fn contains(&self, track: Track) -> bool {
        let (byte, bit) = Self::place(track);
        self.as_slice()
            .get(byte)
            .is_some_and(|&b| Bits::new(b).is_set(bit))
    }

    /// This bitmap with `track` set.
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

/// The flags byte of the user bits (RP-013 p.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UserBitFlags {
    /// `t`: the user bits carry secondary time code.
    pub secondary_time_code: bool,
    /// `j`: binary group flag 1.
    pub group_flag_1: bool,
    /// `i`: binary group flag 0.
    pub group_flag_0: bool,
}

/// The standard user bits: eight binary groups and their flags (RP-013 p.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UserBits {
    /// Binary groups 1 to 8, in order.
    pub groups: [U4; 8],
    /// The flags.
    pub flags: UserBitFlags,
}

/// The extension level of a code: how many `00` bytes precede it
/// (RP-013 p.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Extension {
    /// The base set.
    Base,
    /// `00 nn`: the first extension set.
    First,
    /// `00 00 nn`: the second extension set.
    Second,
}

/// A command or information field name, with its extension level
/// (RP-013 pp.5 and 6): one to three bytes, the last `01` to `7F`. Three
/// leading zeros are not a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct InformationFieldName {
    extension: Extension,
    code: U7,
}

impl InformationFieldName {
    /// The name `code` at `extension`, or `None` for code 0.
    #[must_use]
    pub const fn new(extension: Extension, code: U7) -> Option<Self> {
        if code.get() == 0 {
            None
        } else {
            Some(Self { extension, code })
        }
    }

    /// The base-set name `code`, or `None` for 0.
    #[must_use]
    pub const fn base(code: U7) -> Option<Self> {
        Self::new(Extension::Base, code)
    }

    /// The extension level.
    #[must_use]
    pub const fn extension(self) -> Extension {
        self.extension
    }

    /// The final byte.
    #[must_use]
    pub const fn code(self) -> U7 {
        self.code
    }
}

/// A procedure or event name: `00` to `7E` (`7F` is reserved,
/// RP-013 pp.34 to 38).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(
    what = "a procedure or event name (00 to 7E, 7F is reserved)",
    valid = |raw| raw <= 0x7E
))]
pub struct Slot(u8);

/// One slot or all of them: `7F` selects every procedure, event or group.
///
/// Specification: RP-013 pp.34 to 38 (PROCEDURE, EVENT and GROUP names).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Selection {
    /// The one named.
    One(Slot),
    /// Every one (`7F`).
    All,
}

/// Up to 46 data bytes of a message that is not parsed further: a segment of
/// a longer message, an error's offending command (possibly cut short) or a
/// failure's text.
///
/// Specification: RP-013 section "Segmentation" (p.5) and information field `43` COMMAND ERROR.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Fragment(Bytes);

impl Fragment {
    /// The most bytes a fragment holds.
    pub const MAX: usize = MAX_TRACK_BITMAP_BYTES;

    /// The fragment of `bytes`, or `None` for more than [`MAX`](Self::MAX).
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

    /// The data bytes.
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

    /// The fragment of the wire `bytes`.
    ///
    /// # Errors
    ///
    /// [`BytesError::NotSevenBit`] for a byte over 127 and
    /// [`BytesError::TooLong`] for more than [`MAX`](Self::MAX).
    fn try_from(bytes: &[u8]) -> Result<Self, BytesError> {
        if bytes.len() > Self::MAX {
            return Err(BytesError::TooLong { max: Self::MAX });
        }
        Bytes::from_wire(bytes).map(Self)
    }
}

/// The most string bytes one segment carries: a message holds 48 bytes, and
/// the segment command takes its code, its count and its identification.
pub const SEGMENT_BYTES: usize = 45;

/// The string bytes of one [`Segment`](super::Segment): at most
/// [`SEGMENT_BYTES`] data bytes, each below 128, so a segment always fits
/// one message.
///
/// Specification: RP-013 section "Segmentation" (p.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SegmentBytes(Bytes);

impl SegmentBytes {
    /// The bytes, or `None` for more than [`SEGMENT_BYTES`].
    #[must_use]
    pub fn new(bytes: &[U7]) -> Option<Self> {
        if bytes.len() > SEGMENT_BYTES {
            return None;
        }
        Bytes::from_seven(bytes).ok().map(Self)
    }

    /// The data bytes.
    #[must_use]
    pub fn as_slice(&self) -> &[U7] {
        self.0.as_slice()
    }
}

impl TryFrom<&[u8]> for SegmentBytes {
    type Error = BytesError;

    /// The segment's bytes from the wire.
    ///
    /// # Errors
    ///
    /// [`BytesError::NotSevenBit`] for a byte over 127 and
    /// [`BytesError::TooLong`] for more than [`SEGMENT_BYTES`].
    fn try_from(bytes: &[u8]) -> Result<Self, BytesError> {
        if bytes.len() > SEGMENT_BYTES {
            return Err(BytesError::TooLong { max: SEGMENT_BYTES });
        }
        Bytes::from_wire(bytes).map(Self)
    }
}
