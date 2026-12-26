//! The time code information fields, `01` to `0F`, and the arithmetic on them (RP-013 pp.6 to
//! 11, 32 to 34, 44 to 46 and Appendix B).

use tutti_universal_sysex::machine_control::{
    CodeStatus, Extension, InformationField, InformationFieldName, Position, Sign,
    StandardTimeCode, Subframes, TimeCodeName, TimeLabel, TimeTail,
};
use tutti_universal_sysex::mtc::{Rate, TimeCode};

/// A time code field, `01` to `0F`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Register(TimeCodeName);

impl Register {
    pub(crate) const SELECTED: Self = Self(TimeCodeName::SelectedTimeCode);
    pub(crate) const MASTER: Self = Self(TimeCodeName::SelectedMasterCode);
    pub(crate) const REQUESTED_OFFSET: Self = Self(TimeCodeName::RequestedOffset);
    const ACTUAL_OFFSET: Self = Self(TimeCodeName::ActualOffset);
    pub(crate) const LOCK_DEVIATION: Self = Self(TimeCodeName::LockDeviation);
    pub(crate) const GENERATOR: Self = Self(TimeCodeName::GeneratorTimeCode);
    pub(crate) const INPUT: Self = Self(TimeCodeName::MidiTimeCodeInput);

    /// The field `name`, if it is one of `01` to `0F`.
    pub(crate) fn new(name: InformationFieldName) -> Option<Self> {
        (name.extension() == Extension::Base)
            .then(|| TimeCodeName::new(name.code().get()).map(Self))
            .flatten()
    }

    /// The field whose two byte form `name` is.
    pub(crate) fn from_short(name: InformationFieldName) -> Option<Self> {
        let standard = name.standard_name();
        Self::new(standard).filter(|_| standard != name)
    }

    pub(crate) fn name(self) -> TimeCodeName {
        self.0
    }

    /// Where the field is among the fifteen.
    fn place(self) -> usize {
        usize::from(self.0.get() - TimeCodeName::SelectedTimeCode.get())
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
        self.0.get() >= TimeCodeName::Gp0.get()
    }

    /// Whether the field can hold a negative time (RP-013 p.47).
    fn has_sign(self) -> bool {
        self == Self::REQUESTED_OFFSET || self.is_general_purpose()
    }
}

/// The fields `01` to `0F`.
pub(crate) const REGISTERS: usize = 15;

/// What has been loaded into the fields.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Registers {
    /// TIME STANDARD: the rate of a field nothing has given another.
    pub(crate) time_standard: Rate,
    /// `None` for a field never loaded, which reads as at power up.
    loaded: [Option<StandardTimeCode>; REGISTERS],
}

impl Registers {
    pub(crate) const fn new(time_standard: Rate) -> Self {
        Self {
            time_standard,
            loaded: [None; REGISTERS],
        }
    }

    /// Loads a time the device itself has: its position, the master's or the MIDI Time Code
    /// received. `no_time_code` says it was not read from a time code.
    pub(crate) fn load_position(
        &mut self,
        register: Register,
        label: TimeLabel,
        no_time_code: bool,
    ) {
        self.loaded[register.place()] = Some(StandardTimeCode {
            label,
            tail: TimeTail::Status(status(no_time_code)),
        });
    }

    /// Sets what a field the device itself works out now shows.
    pub(crate) fn show(&mut self, register: Register, code: StandardTimeCode) {
        let tail = if register.has_subframes() {
            code.tail
        } else {
            TimeTail::Status(status(false))
        };
        self.loaded[register.place()] = Some(StandardTimeCode { tail, ..code });
    }

    /// The field as it reads now.
    pub(crate) fn get(&self, register: Register) -> StandardTimeCode {
        match register {
            Register::ACTUAL_OFFSET => self.offset(self.actual_offset()),
            Register::LOCK_DEVIATION => {
                let requested = self.in_selected_frames(Register::REQUESTED_OFFSET);
                self.offset(self.actual_offset() - requested)
            }
            _ => self.loaded[register.place()].unwrap_or_else(|| self.at_power_up(register)),
        }
    }

    /// The time of the field in frames from zero, negative with its sign.
    pub(crate) fn frames(&self, register: Register) -> f64 {
        self.get(register).to_hundredths() as f64 / 100.0
    }

    /// Whether the field was never loaded.
    pub(crate) fn is_blank(&self, register: Register) -> bool {
        self.get(register).label.is_blank()
    }

    /// The field as `name`, which is its standard or its short form.
    pub(crate) fn field(&self, register: Register, short: bool) -> InformationField {
        let code = self.get(register);
        if short {
            InformationField::ShortTimeCode(register.name(), code.into())
        } else {
            InformationField::TimeCode(register.name(), code)
        }
    }

    /// Appendix B: blank but for the offsets worked out and the generator, with a status byte
    /// that says no time code was read.
    fn at_power_up(&self, register: Register) -> StandardTimeCode {
        // REQUESTED OFFSET has the rate of the SELECTED TIME CODE, never drop frame (p.91).
        let rate = if register == Register::REQUESTED_OFFSET {
            self.get(Register::SELECTED)
                .label
                .time_code()
                .rate()
                .to_non_drop()
        } else {
            self.time_standard
        };
        let label = if register == Register::GENERATOR {
            TimeLabel::new(TimeCode::from_frame_count(0, rate))
        } else {
            TimeLabel::blank(rate)
        };
        let tail = if register.has_subframes() {
            TimeTail::Subframes(Subframes::ZERO)
        } else {
            TimeTail::Status(status(register != Register::GENERATOR))
        };
        StandardTimeCode { label, tail }
    }

    /// The time of the field in hundredths of the frames SELECTED TIME CODE counts. A field of
    /// another frame rate is the same length of time in them, to the nearest hundredth. Drop
    /// frame and non-drop share their 30 frames, so their counts compare as they are (p.33).
    fn in_selected_frames(&self, register: Register) -> i64 {
        let code = self.get(register);
        let to = self.get(Register::SELECTED).label.time_code().rate();
        let from = i64::from(code.label.time_code().rate().labels_per_second());
        let scaled = code.to_hundredths() * i64::from(to.labels_per_second());
        (scaled + scaled.signum() * (from / 2)) / from
    }

    /// SELECTED TIME CODE less SELECTED MASTER CODE, within 12 hours either way (p.45).
    fn actual_offset(&self) -> i64 {
        let selected = self.get(Register::SELECTED);
        let ahead = selected.to_hundredths() - self.in_selected_frames(Register::MASTER);
        let day = day(selected.label.time_code().rate());
        let turned = ahead.rem_euclid(day);
        if turned > day / 2 {
            turned - day
        } else {
            turned
        }
    }

    fn offset(&self, value: i64) -> StandardTimeCode {
        let selected = self.get(Register::SELECTED).label.time_code().rate();
        Position::from_hundredths(value, selected.to_non_drop()).into()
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
                TimeTail::Status(_) => TimeTail::Subframes(Subframes::ZERO),
            }
        } else {
            TimeTail::Status(status(register == Register::SELECTED))
        };
        self.loaded[register.place()] = Some(StandardTimeCode { label, tail });
    }

    /// MOVE: the flags go with the time (p.32).
    pub(crate) fn copy(&mut self, destination: Register, source: Register) {
        let from = self.get(source);
        let label = if destination.has_sign() || from.label.sign() == Sign::Positive {
            from.label
        } else {
            // A negative time plus 24 hours.
            let rate = from.label.time_code().rate();
            let ahead = from.to_hundredths().rem_euclid(day(rate));
            let label = Position::from_hundredths(ahead, rate).label;
            label.with_color_frame(from.label.is_color_frame())
        };
        let tail = match (destination.has_subframes(), from.tail) {
            (true, TimeTail::Subframes(rest)) => TimeTail::Subframes(rest),
            (true, TimeTail::Status(_)) => TimeTail::Subframes(Subframes::ZERO),
            (false, TimeTail::Status(flags)) => TimeTail::Status(flags),
            (false, TimeTail::Subframes(_)) => TimeTail::Status(status(true)),
        };
        self.loaded[destination.place()] = Some(StandardTimeCode { label, tail });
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
        let rate = left.label.time_code().rate().to_non_drop();
        let right = right.to_hundredths();
        let mut sum = left.to_hundredths() + if subtract { -right } else { right };
        if !destination.has_sign() {
            sum = sum.rem_euclid(day(rate));
        }
        let Position { label, subframes } = Position::from_hundredths(sum, rate);
        let tail = if destination.has_subframes() {
            TimeTail::Subframes(subframes)
        } else {
            TimeTail::Status(status(true))
        };
        self.loaded[destination.place()] = Some(StandardTimeCode { label, tail });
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
        self.loaded[register.place()] = Some(StandardTimeCode {
            label,
            tail: present.tail,
        });
    }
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

/// The hundredths of a frame in a day.
fn day(rate: Rate) -> i64 {
    i64::from(rate.frames_per_day()) * 100
}
