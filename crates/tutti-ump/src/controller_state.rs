//! What a channel has been told that outlives its notes, as a receiver keeps it.
//!
//! [`ControllerState`] keeps the value of every Control Change
//! ([`controller`](ControllerState::controller)), channel pressure, the pitch wheel with its
//! sensitivity, the Channel Tuning, the Modulation Depth Range, and the selected tuning bank and
//! program, and the values SoundFont's NRPN messages give its generators
//! ([`assignable`](ControllerState::assignable)). A receiver feeds it its Control
//! Changes ([`control`](ControllerState::control)), pressure, wheel and Registered
//! Controllers ([`set_registered`](ControllerState::set_registered)), and reads what it
//! renders from it. One value is one channel's, so it can be handed on whole, or told to a
//! successor as messages ([`chase`](ControllerState::chase)).
//!
//! The values a channel starts with are the receiver's ([`InitialValues`]), and so are the laws
//! that turn a value into a sound.
//!
//! # Which Control Changes
//!
//! Every controller number keeps the value it was last told, but for two kinds that carry none:
//!
//! - Bank Select (CC 0 and 32), Data Entry (6 and 38) and the parameter selects (98 to 101),
//!   which a MIDI 2.0 Protocol receiver ignores (M2-104 section 7.4.6): the bank is a Program
//!   Change's, and the parameters are Registered and Assignable Controllers.
//! - The Channel Mode messages, 120 to 127, which are commands (MIDI 1.0 Detailed
//!   Specification, Channel Mode Messages).
//!
//! # Assignable Controllers
//!
//! Their meanings are each device's (M2-104 section 7.4.7), and the state keeps those of one
//! user: bank 120, indexes 0 to 99, which SoundFont 2.04 section 9.6 gives a generator each
//! ([`crate::soundfont_nrpn`]). Each starts at the value that moves nothing. Reset All
//! Controllers keeps them (RP-015: the values of non-registered parameters are not reset).
//!
//! A controller starts at 0, but Volume, Pan, Expression and the two send levels, which are the
//! receiver's ([`InitialValues`]), Balance (CC 8), which starts at 64, and the Sound Controllers
//! (CC 70 to 79), which start at their centre.
//!
//! Balance's 64 is its neutral position: "64 (40H) = equal balance" (MIDI 1.0 Detailed
//! Specification 4.2.1, Controller Effect, p.13). The Default Control Change Mapping Profile
//! (M2-113 appendix A) gives the same value. Reset All Controllers leaves it, since RP-015 does
//! not name it.
//!
//! # Resolution
//!
//! A controller keeps what its message carried: the 32-bit value of a MIDI 2.0
//! Control Change ([`control`](ControllerState::control); M2-104 section 7.4.6, p.52), or the
//! 14 bits of a MIDI 1.0 MSB (CC 0 to 31) and LSB (CC 32 to 63) pair
//! ([`control_midi1`](ControllerState::control_midi1); MIDI 1.0 Detailed Specification 4.2.1
//! p.11). An MSB sets the LSB to zero. The LSB of a pair stays a controller of its own on the
//! wire, translated or not (M2-104 appendix D.3.3, p.104), so an LSB that follows a 32-bit
//! value makes the 14-bit pair of the top 7 bits of each.
//! [`controller`](ControllerState::controller) gives a pair's 14 bits scaled to 32 (M2-115
//! section 3), so its top 7 bits are the MSB and its top 14 the pair.
//!
//! Which messages a receiver acts on, and what it does with the notes, is the receiver's: a
//! Damper or Sostenuto pedal keeps notes ([`crate::midi1::holds`]), and Portamento On/Off, the
//! Legato Footswitch and Portamento Control say how the next notes are struck. Their values are
//! kept here as any controller's; what they do is the channel note receiver's.

use crate::midi2::{BendValue, ChannelVoice, ControlValue};
use crate::soundfont_nrpn;
use crate::translation::is_ignored_by_midi2_receivers;
use tutti_midi1::control_change::{ChannelState as ResetState, ControllerNumber, StateValue};
use tutti_midi1::parameter_number::{
    DataEntry, DataStep, Nrpn, PitchBendSensitivity, Rpn, channel_tuning, modulation_depth_range,
};
use tutti_midi1::{U7, U14};
use tutti_units::{Bipolar, Cents, Normalized, RoundFrom, Semitones};

const MOD_WHEEL: u8 = ControllerNumber::MODULATION_WHEEL.get();
const PORTAMENTO_TIME: u8 = ControllerNumber::PORTAMENTO_TIME.get();
const BALANCE: u8 = ControllerNumber::BALANCE.get();
const VOLUME: u8 = ControllerNumber::CHANNEL_VOLUME.get();
const PAN: u8 = ControllerNumber::PAN.get();
const EXPRESSION: u8 = ControllerNumber::EXPRESSION.get();

/// The Sound Controllers, CC 70 to 79: Sound Controller 1 to 10.
const SOUND_CONTROLLERS: core::ops::RangeInclusive<u8> =
    ControllerNumber::SOUND_CONTROLLER_1.get()..=ControllerNumber::SOUND_CONTROLLER_10.get();

/// How far an MSB's controller number is below its LSB's (MIDI 1.0 Table III).
const LSB_OFFSET: u8 = 32;

/// Whether a Control Change of `controller` is a value a channel keeps: not one a MIDI 2.0
/// receiver ignores, and no Channel Mode message.
const fn has_value(controller: ControllerNumber) -> bool {
    !is_ignored_by_midi2_receivers(controller) && !controller.is_channel_mode()
}

/// The 14 bits of a pair's word.
fn fourteen(word: ControlValue) -> U14 {
    BendValue::new(word.get()).to_u14()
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
    /// The value of each Control Change, by number. For an MSB of `pairs`, the pair's 14 bits
    /// scaled to 32, so that each fact has one reading.
    controllers: [ControlValue; 128],
    /// Bit `n`: controller `n`, 0 to 31, and `n + 32` were last told as a MIDI 1.0 pair.
    pairs: u32,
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
    /// The values of Assignable Controllers 120/0 to 120/99.
    generators: [ControlValue; soundfont_nrpn::GENERATORS],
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

    /// The most messages [`chase`](Self::chase) writes: the MSB and LSB of 30 pairs, 48
    /// controllers from 64 up, pressure, the wheel, six registered and 100 assignable
    /// controllers.
    pub const CHASE_MESSAGES: usize = 116 + soundfont_nrpn::GENERATORS;

    /// A channel that nothing has been told, with the receiver's `initial` values.
    #[must_use]
    pub fn new(initial: InitialValues) -> Self {
        let mut state = Self {
            controllers: [ControlValue::MIN; 128],
            pairs: u32::MAX,
            pressure: Normalized::MIN,
            modulation_range: initial.modulation_range,
            wheel: Bipolar::NEUTRAL,
            bend_range: initial.bend_range,
            coarse: Semitones::new(0.0),
            fine: Semitones::new(0.0),
            generators: [soundfont_nrpn::UNMOVED; soundfont_nrpn::GENERATORS],
            tuning_bank: U7::MIN,
            tuning_program: U7::MIN,
        };
        for number in SOUND_CONTROLLERS {
            state.controllers[usize::from(number)] = ControlValue::CENTER;
        }
        state.set_msb(BALANCE, const { U7::new(64).unwrap() });
        state.set_msb(VOLUME, initial.volume);
        state.set_msb(PAN, initial.pan);
        state.set_msb(EXPRESSION, initial.expression);
        state.controllers[usize::from(ControllerNumber::EFFECTS_1_DEPTH.get())] =
            ControlValue::from(initial.reverb_send);
        state.controllers[usize::from(ControllerNumber::EFFECTS_3_DEPTH.get())] =
            ControlValue::from(initial.chorus_send);
        state
    }

    /// Reads the MIDI 2.0 Control Change `controller` at `value`, all 32 bits. The LSB
    /// controllers, 33 to 63, also put the top 7 bits of `value` under the top 7 bits of
    /// their MSB's value. Bank Select, Data Entry, the parameter selects and the Channel Mode
    /// messages change nothing (see the module docs).
    ///
    /// A MIDI 1.0 input translated by M2-104 appendix D.3 goes here too.
    pub fn control(&mut self, controller: ControllerNumber, value: ControlValue) {
        if !has_value(controller) {
            return;
        }
        let number = controller.get();
        self.controllers[usize::from(number)] = value;
        if number < LSB_OFFSET {
            self.pairs &= !(1 << number);
        } else if number < 2 * LSB_OFFSET {
            let msb = number - LSB_OFFSET;
            let pair = U14::from_msb_lsb(self.controllers[usize::from(msb)].to_u7(), value.to_u7());
            self.controllers[usize::from(msb)] = ControlValue::from(pair);
            self.pairs |= 1 << msb;
        }
    }

    /// Reads the MIDI 1.0 Control Change `controller` at `value`: as
    /// [`control`](Self::control), but the MSB of a 14-bit controller and its LSB are read as
    /// the 14 bits they are, not as scaled values. An MSB sets the LSB to zero (MIDI 1.0 Detailed
    /// Specification 4.2.1 p.11).
    pub fn control_midi1(&mut self, controller: ControllerNumber, value: U7) {
        if controller.lsb().is_some() && has_value(controller) {
            self.set_msb(controller.get(), value);
        } else {
            self.control(controller, ControlValue::from(value));
        }
    }

    /// Returns what Control Change `controller` sets to what [`new`](Self::new) gives it from
    /// `initial_values`, and for an MSB, 0 to 31, its LSB with it. An LSB, 33 to 63, changes
    /// nothing by itself: it goes with its MSB.
    pub fn reset_controller(
        &mut self,
        controller: ControllerNumber,
        initial_values: InitialValues,
    ) {
        let number = controller.get();
        if (LSB_OFFSET..2 * LSB_OFFSET).contains(&number) {
            return;
        }
        let fresh = Self::new(initial_values);
        self.controllers[usize::from(number)] = fresh.controller(controller);
        if let Some(lsb) = controller.lsb() {
            self.controllers[usize::from(lsb.get())] = fresh.controller(lsb);
            let pair = 1 << number;
            self.pairs = (self.pairs & !pair) | (fresh.pairs & pair);
        }
    }

    /// MSB `number`, 0 to 31, at `value`, with its LSB at zero.
    fn set_msb(&mut self, number: u8, value: U7) {
        self.controllers[usize::from(number)] =
            ControlValue::from(U14::from_msb_lsb(value, U7::MIN));
        self.controllers[usize::from(number + LSB_OFFSET)] = ControlValue::MIN;
        self.pairs |= 1 << number;
    }

    /// Whether MSB `number`, 0 to 31, is read as a 14-bit pair.
    fn is_pair(&self, number: u8) -> bool {
        self.pairs & (1 << number) != 0
    }

    /// The value of `controller`, at 32 bits: a MIDI 2.0 value as told, a MIDI 1.0 value
    /// scaled up (M2-115 section 3), and for an MSB told in MIDI 1.0, the 14 bits of its pair.
    /// [`ControlValue::to_u7`] is the MIDI 1.0 value. A controller that has no value here (see
    /// the module docs) reads 0.
    #[must_use]
    pub fn controller(&self, controller: ControllerNumber) -> ControlValue {
        self.controllers[usize::from(controller.get())]
    }

    /// The position of MSB `number`, `0.0..=1.0`.
    fn position(&self, number: u8) -> Normalized {
        let value = self.controllers[usize::from(number)];
        if self.is_pair(number) {
            Normalized::clamped(f64::from(fourteen(value).get()) / f64::from(U14::MAX.get()))
        } else {
            Normalized::round_from(value)
        }
    }

    /// The position of MSB `number` on the scale of 14 bits, `0.0..=16383.0`, where the laws of
    /// MIDI 1.0 are given: a word's top 14 bits, with the rest as the fraction (M2-115 section
    /// 3.4 downscales by the shift).
    fn steps(&self, number: u8) -> f64 {
        let value = self.controllers[usize::from(number)];
        if self.is_pair(number) {
            f64::from(fourteen(value).get())
        } else {
            (f64::from(value.get()) / f64::from(1_u32 << 18)).min(f64::from(U14::MAX.get()))
        }
    }

    /// How far the Sound Controller `controller` (CC 70 to 79) moves a sound from its preset:
    /// `0.0`, the value 64, for no change, `-1.0` at 0 and `1.0` at 127 (General MIDI 2 sections
    /// 3.3.11 to 3.3.18). `None` for a controller that is no Sound Controller. What each changes
    /// of a sound, and by how much, is the instrument's.
    #[must_use]
    pub fn sound_controller(&self, controller: ControllerNumber) -> Option<Bipolar> {
        SOUND_CONTROLLERS
            .contains(&controller.get())
            .then(|| Bipolar::round_from(BendValue::new(self.controller(controller).get())))
    }

    /// The Reverb Send Level (CC 91). The law that turns it into a level is the instrument's.
    #[must_use]
    pub fn reverb_send(&self) -> ControlValue {
        self.controller(ControllerNumber::EFFECTS_1_DEPTH)
    }

    /// The Chorus Send Level (CC 93).
    #[must_use]
    pub fn chorus_send(&self) -> ControlValue {
        self.controller(ControllerNumber::EFFECTS_3_DEPTH)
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

    /// Stores the value of Assignable Controller `nrpn` if it is one this state keeps (bank
    /// 120, index 0 to 99). Any other changes nothing.
    pub fn set_assignable(&mut self, nrpn: Nrpn, value: ControlValue) {
        if nrpn.bank() == soundfont_nrpn::BANK
            && let Some(generator) = self.generators.get_mut(usize::from(nrpn.index().get()))
        {
            *generator = value;
        }
    }

    /// The value of Assignable Controller `nrpn`, or `None` for one this state does not keep.
    /// For a SoundFont generator, [`soundfont_nrpn::offset`] of it is what to add.
    #[must_use]
    pub fn assignable(&self, nrpn: Nrpn) -> Option<ControlValue> {
        (nrpn.bank() == soundfont_nrpn::BANK)
            .then(|| self.generators.get(usize::from(nrpn.index().get())))
            .flatten()
            .copied()
    }

    /// The word a Relative Assignable Controller (M2-104 section 7.4.8) of `delta` makes of the
    /// value this state holds for `nrpn`
    /// ([`saturating_add_signed`](ControlValue::saturating_add_signed)), or `None` for one it
    /// does not keep.
    #[must_use]
    pub fn relative_assignable(&self, nrpn: Nrpn, delta: i32) -> Option<ControlValue> {
        self.assignable(nrpn)
            .map(|now| now.saturating_add_signed(delta))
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
    /// [`ResetState::RESET_ALL_CONTROLLERS`] takes its reset value: Modulation, Expression, the
    /// pedals (CC 64 to 67 and 69), Channel Pressure and Pitch Bend. Every other controller
    /// stays: those RP-015 says not to reset, and those it names in no line, for which it
    /// allows documented behaviour. The tunings and the registered and assignable parameters stay
    /// too. What
    /// the pedals do to notes is the note receiver's.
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

    /// The value of the MSB message that [`chase`](Self::chase) from `fresh` writes ahead of
    /// the LSB of `controller`'s pair: its top 7 bits, the 32 bits scaled from them. `None` when
    /// it writes no pair there, which is so for a `controller` that is no MSB, 0 to 31, for one
    /// last told as a word, and for one equal to `fresh`'s.
    ///
    /// A successor reads any value with those top 7 bits the same once the LSB follows it, so a
    /// layer that keeps what the MSB message carried beyond them can write that in its place.
    #[must_use]
    pub fn chased_msb(&self, fresh: &Self, controller: ControllerNumber) -> Option<ControlValue> {
        let lsb = controller.lsb()?;
        let number = controller.get();
        let value = self.controller(controller);
        let moved = !fresh.is_pair(number)
            || value != fresh.controller(controller)
            || self.controller(lsb) != fresh.controller(lsb);
        (has_value(controller) && self.is_pair(number) && moved)
            .then(|| ControlValue::from(value.to_u7()))
    }

    /// Writes what this value keeps that `fresh`, a value from [`new`](Self::new), does not, as
    /// the messages that set it: each controller as one Control Change with its 32 bits, or,
    /// for a MIDI 1.0 pair, its MSB and then its LSB, Channel Pressure, the pitch wheel,
    /// RPN 0 to 5 as MIDI 2.0 Registered Controllers and each Assignable Controller of bank
    /// 120. A value equal to `fresh`'s is left out,
    /// so a channel nobody touched writes nothing. The controllers that are events (Portamento
    /// Control, the velocity prefix, Data Increment and Decrement) are not written: telling
    /// them again would act again. At most [`CHASE_MESSAGES`](Self::CHASE_MESSAGES).
    pub fn chase(&self, fresh: &Self, mut emit: impl FnMut(ChannelVoice)) {
        for controller in (0..=127).filter_map(ControllerNumber::new) {
            let number = controller.get();
            let value = self.controller(controller);
            let was = fresh.controller(controller);
            let mut send = |controller, value| {
                emit(ChannelVoice::ControlChange { controller, value });
            };
            if let Some(lsb) = controller.lsb() {
                if !has_value(controller) {
                    continue;
                }
                let low = self.controller(lsb);
                let low_moved = low != fresh.controller(lsb);
                if self.is_pair(number) {
                    if let Some(msb) = self.chased_msb(fresh, controller) {
                        // The LSB goes even when zero: an MSB alone is read as a scaled
                        // 7-bit value.
                        send(controller, msb);
                        send(lsb, low);
                    }
                } else {
                    // An LSB after the word would make a pair of it.
                    if low_moved {
                        send(lsb, low);
                    }
                    if low_moved || fresh.is_pair(number) || value != was {
                        send(controller, value);
                    }
                }
            } else if number >= 2 * LSB_OFFSET && controller.effect().is_some() && value != was {
                send(controller, value);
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
        for (index, (&now, &then)) in (0..).zip(self.generators.iter().zip(&fresh.generators)) {
            if let (Some(index), true) = (U7::new(index), now != then) {
                emit(ChannelVoice::AssignableController {
                    controller: Nrpn::new(soundfont_nrpn::BANK, index),
                    value: now,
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
        self.position(MOD_WHEEL)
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
        self.position(VOLUME)
    }

    /// Expression's position, `0.0..=1.0` (CC 11 and 43).
    #[must_use]
    pub fn expression(&self) -> Normalized {
        self.position(EXPRESSION)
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
        self.steps(PAN)
    }

    /// The position of the pitch wheel, `-1..=1`. A 14-bit wheel is its
    /// [`BendValue`]'s [`to_u14`](BendValue::to_u14).
    #[must_use]
    pub fn wheel(&self) -> Bipolar {
        self.wheel
    }

    /// How far the pitch wheel reaches either way: the Pitch Bend Sensitivity (RPN 0).
    #[must_use]
    pub fn bend_range(&self) -> Semitones {
        self.bend_range
    }

    /// Channel Tuning (RPN 00/01, Channel Fine Tuning, and 00/02, Channel Coarse Tuning;
    /// RP-022): the sum of the two. M2-104 section 7.4.15 counts it among the messages that
    /// modify pitch relatively from any existing pitch state.
    #[must_use]
    pub fn channel_tuning(&self) -> Semitones {
        self.coarse + self.fine
    }

    /// Where the channel's pitch stands: the wheel over its sensitivity, and the
    /// [Channel Tuning](Self::channel_tuning), which are offsets on the current pitch (M2-104
    /// section 7.4.15).
    #[must_use]
    pub fn pitch(&self) -> Semitones {
        self.bend_range * self.wheel.get() + self.channel_tuning()
    }

    /// Portamento Time (CC 5 and 37) on the scale of its 14 bits, `0.0..=16383.0`: a 32-bit
    /// value reaches between the steps.
    #[must_use]
    pub fn portamento_time_steps(&self) -> f64 {
        self.steps(PORTAMENTO_TIME)
    }
}

#[cfg(test)]
mod tests;
