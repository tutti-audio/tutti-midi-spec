use crate::items::{ChannelItem, ChannelValue, DataController, Generator, ItemSet, LAST_RANK};
use crate::per_note::{sensitivity_data, sensitivity_range};
use crate::reset_list::{
    Reset, ResetList, ResetLists, ResetSetting, Rule, SettingKind, SettingRule,
};
use crate::soundfont_selector::UNMOVED;
use tutti_midi_set::Set;
use tutti_midi1::control_change::{ChannelState as ResetState, ControllerNumber, StateValue};
use tutti_midi1::parameter_number::{
    DataEntry, DataStep, Nrpn, PitchBendSensitivity, Rpn, channel_tuning, modulation_depth_range,
};
use tutti_midi1::receiver::ModeSettings;
use tutti_midi1::{U7, U14};
use tutti_ump::midi2::{Bank, BendValue, ChannelVoice, ControlValue};
use tutti_ump::soundfont_nrpn;
use tutti_ump::translation::is_ignored_by_midi2_receivers;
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
fn to_u14(word: ControlValue) -> U14 {
    BendValue::new(word.get()).to_u14()
}

/// The program a channel plays, with the bank it was chosen in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Program {
    /// The bank, if a Program Change has named one.
    pub bank: Option<Bank>,
    /// The program number.
    pub number: U7,
}

/// The bank a MIDI 1.0 device is on at power-up.
const POWER_UP_BANK: Bank = Bank {
    msb: U7::MIN,
    lsb: U7::MIN,
};

/// What a setting changed, as [`set_registered`](ChannelSettings::set_registered) reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Changed {
    /// The pitch of the channel: the Pitch Bend Sensitivity or the tuning.
    Pitch,
    /// The Modulation Depth Range.
    ModulationDepthRange,
}

/// The knobs, pedals, Pitch Bend and settings of one channel.
///
/// It is a `Copy` value, so you can hand it on whole. What a channel starts with is one too:
/// begin from [`DEFAULT`](Self::DEFAULT) and change what your instrument sets otherwise, with the
/// `with_` methods.
///
/// # Examples
///
/// A volume knob turned down, then read back:
///
/// ```
/// # use tutti_midi_receiver::ChannelSettings;
/// # use tutti_midi_receiver::midi1::{U7, control_change::ControllerNumber};
/// # use tutti_ump::tutti_units::{Cents, Semitones};
/// # let initial = ChannelSettings::DEFAULT;
/// # let mut channel = initial;
/// use tutti_ump::midi2::ControlValue;
/// use tutti_ump::tutti_units::Normalized;
///
/// channel.set_controller(ControllerNumber::CHANNEL_VOLUME, ControlValue::MIN);
/// assert_eq!(channel.volume(), Normalized::MIN);
/// ```
///
/// # Feeding it
///
/// Feed it what arrives, then read it while making sound:
///
/// - [`set_controller`](ChannelSettings::set_controller) takes a knob or pedal message (a *Control
///   Change*).
/// - [`set_pitch_bend`](ChannelSettings::set_pitch_bend) and
///   [`set_pressure`](ChannelSettings::set_pressure) take Pitch Bend and channel pressure.
/// - [`set_registered`](ChannelSettings::set_registered) takes a standard setting, such as how
///   far it bends.
/// - [`chase`](ChannelSettings::chase) writes the state out again as messages, to hand it on.
///
/// The starting values are yours, and so is the sound each value makes.
///
/// What the notes do about these is the note receiver's job. A Damper or Sostenuto pedal keeps
/// notes sounding ([`tutti_midi1::holds`]). Portamento On/Off, the Legato Footswitch and
/// Portamento Control say how the next notes are struck. Their values are kept here like any
/// other controller's.
///
/// # Which Control Changes are kept
///
/// Every controller number keeps the value it was last given, except two kinds that carry none:
///
/// - Bank Select (CC 0 and 32), Data Entry (6 and 38) and the setting selects (98 to 101), which
///   a MIDI 2.0 receiver ignores (M2-104 section 7.4.6). The bank belongs to a Program Change.
/// - The Channel Mode messages, 120 to 127, which are commands (MIDI 1.0 Detailed
///   Specification, Channel Mode Messages).
///
/// # Starting values
///
/// A controller starts at 0, with these exceptions:
///
/// - Volume, Pan, Expression and the two send levels come from [`ChannelSettings`].
/// - The Sound Controllers (CC 70 to 79) start at their centre.
/// - Balance (CC 8) starts in the middle, at 64, where its two sides are level (MIDI 1.0
///   Detailed Specification 4.2.1, Controller Effect, p.13), and the Default Control Change
///   Mapping Profile (M2-113 appendix A) starts it there too. RP-015 does not list it, so Reset
///   All Controllers leaves it.
///
/// # Assignable Controllers
///
/// These are settings whose meaning each device chooses (M2-104 section 7.4.7). Only those of
/// SoundFont are kept: bank 120, indexes 0 to 99, one per sound parameter (SoundFont 2.04
/// section 9.6, see [`tutti_ump::soundfont_nrpn`]). Each starts at the value that changes nothing.
/// Reset All Controllers keeps them (RP-015: non-registered parameters are not reset).
///
/// # Resolution
///
/// A controller keeps what its message carried. A MIDI 2.0 Control Change carries 32 bits
/// (M2-104 section 7.4.6, p.52). MIDI 1.0 sends some controllers as two messages, an *MSB* (CC 0
/// to 31) and an *LSB* (CC 32 to 63), which make 14 bits (MIDI 1.0 Detailed Specification 4.2.1
/// p.11). An MSB sets its LSB to zero.
///
/// The LSB stays a controller of its own, translated or not (M2-104 appendix D.3.3, p.104). So an
/// LSB arriving after a 32-bit value makes a 14-bit pair of the top 7 bits of each.
///
/// [`controller`](ChannelSettings::controller) returns a pair's 14 bits scaled to 32 (M2-115
/// section 3). Its top 7 bits are the MSB and its top 14 the pair.
#[derive(Clone, Copy, Debug)]
pub struct ChannelSettings {
    /// The value of each Control Change, by number. For an MSB of `pairs`, the pair's 14 bits
    /// scaled to 32, so that each fact has one reading.
    controllers: [ControlValue; 128],
    /// The MSBs, of the controllers 0 to 31, that with their LSBs were last told as a MIDI 1.0
    /// pair.
    pairs: Set<ControllerNumber>,
    /// Channel Pressure.
    pressure: Normalized,
    modulation_depth_range: Cents,
    /// Pitch Bend, `-1..=1`.
    pitch_bend: Bipolar,
    pitch_bend_sensitivity: Semitones,
    /// Channel Coarse Tuning (RPN 2), whole semitones.
    coarse: Semitones,
    /// Channel Fine Tuning (RPN 1), under a semitone either way.
    fine: Semitones,
    /// The values of Assignable Controllers 120/0 to 120/99.
    generators: [ControlValue; soundfont_nrpn::GENERATORS],
    /// The tuning bank (RPN 4) and program (RPN 3) the channel plays by.
    tuning_bank: U7,
    tuning_program: U7,
    /// `None` until a Program Change.
    program: Option<Program>,
    /// The Per-Note Pitch Bend Sensitivity (RPN 7).
    per_note_pitch_bend_sensitivity: Semitones,
    /// The numbers a message, a reset or a setter has given a value.
    told: Set<ControllerNumber>,
    /// Whether a message named the bank of the program.
    bank_named: bool,
    /// Local Control (CC 122).
    local_control: bool,
    /// The items written since the settings were a start a chase knows, but for the
    /// controllers a setter gave a value, which `moved_controllers` says and `told` names: each
    /// other item has the value the start gives it. It is no setting, and no part of equality.
    written: ItemSet,
    /// Whether a setter has given a controller a value since that start. What the start itself
    /// was given by [`with_midi1`](Self::with_midi1) is no write. No part of equality.
    moved_controllers: bool,
}

impl PartialEq for ChannelSettings {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            controllers,
            pairs,
            pressure,
            modulation_depth_range,
            pitch_bend,
            pitch_bend_sensitivity,
            coarse,
            fine,
            generators,
            tuning_bank,
            tuning_program,
            program,
            per_note_pitch_bend_sensitivity,
            told,
            bank_named: _,
            local_control,
            written: _,
            moved_controllers: _,
        } = self;
        same_values(controllers, &other.controllers)
            && *pairs == other.pairs
            && *pressure == other.pressure
            && *modulation_depth_range == other.modulation_depth_range
            && *pitch_bend == other.pitch_bend
            && *pitch_bend_sensitivity == other.pitch_bend_sensitivity
            && *coarse == other.coarse
            && *fine == other.fine
            && *generators == other.generators
            && *tuning_bank == other.tuning_bank
            && *tuning_program == other.tuning_program
            && *program == other.program
            && *per_note_pitch_bend_sensitivity == other.per_note_pitch_bend_sensitivity
            && *told == other.told
            && *local_control == other.local_control
    }
}

/// Whether `one` and `other` are equal, comparing every value: a chase compares the starts of
/// all sixteen channels at each call, which are equal as a rule, so stopping at the first
/// difference saves nothing and keeps the loop from being vectorized.
fn same_values(one: &[ControlValue; 128], other: &[ControlValue; 128]) -> bool {
    let differences = one
        .iter()
        .zip(other)
        .fold(0, |bits, (one, other)| bits | (one.get() ^ other.get()));
    differences == 0
}

/// The MSBs, controllers 0 to 31.
const EVERY_MSB: Set<ControllerNumber> = {
    let mut set = Set::EMPTY;
    let mut number = 0;
    while number < LSB_OFFSET {
        if let Some(msb) = ControllerNumber::new(number) {
            set = msb.added_to(set);
        }
        number += 1;
    }
    set
};

impl ChannelSettings {
    /// Keeps every value, and names no more than `start` does: the numbers and the bank a
    /// message named are forgotten.
    pub(crate) fn forget_told(&mut self, start: &Self) {
        self.told = start.told;
        self.bank_named = start.bank_named;
    }

    /// The most messages [`chase`](Self::chase) writes: 219.
    ///
    /// That is the program, the two halves of 30 pairs, 48 controllers from 64 up, pressure, the
    /// wheel, Local Control, seven standard settings and 100 assignable ones.
    pub const CHASE_MESSAGES: usize = 119 + soundfont_nrpn::GENERATORS;

    /// A channel as the specifications start it.
    ///
    /// Volume is 100, pan and balance are in the middle and expression is at its most (M2-113
    /// section 2.4 and its table). The Sound Controllers are in the middle. Nothing is sent to the
    /// reverb or the chorus. The Pitch Bend reaches 2 semitones and the modulation wheel 50 cents.
    /// A per-note pitch bend reaches 48 semitones, the figure of MPE (RP-053): M2-104 gives none.
    /// Every other value is zero, off or centre, and no program is chosen.
    pub const DEFAULT: Self = {
        let mut state = Self {
            controllers: [ControlValue::MIN; 128],
            pairs: EVERY_MSB,
            pressure: Normalized::MIN,
            modulation_depth_range: Cents::new(50.0),
            pitch_bend: Bipolar::NEUTRAL,
            pitch_bend_sensitivity: Semitones::new(2.0),
            coarse: Semitones::new(0.0),
            fine: Semitones::new(0.0),
            generators: [UNMOVED; soundfont_nrpn::GENERATORS],
            tuning_bank: U7::MIN,
            tuning_program: U7::MIN,
            program: None,
            per_note_pitch_bend_sensitivity: Semitones::new(48.0),
            told: Set::EMPTY,
            bank_named: false,
            local_control: true,
            written: ItemSet::EMPTY,
            moved_controllers: false,
        };
        let mut number = *SOUND_CONTROLLERS.start();
        while number <= *SOUND_CONTROLLERS.end() {
            state.controllers[number as usize] = ControlValue::CENTER;
            number += 1;
        }
        state.set_msb(BALANCE, U7::new(64).unwrap());
        state.set_msb(VOLUME, U7::new(100).unwrap());
        state.set_msb(PAN, U7::new(64).unwrap());
        state.set_msb(EXPRESSION, U7::MAX);
        state
    };

    /// Returns these settings with `controller` given the MIDI 1.0 value `value`, as
    /// [`set_controller_midi1`](Self::set_controller_midi1) gives it.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_receiver::ChannelSettings;
    /// use tutti_midi_receiver::midi1::U7;
    /// use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// const START: ChannelSettings = ChannelSettings::DEFAULT
    ///     .with_midi1(ControllerNumber::EFFECTS_1_DEPTH, U7::new(40).unwrap());
    /// assert_eq!(START.reverb_send(), ControlValue::from(U7::new(40).unwrap()));
    /// ```
    #[must_use]
    pub const fn with_midi1(mut self, controller: ControllerNumber, value: U7) -> Self {
        let number = controller.get();
        if controller.lsb().is_some() && has_value(controller) {
            self.told = controller.added_to(self.told);
            if let Some(lsb) = controller.lsb() {
                self.told = lsb.added_to(self.told);
            }
            self.set_msb(number, value);
        } else if has_value(controller) && (number < LSB_OFFSET || number >= 2 * LSB_OFFSET) {
            self.told = controller.added_to(self.told);
            self.controllers[number as usize] = ControlValue::from_u7(value);
        }
        self
    }

    /// Returns these settings with a Pitch Bend Sensitivity of `range`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_receiver::ChannelSettings;
    /// use tutti_ump::tutti_units::Semitones;
    ///
    /// let start = ChannelSettings::DEFAULT.with_pitch_bend_sensitivity(Semitones::new(12.0));
    /// assert_eq!(start.pitch_bend_sensitivity(), Semitones::new(12.0));
    /// ```
    #[must_use]
    pub const fn with_pitch_bend_sensitivity(mut self, range: Semitones) -> Self {
        self.pitch_bend_sensitivity = range;
        self
    }

    /// Returns these settings with a modulation wheel that reaches `range`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_receiver::ChannelSettings;
    /// use tutti_ump::tutti_units::Cents;
    ///
    /// let start = ChannelSettings::DEFAULT.with_modulation_depth_range(Cents::new(600.0));
    /// assert_eq!(start.modulation_depth_range(), Cents::new(600.0));
    /// ```
    #[must_use]
    pub const fn with_modulation_depth_range(mut self, range: Cents) -> Self {
        self.modulation_depth_range = range;
        self
    }

    /// Returns these settings with per-note pitch bends that reach `range` either way.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_receiver::ChannelSettings;
    /// use tutti_ump::tutti_units::Semitones;
    ///
    /// let start = ChannelSettings::DEFAULT.with_per_note_pitch_bend_sensitivity(Semitones::new(2.0));
    /// assert_eq!(start.per_note_pitch_bend_sensitivity(), Semitones::new(2.0));
    /// ```
    #[must_use]
    pub const fn with_per_note_pitch_bend_sensitivity(mut self, range: Semitones) -> Self {
        self.per_note_pitch_bend_sensitivity = range;
        self
    }

    /// Returns the settings of a channel that starts on `program`.
    ///
    /// Name the program your instrument starts with, where it is not program 0 of bank 0/0, so
    /// that a chase can bring it back.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_receiver::{ChannelSettings, Program};
    /// use tutti_midi_receiver::midi1::U7;
    ///
    /// let program = Program { bank: None, number: U7::new(40).unwrap() };
    /// let start = ChannelSettings::DEFAULT.with_program(program);
    /// assert_eq!(start.program(), Some(program));
    /// ```
    #[must_use]
    pub const fn with_program(mut self, program: Program) -> Self {
        self.program = Some(program);
        self
    }

    /// Returns the program the channel plays, or `None` before a Program Change.
    #[must_use]
    pub fn program(&self) -> Option<Program> {
        self.program
    }

    /// The bank the channel is on, where it started on `start`.
    pub(crate) fn bank_or(&self, start: Bank) -> Bank {
        self.program
            .and_then(|program| program.bank)
            .unwrap_or(start)
    }

    /// The bank a channel that starts with these settings is on.
    pub(crate) fn start_bank(&self) -> Bank {
        self.bank_or(POWER_UP_BANK)
    }

    /// The Program Change that brings a channel with `had`'s program to this one's, or `None`
    /// where it plays it already, or neither was given a program. This channel started with
    /// `start`; `had_bank` is the bank the other is on, and `waiting` the bank the channel's next Program Change picks from. A channel given no
    /// program plays `start`'s, or else program 0.
    pub(crate) fn program_change(
        &self,
        had: &Self,
        start: &Self,
        had_bank: Bank,
        waiting: Bank,
        is_unknown_start: bool,
        is_untold: bool,
    ) -> Option<ChannelVoice> {
        if self.program.is_none() && had.program.is_none() {
            return None;
        }
        let number = self
            .program
            .or(start.program)
            .map_or(U7::MIN, |program| program.number);
        let bank = self.bank_or(start.start_bank());
        // A bank no message named goes unnamed while the channel is on it anyway.
        let named = if is_unknown_start {
            self.bank_named
        } else {
            self.program.is_some_and(|program| program.bank.is_some())
        };
        if !is_untold
            && (!is_unknown_start || had.bank_named || !named)
            && had.program.is_some_and(|had| had.number == number)
            && bank == had_bank
        {
            return None;
        }
        Some(ChannelVoice::ProgramChange {
            program: number,
            bank: (named || had_bank != bank || waiting != bank).then_some(bank),
        })
    }

    /// Returns how far a per-note pitch bend reaches either way (RPN 7).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_receiver::ChannelSettings;
    /// use tutti_units::Semitones;
    ///
    /// // 48 semitones by default, and readable in a `const`.
    /// const RANGE: Semitones = ChannelSettings::DEFAULT.per_note_pitch_bend_sensitivity();
    /// assert_eq!(RANGE, Semitones::new(48.0));
    /// ```
    #[must_use]
    pub const fn per_note_pitch_bend_sensitivity(&self) -> Semitones {
        self.per_note_pitch_bend_sensitivity
    }

    /// Takes a Program Change. One that names no bank keeps the bank (M2-104 section 7.4.9).
    pub(crate) fn set_program(&mut self, number: U7, bank: Option<Bank>) {
        self.write_value(ChannelValue::Program);
        self.bank_named |= bank.is_some();
        let bank = bank.or_else(|| self.program.and_then(|program| program.bank));
        self.program = Some(Program { bank, number });
    }

    pub(crate) fn set_per_note_pitch_bend_sensitivity(&mut self, range: Semitones) {
        self.write_value(ChannelValue::PerNotePitchBendSensitivity);
        self.per_note_pitch_bend_sensitivity = range;
    }

    /// Applies a MIDI 2.0 Control Change: `controller` moved to `value`.
    ///
    /// All 32 bits are kept. The LSB controllers, 33 to 63, also put the top 7 bits of `value`
    /// under the top 7 bits of their MSB's value.
    ///
    /// Bank Select, Data Entry, the selects and the Channel Mode messages change nothing (see the
    /// [type's page](Self)). A MIDI 1.0 input translated by M2-104 appendix D.3 goes here too.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let mut channel = initial;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// channel.set_controller(ControllerNumber::DAMPER_PEDAL, ControlValue::MAX);
    /// assert_eq!(channel.controller(ControllerNumber::DAMPER_PEDAL), ControlValue::MAX);
    /// // Data Entry has no value of its own.
    /// channel.set_controller(ControllerNumber::DATA_ENTRY_MSB, ControlValue::MAX);
    /// assert_eq!(channel.controller(ControllerNumber::DATA_ENTRY_MSB), ControlValue::MIN);
    /// ```
    pub fn set_controller(&mut self, controller: ControllerNumber, value: ControlValue) {
        let number = controller.get();
        self.told.insert(controller);
        self.moved_controllers = true;
        self.controllers[usize::from(number)] = value;
        if controller == ControllerNumber::LOCAL_CONTROL {
            self.local_control = value.to_u7().is_on();
        }
        if keeps_no_value(controller) {
            return;
        }
        if number < LSB_OFFSET {
            self.pairs.remove(controller);
        } else if number < 2 * LSB_OFFSET {
            let msb = number - LSB_OFFSET;
            let pair = U14::from_msb_lsb(self.controllers[usize::from(msb)].to_u7(), value.to_u7());
            self.controllers[usize::from(msb)] = ControlValue::from(pair);
            if let Some(msb) = ControllerNumber::new(msb) {
                self.pairs.insert(msb);
                self.told.insert(msb);
            }
        }
    }

    /// Applies a MIDI 1.0 Control Change: `controller` moved to `value`.
    ///
    /// This is [`set_controller`](Self::set_controller), except for 14-bit controllers. Their MSB
    /// and LSB are read as the 14 bits they are, not scaled up. An MSB sets the LSB to zero (MIDI
    /// 1.0 Detailed Specification 4.2.1 p.11).
    ///
    /// # Examples
    ///
    /// Volume sent in two halves, 100 then 5:
    ///
    /// ```
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let mut channel = initial;
    /// use tutti_ump::midi2::ControlValue;
    /// use tutti_midi_receiver::midi1::U14;
    ///
    /// let lsb = ControllerNumber::new(39).unwrap();
    /// channel.set_controller_midi1(ControllerNumber::CHANNEL_VOLUME, U7::new(100).unwrap());
    /// channel.set_controller_midi1(lsb, U7::new(5).unwrap());
    /// let pair = ControlValue::from(U14::new((100 << 7) | 5).unwrap());
    /// assert_eq!(channel.controller(ControllerNumber::CHANNEL_VOLUME), pair);
    /// ```
    pub fn set_controller_midi1(&mut self, controller: ControllerNumber, value: U7) {
        if controller.lsb().is_some() && has_value(controller) {
            // The MSB gives its LSB a value too: zero.
            self.told.insert(controller);
            self.moved_controllers = true;
            if let Some(lsb) = controller.lsb() {
                self.told.insert(lsb);
            }
            self.set_msb(controller.get(), value);
        } else {
            self.set_controller(controller, ControlValue::from(value));
        }
    }

    /// Returns one controller to the value it has in `start`.
    ///
    /// For an MSB (0 to 31) its LSB goes with it. An LSB (33 to 63) changes nothing by itself.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let mut channel = initial;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// let volume = ControllerNumber::CHANNEL_VOLUME;
    /// let start = channel.controller(volume);
    /// channel.set_controller(volume, ControlValue::MIN);
    /// channel.reset_controller(volume, &initial);
    /// assert_eq!(channel.controller(volume), start);
    /// ```
    pub fn reset_controller(&mut self, controller: ControllerNumber, start: &Self) {
        let number = controller.get();
        if (LSB_OFFSET..2 * LSB_OFFSET).contains(&number) {
            return;
        }
        self.copy_controller(start, controller);
    }

    /// Takes `controller`'s value from `from`, with the other half of its pair and what was told
    /// of both: what one of the two halves says is never read apart from the other.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_receiver::ChannelSettings;
    /// use tutti_midi_receiver::midi1::{U7, control_change::ControllerNumber};
    ///
    /// let volume = ControllerNumber::CHANNEL_VOLUME;
    /// let mut played = ChannelSettings::DEFAULT;
    /// played.set_controller_midi1(volume, U7::MIN);
    /// let mut other = ChannelSettings::DEFAULT;
    /// other.copy_controller(&played, volume);
    /// assert_eq!(other.last_received(volume), played.last_received(volume));
    /// ```
    pub fn copy_controller(&mut self, from: &Self, controller: ControllerNumber) {
        let number = controller.get();
        let number = if (LSB_OFFSET..2 * LSB_OFFSET).contains(&number) {
            number - LSB_OFFSET
        } else {
            number
        };
        let Some(controller) = ControllerNumber::new(number) else {
            return;
        };
        self.write_controller(number);
        let fresh = from;
        self.controllers[usize::from(number)] = fresh.controller(controller);
        if controller == ControllerNumber::LOCAL_CONTROL {
            self.local_control = fresh.local_control;
        }
        let own = Set::from([controller]);
        let mut taken = own;
        if let Some(lsb) = controller.lsb() {
            self.controllers[usize::from(lsb.get())] = fresh.controller(lsb);
            self.pairs = self
                .pairs
                .difference(own)
                .union(fresh.pairs.intersection(own));
            taken.insert(lsb);
        }
        self.told = self
            .told
            .difference(taken)
            .union(fresh.told.intersection(taken));
    }

    /// MSB `number`, 0 to 31, at `value`, with its LSB at zero.
    const fn set_msb(&mut self, number: u8, value: U7) {
        self.controllers[number as usize] =
            ControlValue::from_u14(U14::from_msb_lsb(value, U7::MIN));
        self.controllers[(number + LSB_OFFSET) as usize] = ControlValue::MIN;
        if let Some(msb) = ControllerNumber::new(number) {
            self.pairs = msb.added_to(self.pairs);
        }
    }

    /// Returns the value of `msb`, 0 to 31, and whether it is read as a 14-bit pair.
    pub(crate) fn pair_of(&self, msb: DataController) -> (ControlValue, bool) {
        let number = msb.get().get();
        (self.controllers[usize::from(number)], self.is_pair(number))
    }

    /// Whether MSB `number`, 0 to 31, is read as a 14-bit pair.
    fn is_pair(&self, number: u8) -> bool {
        ControllerNumber::new(number).is_some_and(|msb| self.pairs.contains(msb))
    }

    /// Returns whether the device's own keyboard sounds it (Local Control, CC 122). On until a
    /// message turns it off. Reset All Controllers leaves it.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_receiver::ChannelSettings;
    /// use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// let mut channel = ChannelSettings::DEFAULT;
    /// assert!(channel.local_control());
    /// channel.set_controller(ControllerNumber::LOCAL_CONTROL, ControlValue::MIN);
    /// assert!(!channel.local_control());
    /// ```
    #[must_use]
    pub fn local_control(&self) -> bool {
        self.local_control
    }

    /// Returns the last value the controller `number` was given, whatever the number means: for
    /// a format that reads controllers by number. `None` while no message, reset or setter has
    /// given it one; a value the channel only started with is not one.
    ///
    /// Each number reads apart: an MSB (0 to 31) of a MIDI 1.0 pair reads its own 7 bits, scaled
    /// as any 7-bit value, and its LSB answers under its own number, while
    /// [`controller`](Self::controller) keeps the pair's 14 bits. A MIDI 2.0 value comes back as
    /// given. Bank Select, Data Entry, the selects and the Channel Mode messages, which have no
    /// value there, read what last arrived.
    ///
    /// Whether a number was told is part of these settings' equality, and a chase carries it: a
    /// number told here and not in the target is written, at the same value too. A value the
    /// caller puts in [`Config::start`](crate::Config::start) with a setter counts as told there.
    ///
    /// No message makes a number untold: where the target was told one that was not told here,
    /// the two stay apart in that, and a chase writes it only if the values differ. The numbers
    /// with no value are never chased.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_receiver::ChannelSettings;
    /// use tutti_midi_receiver::midi1::U7;
    /// use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// let mut channel = ChannelSettings::DEFAULT;
    /// let entry = ControllerNumber::DATA_ENTRY_MSB;
    /// assert_eq!(channel.last_received(entry), None);
    /// channel.set_controller_midi1(entry, U7::new(12).unwrap());
    /// assert_eq!(channel.last_received(entry), Some(ControlValue::from(U7::new(12).unwrap())));
    /// // Volume starts at 100, which nobody told the channel.
    /// assert_eq!(channel.last_received(ControllerNumber::CHANNEL_VOLUME), None);
    /// ```
    #[must_use]
    pub fn last_received(&self, number: ControllerNumber) -> Option<ControlValue> {
        self.told.contains(number).then(|| {
            let value = self.controllers[usize::from(number.get())];
            // The numbers with no value are never paired, whatever `pairs` starts with.
            if !keeps_no_value(number) && self.is_pair(number.get()) {
                ControlValue::from(value.to_u7())
            } else {
                value
            }
        })
    }

    /// Whether `controller` was told here and not in `from`.
    pub(crate) fn newly_received(&self, from: &Self, controller: ControllerNumber) -> bool {
        self.told.difference(from.told).contains(controller)
    }

    /// Returns the value of `controller` as 32 bits.
    ///
    /// A MIDI 2.0 value comes back as given and a MIDI 1.0 value scaled up (M2-115 section 3). An
    /// MSB given in MIDI 1.0 returns the 14 bits of its pair. [`ControlValue::to_u7`] gives the
    /// MIDI 1.0 value. A controller with no value here (see [`ChannelSettings`]) reads 0.
    ///
    /// # Examples
    ///
    /// See the example on [`set_controller`](Self::set_controller).
    #[must_use]
    pub fn controller(&self, controller: ControllerNumber) -> ControlValue {
        if keeps_no_value(controller) {
            return ControlValue::MIN;
        }
        self.controllers[usize::from(controller.get())]
    }

    /// The position of MSB `number`, `0.0..=1.0`.
    fn position(&self, number: u8) -> Normalized {
        let value = self.controllers[usize::from(number)];
        if self.is_pair(number) {
            Normalized::clamped(f64::from(to_u14(value).get()) / f64::from(U14::MAX.get()))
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
            f64::from(to_u14(value).get())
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
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let mut channel = initial;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// let brightness = ControllerNumber::SOUND_CONTROLLER_5;
    /// assert_eq!(channel.sound_controller(brightness).unwrap().get(), 0.0);
    /// channel.set_controller(brightness, ControlValue::MAX);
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
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let mut channel = initial;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// assert_eq!(channel.reverb_send(), ControlValue::MIN);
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
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let mut channel = initial;
    /// use tutti_ump::tutti_units::Normalized;
    ///
    /// channel.set_pressure(Normalized::MAX);
    /// assert_eq!(channel.pressure(), Normalized::MAX);
    /// ```
    pub fn set_pressure(&mut self, pressure: Normalized) {
        self.write_value(ChannelValue::Pressure);
        self.pressure = pressure;
    }

    /// Records the Pitch Bend, from -1 (fully down) to 1 (fully up).
    ///
    /// # Examples
    ///
    /// With a range of two semitones, halfway up is one semitone:
    ///
    /// ```
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let mut channel = initial;
    /// use tutti_ump::tutti_units::Bipolar;
    ///
    /// channel.set_pitch_bend(Bipolar::new(0.5).unwrap());
    /// assert_eq!(channel.pitch(), Semitones::new(1.0));
    /// ```
    pub fn set_pitch_bend(&mut self, position: Bipolar) {
        self.write_value(ChannelValue::PitchBend);
        self.pitch_bend = position;
    }

    /// Applies a standard setting and says what changed.
    ///
    /// It keeps Pitch Bend Sensitivity (RPN 0, how far Pitch Bend reaches), Channel Fine and Coarse
    /// Tuning (1 and 2) and Modulation Depth Range (5). Returns `None` for any other setting, or if
    /// the data is refused. A Pitch Bend Sensitivity with 100 cents or more is refused.
    ///
    /// Tuning Program and Bank Select depend on what you have stored, so set those yourself with
    /// [`set_tuning_program`](Self::set_tuning_program) and
    /// [`set_tuning_bank`](Self::set_tuning_bank).
    ///
    /// # Examples
    ///
    /// Widening Pitch Bend to 12 semitones:
    ///
    /// ```
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let mut channel = initial;
    /// use tutti_midi_receiver::Changed;
    /// use tutti_midi_receiver::midi1::parameter_number::{DataEntry, Rpn};
    ///
    /// let twelve = DataEntry::new(U7::new(12).unwrap(), U7::MIN);
    /// assert_eq!(channel.set_registered(Rpn::PITCH_BEND_SENSITIVITY, twelve), Some(Changed::Pitch));
    /// assert_eq!(channel.pitch_bend_sensitivity(), Semitones::new(12.0));
    /// assert_eq!(channel.set_registered(Rpn::TUNING_BANK_SELECT, twelve), None);
    /// ```
    pub fn set_registered(&mut self, rpn: Rpn, data: DataEntry) -> Option<Changed> {
        let value = match rpn {
            Rpn::PITCH_BEND_SENSITIVITY => Some(ChannelValue::PitchBendSensitivity),
            Rpn::CHANNEL_FINE_TUNING => Some(ChannelValue::FineTuning),
            Rpn::CHANNEL_COARSE_TUNING => Some(ChannelValue::CoarseTuning),
            Rpn::MODULATION_DEPTH_RANGE => Some(ChannelValue::ModulationDepthRange),
            _ => None,
        };
        if let Some(value) = value {
            self.write_value(value);
        }
        match rpn {
            // Cents of 100 or more are no cents: the entry is refused.
            Rpn::PITCH_BEND_SENSITIVITY => {
                self.pitch_bend_sensitivity = PitchBendSensitivity::try_from(data).ok()?.range();
            }
            Rpn::CHANNEL_FINE_TUNING => self.fine = channel_tuning::fine_from_data_entry(data),
            Rpn::CHANNEL_COARSE_TUNING => {
                self.coarse = channel_tuning::coarse_from_data_entry(data)
            }
            Rpn::MODULATION_DEPTH_RANGE => {
                self.modulation_depth_range = modulation_depth_range::from_data_entry(data);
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
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let mut channel = initial;
    /// use tutti_midi_receiver::midi1::parameter_number::Nrpn;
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
            if let Some(generator) = Generator::new(nrpn.index().get()) {
                self.written.insert(ChannelItem::Generator(generator));
            }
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
    /// A relative message moves a setting up or down (M2-104 section 7.4.8). It stops at the ends
    /// of the range. Returns `None` for a parameter that is not kept. Nothing is stored.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let mut channel = initial;
    /// use tutti_midi_receiver::midi1::parameter_number::Nrpn;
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

    /// Returns how far SoundFont's NRPNs have moved `generator` from the instrument's own value
    /// (SoundFont 2.04 section 9.6), `-8192..=8191`, and 0 where none has.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_receiver::{ChannelSettings, Generator};
    /// # let mut channel = ChannelSettings::DEFAULT;
    /// use tutti_midi_receiver::midi1::U7;
    /// use tutti_midi_receiver::midi1::parameter_number::Nrpn;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// let generator = Generator::new(8).unwrap();
    /// assert_eq!(channel.generator_offset(generator), 0);
    /// let number = Nrpn::new(U7::new(120).unwrap(), U7::new(8).unwrap());
    /// channel.set_assignable(number, ControlValue::MAX);
    /// assert_eq!(channel.generator_offset(generator), 8191);
    /// ```
    #[must_use]
    pub fn generator_offset(&self, generator: Generator) -> i16 {
        soundfont_nrpn::offset(self.generators[usize::from(generator.get())])
    }

    /// Records which tuning program the channel uses (RPN 3).
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let mut channel = initial;
    /// channel.set_tuning_program(U7::new(3).unwrap());
    /// channel.set_tuning_bank(U7::new(1).unwrap());
    /// assert_eq!((channel.tuning_program().get(), channel.tuning_bank().get()), (3, 1));
    /// ```
    pub fn set_tuning_program(&mut self, program: U7) {
        self.write_value(ChannelValue::TuningProgram);
        self.tuning_program = program;
    }

    /// Records which tuning bank the channel uses (RPN 4).
    ///
    /// # Examples
    ///
    /// See the example on [`set_tuning_program`](Self::set_tuning_program).
    pub fn set_tuning_bank(&mut self, bank: U7) {
        self.write_value(ChannelValue::TuningBank);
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
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let mut channel = initial;
    /// use tutti_midi_receiver::midi1::parameter_number::Rpn;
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
                let range = PitchBendSensitivity::nearest(self.pitch_bend_sensitivity);
                Some(range.to_data_entry())
            }
            Rpn::CHANNEL_FINE_TUNING => Some(channel_tuning::fine_to_data_entry(self.fine)),
            Rpn::CHANNEL_COARSE_TUNING => Some(channel_tuning::coarse_to_data_entry(self.coarse)),
            Rpn::TUNING_PROGRAM_SELECT => Some(DataEntry::new(self.tuning_program, U7::MIN)),
            Rpn::TUNING_BANK_SELECT => Some(DataEntry::new(self.tuning_bank, U7::MIN)),
            Rpn::MODULATION_DEPTH_RANGE => Some(modulation_depth_range::to_data_entry(
                self.modulation_depth_range,
            )),
            Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND => Some(DataEntry::from(sensitivity_data(
                self.per_note_pitch_bend_sensitivity,
            ))),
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
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let mut channel = initial;
    /// use tutti_midi_receiver::midi1::parameter_number::Rpn;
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
    /// [`set_controller`](Self::set_controller) ignores them. A MIDI 1.0 input asks here, for the
    /// setting it has selected. Nothing is stored.
    ///
    /// # Examples
    ///
    /// the Pitch Bend Sensitivity steps by one cent:
    ///
    /// ```
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let mut channel = initial;
    /// use tutti_midi_receiver::midi1::parameter_number::{DataStep, Rpn};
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
    /// [`ChannelSettings`].
    ///
    /// Everything else stays. That is what RP-015 says not to reset, and what it does not name,
    /// where it allows documented behaviour. The tunings and settings stay too. What the pedals do
    /// to notes is the note receiver's job.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let mut channel = initial;
    /// use tutti_ump::midi2::ControlValue;
    /// use tutti_ump::tutti_units::Normalized;
    ///
    /// channel.set_controller(ControllerNumber::MODULATION_WHEEL, ControlValue::MAX);
    /// channel.set_controller(ControllerNumber::CHANNEL_VOLUME, ControlValue::MIN);
    /// channel.reset_all_controllers();
    /// assert_eq!(channel.modulation(), Normalized::MIN);
    /// // Volume is not reset.
    /// assert_eq!(channel.volume(), Normalized::MIN);
    /// ```
    pub fn reset_all_controllers(&mut self) {
        for state in ResetState::RESET_ALL_CONTROLLERS {
            match state.reset_value() {
                Some(StateValue::Controller { controller, value }) => {
                    self.set_controller_midi1(controller, value);
                }
                Some(StateValue::ChannelPressure(value)) => {
                    self.set_pressure(Normalized::round_from(ControlValue::from(value)));
                }
                Some(StateValue::PitchBend(value)) => {
                    self.set_pitch_bend(Bipolar::round_from(BendValue::from(value)));
                }
                None => {}
            }
        }
    }

    /// The controllers a Reset All Controllers of `value` under `lists` names: RP-015's and
    /// the lists', whatever it makes of each.
    pub(crate) fn reset_names(
        lists: &ResetLists,
        value: ControlValue,
    ) -> impl Iterator<Item = ControllerNumber> {
        (0..=127)
            .filter_map(ControllerNumber::new)
            .filter(move |&controller| {
                let rp_015 = ResetState::RESET_ALL_CONTROLLERS.iter().any(|state| {
                matches!(state.reset_value(), Some(StateValue::Controller { controller: named, .. })
                    if named == controller)
            });
                rp_015 || matches!(lists.controller(controller, value), Rule::Listed(_))
            })
    }

    /// Resets what a Reset All Controllers message of `value` resets of these settings, on a
    /// channel with `lists` that started as `start`: RP-015's controls, as
    /// [`reset_all_controllers`](Self::reset_all_controllers), and what the lists say.
    ///
    /// A receiver does this itself. It is for a layer that keeps a controller's value apart from
    /// the channel's settings.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_receiver::{ChannelSettings, ResetLists};
    /// use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// let start = ChannelSettings::DEFAULT;
    /// let mut channel = start;
    /// channel.set_controller(ControllerNumber::MODULATION_WHEEL, ControlValue::MAX);
    /// channel.reset_by(&ResetLists::NONE, ControlValue::MIN, &start);
    /// assert_eq!(channel.controller(ControllerNumber::MODULATION_WHEEL), ControlValue::MIN);
    /// ```
    pub fn reset_by(&mut self, lists: &ResetLists, value: ControlValue, start: &Self) {
        let before = *self;
        self.reset_all_controllers();
        for data in (0..=127)
            .filter_map(ControllerNumber::new)
            .filter_map(DataController::new)
        {
            let controller = data.get();
            let Rule::Listed(reset) = lists.controller(controller, value) else {
                continue;
            };
            match reset {
                Reset::To(value) => self.set_controller_midi1(controller, value.to_u7()),
                // An LSB is kept or returned with its MSB.
                Reset::Keep | Reset::Start if data.paired_msb().is_some() => {}
                Reset::Keep => self.copy_controller(&before, controller),
                Reset::Start => self.copy_controller(start, controller),
            }
        }
        for kind in SettingKind::ALL {
            match lists.setting(kind, value) {
                SettingRule::Set(setting) => self.set_to(setting),
                SettingRule::Keep => self.copy_item(&before, kind.item()),
                SettingRule::Rp015 => {}
            }
        }
    }

    /// Gives every controller and channel value `list` names what it says, as a Reset All
    /// Controllers it resets on would, and nothing else: its parameters, which these settings
    /// do not hold, and what it says of the unlisted are left alone.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    /// use tutti_midi_receiver::{ChannelSettings, Reset, ResetList, ResetValues, Unlisted};
    /// use tutti_midi_receiver::midi1::U7;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// static LIST: ResetList = ResetList {
    ///     controllers: &[(ControllerNumber::EXPRESSION, Reset::To(ControlValue::MAX))],
    ///     parameters: &[],
    ///     settings: &[],
    ///     unlisted: Unlisted::Start,
    ///     values: ResetValues::Max,
    /// };
    /// let start = ChannelSettings::DEFAULT;
    /// let mut channel = start;
    /// channel.set_controller(ControllerNumber::EXPRESSION, ControlValue::MIN);
    /// channel.set_controller(ControllerNumber::PAN, ControlValue::MIN);
    /// channel.set_named(&LIST, &start);
    /// // A controller of a pair takes the 7 bits of its MIDI 1.0 message.
    /// assert_eq!(channel.controller(ControllerNumber::EXPRESSION).to_u7(), U7::MAX);
    /// assert_eq!(channel.controller(ControllerNumber::PAN), ControlValue::MIN);
    /// ```
    pub fn set_named(&mut self, list: &ResetList, start: &Self) {
        for &(controller, reset) in list.controllers {
            match reset {
                Reset::To(value) => self.set_controller_midi1(controller, value.to_u7()),
                Reset::Start => self.copy_controller(start, controller),
                Reset::Keep => {}
            }
        }
        for &setting in list.settings {
            self.set_to(setting);
        }
    }

    fn set_to(&mut self, setting: ResetSetting) {
        match setting {
            ResetSetting::ChannelPressure(value) => {
                self.set_pressure(Normalized::round_from(value));
            }
            ResetSetting::PitchBend(value) => self.set_pitch_bend(Bipolar::round_from(value)),
            // A Data Entry that is no range is refused, as from the wire.
            ResetSetting::PitchBendSensitivity(data) => {
                self.set_registered(Rpn::PITCH_BEND_SENSITIVITY, data);
            }
            ResetSetting::FineTuning(data) => {
                self.set_registered(Rpn::CHANNEL_FINE_TUNING, data);
            }
            ResetSetting::CoarseTuning(data) => {
                self.set_registered(Rpn::CHANNEL_COARSE_TUNING, data);
            }
        }
    }

    /// Returns the MSB value that [`chase`](Self::chase) writes before the LSB of `controller`.
    ///
    /// It is the top 7 bits of the value, scaled back to 32 bits. Returns `None` when `chase`
    /// writes no pair there: `controller` is no MSB (0 to 31), was last given as a 32-bit value, or
    /// equals `fresh`'s.
    ///
    /// Another receiver reads any value with those top 7 bits the same once the LSB follows. So if
    /// you keep more of the MSB message than that, you can write yours instead.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let mut channel = initial;
    /// use tutti_ump::midi2::ControlValue;
    ///
    /// let volume = ControllerNumber::CHANNEL_VOLUME;
    /// let fresh = initial;
    /// assert_eq!(channel.chased_msb(&fresh, volume), None);
    /// channel.set_controller_midi1(volume, U7::new(90).unwrap());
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
    /// song. `fresh` is what the receiver's channel starts with, and one equal to it writes
    /// nothing.
    ///
    /// It writes, in this order:
    ///
    /// - the Program Change,
    /// - RPN 0 to 5 and 7 as MIDI 2.0 Registered Controllers,
    /// - each SoundFont parameter of bank 120,
    /// - each controller as one Control Change with its 32 bits, or for a MIDI 1.0 pair its MSB and
    ///   then its LSB,
    /// - Pitch Bend, Channel Pressure and last the pedals, CC 64 to 69.
    ///
    /// Controllers that are events (Portamento Control, the velocity prefix, Data Increment and
    /// Decrement) are left out, since sending them again would act again. There are at most
    /// [`CHASE_MESSAGES`](Self::CHASE_MESSAGES).
    ///
    /// A number told here and not in `fresh` differs, at the same value too, and is written; one
    /// both were told is written only if the values differ. There is one difference a chase
    /// cannot close: no message makes a number untold, so where `fresh` was told a number that
    /// was not told here, it is written only if the values differ, and the two stay apart in
    /// [`last_received`](Self::last_received) and in equality. The numbers with no value of their own
    /// and the events are never written.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let mut channel = initial;
    /// use tutti_ump::midi2::{ChannelVoice, ControlValue};
    ///
    /// let fresh = initial;
    /// let volume = ControllerNumber::CHANNEL_VOLUME;
    /// channel.set_controller(volume, ControlValue::MAX);
    ///
    /// let mut sent = Vec::new();
    /// channel.chase(&fresh, |message| sent.push(message));
    /// assert_eq!(sent, [ChannelVoice::control_change(volume, ControlValue::MAX)]);
    /// ```
    pub fn chase(&self, fresh: &Self, emit: impl FnMut(ChannelVoice)) {
        let mut items = ItemSet::EMPTY;
        self.differences(fresh, &mut items);
        self.emit(items, 0..=LAST_RANK, emit);
    }

    /// Writes the messages of those of `items` whose rank is in `ranks`, in rank order.
    pub(crate) fn emit(
        &self,
        items: ItemSet,
        ranks: core::ops::RangeInclusive<u8>,
        mut emit: impl FnMut(ChannelVoice),
    ) {
        for now in ranks {
            for item in items.iter().filter(|&item| item.rank() == now) {
                for message in self.messages_of(items, item).into_iter().flatten() {
                    emit(message);
                }
            }
        }
    }

    /// Returns the messages [`emit`](Self::emit) writes where it comes to `item` of `items`: two
    /// for a controller's MSB and the LSB that goes with it, none for that LSB.
    pub(crate) fn messages_of(
        &self,
        items: ItemSet,
        item: ChannelItem,
    ) -> [Option<ChannelVoice>; 2] {
        let ChannelItem::Controller(controller) = item else {
            return [self.message(item), None];
        };
        let number = controller.get().get();
        if let Some(lsb) = controller.get().lsb().and_then(DataController::new) {
            let lsb = ChannelItem::Controller(lsb);
            if self.is_pair(number) {
                // The LSB goes even when zero: an MSB alone is read as a scaled 7-bit value.
                [self.message(item), self.message(lsb)]
            } else if items.contains(lsb) {
                // An LSB after the word would make a pair of it.
                [self.message(lsb), self.message(item)]
            } else {
                [self.message(item), None]
            }
        } else if controller
            .paired_msb()
            .is_none_or(|msb| !items.contains(ChannelItem::Controller(msb)))
        {
            [self.message(item), None]
        } else {
            [None, None]
        }
    }

    /// Adds to `items` those that differ from `from`'s. A new field does not compile until it is
    /// compared here.
    pub(crate) fn differences(&self, from: &Self, items: &mut ItemSet) {
        self.differences_of(from, ChannelItem::all(), items);
    }

    /// Whether nothing was written to `self` or `other` since the start.
    pub(crate) fn unwritten_with(&self, other: &Self) -> bool {
        self.written == ItemSet::EMPTY
            && other.written == ItemSet::EMPTY
            && !self.moved_controllers
            && !other.moved_controllers
    }

    /// Whether so much was told that comparing every item costs less than gathering them.
    pub(crate) fn mostly_written_with(&self, other: &Self) -> bool {
        self.told.len() + other.told.len() > 64
    }

    /// The controllers and generators a write may have moved from a start, those of `self`
    /// and of `other`, some of them twice.
    pub(crate) fn written_with<'a>(
        &'a self,
        other: &'a Self,
    ) -> impl Iterator<Item = ChannelItem> + 'a {
        let told = self.told.union(other.told);
        // An LSB is compared with its MSB.
        let told = told.iter().filter_map(DataController::new);
        let written = self.written.iter().chain(other.written.iter());
        written.chain(told.map(ChannelItem::Controller))
    }

    /// Marks each item whose value `start` does not give it, for settings taken whole from
    /// another start.
    pub(crate) fn write_differences(&mut self, start: &Self) {
        let mut items = ItemSet::EMPTY;
        self.differences(start, &mut items);
        self.written |= items;
    }

    /// Puts Channel Coarse Tuning back to 0, as if it had never been written.
    pub(crate) fn clear_coarse_tuning(&mut self) {
        self.coarse = Semitones::new(0.0);
        self.written
            .remove(ChannelItem::Value(ChannelValue::CoarseTuning));
    }

    fn write_value(&mut self, value: ChannelValue) {
        self.written.insert(ChannelItem::Value(value));
    }

    /// A controller, with the MSB of an LSB, and Local Control where the number is that.
    fn write_controller(&mut self, number: u8) {
        if number == ControllerNumber::LOCAL_CONTROL.get() {
            self.write_value(ChannelValue::LocalControl);
        }
        let pair = if (LSB_OFFSET..2 * LSB_OFFSET).contains(&number) {
            [Some(number), Some(number - LSB_OFFSET)]
        } else if number < LSB_OFFSET {
            [Some(number), Some(number + LSB_OFFSET)]
        } else {
            [Some(number), None]
        };
        for number in pair.into_iter().flatten() {
            if let Some(data) = ControllerNumber::new(number).and_then(DataController::new) {
                self.written.insert(ChannelItem::Controller(data));
            }
        }
    }

    /// [`differences`](Self::differences) among the controllers and generators of `of`, and
    /// every channel value.
    pub(crate) fn differences_of(
        &self,
        from: &Self,
        of: impl Iterator<Item = ChannelItem>,
        items: &mut ItemSet,
    ) {
        let Self {
            controllers,
            pairs: _,
            pressure,
            modulation_depth_range,
            pitch_bend,
            pitch_bend_sensitivity,
            coarse,
            fine,
            generators,
            tuning_bank,
            tuning_program,
            program,
            per_note_pitch_bend_sensitivity,
            told,
            bank_named: _,
            local_control,
            written: _,
            moved_controllers: _,
        } = self;
        let channel_values = [
            (ChannelValue::Program, *program != from.program),
            (ChannelValue::Pressure, *pressure != from.pressure),
            (ChannelValue::PitchBend, *pitch_bend != from.pitch_bend),
            (
                ChannelValue::PitchBendSensitivity,
                *pitch_bend_sensitivity != from.pitch_bend_sensitivity,
            ),
            (ChannelValue::FineTuning, *fine != from.fine),
            (ChannelValue::CoarseTuning, *coarse != from.coarse),
            (
                ChannelValue::TuningProgram,
                *tuning_program != from.tuning_program,
            ),
            (ChannelValue::TuningBank, *tuning_bank != from.tuning_bank),
            (
                ChannelValue::ModulationDepthRange,
                *modulation_depth_range != from.modulation_depth_range,
            ),
            (
                ChannelValue::LocalControl,
                *local_control != from.local_control,
            ),
            (
                ChannelValue::PerNotePitchBendSensitivity,
                *per_note_pitch_bend_sensitivity != from.per_note_pitch_bend_sensitivity,
            ),
        ];
        for (channel_value, differs) in channel_values {
            if differs {
                items.insert(ChannelItem::Value(channel_value));
            }
        }
        for item in of {
            match item {
                ChannelItem::Value(_) => {}
                ChannelItem::Generator(generator) => {
                    let index = usize::from(generator.get());
                    if generators[index] != from.generators[index] {
                        items.insert(item);
                    }
                }
                ChannelItem::Controller(controller) => {
                    // An LSB is compared with its MSB.
                    if controller.paired_msb().is_some() {
                        continue;
                    }
                    let number = controller.get().get();
                    let at = usize::from(number);
                    // A number told here and not there differs, at the same value too; one told
                    // there alone does not by that, since no message makes it untold.
                    let newly = told.difference(from.told);
                    let mut differs =
                        controllers[at] != from.controllers[at] || newly.contains(controller.get());
                    if let Some(lsb) = controller.get().lsb().and_then(DataController::new) {
                        let low = usize::from(lsb.get().get());
                        let low_differs =
                            controllers[low] != from.controllers[low] || newly.contains(lsb.get());
                        let pair = self.is_pair(number);
                        differs |= low_differs || pair != from.is_pair(number);
                        if low_differs || (pair && differs) {
                            items.insert(ChannelItem::Controller(lsb));
                        }
                    }
                    if differs {
                        items.insert(item);
                    }
                }
            }
        }
    }

    /// Gives `item` the value `from` has. A controller of a pair takes its other half with it.
    /// The mode is not kept here.
    pub(crate) fn copy_item(&mut self, from: &Self, item: ChannelItem) {
        self.written.insert(item);
        match item {
            ChannelItem::Value(channel_value) => match channel_value {
                ChannelValue::Program => self.program = from.program,
                ChannelValue::Pressure => self.pressure = from.pressure,
                ChannelValue::PitchBend => self.pitch_bend = from.pitch_bend,
                ChannelValue::PitchBendSensitivity => {
                    self.pitch_bend_sensitivity = from.pitch_bend_sensitivity
                }
                ChannelValue::FineTuning => self.fine = from.fine,
                ChannelValue::CoarseTuning => self.coarse = from.coarse,
                ChannelValue::TuningProgram => self.tuning_program = from.tuning_program,
                ChannelValue::TuningBank => self.tuning_bank = from.tuning_bank,
                ChannelValue::ModulationDepthRange => {
                    self.modulation_depth_range = from.modulation_depth_range
                }
                ChannelValue::LocalControl => self.local_control = from.local_control,
                ChannelValue::PerNotePitchBendSensitivity => {
                    self.per_note_pitch_bend_sensitivity = from.per_note_pitch_bend_sensitivity
                }
                ChannelValue::Omni | ChannelValue::Mono | ChannelValue::PortamentoSource => {}
            },
            ChannelItem::Controller(controller) => self.copy_controller(from, controller.get()),
            ChannelItem::Generator(generator) => {
                let index = usize::from(generator.get());
                self.generators[index] = from.generators[index];
            }
        }
    }

    /// The message that sets `item` to its value here, or `None` where no message says it: no
    /// program chosen, or a value the mode keeps.
    pub(crate) fn message(&self, item: ChannelItem) -> Option<ChannelVoice> {
        let registered = |controller: Rpn| {
            let value = ControlValue::from(self.registered_data(controller)?);
            Some(ChannelVoice::RegisteredController { controller, value })
        };
        match item {
            ChannelItem::Value(channel_value) => match channel_value {
                ChannelValue::Program => self.program.map(|program| ChannelVoice::ProgramChange {
                    program: program.number,
                    bank: program.bank,
                }),
                ChannelValue::Pressure => Some(ChannelVoice::ChannelPressure(
                    ControlValue::round_from(self.pressure),
                )),
                ChannelValue::PitchBend => Some(ChannelVoice::PitchBend(BendValue::round_from(
                    self.pitch_bend,
                ))),
                ChannelValue::PitchBendSensitivity => registered(Rpn::PITCH_BEND_SENSITIVITY),
                ChannelValue::FineTuning => registered(Rpn::CHANNEL_FINE_TUNING),
                ChannelValue::CoarseTuning => registered(Rpn::CHANNEL_COARSE_TUNING),
                ChannelValue::TuningProgram => registered(Rpn::TUNING_PROGRAM_SELECT),
                ChannelValue::TuningBank => registered(Rpn::TUNING_BANK_SELECT),
                ChannelValue::ModulationDepthRange => registered(Rpn::MODULATION_DEPTH_RANGE),
                ChannelValue::LocalControl => Some(ChannelVoice::control_change(
                    ControllerNumber::LOCAL_CONTROL,
                    if self.local_control {
                        ControlValue::MAX
                    } else {
                        ControlValue::MIN
                    },
                )),
                ChannelValue::PerNotePitchBendSensitivity => {
                    Some(ChannelVoice::RegisteredController {
                        controller: Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND,
                        value: sensitivity_data(self.per_note_pitch_bend_sensitivity),
                    })
                }
                ChannelValue::Omni | ChannelValue::Mono | ChannelValue::PortamentoSource => None,
            },
            ChannelItem::Controller(controller) => {
                let number = controller.get().get();
                let mut value = self.controller(controller.get());
                if controller.get().lsb().is_some() && self.is_pair(number) {
                    value = ControlValue::from(value.to_u7());
                }
                Some(ChannelVoice::control_change(controller.get(), value))
            }
            ChannelItem::Generator(generator) => {
                let value = self.generators[usize::from(generator.get())];
                U7::new(generator.get()).map(|index| ChannelVoice::AssignableController {
                    controller: Nrpn::new(soundfont_nrpn::BANK, index),
                    value,
                })
            }
        }
    }

    /// Moves `item` by `delta` steps of its 32-bit data, stopping at the ends. Returns `false` for
    /// an item no message moves by a step.
    pub(crate) fn step(&mut self, item: ChannelItem, delta: i32) -> bool {
        self.written.insert(item);
        match item {
            ChannelItem::Value(channel_value) => {
                let rpn = match channel_value {
                    ChannelValue::PitchBendSensitivity => Rpn::PITCH_BEND_SENSITIVITY,
                    ChannelValue::FineTuning => Rpn::CHANNEL_FINE_TUNING,
                    ChannelValue::CoarseTuning => Rpn::CHANNEL_COARSE_TUNING,
                    ChannelValue::TuningProgram => Rpn::TUNING_PROGRAM_SELECT,
                    ChannelValue::TuningBank => Rpn::TUNING_BANK_SELECT,
                    ChannelValue::ModulationDepthRange => Rpn::MODULATION_DEPTH_RANGE,
                    ChannelValue::PerNotePitchBendSensitivity => {
                        let word = sensitivity_data(self.per_note_pitch_bend_sensitivity);
                        self.per_note_pitch_bend_sensitivity =
                            sensitivity_range(word.saturating_add_signed(delta));
                        return true;
                    }
                    ChannelValue::Program
                    | ChannelValue::Pressure
                    | ChannelValue::PitchBend
                    | ChannelValue::Omni
                    | ChannelValue::Mono
                    | ChannelValue::PortamentoSource
                    | ChannelValue::LocalControl => return false,
                };
                let Some(value) = self.relative_value(rpn, delta) else {
                    return false;
                };
                let data = DataEntry::from(value);
                match rpn {
                    Rpn::TUNING_PROGRAM_SELECT => self.tuning_program = data.msb(),
                    Rpn::TUNING_BANK_SELECT => self.tuning_bank = data.msb(),
                    _ => return self.set_registered(rpn, data).is_some(),
                }
                true
            }
            ChannelItem::Generator(generator) => {
                let at = &mut self.generators[usize::from(generator.get())];
                *at = at.saturating_add_signed(delta);
                true
            }
            ChannelItem::Controller(_) => false,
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
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let mut channel = initial;
    /// use tutti_ump::midi2::ControlValue;
    /// use tutti_ump::tutti_units::Normalized;
    ///
    /// channel.set_controller(ControllerNumber::MODULATION_WHEEL, ControlValue::MAX);
    /// assert_eq!(channel.modulation(), Normalized::MAX);
    /// ```
    #[must_use]
    pub fn modulation(&self) -> Normalized {
        self.position(MOD_WHEEL)
    }

    /// Returns how much a full modulation wheel does: the Modulation Depth Range (RPN 5).
    #[must_use]
    pub fn modulation_depth_range(&self) -> Cents {
        self.modulation_depth_range
    }

    /// Returns Channel Volume's position, `0.0..=1.0` (CC 7 and 39).
    ///
    /// The instrument turns it into loudness. See [`ChannelSettings`] for an example.
    #[must_use]
    pub fn volume(&self) -> Normalized {
        self.position(VOLUME)
    }

    /// Returns Expression's position, `0.0..=1.0` (CC 11 and 43).
    #[must_use]
    pub fn expression(&self) -> Normalized {
        self.position(EXPRESSION)
    }

    /// Returns channel pressure as the value of its message, for a target that takes it on the
    /// wire: a MIDI 1.0 one has its 7 bits from [`to_u7`](ControlValue::to_u7).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_receiver::ChannelSettings;
    /// use tutti_midi_receiver::midi1::U7;
    /// use tutti_ump::midi2::ControlValue;
    /// use tutti_ump::tutti_units::Normalized;
    ///
    /// let mut channel = ChannelSettings::DEFAULT;
    /// channel.set_pressure(Normalized::MAX);
    /// assert_eq!(channel.pressure_value(), ControlValue::MAX);
    /// assert_eq!(channel.pressure_value().to_u7(), U7::MAX);
    /// ```
    #[must_use]
    pub fn pressure_value(&self) -> ControlValue {
        ControlValue::round_from(self.pressure)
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
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let mut channel = initial;
    /// assert_eq!(channel.pan_steps(), 8192.0);
    /// ```
    #[must_use]
    pub fn pan_steps(&self) -> f64 {
        self.steps(PAN)
    }

    /// Returns the Pitch Bend as the value of its message, for a target that takes it on the
    /// wire: a MIDI 1.0 one has its 14 bits from [`to_u14`](BendValue::to_u14).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_receiver::ChannelSettings;
    /// use tutti_ump::midi2::BendValue;
    ///
    /// assert_eq!(ChannelSettings::DEFAULT.pitch_bend_value(), BendValue::CENTER);
    /// assert_eq!(ChannelSettings::DEFAULT.pitch_bend_value().to_u14().get(), 8192);
    /// ```
    #[must_use]
    pub fn pitch_bend_value(&self) -> BendValue {
        BendValue::round_from(self.pitch_bend)
    }

    /// Returns the Pitch Bend, `-1..=1`.
    ///
    /// A 14-bit Pitch Bend is its [`BendValue`]'s [`to_u14`](BendValue::to_u14). See
    /// [`set_pitch_bend`](Self::set_pitch_bend).
    #[must_use]
    pub fn pitch_bend(&self) -> Bipolar {
        self.pitch_bend
    }

    /// Returns how far Pitch Bend reaches either way: the Pitch Bend Sensitivity (RPN 0).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_receiver::ChannelSettings;
    /// use tutti_units::Semitones;
    ///
    /// // 2 semitones by default, and readable in a `const`.
    /// const RANGE: Semitones = ChannelSettings::DEFAULT.pitch_bend_sensitivity();
    /// assert_eq!(RANGE, Semitones::new(2.0));
    /// ```
    #[must_use]
    pub const fn pitch_bend_sensitivity(&self) -> Semitones {
        self.pitch_bend_sensitivity
    }

    /// Returns the channel's tuning, in semitones: fine tuning plus coarse tuning.
    ///
    /// These are RPN 00/01 and 00/02 (RP-022). M2-104 section 7.4.15 counts them among the messages
    /// that change pitch relative to what it already is.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let mut channel = initial;
    /// use tutti_midi_receiver::midi1::parameter_number::{DataEntry, Rpn};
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

    /// Returns how far the channel's pitch is moved: the Pitch Bend times its sensitivity, plus the
    /// tuning.
    ///
    /// Both are offsets on the current pitch (M2-104 section 7.4.15). See
    /// [`set_pitch_bend`](Self::set_pitch_bend).
    #[must_use]
    pub fn pitch(&self) -> Semitones {
        self.pitch_bend_sensitivity * self.pitch_bend.get() + self.channel_tuning()
    }

    /// Returns Portamento Time (CC 5 and 37) on its 14-bit scale, `0.0..=16383.0`.
    ///
    /// *Portamento* is a glide from one note to the next. A 32-bit value reaches between the steps.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver::midi1::{U7, control_change::ControllerNumber};
    /// # use tutti_ump::tutti_units::{Cents, Semitones};
    /// # let initial = ChannelSettings::DEFAULT;
    /// # let mut channel = initial;
    /// channel.set_controller_midi1(ControllerNumber::PORTAMENTO_TIME, U7::new(1).unwrap());
    /// assert_eq!(channel.portamento_time_steps(), 128.0);
    /// ```
    #[must_use]
    pub fn portamento_time_steps(&self) -> f64 {
        self.steps(PORTAMENTO_TIME)
    }
}

/// Whether `controller` has no value here: CC 0, 6, 32, 38, 98 to 101 and 120 to 127. What
/// last arrived under it is read with [`ChannelSettings::last_received`] alone.
pub(crate) const fn keeps_no_value(controller: ControllerNumber) -> bool {
    matches!(controller.get(), 0 | 6 | 32 | 38 | 98..=101 | 120..)
}

/// A channel as its items see it: the settings and the mode.
///
/// [`Receiver::items`](crate::Receiver::items) gives one. Compare two with
/// [`differences`](Self::differences), and copy, send or move one value by its
/// [`ChannelItem`].
///
/// # Examples
///
/// ```
/// use tutti_midi_receiver::{Channel, ChannelItem, ChannelSettings, ChannelValue};
/// use tutti_midi_receiver::midi1::receiver::ModeSettings;
///
/// let mode = ModeSettings { omni: false, mono: None, source: None };
/// let fresh = Channel { settings: ChannelSettings::DEFAULT, mode };
/// let bend = ChannelItem::Value(ChannelValue::PitchBendSensitivity);
///
/// let mut channel = fresh;
/// assert!(channel.step(bend, 1 << 25)); // one semitone wider
/// assert!(channel.differences(&fresh).contains(bend));
/// channel.copy_item(&fresh, bend);
/// assert_eq!(channel, fresh);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Channel {
    /// The knobs, pedals, Pitch Bend and numbered settings.
    pub settings: ChannelSettings,
    /// Omni, Mono and the key to glide from.
    pub mode: ModeSettings,
}

impl Channel {
    /// Returns the items whose value differs from `from`'s.
    ///
    /// The two halves of a MIDI 1.0 pair of controllers are both in it when either differs.
    ///
    /// See the example on [`Channel`].
    #[must_use]
    pub fn differences(&self, from: &Self) -> ItemSet {
        let Self { settings, mode } = self;
        let ModeSettings { omni, mono, source } = *mode;
        let mut items = ItemSet::EMPTY;
        settings.differences(&from.settings, &mut items);
        for (channel_value, differs) in [
            (ChannelValue::Omni, omni != from.mode.omni),
            (ChannelValue::Mono, mono != from.mode.mono),
            (ChannelValue::PortamentoSource, source != from.mode.source),
        ] {
            if differs {
                items.insert(ChannelItem::Value(channel_value));
            }
        }
        items
    }

    /// Gives `item` the value `from` has.
    ///
    /// A controller of a pair takes its other half with it.
    ///
    /// See the example on [`Channel`].
    pub fn copy_item(&mut self, from: &Self, item: ChannelItem) {
        match item {
            ChannelItem::Value(ChannelValue::Omni) => self.mode.omni = from.mode.omni,
            ChannelItem::Value(ChannelValue::Mono) => self.mode.mono = from.mode.mono,
            ChannelItem::Value(ChannelValue::PortamentoSource) => {
                self.mode.source = from.mode.source
            }
            ChannelItem::Value(_) | ChannelItem::Controller(_) | ChannelItem::Generator(_) => {
                self.settings.copy_item(&from.settings, item);
            }
        }
    }

    /// Returns the message that sets `item` to its value here.
    ///
    /// `None` means no message says it: no program is chosen, or there is no key to glide from.
    /// The mode messages belong on the Basic Channel.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_receiver::{Channel, ChannelItem, ChannelSettings, ChannelValue};
    /// use tutti_midi_receiver::midi1::receiver::ModeSettings;
    /// use tutti_ump::midi2::ChannelVoice;
    ///
    /// let mode = ModeSettings { omni: false, mono: None, source: None };
    /// let channel = Channel { settings: ChannelSettings::DEFAULT, mode };
    /// let pitch_bend = channel.message(ChannelItem::Value(ChannelValue::PitchBend));
    /// assert!(matches!(pitch_bend, Some(ChannelVoice::PitchBend(_))));
    /// assert_eq!(channel.message(ChannelItem::Value(ChannelValue::Program)), None);
    /// ```
    #[must_use]
    pub fn message(&self, item: ChannelItem) -> Option<ChannelVoice> {
        let mode = |controller, value| Some(ChannelVoice::control_change(controller, value));
        match item {
            ChannelItem::Value(ChannelValue::Omni) => {
                let controller = if self.mode.omni {
                    ControllerNumber::OMNI_MODE_ON
                } else {
                    ControllerNumber::OMNI_MODE_OFF
                };
                mode(controller, ControlValue::MIN)
            }
            ChannelItem::Value(ChannelValue::Mono) => match self.mode.mono {
                Some(channels) => mode(
                    ControllerNumber::MONO_MODE_ON,
                    ControlValue::from(U7::masked(channels.get())),
                ),
                None => mode(ControllerNumber::POLY_MODE_ON, ControlValue::MIN),
            },
            ChannelItem::Value(ChannelValue::PortamentoSource) => {
                let key = self.mode.source?;
                mode(
                    ControllerNumber::PORTAMENTO_CONTROL,
                    ControlValue::from(U7::masked(key.get())),
                )
            }
            ChannelItem::Value(_) | ChannelItem::Controller(_) | ChannelItem::Generator(_) => {
                self.settings.message(item)
            }
        }
    }

    /// Moves `item` by `delta` steps of its 32-bit data, stopping at the ends.
    ///
    /// Returns `false` for an item no message moves this way: a controller, the program, the Pitch
    /// Bend, pressure and the mode. A MIDI 2.0 Relative Controller moves a numbered setting or a
    /// SoundFont generator (M2-104 section 7.4.8).
    ///
    /// See the example on [`Channel`].
    pub fn step(&mut self, item: ChannelItem, delta: i32) -> bool {
        self.settings.step(item, delta)
    }
}

impl DataController {
    /// The MSB controller whose pair this one is the LSB of.
    pub(crate) fn paired_msb(self) -> Option<Self> {
        let number = self.get().get();
        if !(LSB_OFFSET..2 * LSB_OFFSET).contains(&number) {
            return None;
        }
        ControllerNumber::new(number - LSB_OFFSET).and_then(DataController::new)
    }
}

#[cfg(test)]
mod tests;
