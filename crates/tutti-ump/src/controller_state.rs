//! What a channel remembers besides its notes: knobs, pedals, pitch wheel and settings.
//!
//! A keyboard sends notes, but also knob and pedal movements. A sound generator must keep the
//! latest of each, on each *channel* (a numbered stream of messages, one per instrument).
//! [`ControllerState`] is that memory, for one channel.
//!
//! Feed it what arrives, then read it while making sound:
//!
//! - [`control`](ControllerState::control) takes a knob or pedal message (a *Control Change*).
//! - [`set_wheel`](ControllerState::set_wheel) and [`set_pressure`](ControllerState::set_pressure)
//!   take the pitch wheel and channel pressure.
//! - [`set_registered`](ControllerState::set_registered) takes a standard setting, such as how
//!   far the wheel bends.
//! - [`chase`](ControllerState::chase) writes the state out again as messages, to hand it on.
//!
//! The starting values are yours ([`InitialValues`]), and so is the sound each value makes.
//!
//! What the notes do about these is the note receiver's job. A Damper or Sostenuto pedal keeps
//! notes sounding ([`crate::midi1::holds`]). Portamento On/Off, the Legato Footswitch and
//! Portamento Control say how the next notes are struck. Their values are kept here like any
//! other controller's.
//!
//! # Which Control Changes are kept
//!
//! Every controller number keeps the value it was last given, except two kinds that carry none:
//!
//! - Bank Select (CC 0 and 32), Data Entry (6 and 38) and the setting selects (98 to 101), which
//!   a MIDI 2.0 receiver ignores (M2-104 section 7.4.6). The bank belongs to a Program Change.
//! - The Channel Mode messages, 120 to 127, which are commands (MIDI 1.0 Detailed
//!   Specification, Channel Mode Messages).
//!
//! # Starting values
//!
//! A controller starts at 0, with these exceptions:
//!
//! - Volume, Pan, Expression and the two send levels come from [`InitialValues`].
//! - The Sound Controllers (CC 70 to 79) start at their centre.
//! - Balance (CC 8) starts at 64, its neutral position: "64 (40H) = equal balance" (MIDI 1.0
//!   Detailed Specification 4.2.1, Controller Effect, p.13). The Default Control Change Mapping
//!   Profile (M2-113 appendix A) gives the same value. Reset All Controllers leaves it, since
//!   RP-015 does not name it.
//!
//! # Assignable Controllers
//!
//! These are settings whose meaning each device chooses (M2-104 section 7.4.7). Only those of
//! SoundFont are kept: bank 120, indexes 0 to 99, one per sound parameter (SoundFont 2.04
//! section 9.6, see [`crate::soundfont_nrpn`]). Each starts at the value that changes nothing.
//! Reset All Controllers keeps them (RP-015: non-registered parameters are not reset).
//!
//! # Resolution
//!
//! A controller keeps what its message carried. A MIDI 2.0 Control Change carries 32 bits
//! (M2-104 section 7.4.6, p.52). MIDI 1.0 sends some controllers as two messages, an *MSB* (CC 0
//! to 31) and an *LSB* (CC 32 to 63), which make 14 bits (MIDI 1.0 Detailed Specification 4.2.1
//! p.11). An MSB sets its LSB to zero.
//!
//! The LSB stays a controller of its own, translated or not (M2-104 appendix D.3.3, p.104). So an
//! LSB arriving after a 32-bit value makes a 14-bit pair of the top 7 bits of each.
//!
//! [`controller`](ControllerState::controller) returns a pair's 14 bits scaled to 32 (M2-115
//! section 3). Its top 7 bits are the MSB and its top 14 the pair.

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

/// The values a channel starts with, chosen by the instrument.
///
/// Every other value of a [`ControllerState`] starts at zero, off or centre.
///
/// # Examples
///
/// An instrument with a two-semitone pitch wheel:
///
/// ```
/// use tutti_ump::controller_state::{ControllerState, InitialValues};
/// use tutti_ump::midi1::U7;
/// use tutti_ump::tutti_units::{Cents, Semitones};
///
/// let initial = InitialValues {
///     volume: U7::new(100).unwrap(),
///     pan: U7::new(64).unwrap(), // the middle
///     expression: U7::MAX,
///     reverb_send: U7::new(40).unwrap(),
///     chorus_send: U7::MIN,
///     bend_range: Semitones::new(2.0),
///     modulation_range: Cents::new(50.0),
/// };
/// let channel = ControllerState::new(initial);
/// assert_eq!(channel.bend_range(), Semitones::new(2.0));
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InitialValues {
    /// Channel Volume (CC 7).
    pub volume: U7,
    /// Pan, left to right (CC 10).
    pub pan: U7,
    /// Expression, a second volume for playing dynamics (CC 11).
    pub expression: U7,
    /// How much is sent to the reverb (CC 91).
    pub reverb_send: U7,
    /// How much is sent to the chorus (CC 93).
    pub chorus_send: U7,
    /// How far the pitch wheel reaches either way: the Pitch Bend Sensitivity (RPN 0).
    pub bend_range: Semitones,
    /// How much a full modulation wheel does: the Modulation Depth Range (RPN 5).
    pub modulation_range: Cents,
}

/// What a setting changed, as [`set_registered`](ControllerState::set_registered) reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Changed {
    /// The pitch of the channel: the wheel's range or the tuning.
    Pitch,
    /// The Modulation Depth Range.
    ModulationDepthRange,
}

/// The knobs, pedals, pitch wheel and settings of one channel.
///
/// It is a small `Copy` value, so you can hand it on whole. See the
/// [module docs](self) for what it keeps and where each value starts.
///
/// # Examples
///
/// A volume knob turned down, then read back:
///
/// ```
/// # use tutti_ump::controller_state::{ControllerState, InitialValues};
/// # use tutti_ump::midi1::{U7, control_change::ControllerNumber};
/// # use tutti_ump::tutti_units::{Cents, Semitones};
/// # let initial = InitialValues {
/// #     volume: U7::new(100).unwrap(), pan: U7::new(64).unwrap(), expression: U7::MAX,
/// #     reverb_send: U7::new(40).unwrap(), chorus_send: U7::MIN,
/// #     bend_range: Semitones::new(2.0), modulation_range: Cents::new(50.0),
/// # };
/// # let mut channel = ControllerState::new(initial);
/// use tutti_ump::midi2::ControlValue;
/// use tutti_ump::tutti_units::Normalized;
///
/// channel.control(ControllerNumber::CHANNEL_VOLUME, ControlValue::MIN);
/// assert_eq!(channel.volume(), Normalized::MIN);
/// ```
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

    /// The most messages [`chase`](Self::chase) writes: 216.
    ///
    /// That is the two halves of 30 pairs, 48 controllers from 64 up, pressure, the wheel, six
    /// standard settings and 100 assignable ones.
    pub const CHASE_MESSAGES: usize = 116 + soundfont_nrpn::GENERATORS;

    /// Creates a channel that has received nothing, with the instrument's `initial` values.
    ///
    /// See [`InitialValues`] for an example.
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

    /// Applies a MIDI 2.0 Control Change: `controller` moved to `value`.
    ///
    /// All 32 bits are kept. The LSB controllers, 33 to 63, also put the top 7 bits of `value` under
    /// the top 7 bits of their MSB's value.
    ///
    /// Bank Select, Data Entry, the selects and the Channel Mode messages change nothing (see the
    /// [module docs](self)). A MIDI 1.0 input translated by M2-104 appendix D.3 goes here too.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::controller_state::{ControllerState, InitialValues};
    /// # use tutti_ump::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(), pan: U7::new(64).unwrap(), expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(), chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0), modulation_range: Cents::new(50.0),
    /// # };
    /// # let mut channel = ControllerState::new(initial);
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// channel.control(ControllerNumber::DAMPER_PEDAL, ControlValue::MAX);
    /// assert_eq!(channel.controller(ControllerNumber::DAMPER_PEDAL), ControlValue::MAX);
    /// // Data Entry has no value of its own.
    /// channel.control(ControllerNumber::DATA_ENTRY_MSB, ControlValue::MAX);
    /// assert_eq!(channel.controller(ControllerNumber::DATA_ENTRY_MSB), ControlValue::MIN);
    /// ```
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

    /// Applies a MIDI 1.0 Control Change: `controller` moved to `value`.
    ///
    /// This is [`control`](Self::control), except for 14-bit controllers. Their MSB and LSB are read
    /// as the 14 bits they are, not scaled up. An MSB sets the LSB to zero (MIDI 1.0 Detailed
    /// Specification 4.2.1 p.11).
    ///
    /// # Examples
    ///
    /// Volume sent in two halves, 100 then 5:
    ///
    /// ```
    /// # use tutti_ump::controller_state::{ControllerState, InitialValues};
    /// # use tutti_ump::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(), pan: U7::new(64).unwrap(), expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(), chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0), modulation_range: Cents::new(50.0),
    /// # };
    /// # let mut channel = ControllerState::new(initial);
    /// use tutti_ump::midi2::ControlValue;
    /// use tutti_ump::midi1::U14;
    ///
    /// let lsb = ControllerNumber::new(39).unwrap();
    /// channel.control_midi1(ControllerNumber::CHANNEL_VOLUME, U7::new(100).unwrap());
    /// channel.control_midi1(lsb, U7::new(5).unwrap());
    /// let pair = ControlValue::from(U14::new((100 << 7) | 5).unwrap());
    /// assert_eq!(channel.controller(ControllerNumber::CHANNEL_VOLUME), pair);
    /// ```
    pub fn control_midi1(&mut self, controller: ControllerNumber, value: U7) {
        if controller.lsb().is_some() && has_value(controller) {
            self.set_msb(controller.get(), value);
        } else {
            self.control(controller, ControlValue::from(value));
        }
    }

    /// Returns one controller to what [`new`](Self::new) gives it from `initial_values`.
    ///
    /// For an MSB (0 to 31) its LSB goes with it. An LSB (33 to 63) changes nothing by itself.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::controller_state::{ControllerState, InitialValues};
    /// # use tutti_ump::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(), pan: U7::new(64).unwrap(), expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(), chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0), modulation_range: Cents::new(50.0),
    /// # };
    /// # let mut channel = ControllerState::new(initial);
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// let volume = ControllerNumber::CHANNEL_VOLUME;
    /// let start = channel.controller(volume);
    /// channel.control(volume, ControlValue::MIN);
    /// channel.reset_controller(volume, initial);
    /// assert_eq!(channel.controller(volume), start);
    /// ```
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

    /// Returns the value of `controller` as 32 bits.
    ///
    /// A MIDI 2.0 value comes back as given and a MIDI 1.0 value scaled up (M2-115 section 3). An
    /// MSB given in MIDI 1.0 returns the 14 bits of its pair. [`ControlValue::to_u7`] gives the MIDI
    /// 1.0 value. A controller with no value here (see the [module docs](self)) reads 0.
    ///
    /// # Examples
    ///
    /// See the example on [`control`](Self::control).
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

    /// Returns how far a Sound Controller (CC 70 to 79) moves a sound from its preset.
    ///
    /// A *Sound Controller* is a knob for a sound quality, such as brightness. The answer is `0.0`
    /// at the value 64 (no change), `-1.0` at 0 and `1.0` at 127 (General MIDI 2 sections 3.3.11 to
    /// 3.3.18). The instrument decides what changes, and by how much. Returns `None` for any other
    /// controller.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::controller_state::{ControllerState, InitialValues};
    /// # use tutti_ump::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(), pan: U7::new(64).unwrap(), expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(), chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0), modulation_range: Cents::new(50.0),
    /// # };
    /// # let mut channel = ControllerState::new(initial);
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// let brightness = ControllerNumber::SOUND_CONTROLLER_5;
    /// assert_eq!(channel.sound_controller(brightness).unwrap().get(), 0.0);
    /// channel.control(brightness, ControlValue::MAX);
    /// assert_eq!(channel.sound_controller(brightness).unwrap().get(), 1.0);
    /// assert_eq!(channel.sound_controller(ControllerNumber::PAN), None);
    /// ```
    #[must_use]
    pub fn sound_controller(&self, controller: ControllerNumber) -> Option<Bipolar> {
        SOUND_CONTROLLERS
            .contains(&controller.get())
            .then(|| Bipolar::round_from(BendValue::new(self.controller(controller).get())))
    }

    /// Returns the Reverb Send Level (CC 91).
    ///
    /// The instrument turns it into an amount of reverb.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::controller_state::{ControllerState, InitialValues};
    /// # use tutti_ump::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(), pan: U7::new(64).unwrap(), expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(), chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0), modulation_range: Cents::new(50.0),
    /// # };
    /// # let mut channel = ControllerState::new(initial);
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// assert_eq!(channel.reverb_send(), ControlValue::from(U7::new(40).unwrap()));
    /// assert_eq!(channel.chorus_send(), ControlValue::MIN);
    /// ```
    #[must_use]
    pub fn reverb_send(&self) -> ControlValue {
        self.controller(ControllerNumber::EFFECTS_1_DEPTH)
    }

    /// Returns the Chorus Send Level (CC 93). See [`reverb_send`](Self::reverb_send).
    #[must_use]
    pub fn chorus_send(&self) -> ControlValue {
        self.controller(ControllerNumber::EFFECTS_3_DEPTH)
    }

    /// Records channel pressure: how hard the keys are pressed down after striking.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::controller_state::{ControllerState, InitialValues};
    /// # use tutti_ump::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(), pan: U7::new(64).unwrap(), expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(), chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0), modulation_range: Cents::new(50.0),
    /// # };
    /// # let mut channel = ControllerState::new(initial);
    /// use tutti_ump::tutti_units::Normalized;
    ///
    /// channel.set_pressure(Normalized::MAX);
    /// assert_eq!(channel.pressure(), Normalized::MAX);
    /// ```
    pub fn set_pressure(&mut self, pressure: Normalized) {
        self.pressure = pressure;
    }

    /// Records the position of the pitch wheel, from -1 (fully down) to 1 (fully up).
    ///
    /// # Examples
    ///
    /// With a range of two semitones, halfway up is one semitone:
    ///
    /// ```
    /// # use tutti_ump::controller_state::{ControllerState, InitialValues};
    /// # use tutti_ump::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(), pan: U7::new(64).unwrap(), expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(), chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0), modulation_range: Cents::new(50.0),
    /// # };
    /// # let mut channel = ControllerState::new(initial);
    /// use tutti_ump::tutti_units::Bipolar;
    ///
    /// channel.set_wheel(Bipolar::new(0.5).unwrap());
    /// assert_eq!(channel.pitch(), Semitones::new(1.0));
    /// ```
    pub fn set_wheel(&mut self, position: Bipolar) {
        self.wheel = position;
    }

    /// Applies a standard setting and says what changed.
    ///
    /// It keeps Pitch Bend Sensitivity (RPN 0, how far the wheel reaches), Channel Fine and Coarse
    /// Tuning (1 and 2) and Modulation Depth Range (5). Returns `None` for any other setting, or if
    /// the data is refused. A Pitch Bend Sensitivity with 100 cents or more is refused.
    ///
    /// Tuning Program and Bank Select depend on what you have stored, so set those yourself with
    /// [`set_tuning_program`](Self::set_tuning_program) and
    /// [`set_tuning_bank`](Self::set_tuning_bank).
    ///
    /// # Examples
    ///
    /// Widening the wheel to 12 semitones:
    ///
    /// ```
    /// # use tutti_ump::controller_state::{ControllerState, InitialValues};
    /// # use tutti_ump::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(), pan: U7::new(64).unwrap(), expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(), chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0), modulation_range: Cents::new(50.0),
    /// # };
    /// # let mut channel = ControllerState::new(initial);
    /// use tutti_ump::controller_state::Changed;
    /// use tutti_ump::midi1::parameter_number::{DataEntry, Rpn};
    ///
    /// let twelve = DataEntry::new(U7::new(12).unwrap(), U7::MIN);
    /// assert_eq!(channel.set_registered(Rpn::PITCH_BEND_SENSITIVITY, twelve), Some(Changed::Pitch));
    /// assert_eq!(channel.bend_range(), Semitones::new(12.0));
    /// assert_eq!(channel.set_registered(Rpn::TUNING_BANK_SELECT, twelve), None);
    /// ```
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

    /// Stores a SoundFont parameter (bank 120, index 0 to 99). Any other changes nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::controller_state::{ControllerState, InitialValues};
    /// # use tutti_ump::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(), pan: U7::new(64).unwrap(), expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(), chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0), modulation_range: Cents::new(50.0),
    /// # };
    /// # let mut channel = ControllerState::new(initial);
    /// use tutti_ump::midi1::parameter_number::Nrpn;
    /// use tutti_ump::midi2::ControlValue;
    /// use tutti_ump::soundfont_nrpn;
    ///
    /// let cutoff = Nrpn::new(soundfont_nrpn::BANK, U7::new(8).unwrap());
    /// channel.set_assignable(cutoff, ControlValue::MAX);
    /// assert_eq!(channel.assignable(cutoff), Some(ControlValue::MAX));
    /// assert_eq!(channel.assignable(Nrpn::new(U7::MIN, U7::MIN)), None);
    /// ```
    pub fn set_assignable(&mut self, nrpn: Nrpn, value: ControlValue) {
        if nrpn.bank() == soundfont_nrpn::BANK
            && let Some(generator) = self.generators.get_mut(usize::from(nrpn.index().get()))
        {
            *generator = value;
        }
    }

    /// Returns a stored SoundFont parameter, or `None` for one that is not kept.
    ///
    /// [`soundfont_nrpn::offset`] turns it into the amount to add.
    ///
    /// # Examples
    ///
    /// See the example on [`set_assignable`](Self::set_assignable).
    #[must_use]
    pub fn assignable(&self, nrpn: Nrpn) -> Option<ControlValue> {
        (nrpn.bank() == soundfont_nrpn::BANK)
            .then(|| self.generators.get(usize::from(nrpn.index().get())))
            .flatten()
            .copied()
    }

    /// Returns the value a Relative Assignable Controller of `delta` would give a stored parameter.
    ///
    /// A relative message moves a setting up or down (M2-104 section 7.4.8). It stops at the ends of
    /// the range. Returns `None` for a parameter that is not kept. Nothing is stored.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::controller_state::{ControllerState, InitialValues};
    /// # use tutti_ump::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(), pan: U7::new(64).unwrap(), expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(), chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0), modulation_range: Cents::new(50.0),
    /// # };
    /// # let mut channel = ControllerState::new(initial);
    /// use tutti_ump::midi1::parameter_number::Nrpn;
    /// use tutti_ump::midi2::ControlValue;
    /// use tutti_ump::soundfont_nrpn;
    ///
    /// let cutoff = Nrpn::new(soundfont_nrpn::BANK, U7::new(8).unwrap());
    /// // An untouched parameter sits at the centre.
    /// assert_eq!(channel.relative_assignable(cutoff, 5), Some(ControlValue::new(0x8000_0005)));
    /// ```
    #[must_use]
    pub fn relative_assignable(&self, nrpn: Nrpn, delta: i32) -> Option<ControlValue> {
        self.assignable(nrpn)
            .map(|now| now.saturating_add_signed(delta))
    }

    /// Records which tuning program the channel uses (RPN 3).
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::controller_state::{ControllerState, InitialValues};
    /// # use tutti_ump::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(), pan: U7::new(64).unwrap(), expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(), chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0), modulation_range: Cents::new(50.0),
    /// # };
    /// # let mut channel = ControllerState::new(initial);
    /// channel.set_tuning_program(U7::new(3).unwrap());
    /// channel.set_tuning_bank(U7::new(1).unwrap());
    /// assert_eq!((channel.tuning_program().get(), channel.tuning_bank().get()), (3, 1));
    /// ```
    pub fn set_tuning_program(&mut self, program: U7) {
        self.tuning_program = program;
    }

    /// Records which tuning bank the channel uses (RPN 4).
    ///
    /// # Examples
    ///
    /// See the example on [`set_tuning_program`](Self::set_tuning_program).
    pub fn set_tuning_bank(&mut self, bank: U7) {
        self.tuning_bank = bank;
    }

    /// Returns the data that would set `rpn` to the value kept here, or `None` for one not kept.
    ///
    /// This undoes [`set_registered`](Self::set_registered), and covers the tuning selections too.
    /// Bits finer than the setting has are zero (M2-104 section 7.4.7 leaves them undefined and
    /// ignored).
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::controller_state::{ControllerState, InitialValues};
    /// # use tutti_ump::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(), pan: U7::new(64).unwrap(), expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(), chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0), modulation_range: Cents::new(50.0),
    /// # };
    /// # let mut channel = ControllerState::new(initial);
    /// use tutti_ump::midi1::parameter_number::Rpn;
    ///
    /// let data = channel.registered_data(Rpn::PITCH_BEND_SENSITIVITY).unwrap();
    /// // Two semitones and no cents.
    /// assert_eq!((data.msb().get(), data.lsb().get()), (2, 0));
    /// assert_eq!(channel.registered_data(Rpn::NULL), None);
    /// ```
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

    /// Returns the value a Relative Registered Controller of `delta` would give `rpn`.
    ///
    /// Like [`relative_assignable`](Self::relative_assignable), for the standard settings (M2-104
    /// section 7.4.8). Returns `None` for one not kept. Nothing is stored.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::controller_state::{ControllerState, InitialValues};
    /// # use tutti_ump::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(), pan: U7::new(64).unwrap(), expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(), chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0), modulation_range: Cents::new(50.0),
    /// # };
    /// # let mut channel = ControllerState::new(initial);
    /// use tutti_ump::midi1::parameter_number::Rpn;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// // One more semitone on a range of two: the semitones are the top 7 bits.
    /// let three = channel.relative_value(Rpn::PITCH_BEND_SENSITIVITY, 1 << 25);
    /// assert_eq!(three, Some(ControlValue::new(3 << 25)));
    /// ```
    #[must_use]
    pub fn relative_value(&self, rpn: Rpn, delta: i32) -> Option<ControlValue> {
        self.registered_data(rpn)
            .map(|now| ControlValue::from(now).saturating_add_signed(delta))
    }

    /// Returns the data a Data Increment or Decrement would give `rpn`, or `None` for one not kept.
    ///
    /// These MIDI 1.0 messages (CC 96 and 97) step a selected setting up or down by one
    /// ([`DataStep::apply`]). MIDI 2.0 gives them no such job (M2-104 Appendix D.3.3), so
    /// [`control`](Self::control) ignores them. A MIDI 1.0 input asks here, for the setting it has
    /// selected. Nothing is stored.
    ///
    /// # Examples
    ///
    /// The wheel range steps by one cent:
    ///
    /// ```
    /// # use tutti_ump::controller_state::{ControllerState, InitialValues};
    /// # use tutti_ump::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(), pan: U7::new(64).unwrap(), expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(), chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0), modulation_range: Cents::new(50.0),
    /// # };
    /// # let mut channel = ControllerState::new(initial);
    /// use tutti_ump::midi1::parameter_number::{DataStep, Rpn};
    ///
    /// let next = channel.step_data(Rpn::PITCH_BEND_SENSITIVITY, DataStep::Increment).unwrap();
    /// assert_eq!((next.msb().get(), next.lsb().get()), (2, 1));
    /// ```
    #[must_use]
    pub fn step_data(&self, rpn: Rpn, step: DataStep) -> Option<DataEntry> {
        self.registered_data(rpn).map(|now| step.apply(rpn, now))
    }

    /// Applies *Reset All Controllers*, the message that returns the playing controls to rest.
    ///
    /// Each control named by [`ResetState::RESET_ALL_CONTROLLERS`] takes its reset value:
    /// Modulation, Expression, the pedals (CC 64 to 67 and 69), Channel Pressure and Pitch Bend
    /// (RP-015; M2-104 Appendix B.2). Note that these are the specification's values, not your
    /// [`InitialValues`].
    ///
    /// Everything else stays. That is what RP-015 says not to reset, and what it does not name,
    /// where it allows documented behaviour. The tunings and settings stay too. What the pedals do to
    /// notes is the note receiver's job.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::controller_state::{ControllerState, InitialValues};
    /// # use tutti_ump::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(), pan: U7::new(64).unwrap(), expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(), chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0), modulation_range: Cents::new(50.0),
    /// # };
    /// # let mut channel = ControllerState::new(initial);
    /// use tutti_ump::midi2::ControlValue;
    /// use tutti_ump::tutti_units::Normalized;
    ///
    /// channel.control(ControllerNumber::MODULATION_WHEEL, ControlValue::MAX);
    /// channel.control(ControllerNumber::CHANNEL_VOLUME, ControlValue::MIN);
    /// channel.reset_all_controllers();
    /// assert_eq!(channel.modulation(), Normalized::MIN);
    /// // Volume is not reset.
    /// assert_eq!(channel.volume(), Normalized::MIN);
    /// ```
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

    /// Returns the MSB value that [`chase`](Self::chase) writes before the LSB of `controller`.
    ///
    /// It is the top 7 bits of the value, scaled back to 32 bits. Returns `None` when `chase` writes
    /// no pair there: `controller` is no MSB (0 to 31), was last given as a 32-bit value, or equals
    /// `fresh`'s.
    ///
    /// Another receiver reads any value with those top 7 bits the same once the LSB follows. So if you
    /// keep more of the MSB message than that, you can write yours instead.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::controller_state::{ControllerState, InitialValues};
    /// # use tutti_ump::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(), pan: U7::new(64).unwrap(), expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(), chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0), modulation_range: Cents::new(50.0),
    /// # };
    /// # let mut channel = ControllerState::new(initial);
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// let volume = ControllerNumber::CHANNEL_VOLUME;
    /// let fresh = ControllerState::new(initial);
    /// assert_eq!(channel.chased_msb(&fresh, volume), None);
    /// channel.control_midi1(volume, U7::new(90).unwrap());
    /// let msb = ControlValue::from(U7::new(90).unwrap());
    /// assert_eq!(channel.chased_msb(&fresh, volume), Some(msb));
    /// ```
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

    /// Writes the messages that set what differs from `fresh`, one `emit` call each.
    ///
    /// *Chasing* brings another receiver up to date, for instance after jumping to a new place in a
    /// song. `fresh` is a value from [`new`](Self::new), and a channel nobody touched writes
    /// nothing.
    ///
    /// It writes, in this order:
    ///
    /// - each controller as one Control Change with its 32 bits, or for a MIDI 1.0 pair its MSB and
    ///   then its LSB,
    /// - Channel Pressure and the pitch wheel,
    /// - RPN 0 to 5 as MIDI 2.0 Registered Controllers,
    /// - each SoundFont parameter of bank 120.
    ///
    /// Controllers that are events (Portamento Control, the velocity prefix, Data Increment and
    /// Decrement) are left out, since sending them again would act again. There are at most
    /// [`CHASE_MESSAGES`](Self::CHASE_MESSAGES).
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::controller_state::{ControllerState, InitialValues};
    /// # use tutti_ump::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(), pan: U7::new(64).unwrap(), expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(), chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0), modulation_range: Cents::new(50.0),
    /// # };
    /// # let mut channel = ControllerState::new(initial);
    /// use tutti_ump::midi2::{ChannelVoice, ControlValue};
    ///
    /// let fresh = ControllerState::new(initial);
    /// let volume = ControllerNumber::CHANNEL_VOLUME;
    /// channel.control(volume, ControlValue::MAX);
    ///
    /// let mut sent = Vec::new();
    /// channel.chase(&fresh, |message| sent.push(message));
    /// assert_eq!(sent, [ChannelVoice::control_change(volume, ControlValue::MAX)]);
    /// ```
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

    /// Returns the tuning bank the channel uses (RPN 4), 0 until set.
    #[must_use]
    pub fn tuning_bank(&self) -> U7 {
        self.tuning_bank
    }

    /// Returns the tuning program the channel uses (RPN 3), 0 until set.
    #[must_use]
    pub fn tuning_program(&self) -> U7 {
        self.tuning_program
    }

    /// Returns the modulation wheel's position, `0.0..=1.0` (CC 1 and 33).
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::controller_state::{ControllerState, InitialValues};
    /// # use tutti_ump::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(), pan: U7::new(64).unwrap(), expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(), chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0), modulation_range: Cents::new(50.0),
    /// # };
    /// # let mut channel = ControllerState::new(initial);
    /// use tutti_ump::midi2::ControlValue;
    /// use tutti_ump::tutti_units::Normalized;
    ///
    /// channel.control(ControllerNumber::MODULATION_WHEEL, ControlValue::MAX);
    /// assert_eq!(channel.modulation(), Normalized::MAX);
    /// ```
    #[must_use]
    pub fn modulation(&self) -> Normalized {
        self.position(MOD_WHEEL)
    }

    /// Returns how much a full modulation wheel does: the Modulation Depth Range (RPN 5).
    #[must_use]
    pub fn modulation_range(&self) -> Cents {
        self.modulation_range
    }

    /// Returns Channel Volume's position, `0.0..=1.0` (CC 7 and 39).
    ///
    /// The instrument turns it into loudness. See [`ControllerState`] for an example.
    #[must_use]
    pub fn volume(&self) -> Normalized {
        self.position(VOLUME)
    }

    /// Returns Expression's position, `0.0..=1.0` (CC 11 and 43).
    #[must_use]
    pub fn expression(&self) -> Normalized {
        self.position(EXPRESSION)
    }

    /// Returns channel pressure. See [`set_pressure`](Self::set_pressure).
    #[must_use]
    pub fn pressure(&self) -> Normalized {
        self.pressure
    }

    /// Returns Pan (CC 10 and 42) on its 14-bit scale, `0.0..=16383.0`, with the fraction kept.
    ///
    /// The middle is 8192. A 32-bit value reaches between the steps.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::controller_state::{ControllerState, InitialValues};
    /// # use tutti_ump::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(), pan: U7::new(64).unwrap(), expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(), chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0), modulation_range: Cents::new(50.0),
    /// # };
    /// # let mut channel = ControllerState::new(initial);
    /// assert_eq!(channel.pan_steps(), 8192.0);
    /// ```
    #[must_use]
    pub fn pan_steps(&self) -> f64 {
        self.steps(PAN)
    }

    /// Returns the position of the pitch wheel, `-1..=1`.
    ///
    /// A 14-bit wheel is its [`BendValue`]'s [`to_u14`](BendValue::to_u14). See
    /// [`set_wheel`](Self::set_wheel).
    #[must_use]
    pub fn wheel(&self) -> Bipolar {
        self.wheel
    }

    /// Returns how far the pitch wheel reaches either way: the Pitch Bend Sensitivity (RPN 0).
    #[must_use]
    pub fn bend_range(&self) -> Semitones {
        self.bend_range
    }

    /// Returns the channel's tuning, in semitones: fine tuning plus coarse tuning.
    ///
    /// These are RPN 00/01 and 00/02 (RP-022). M2-104 section 7.4.15 counts them among the messages
    /// that change pitch relative to what it already is.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::controller_state::{ControllerState, InitialValues};
    /// # use tutti_ump::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(), pan: U7::new(64).unwrap(), expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(), chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0), modulation_range: Cents::new(50.0),
    /// # };
    /// # let mut channel = ControllerState::new(initial);
    /// use tutti_ump::midi1::parameter_number::{DataEntry, Rpn};
    ///
    /// // Coarse tuning counts whole semitones from 64.
    /// let up_one = DataEntry::new(U7::new(65).unwrap(), U7::MIN);
    /// channel.set_registered(Rpn::CHANNEL_COARSE_TUNING, up_one);
    /// assert_eq!(channel.channel_tuning(), Semitones::new(1.0));
    /// ```
    #[must_use]
    pub fn channel_tuning(&self) -> Semitones {
        self.coarse + self.fine
    }

    /// Returns how far the channel's pitch is moved: the wheel times its range, plus the tuning.
    ///
    /// Both are offsets on the current pitch (M2-104 section 7.4.15). See
    /// [`set_wheel`](Self::set_wheel).
    #[must_use]
    pub fn pitch(&self) -> Semitones {
        self.bend_range * self.wheel.get() + self.channel_tuning()
    }

    /// Returns Portamento Time (CC 5 and 37) on its 14-bit scale, `0.0..=16383.0`.
    ///
    /// *Portamento* is a glide from one note to the next. A 32-bit value reaches between the steps.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_ump::controller_state::{ControllerState, InitialValues};
    /// # use tutti_ump::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = InitialValues {
    /// #     volume: U7::new(100).unwrap(), pan: U7::new(64).unwrap(), expression: U7::MAX,
    /// #     reverb_send: U7::new(40).unwrap(), chorus_send: U7::MIN,
    /// #     bend_range: Semitones::new(2.0), modulation_range: Cents::new(50.0),
    /// # };
    /// # let mut channel = ControllerState::new(initial);
    /// channel.control_midi1(ControllerNumber::PORTAMENTO_TIME, U7::new(1).unwrap());
    /// assert_eq!(channel.portamento_time_steps(), 128.0);
    /// ```
    #[must_use]
    pub fn portamento_time_steps(&self) -> f64 {
        self.steps(PORTAMENTO_TIME)
    }
}

#[cfg(test)]
mod tests;
