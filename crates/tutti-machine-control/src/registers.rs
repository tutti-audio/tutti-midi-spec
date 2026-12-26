//! The time code information fields, `01` to `0F`, and the arithmetic on them (RP-013 pp.6 to
//! 11, 32 to 34, 44 to 46 and Appendix B).

use tutti_universal_sysex::machine_control::{
    CodeStatus, InformationField, ShortFrames, Sign, StandardShortTimeCode, StandardTimeCode,
    Subframes, TimeCodeName, TimeLabel, TimeTail,
};
use tutti_universal_sysex::mtc::{Rate, TimeCode};
use tutti_universal_sysex::tutti_music::SmpteFrameRate;

/// The standard time code fields, in the order of their codes from `01`.
const NAMES: [TimeCodeName; 15] = [
    TimeCodeName::SelectedTimeCode,
    TimeCodeName::SelectedMasterCode,
    TimeCodeName::RequestedOffset,
    TimeCodeName::ActualOffset,
    TimeCodeName::LockDeviation,
    TimeCodeName::GeneratorTimeCode,
    TimeCodeName::MidiTimeCodeInput,
    TimeCodeName::Gp0,
    TimeCodeName::Gp1,
    TimeCodeName::Gp2,
    TimeCodeName::Gp3,
    TimeCodeName::Gp4,
    TimeCodeName::Gp5,
    TimeCodeName::Gp6,
    TimeCodeName::Gp7,
];

/// What a short time code's name adds to the code of its standard one.
const SHORT: u8 = 0x20;

/// A time code field: its place in [`NAMES`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Register(usize);

impl Register {
    pub(crate) const SELECTED: Self = Self(0);
    pub(crate) const MASTER: Self = Self(1);
    pub(crate) const REQUESTED_OFFSET: Self = Self(2);
    const ACTUAL_OFFSET: Self = Self(3);
    pub(crate) const LOCK_DEVIATION: Self = Self(4);
    const GENERATOR: Self = Self(5);
    pub(crate) const INPUT: Self = Self(6);

    /// The field named by the standard code `code`.
    pub(crate) fn new(code: u8) -> Option<Self> {
        let place = usize::from(code.checked_sub(1)?);
        (place < NAMES.len()).then_some(Self(place))
    }

    /// The field named by the short code `code`.
    pub(crate) fn from_short(code: u8) -> Option<Self> {
        Self::new(code.checked_sub(SHORT)?)
    }

    pub(crate) fn name(self) -> TimeCodeName {
        NAMES[self.0]
    }

    /// Whether the field holds subframes (type `ff`) and not a status byte (`st`).
    fn has_subframes(self) -> bool {
        matches!(
            self,
            Self::REQUESTED_OFFSET | Self::ACTUAL_OFFSET | Self::LOCK_DEVIATION
        ) || self.is_general_purpose()
    }

    /// Whether the field is one of GP0 to GP7.
    pub(crate) fn is_general_purpose(self) -> bool {
        self.0 > Self::INPUT.0
    }

    /// Whether a controller can write the field.
    pub(crate) fn is_writable(self) -> bool {
        matches!(
            self,
            Self::SELECTED | Self::REQUESTED_OFFSET | Self::GENERATOR
        ) || self.is_general_purpose()
    }

    /// Whether the field can hold a negative time (RP-013 p.47).
    fn has_sign(self) -> bool {
        self == Self::REQUESTED_OFFSET || self.is_general_purpose()
    }
}

/// What has been loaded into the fields.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Registers {
    /// TIME STANDARD: the rate of a field nothing has given another.
    pub(crate) time_standard: Rate,
    /// `None` for a field never loaded, which reads as at power up.
    loaded: [Option<StandardTimeCode>; NAMES.len()],
}

impl Registers {
    pub(crate) const fn new(time_standard: Rate) -> Self {
        Self {
            time_standard,
            loaded: [None; NAMES.len()],
        }
    }

    /// Loads a time the device itself has: its position, the master's or the MIDI Time Code
    /// received. `no_time_code` says it was not read from a time code.
    pub(crate) fn take(&mut self, register: Register, label: TimeLabel, no_time_code: bool) {
        self.loaded[register.0] = Some(StandardTimeCode {
            label,
            tail: TimeTail::Status(status(no_time_code)),
        });
    }

    /// The field as it reads now.
    pub(crate) fn get(&self, register: Register) -> StandardTimeCode {
        match register {
            Register::ACTUAL_OFFSET => self.offset(self.actual_offset()),
            Register::LOCK_DEVIATION => {
                let requested = hundredths(self.get(Register::REQUESTED_OFFSET));
                self.offset(self.actual_offset() - requested)
            }
            _ => self.loaded[register.0].unwrap_or_else(|| self.at_power_up(register)),
        }
    }

    /// The time of the field in frames from zero, negative with its sign.
    pub(crate) fn frames(&self, register: Register) -> f64 {
        hundredths(self.get(register)) as f64 / 100.0
    }

    /// Whether the field was never loaded.
    pub(crate) fn is_blank(&self, register: Register) -> bool {
        self.get(register).label.is_blank()
    }

    /// The field as `name`, which is its standard or its short form.
    pub(crate) fn field(&self, register: Register, short: bool) -> InformationField {
        let code = self.get(register);
        if short {
            InformationField::ShortTimeCode(register.name(), shortened(code))
        } else {
            InformationField::TimeCode(register.name(), code)
        }
    }

    /// Appendix B: blank but for the offsets worked out and the generator, with a status byte
    /// that says no time code was read.
    fn at_power_up(&self, register: Register) -> StandardTimeCode {
        // REQUESTED OFFSET has the rate of the SELECTED TIME CODE, never drop frame (p.91).
        let rate = if register == Register::REQUESTED_OFFSET {
            non_drop(self.get(Register::SELECTED).label.time_code().rate())
        } else {
            self.time_standard
        };
        let label = if register == Register::GENERATOR {
            TimeLabel::new(TimeCode::from_frame_count(0, rate))
        } else {
            TimeLabel::blank(rate)
        };
        let tail = if register.has_subframes() {
            TimeTail::Subframes(subframes(0))
        } else {
            TimeTail::Status(status(register != Register::GENERATOR))
        };
        StandardTimeCode { label, tail }
    }

    /// SELECTED TIME CODE less SELECTED MASTER CODE, within 12 hours either way (p.45).
    fn actual_offset(&self) -> i64 {
        let selected = self.get(Register::SELECTED);
        let ahead = hundredths(selected) - hundredths(self.get(Register::MASTER));
        let day = day(selected.label.time_code().rate());
        let turned = ahead.rem_euclid(day);
        if turned > day / 2 {
            turned - day
        } else {
            turned
        }
    }

    fn offset(&self, value: i64) -> StandardTimeCode {
        let rate = non_drop(self.get(Register::SELECTED).label.time_code().rate());
        let (label, rest) = encoded(value, rate);
        StandardTimeCode {
            label,
            tail: TimeTail::Subframes(rest),
        }
    }

    /// WRITE of `data` into a writable field. Appendix B says which of its bits are loaded.
    pub(crate) fn write(&mut self, register: Register, data: StandardTimeCode) {
        let present = self.get(register);
        let written = data.label.time_code();
        let rate = match register {
            // The rate of time code that has been read is that code's.
            Register::SELECTED if !no_time_code(present) => present.label.time_code().rate(),
            Register::REQUESTED_OFFSET => present.label.time_code().rate(),
            _ => written.rate(),
        };
        let mut label = TimeLabel::new(TimeCode::clamped(rate, written.labels()));
        if register.has_sign() {
            label = label.with_sign(data.label.sign());
        }
        if register.is_general_purpose() {
            label = label.with_color_frame(data.label.is_color_frame());
        }
        let tail = if register.has_subframes() {
            match data.tail {
                TimeTail::Subframes(rest) => TimeTail::Subframes(rest),
                TimeTail::Status(_) => TimeTail::Subframes(subframes(0)),
            }
        } else {
            TimeTail::Status(status(register == Register::SELECTED))
        };
        self.loaded[register.0] = Some(StandardTimeCode { label, tail });
    }

    /// MOVE: the flags go with the time (p.32).
    pub(crate) fn copy(&mut self, destination: Register, source: Register) {
        let from = self.get(source);
        let label = if destination.has_sign() || from.label.sign() == Sign::Positive {
            from.label
        } else {
            // A negative time plus 24 hours.
            let rate = from.label.time_code().rate();
            let (label, _) = encoded(hundredths(from).rem_euclid(day(rate)), rate);
            label.with_color_frame(from.label.is_color_frame())
        };
        let tail = match (destination.has_subframes(), from.tail) {
            (true, TimeTail::Subframes(rest)) => TimeTail::Subframes(rest),
            (true, TimeTail::Status(_)) => TimeTail::Subframes(subframes(0)),
            (false, TimeTail::Status(flags)) => TimeTail::Status(flags),
            (false, TimeTail::Subframes(_)) => TimeTail::Status(status(true)),
        };
        self.loaded[destination.0] = Some(StandardTimeCode { label, tail });
    }

    /// ADD, and with `subtract` SUBTRACT: the result is never drop frame (p.33).
    pub(crate) fn add(
        &mut self,
        destination: Register,
        first: Register,
        second: Register,
        subtract: bool,
    ) {
        let (left, right) = (self.get(first), self.get(second));
        let rate = non_drop(left.label.time_code().rate());
        let right = hundredths(right);
        let mut sum = hundredths(left) + if subtract { -right } else { right };
        if !destination.has_sign() {
            sum = sum.rem_euclid(day(rate));
        }
        let (label, rest) = encoded(sum, rate);
        let tail = if destination.has_subframes() {
            TimeTail::Subframes(rest)
        } else {
            TimeTail::Status(status(true))
        };
        self.loaded[destination.0] = Some(StandardTimeCode { label, tail });
    }

    /// DROP FRAME ADJUST: a 30 frame non-drop time becomes drop frame, any other stays (p.33).
    pub(crate) fn adjust_to_drop_frame(&mut self, register: Register) {
        let present = self.get(register);
        if present.label.time_code().rate() != Rate::Fps30 || present.label.is_blank() {
            return;
        }
        let frames = present.label.time_code().frame_count();
        let label = TimeLabel::new(TimeCode::from_frame_count(frames, Rate::Fps30DropFrame))
            .with_sign(present.label.sign())
            .with_color_frame(present.label.is_color_frame());
        self.loaded[register.0] = Some(StandardTimeCode {
            label,
            tail: present.tail,
        });
    }
}

/// The short form of `code`: its frames, sign and last byte.
pub(crate) fn shortened(code: StandardTimeCode) -> StandardShortTimeCode {
    let frames = ShortFrames::new(code.label.time_code().labels().frames);
    StandardShortTimeCode::new(
        frames.unwrap_or_else(|| unreachable!("a time code's frames are below 30")),
        code.label.sign(),
        code.tail,
    )
}

fn status(no_time_code: bool) -> CodeStatus {
    CodeStatus {
        estimated: false,
        invalid: false,
        field_one: false,
        no_time_code,
    }
}

fn no_time_code(code: StandardTimeCode) -> bool {
    matches!(code.tail, TimeTail::Status(flags) if flags.no_time_code)
}

fn subframes(count: i64) -> Subframes {
    u8::try_from(count)
        .ok()
        .and_then(Subframes::new)
        .unwrap_or_else(|| unreachable!("a remainder of 100"))
}

fn non_drop(rate: Rate) -> Rate {
    match rate {
        Rate::Fps30DropFrame => Rate::Fps30,
        other => other,
    }
}

/// The frames in a day of `rate`.
pub(crate) fn frames_per_day(rate: Rate) -> u64 {
    SmpteFrameRate::from(rate).frames_per_day()
}

/// The hundredths of a frame in a day.
fn day(rate: Rate) -> i64 {
    // At most 24 * 3600 * 30 * 100.
    i64::try_from(frames_per_day(rate) * 100).unwrap_or(i64::MAX)
}

/// The time of `code` in hundredths of a frame from zero, negative with its sign. A time with a
/// status byte has no subframes. Frames are counted as they pass, so drop frame numbers that were
/// skipped are not (p.10).
fn hundredths(code: StandardTimeCode) -> i64 {
    let frames = i64::try_from(code.label.time_code().frame_count()).unwrap_or(0);
    let rest = match code.tail {
        TimeTail::Subframes(count) => i64::from(count.get()),
        TimeTail::Status(_) => 0,
    };
    let size = frames * 100 + rest;
    match code.label.sign() {
        Sign::Positive => size,
        Sign::Negative => -size,
    }
}

/// The label and subframes of `value` hundredths, less than a day either way.
fn encoded(value: i64, rate: Rate) -> (TimeLabel, Subframes) {
    let size = value.unsigned_abs() % day(rate).unsigned_abs();
    let label = TimeLabel::new(TimeCode::from_frame_count(size / 100, rate));
    let sign = if value < 0 && size != 0 {
        Sign::Negative
    } else {
        Sign::Positive
    };
    let rest = subframes(i64::try_from(size % 100).unwrap_or(0));
    (label.with_sign(sign), rest)
}
