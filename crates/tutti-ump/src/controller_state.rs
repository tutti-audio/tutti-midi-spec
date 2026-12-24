//! What a channel has been told that outlives its notes, as a receiver keeps it.
//!
//! [`ControllerState`] keeps the continuous controllers (modulation, volume, pan, expression,
//! Portamento Time), the Sound Controllers, the Reverb and Chorus Send Levels, channel pressure, the pitch wheel with its sensitivity and the Channel
//! Tuning, the Modulation Depth Range, and the selected tuning bank and program. A receiver feeds it its Control
//! Changes ([`control`](ControllerState::control)), pressure, wheel and Registered
//! Controllers ([`set_registered`](ControllerState::set_registered)), and reads what it
//! renders from it. One value is one channel's, so it can be handed on whole, or told to a
//! successor as messages ([`chase`](ControllerState::chase)).
//!
//! The values a channel starts with are the receiver's ([`InitialValues`]), and so are the laws
//! that turn a value into a sound.
//!
//! # Resolution
//!
//! A continuous controller keeps what its message carried: the 32-bit value of a MIDI 2.0
//! Control Change ([`control`](ControllerState::control); M2-104 section 7.4.6, p.52), or the
//! 14 bits of a MIDI 1.0 MSB (CC 0 to 31) and LSB (CC 32 to 63) pair
//! ([`control_midi1`](ControllerState::control_midi1); MIDI 1.0 Detailed Specification 4.2.1
//! p.11). An MSB sets the LSB to zero. The LSB of a pair stays a controller of its own on the
//! wire, translated or not (M2-104 appendix D.3.3, p.104), so an LSB that follows a 32-bit
//! value makes the 14-bit pair of the top 7 bits of each.
//!
//! Which messages a receiver acts on, and what it does with the notes, is the receiver's: a
//! Damper or Sostenuto pedal keeps notes ([`crate::midi1::holds`]), and Portamento On/Off, the
//! Legato Footswitch and Portamento Control say how the next notes are struck. None of them is
//! channel state here; the channel note receiver keeps them.

use crate::midi2::{BendValue, ChannelVoice, ControlValue};
use tutti_midi1::control_change::{ChannelState as ResetState, ControllerNumber, StateValue};
use tutti_midi1::parameter_number::{
    DataEntry, DataStep, PitchBendSensitivity, Rpn, channel_tuning, modulation_depth_range,
};
use tutti_midi1::{U7, U14};
use tutti_units::{Bipolar, Cents, Normalized, RoundFrom, Semitones};

const MOD_WHEEL_LSB: ControllerNumber = ControllerNumber::MODULATION_WHEEL.lsb().unwrap();
const PORTAMENTO_TIME_LSB: ControllerNumber = ControllerNumber::PORTAMENTO_TIME.lsb().unwrap();
const VOLUME_LSB: ControllerNumber = ControllerNumber::CHANNEL_VOLUME.lsb().unwrap();
const PAN_LSB: ControllerNumber = ControllerNumber::PAN.lsb().unwrap();
const EXPRESSION_LSB: ControllerNumber = ControllerNumber::EXPRESSION.lsb().unwrap();

/// The Sound Controllers, CC 70 to 79: Sound Controller 1 to 10.
const SOUND_CONTROLLERS: core::ops::RangeInclusive<u8> =
    ControllerNumber::SOUND_CONTROLLER_1.get()..=ControllerNumber::SOUND_CONTROLLER_10.get();

/// How many there are of [`SOUND_CONTROLLERS`].
const SOUND_CONTROLLER_COUNT: usize = 10;

/// Where [`ControllerState`] keeps `controller`, if it is a Sound Controller.
fn sound_index(controller: ControllerNumber) -> Option<usize> {
    let number = controller.get();
    SOUND_CONTROLLERS
        .contains(&number)
        .then(|| usize::from(number - SOUND_CONTROLLERS.start()))
}

/// The value of a continuous controller, at the resolution it was given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Continuous {
    /// The 32 bits of a MIDI 2.0 Control Change.
    Word(ControlValue),
    /// The 14 bits of an MSB and LSB pair of the MIDI 1.0 controllers.
    Pair(U14),
}

impl Continuous {
    /// A MIDI 1.0 MSB: the LSB goes to zero (MIDI 1.0 Detailed Specification 4.2.1 p.11: a
    /// receiver sets its concept of the LSB to zero when an MSB is received).
    fn from_msb(msb: U7) -> Self {
        Self::Pair(U14::from_msb_lsb(msb, U7::MIN))
    }

    /// The most significant 7 bits.
    fn msb(self) -> U7 {
        match self {
            Self::Word(word) => word.to_u7(),
            Self::Pair(pair) => pair.msb(),
        }
    }

    /// The pair with the least significant 7 bits replaced (CC 32 to 63).
    fn with_lsb(self, lsb: U7) -> Self {
        Self::Pair(U14::from_msb_lsb(self.msb(), lsb))
    }

    /// The reading, `0.0..=1.0`.
    fn position(self) -> Normalized {
        match self {
            Self::Word(word) => Normalized::round_from(word),
            Self::Pair(pair) => {
                Normalized::clamped(f64::from(pair.get()) / f64::from(U14::MAX.get()))
            }
        }
    }

    /// The position on the scale of 14 bits, `0.0..=16383.0`, where the laws of MIDI 1.0 are
    /// given: a word's top 14 bits, with the rest as the fraction (M2-115 section 3.4
    /// downscales by the shift).
    fn steps(self) -> f64 {
        match self {
            Self::Word(word) => {
                (f64::from(word.get()) / f64::from(1_u32 << 18)).min(f64::from(U14::MAX.get()))
            }
            Self::Pair(pair) => f64::from(pair.get()),
        }
    }
}

/// What a channel starts with where the receiver chooses it. Every other value of a
/// [`ControllerState`] starts at zero, off or centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InitialValues {
    /// Channel Volume (CC 7).
    pub volume: U7,
    /// Pan (CC 10).
    pub pan: U7,
    /// Expression (CC 11).
    pub expression: U7,
    /// Reverb Send Level (CC 91).
    pub reverb_send: U7,
    /// Chorus Send Level (CC 93).
    pub chorus_send: U7,
    /// How far the pitch wheel reaches either way: the Pitch Bend Sensitivity (RPN 0).
    pub bend_range: Semitones,
    /// The Modulation Depth Range (RPN 5).
    pub modulation_range: Cents,
}

/// What a Registered Controller changed in a [`ControllerState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Changed {
    /// The channel's pitch: the bend sensitivity or a Channel Tuning.
    Pitch,
    /// The Modulation Depth Range.
    ModulationDepthRange,
}

/// What a channel has been told, apart from its notes. See the module docs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControllerState {
    modulation: Continuous,
    volume: Continuous,
    pan: Continuous,
    expression: Continuous,
    /// Channel Pressure.
    pressure: Normalized,
    modulation_range: Cents,
    /// The wheel, `-1..=1`.
    wheel: Bipolar,
    bend_range: Semitones,
    /// Channel Coarse Tuning (RPN 2), whole semitones.
    coarse: Semitones,
    /// Channel Fine Tuning (RPN 1), under a semitone either way.
    fine: Semitones,
    /// Portamento Time (CC 5 and 37).
    portamento_time: Continuous,
    /// The Sound Controllers, CC 70 to 79: relative to the sound's preset, the centre for none.
    sound: [ControlValue; SOUND_CONTROLLER_COUNT],
    /// Reverb Send Level (CC 91).
    reverb_send: ControlValue,
    /// Chorus Send Level (CC 93).
    chorus_send: ControlValue,
    /// The tuning bank (RPN 4) and program (RPN 3) the channel plays by.
    tuning_bank: U7,
    tuning_program: U7,
}

impl ControllerState {
    /// The Registered Controllers this state keeps: RPN 0, 1, 2, 3, 4 and 5.
    const REGISTERED: [Rpn; 6] = [
        Rpn::PITCH_BEND_SENSITIVITY,
        Rpn::CHANNEL_FINE_TUNING,
        Rpn::CHANNEL_COARSE_TUNING,
        Rpn::TUNING_PROGRAM_SELECT,
        Rpn::TUNING_BANK_SELECT,
        Rpn::MODULATION_DEPTH_RANGE,
    ];

    /// The most messages [`chase`](Self::chase) writes: ten halves of 14-bit pairs, ten Sound
    /// Controllers, two sends, pressure, the wheel and six registered controllers.
    pub const CHASE_MESSAGES: usize = 30;

    /// A channel that nothing has been told, with the receiver's `initial` values.
    #[must_use]
    pub fn new(initial: InitialValues) -> Self {
        Self {
            modulation: Continuous::from_msb(U7::MIN),
            volume: Continuous::from_msb(initial.volume),
            pan: Continuous::from_msb(initial.pan),
            expression: Continuous::from_msb(initial.expression),
            pressure: Normalized::MIN,
            modulation_range: initial.modulation_range,
            wheel: Bipolar::NEUTRAL,
            bend_range: initial.bend_range,
            coarse: Semitones::new(0.0),
            fine: Semitones::new(0.0),
            portamento_time: Continuous::from_msb(U7::MIN),
            sound: [ControlValue::CENTER; SOUND_CONTROLLER_COUNT],
            reverb_send: ControlValue::from(initial.reverb_send),
            chorus_send: ControlValue::from(initial.chorus_send),
            tuning_bank: U7::MIN,
            tuning_program: U7::MIN,
        }
    }

    /// Reads the MIDI 2.0 Control Change `controller` at `value`, if it is one this state keeps:
    /// modulation, volume, pan, expression, Portamento Time, the Sound Controllers, CC 70 to
    /// 79, and the Reverb and Chorus Send Levels, CC 91 and 93 (all at 32 bits). The LSB
    /// controllers 33, 37, 39, 42 and 43 put the top 7 bits of `value` under the top 7 bits of
    /// their MSB's value. Any other changes nothing.
    ///
    /// A MIDI 1.0 input translated by M2-104 appendix D.3 goes here too.
    pub fn control(&mut self, controller: ControllerNumber, value: ControlValue) {
        match controller {
            ControllerNumber::MODULATION_WHEEL => self.modulation = Continuous::Word(value),
            ControllerNumber::CHANNEL_VOLUME => self.volume = Continuous::Word(value),
            ControllerNumber::PAN => self.pan = Continuous::Word(value),
            ControllerNumber::EXPRESSION => self.expression = Continuous::Word(value),
            ControllerNumber::PORTAMENTO_TIME => self.portamento_time = Continuous::Word(value),
            ControllerNumber::EFFECTS_1_DEPTH => self.reverb_send = value,
            ControllerNumber::EFFECTS_3_DEPTH => self.chorus_send = value,
            _ => match sound_index(controller) {
                Some(index) => self.sound[index] = value,
                None => self.control_7_bit(controller, value.to_u7()),
            },
        }
    }

    /// Reads the MIDI 1.0 Control Change `controller` at `value`, if it is one this state keeps:
    /// as [`control`](Self::control), but the MSB of a 14-bit controller and its LSB are read as
    /// the 14 bits they are, not as scaled values. An MSB sets the LSB to zero (MIDI 1.0 Detailed
    /// Specification 4.2.1 p.11).
    pub fn control_midi1(&mut self, controller: ControllerNumber, value: U7) {
        match controller {
            ControllerNumber::MODULATION_WHEEL => self.modulation = Continuous::from_msb(value),
            ControllerNumber::CHANNEL_VOLUME => self.volume = Continuous::from_msb(value),
            ControllerNumber::PAN => self.pan = Continuous::from_msb(value),
            ControllerNumber::EXPRESSION => self.expression = Continuous::from_msb(value),
            ControllerNumber::PORTAMENTO_TIME => {
                self.portamento_time = Continuous::from_msb(value);
            }
            ControllerNumber::EFFECTS_1_DEPTH => self.reverb_send = ControlValue::from(value),
            ControllerNumber::EFFECTS_3_DEPTH => self.chorus_send = ControlValue::from(value),
            _ => match sound_index(controller) {
                Some(index) => self.sound[index] = ControlValue::from(value),
                None => self.control_7_bit(controller, value),
            },
        }
    }

    /// Returns what Control Change `controller` sets, a continuous controller, a Sound
    /// Controller or a send level, to what [`new`](Self::new) gives it from `initial_values`.
    /// A controller this value keeps nothing of, an LSB among them, changes nothing: the LSB of
    /// a pair goes with its MSB.
    pub fn reset_controller(
        &mut self,
        controller: ControllerNumber,
        initial_values: InitialValues,
    ) {
        let fresh = Self::new(initial_values);
        match controller {
            ControllerNumber::MODULATION_WHEEL => self.modulation = fresh.modulation,
            ControllerNumber::PORTAMENTO_TIME => self.portamento_time = fresh.portamento_time,
            ControllerNumber::CHANNEL_VOLUME => self.volume = fresh.volume,
            ControllerNumber::PAN => self.pan = fresh.pan,
            ControllerNumber::EXPRESSION => self.expression = fresh.expression,
            ControllerNumber::EFFECTS_1_DEPTH => self.reverb_send = fresh.reverb_send,
            ControllerNumber::EFFECTS_3_DEPTH => self.chorus_send = fresh.chorus_send,
            _ => {
                if let Some(index) = sound_index(controller) {
                    self.sound[index] = fresh.sound[index];
                }
            }
        }
    }

    /// The controllers whose value is 7 bits under either protocol: the LSBs.
    fn control_7_bit(&mut self, controller: ControllerNumber, value: U7) {
        match controller {
            MOD_WHEEL_LSB => self.modulation = self.modulation.with_lsb(value),
            VOLUME_LSB => self.volume = self.volume.with_lsb(value),
            PAN_LSB => self.pan = self.pan.with_lsb(value),
            EXPRESSION_LSB => self.expression = self.expression.with_lsb(value),
            PORTAMENTO_TIME_LSB => {
                self.portamento_time = self.portamento_time.with_lsb(value);
            }
            _ => {}
        }
    }

    /// How far the Sound Controller `controller` (CC 70 to 79) moves a sound from its preset:
    /// `0.0`, the value 64, for no change, `-1.0` at 0 and `1.0` at 127 (General MIDI 2 sections
    /// 3.3.11 to 3.3.18). `None` for a controller that is no Sound Controller. What each changes
    /// of a sound, and by how much, is the instrument's.
    #[must_use]
    pub fn sound_controller(&self, controller: ControllerNumber) -> Option<Bipolar> {
        sound_index(controller)
            .map(|index| Bipolar::round_from(BendValue::new(self.sound[index].get())))
    }

    /// The Reverb Send Level (CC 91). The law that turns it into a level is the instrument's.
    #[must_use]
    pub fn reverb_send(&self) -> ControlValue {
        self.reverb_send
    }

    /// The Chorus Send Level (CC 93).
    #[must_use]
    pub fn chorus_send(&self) -> ControlValue {
        self.chorus_send
    }

    /// Channel Pressure.
    pub fn set_pressure(&mut self, pressure: Normalized) {
        self.pressure = pressure;
    }

    /// The position of the pitch wheel, `-1..=1`.
    pub fn set_wheel(&mut self, position: Bipolar) {
        self.wheel = position;
    }

    /// Stores the data of Registered Controller `rpn` if it is one of Pitch Bend Sensitivity
    /// (RPN 0), Channel Fine and Coarse Tuning (1 and 2) and Modulation Depth Range (5), and
    /// says what changed. Any other changes nothing: Tuning Program and Bank Select depend on
    /// what the receiver stores, so it sets them
    /// ([`set_tuning_program`](Self::set_tuning_program),
    /// [`set_tuning_bank`](Self::set_tuning_bank)).
    pub fn set_registered(&mut self, rpn: Rpn, data: DataEntry) -> Option<Changed> {
        match rpn {
            // Cents of 100 or more are no cents: the entry is refused.
            Rpn::PITCH_BEND_SENSITIVITY => {
                self.bend_range = PitchBendSensitivity::try_from(data).ok()?.range();
            }
            Rpn::CHANNEL_FINE_TUNING => self.fine = channel_tuning::fine_from_data_entry(data),
            Rpn::CHANNEL_COARSE_TUNING => {
                self.coarse = channel_tuning::coarse_from_data_entry(data)
            }
            Rpn::MODULATION_DEPTH_RANGE => {
                self.modulation_range = modulation_depth_range::from_data_entry(data);
                return Some(Changed::ModulationDepthRange);
            }
            _ => return None,
        }
        Some(Changed::Pitch)
    }

    /// The Tuning Program the channel plays by (RPN 3).
    pub fn set_tuning_program(&mut self, program: U7) {
        self.tuning_program = program;
    }

    /// The Tuning Bank the channel plays by (RPN 4).
    pub fn set_tuning_bank(&mut self, bank: U7) {
        self.tuning_bank = bank;
    }

    /// The data that sets Registered Controller `rpn` to the value this state holds (the
    /// inverse of [`set_registered`](Self::set_registered), with the tuning selections), or
    /// `None` for a parameter it does not keep. The data carries only the resolution the
    /// parameter has: the bits below it are zero (M2-104 section 7.4.7: they are undefined
    /// and ignored).
    #[must_use]
    pub fn registered_data(&self, rpn: Rpn) -> Option<DataEntry> {
        match rpn {
            Rpn::PITCH_BEND_SENSITIVITY => {
                // MSB semitones, LSB cents.
                let hundredths =
                    libm::round(self.bend_range.get() * 100.0).clamp(0.0, 12_799.0) as u32;
                Some(DataEntry::new(
                    U7::masked((hundredths / 100) as u8),
                    U7::masked((hundredths % 100) as u8),
                ))
            }
            Rpn::CHANNEL_FINE_TUNING => Some(channel_tuning::fine_to_data_entry(self.fine)),
            Rpn::CHANNEL_COARSE_TUNING => Some(channel_tuning::coarse_to_data_entry(self.coarse)),
            Rpn::TUNING_PROGRAM_SELECT => Some(DataEntry::new(self.tuning_program, U7::MIN)),
            Rpn::TUNING_BANK_SELECT => Some(DataEntry::new(self.tuning_bank, U7::MIN)),
            Rpn::MODULATION_DEPTH_RANGE => {
                Some(modulation_depth_range::to_data_entry(self.modulation_range))
            }
            _ => None,
        }
    }

    /// The word a Relative Registered Controller (M2-104 section 7.4.8) of `delta` makes of
    /// the value this state holds for `rpn`
    /// ([`saturating_add_signed`](ControlValue::saturating_add_signed)), or `None` for a
    /// parameter it does not keep.
    #[must_use]
    pub fn relative_value(&self, rpn: Rpn, delta: i32) -> Option<ControlValue> {
        self.registered_data(rpn)
            .map(|now| ControlValue::from(now).saturating_add_signed(delta))
    }

    /// The data a Data Increment or Decrement makes of the value this state holds for `rpn`
    /// ([`DataStep::apply`]), or `None` for a parameter it does not keep. A MIDI 2.0 Protocol
    /// gives Control Changes 96 and 97 no parameter function (M2-104 Appendix D.3.3), so
    /// [`control`](Self::control) ignores them: a MIDI 1.0 input asks here, for the parameter
    /// it has selected.
    #[must_use]
    pub fn step_data(&self, rpn: Rpn, step: DataStep) -> Option<DataEntry> {
        self.registered_data(rpn).map(|now| step.apply(rpn, now))
    }

    /// Reset All Controllers (RP-015; M2-104 Appendix B.2): each state of
    /// [`ResetState::RESET_ALL_CONTROLLERS`] takes its reset value. The program, volume, pan,
    /// the tunings and the registered parameters stay. The pedals and Portamento On/Off are the
    /// note receiver's to return.
    pub fn reset_all_controllers(&mut self) {
        for state in ResetState::RESET_ALL_CONTROLLERS {
            match state.reset_value() {
                Some(StateValue::Controller { controller, value }) => {
                    self.control_midi1(controller, value);
                }
                Some(StateValue::ChannelPressure(value)) => {
                    self.set_pressure(Normalized::round_from(ControlValue::from(value)));
                }
                Some(StateValue::PitchBend(value)) => {
                    self.set_wheel(Bipolar::round_from(BendValue::from(value)));
                }
                None => {}
            }
        }
    }

    /// Writes what this value keeps that `fresh` does not, as the messages that set it: each
    /// continuous controller as one Control Change with its 32 bits, or, for a MIDI 1.0 pair, its
    /// MSB and then its LSB, Channel Pressure, the pitch wheel, and RPN 0 to 5 as MIDI 2.0
    /// Registered Controllers. Each Sound Controller and send level is one Control Change.
    /// A value equal to `fresh`'s is left out, so a channel nobody touched writes nothing. At
    /// most [`CHASE_MESSAGES`](Self::CHASE_MESSAGES).
    pub fn chase(&self, fresh: &Self, mut emit: impl FnMut(ChannelVoice)) {
        let control_change =
            |controller: ControllerNumber, value: U7| ChannelVoice::ControlChange {
                controller,
                value: ControlValue::from(value),
            };
        let mut continuous = |msb: ControllerNumber, now: Continuous, then: Continuous| {
            if now == then {
                return;
            }
            match now {
                Continuous::Word(value) => emit(ChannelVoice::ControlChange {
                    controller: msb,
                    value,
                }),
                // The LSB goes even when zero: an MSB alone is read as a scaled 7-bit value.
                Continuous::Pair(pair) => {
                    emit(control_change(msb, pair.msb()));
                    if let Some(lsb) = msb.lsb() {
                        emit(control_change(lsb, pair.lsb()));
                    }
                }
            }
        };
        continuous(
            ControllerNumber::MODULATION_WHEEL,
            self.modulation,
            fresh.modulation,
        );
        continuous(ControllerNumber::CHANNEL_VOLUME, self.volume, fresh.volume);
        continuous(ControllerNumber::PAN, self.pan, fresh.pan);
        continuous(
            ControllerNumber::EXPRESSION,
            self.expression,
            fresh.expression,
        );
        continuous(
            ControllerNumber::PORTAMENTO_TIME,
            self.portamento_time,
            fresh.portamento_time,
        );
        for ((number, now), then) in SOUND_CONTROLLERS.zip(self.sound).zip(fresh.sound) {
            if let (Some(controller), true) = (ControllerNumber::new(number), now != then) {
                emit(ChannelVoice::ControlChange {
                    controller,
                    value: now,
                });
            }
        }
        for (controller, now, then) in [
            (
                ControllerNumber::EFFECTS_1_DEPTH,
                self.reverb_send,
                fresh.reverb_send,
            ),
            (
                ControllerNumber::EFFECTS_3_DEPTH,
                self.chorus_send,
                fresh.chorus_send,
            ),
        ] {
            if now != then {
                emit(ChannelVoice::ControlChange {
                    controller,
                    value: now,
                });
            }
        }
        if self.pressure != fresh.pressure {
            emit(ChannelVoice::ChannelPressure(ControlValue::round_from(
                self.pressure,
            )));
        }
        if self.wheel != fresh.wheel {
            emit(ChannelVoice::PitchBend(BendValue::round_from(self.wheel)));
        }
        for rpn in Self::REGISTERED {
            let (now, then) = (self.registered_data(rpn), fresh.registered_data(rpn));
            if let (Some(data), true) = (now, now != then) {
                emit(ChannelVoice::RegisteredController {
                    controller: rpn,
                    value: ControlValue::from(data),
                });
            }
        }
    }

    /// The tuning bank the channel plays by (RPN 4), 0 until set.
    #[must_use]
    pub fn tuning_bank(&self) -> U7 {
        self.tuning_bank
    }

    /// The tuning program the channel plays by (RPN 3), 0 until set.
    #[must_use]
    pub fn tuning_program(&self) -> U7 {
        self.tuning_program
    }

    /// The Modulation Wheel's position, `0.0..=1.0` (CC 1 and 33).
    #[must_use]
    pub fn modulation(&self) -> Normalized {
        self.modulation.position()
    }

    /// What a full Modulation Wheel spans: the Modulation Depth Range (RPN 5).
    #[must_use]
    pub fn modulation_range(&self) -> Cents {
        self.modulation_range
    }

    /// Channel Volume's position, `0.0..=1.0` (CC 7 and 39). The law that turns it into a gain
    /// is the instrument's.
    #[must_use]
    pub fn volume(&self) -> Normalized {
        self.volume.position()
    }

    /// Expression's position, `0.0..=1.0` (CC 11 and 43).
    #[must_use]
    pub fn expression(&self) -> Normalized {
        self.expression.position()
    }

    /// Channel Pressure.
    #[must_use]
    pub fn pressure(&self) -> Normalized {
        self.pressure
    }

    /// Pan (CC 10 and 42) on the scale of its 14 bits, `0.0..=16383.0`: a 32-bit value
    /// reaches between the steps.
    #[must_use]
    pub fn pan_steps(&self) -> f64 {
        self.pan.steps()
    }

    /// Where the channel's pitch stands: the wheel over its sensitivity, and the Channel
    /// Tuning (RP-022), which are offsets on the current pitch (M2-104 section 7.4.15).
    #[must_use]
    pub fn pitch(&self) -> Semitones {
        self.bend_range * self.wheel.get() + self.coarse + self.fine
    }

    /// Portamento Time (CC 5 and 37) on the scale of its 14 bits, `0.0..=16383.0`: a 32-bit
    /// value reaches between the steps.
    #[must_use]
    pub fn portamento_time_steps(&self) -> f64 {
        self.portamento_time.steps()
    }
}

#[cfg(test)]
mod tests;
