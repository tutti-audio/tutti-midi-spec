//! [`ControllerNumber`]: which controller a Control Change message is for.
//!
//! It is an address, not a quantity: it picks a controller, and the value it carries is a
//! [`U7`](crate::U7) (MIDI 1.0 Detailed Specification, Control Change Messages).

use tutti_units::Unit;

/// The number of a controller: a knob, slider or pedal, from 0 to 127.
///
/// The numbers and names come from Table III "Controller Numbers" (MIDI 1.0 Detailed
/// Specification, Control Change). 120 to 127 are the Channel Mode Messages of Table IV.
///
/// [`new`](Self::new) refuses a larger number, and [`masked`](Self::masked) keeps the low bits.
/// With `serde` it is the bare number, checked again when read.
///
/// # Examples
///
/// Volume is controller 7:
///
/// ```
/// use tutti_midi1::control_change::ControllerNumber;
///
/// assert_eq!(ControllerNumber::new(7), Some(ControllerNumber::CHANNEL_VOLUME));
/// assert_eq!(ControllerNumber::new(128), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 7))]
pub struct ControllerNumber(u8);

impl ControllerNumber {
    /// Returns `set` with this number in it, as [`Set::insert`](tutti_midi_set::Set::insert)
    /// puts it, in a `const`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_set::Set;
    /// use tutti_midi1::control_change::ControllerNumber;
    ///
    /// const VOLUME: Set<ControllerNumber> = ControllerNumber::CHANNEL_VOLUME.added_to(Set::EMPTY);
    /// assert!(VOLUME.contains(ControllerNumber::CHANNEL_VOLUME));
    /// assert_eq!(VOLUME.len(), 1);
    /// ```
    #[must_use]
    pub const fn added_to(self, set: tutti_midi_set::Set<Self>) -> tutti_midi_set::Set<Self> {
        // Every `u128` is a set of the 128 numbers.
        match tutti_midi_set::Set::from_u128(set.bits() | (1 << self.0)) {
            Some(with) => with,
            None => set,
        }
    }
}

impl tutti_midi_set::Slot for ControllerNumber {
    type Bits = u128;

    const SLOTS: u128 = u128::MAX;

    fn position(self) -> u8 {
        self.get()
    }

    fn from_position(slot: u8) -> Option<Self> {
        ControllerNumber::new(slot)
    }
}

impl ControllerNumber {
    // The names are Table III's (Table IV for 120 to 127); the meaning a Table III name gives a
    // controller by default, and the one General MIDI 2 (RP-023) gives 91 and 93, are in the
    // doc. They live on the type, not as loose constants, so that `MODULATION_WHEEL` cannot be
    // handed to something expecting a channel. A controller Table III leaves "Undefined" has no
    // constant, and an app's own meaning for a number is the app's.

    /// Bank Select (most significant byte), controller 0.
    pub const BANK_SELECT: ControllerNumber = ControllerNumber(0);
    /// Modulation wheel or lever, controller 1.
    pub const MODULATION_WHEEL: ControllerNumber = ControllerNumber(1);
    /// Breath Controller, controller 2.
    pub const BREATH_CONTROLLER: ControllerNumber = ControllerNumber(2);
    /// Foot controller, controller 4.
    pub const FOOT_CONTROLLER: ControllerNumber = ControllerNumber(4);
    /// Portamento time, controller 5.
    pub const PORTAMENTO_TIME: ControllerNumber = ControllerNumber(5);
    /// Data entry MSB: the most significant byte of the value of a parameter number, controller 6.
    pub const DATA_ENTRY_MSB: ControllerNumber = ControllerNumber(6);
    /// Channel Volume (formerly Main Volume), controller 7.
    pub const CHANNEL_VOLUME: ControllerNumber = ControllerNumber(7);
    /// Balance, controller 8.
    pub const BALANCE: ControllerNumber = ControllerNumber(8);
    /// Pan, controller 10.
    pub const PAN: ControllerNumber = ControllerNumber(10);
    /// Expression Controller, controller 11.
    pub const EXPRESSION: ControllerNumber = ControllerNumber(11);
    /// Effect Control 1, controller 12.
    pub const EFFECT_CONTROL_1: ControllerNumber = ControllerNumber(12);
    /// Effect Control 2, controller 13.
    pub const EFFECT_CONTROL_2: ControllerNumber = ControllerNumber(13);
    /// General Purpose Controller 1, controller 16.
    pub const GENERAL_PURPOSE_CONTROLLER_1: ControllerNumber = ControllerNumber(16);
    /// General Purpose Controller 2, controller 17.
    pub const GENERAL_PURPOSE_CONTROLLER_2: ControllerNumber = ControllerNumber(17);
    /// General Purpose Controller 3, controller 18.
    pub const GENERAL_PURPOSE_CONTROLLER_3: ControllerNumber = ControllerNumber(18);
    /// General Purpose Controller 4, controller 19.
    pub const GENERAL_PURPOSE_CONTROLLER_4: ControllerNumber = ControllerNumber(19);
    /// LSB for values 0-31 of Bank Select: the least significant byte of a bank (the most
    /// significant is [`BANK_SELECT`](Self::BANK_SELECT)), controller 32.
    pub const BANK_SELECT_LSB: ControllerNumber = ControllerNumber(32);
    /// LSB for values 0-31 of Data entry: the least significant byte of the value of a parameter
    /// number (the most significant is [`DATA_ENTRY_MSB`](Self::DATA_ENTRY_MSB)), controller 38.
    pub const DATA_ENTRY_LSB: ControllerNumber = ControllerNumber(38);
    /// Damper pedal (sustain), controller 64.
    pub const DAMPER_PEDAL: ControllerNumber = ControllerNumber(64);
    /// Portamento On/Off, controller 65.
    pub const PORTAMENTO_ON_OFF: ControllerNumber = ControllerNumber(65);
    /// Sostenuto, controller 66.
    pub const SOSTENUTO: ControllerNumber = ControllerNumber(66);
    /// Soft pedal, controller 67.
    pub const SOFT_PEDAL: ControllerNumber = ControllerNumber(67);
    /// Legato Footswitch, controller 68.
    pub const LEGATO_FOOTSWITCH: ControllerNumber = ControllerNumber(68);
    /// Hold 2, controller 69.
    pub const HOLD_2: ControllerNumber = ControllerNumber(69);
    /// Sound Controller 1 (default: Sound Variation), controller 70.
    pub const SOUND_CONTROLLER_1: ControllerNumber = ControllerNumber(70);
    /// Sound Controller 2 (default: Timbre/Harmonic Intensity), controller 71.
    pub const SOUND_CONTROLLER_2: ControllerNumber = ControllerNumber(71);
    /// Sound Controller 3 (default: Release Time), controller 72.
    pub const SOUND_CONTROLLER_3: ControllerNumber = ControllerNumber(72);
    /// Sound Controller 4 (default: Attack Time), controller 73.
    pub const SOUND_CONTROLLER_4: ControllerNumber = ControllerNumber(73);
    /// Sound Controller 5 (default: Brightness). MPE uses it for the slide dimension of a note,
    /// controller 74.
    pub const SOUND_CONTROLLER_5: ControllerNumber = ControllerNumber(74);
    /// Sound Controller 6 (no default), controller 75.
    pub const SOUND_CONTROLLER_6: ControllerNumber = ControllerNumber(75);
    /// Sound Controller 7 (no default), controller 76.
    pub const SOUND_CONTROLLER_7: ControllerNumber = ControllerNumber(76);
    /// Sound Controller 8 (no default), controller 77.
    pub const SOUND_CONTROLLER_8: ControllerNumber = ControllerNumber(77);
    /// Sound Controller 9 (no default), controller 78.
    pub const SOUND_CONTROLLER_9: ControllerNumber = ControllerNumber(78);
    /// Sound Controller 10 (no default), controller 79.
    pub const SOUND_CONTROLLER_10: ControllerNumber = ControllerNumber(79);
    /// General Purpose Controller 5, controller 80.
    pub const GENERAL_PURPOSE_CONTROLLER_5: ControllerNumber = ControllerNumber(80);
    /// General Purpose Controller 6, controller 81.
    pub const GENERAL_PURPOSE_CONTROLLER_6: ControllerNumber = ControllerNumber(81);
    /// General Purpose Controller 7, controller 82.
    pub const GENERAL_PURPOSE_CONTROLLER_7: ControllerNumber = ControllerNumber(82);
    /// General Purpose Controller 8, controller 83.
    pub const GENERAL_PURPOSE_CONTROLLER_8: ControllerNumber = ControllerNumber(83);
    /// Portamento Control: the source key of the next note's glide, controller 84.
    pub const PORTAMENTO_CONTROL: ControllerNumber = ControllerNumber(84);
    /// High Resolution Velocity Prefix (CA-031, not in Table III): the low 7 bits of the velocity
    /// of the next Note On or Note Off, controller 88.
    pub const HIGH_RESOLUTION_VELOCITY_PREFIX: ControllerNumber = ControllerNumber(88);
    /// Effects 1 Depth (once External Effects Depth; the Reverb Send Level by default, RP-023),
    /// controller 91.
    pub const EFFECTS_1_DEPTH: ControllerNumber = ControllerNumber(91);
    /// Effects 2 Depth (once Tremolo Depth), controller 92.
    pub const EFFECTS_2_DEPTH: ControllerNumber = ControllerNumber(92);
    /// Effects 3 Depth (formerly Chorus Depth; default: Chorus Send Level, RP-023), controller 93.
    pub const EFFECTS_3_DEPTH: ControllerNumber = ControllerNumber(93);
    /// Effects 4 Depth (once Celeste (Detune) Depth), controller 94.
    pub const EFFECTS_4_DEPTH: ControllerNumber = ControllerNumber(94);
    /// Effects 5 Depth (once Phaser Depth), controller 95.
    pub const EFFECTS_5_DEPTH: ControllerNumber = ControllerNumber(95);
    /// Data increment (an event, not a value), controller 96.
    pub const DATA_INCREMENT: ControllerNumber = ControllerNumber(96);
    /// Data decrement (an event, not a value), controller 97.
    pub const DATA_DECREMENT: ControllerNumber = ControllerNumber(97);
    /// Non-Registered Parameter Number LSB, controller 98.
    pub const NRPN_LSB: ControllerNumber = ControllerNumber(98);
    /// Non-Registered Parameter Number MSB, controller 99.
    pub const NRPN_MSB: ControllerNumber = ControllerNumber(99);
    /// Registered Parameter Number LSB, controller 100.
    pub const RPN_LSB: ControllerNumber = ControllerNumber(100);
    /// Registered Parameter Number MSB, controller 101.
    pub const RPN_MSB: ControllerNumber = ControllerNumber(101);
    /// All Sound Off: silences the channel's sounding notes at once (Table IV), controller 120.
    pub const ALL_SOUND_OFF: ControllerNumber = ControllerNumber(120);
    /// Reset All Controllers (Table IV), controller 121.
    pub const RESET_ALL_CONTROLLERS: ControllerNumber = ControllerNumber(121);
    /// Local Control (Table IV), controller 122.
    pub const LOCAL_CONTROL: ControllerNumber = ControllerNumber(122);
    /// All Notes Off: releases the channel's kept notes (Table IV), controller 123.
    pub const ALL_NOTES_OFF: ControllerNumber = ControllerNumber(123);
    /// Omni Mode Off (Table IV), controller 124.
    pub const OMNI_MODE_OFF: ControllerNumber = ControllerNumber(124);
    /// Omni Mode On (Table IV), controller 125.
    pub const OMNI_MODE_ON: ControllerNumber = ControllerNumber(125);
    /// Mono Mode On (Poly Mode Off) (Table IV): its value is the number of channels, `0..=16`,
    /// controller 126.
    pub const MONO_MODE_ON: ControllerNumber = ControllerNumber(126);
    /// Poly Mode On (Mono Mode Off) (Table IV), controller 127.
    pub const POLY_MODE_ON: ControllerNumber = ControllerNumber(127);

    /// Returns the controller that carries the low 7 bits of this one's 14-bit value.
    ///
    /// Controllers 0 to 31 are the high halves, and 32 to 63 their low halves, 32 apart (MIDI 1.0
    /// Table III). Returns `None` for any other controller, a low half included.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::control_change::ControllerNumber;
    ///
    /// assert_eq!(ControllerNumber::DATA_ENTRY_MSB.lsb(), Some(ControllerNumber::DATA_ENTRY_LSB));
    /// assert_eq!(ControllerNumber::DATA_ENTRY_LSB.lsb(), None);
    /// ```
    #[inline]
    #[must_use]
    pub const fn lsb(self) -> Option<ControllerNumber> {
        if self.0 < 32 {
            Some(ControllerNumber(self.0 + 32))
        } else {
            None
        }
    }

    /// Returns `true` for the Channel Mode controllers, 120 to 127.
    ///
    /// They are All Sound Off, Reset All Controllers, Local Control, All Notes Off and the Omni,
    /// Mono and Poly modes (MIDI 1.0 Detailed Specification, Channel Mode Messages).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::control_change::ControllerNumber;
    ///
    /// assert!(ControllerNumber::POLY_MODE_ON.is_channel_mode());
    /// assert!(!ControllerNumber::DATA_DECREMENT.is_channel_mode());
    /// ```
    #[inline]
    #[must_use]
    pub const fn is_channel_mode(self) -> bool {
        self.0 >= 120
    }

    /// Returns `true` for a controller that carries an amount that goes on changing as a hand
    /// moves it: Control Changes 1 to 31 and their low halves 33 to 63, the Sound Controllers 70
    /// to 79 and the effect depths 91 to 95.
    ///
    /// Bank Select and Data Entry are not among them: they carry a choice and the value of a
    /// parameter. Nor is a switch. A receiver without a mode it was asked for ignores these, so
    /// that what one voice's part does with them does not reach every voice (p. 23).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::control_change::ControllerNumber;
    ///
    /// assert!(ControllerNumber::CHANNEL_VOLUME.is_continuous());
    /// assert!(!ControllerNumber::DAMPER_PEDAL.is_continuous());
    /// assert!(!ControllerNumber::DATA_ENTRY_MSB.is_continuous());
    /// ```
    #[inline]
    #[must_use]
    pub const fn is_continuous(self) -> bool {
        matches!(self.0, 1..=5 | 7..=31 | 33..=37 | 39..=63 | 70..=79 | 91..=95)
    }

    /// Returns how this message turns off the channel's notes, or `None` if it does not.
    ///
    /// All Sound Off (120) cuts them. All Notes Off (123) releases them, and so do Omni Off, Omni
    /// On, Mono Mode On and Poly Mode On (124 to 127), each of which does its work too. Reset All
    /// Controllers (121) and Local Control (122) end no note (MIDI 1.0 Detailed Specification, All
    /// Sound Off and Mode Messages as All Notes Off Messages).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::control_change::{ControllerNumber, Stop};
    ///
    /// assert_eq!(ControllerNumber::ALL_SOUND_OFF.stop(), Some(Stop::Cut));
    /// assert_eq!(ControllerNumber::MONO_MODE_ON.stop(), Some(Stop::Release));
    /// assert_eq!(ControllerNumber::RESET_ALL_CONTROLLERS.stop(), None);
    /// ```
    #[inline]
    #[must_use]
    pub const fn stop(self) -> Option<Stop> {
        match self.0 {
            120 => Some(Stop::Cut),
            123..=127 => Some(Stop::Release),
            _ => None,
        }
    }

    /// Returns `true` if the message turns off the channel's notes.
    ///
    /// [`stop`](Self::stop) says how.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::control_change::ControllerNumber;
    ///
    /// assert!(ControllerNumber::ALL_SOUND_OFF.ends_notes());
    /// assert!(ControllerNumber::MONO_MODE_ON.ends_notes());
    /// assert!(!ControllerNumber::RESET_ALL_CONTROLLERS.ends_notes());
    /// ```
    #[inline]
    #[must_use]
    pub const fn ends_notes(self) -> bool {
        self.stop().is_some()
    }
}

/// How a message that ends a channel's notes ends them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stop {
    /// Let each note fade out, so a pedal that is down still keeps it (All Notes Off and the mode
    /// messages).
    Release,
    /// Silence at once; nothing keeps a note against it (All Sound Off).
    Cut,
}

// Deliberately no infallible `From<u8> for ControllerNumber`, for the same reason `MidiChannel`
// refuses one: the conversion would mask or fail, and a lossy conversion does not
// belong in a trait that promises not to lose data.

#[cfg(test)]
mod tests {
    use super::*;

    /// The named roster against the MIDI 1.0 Table III. A wrong
    /// number here is silent at runtime — the synth just responds to the wrong
    /// knob — so the table is asserted rather than trusted.
    /// Spec: m1/p.12#11, m1/p.t3#1
    #[test]
    fn the_named_controllers_have_their_spec_numbers() {
        assert_eq!(ControllerNumber::BANK_SELECT.get(), 0);
        assert_eq!(ControllerNumber::MODULATION_WHEEL.get(), 1);
        assert_eq!(ControllerNumber::BREATH_CONTROLLER.get(), 2);
        assert_eq!(ControllerNumber::FOOT_CONTROLLER.get(), 4);
        assert_eq!(ControllerNumber::PORTAMENTO_TIME.get(), 5);
        assert_eq!(ControllerNumber::DATA_ENTRY_MSB.get(), 6);
        assert_eq!(ControllerNumber::CHANNEL_VOLUME.get(), 7);
        assert_eq!(ControllerNumber::BALANCE.get(), 8);
        assert_eq!(ControllerNumber::PAN.get(), 10);
        assert_eq!(ControllerNumber::EXPRESSION.get(), 11);
        assert_eq!(ControllerNumber::BANK_SELECT_LSB.get(), 32);
        assert_eq!(ControllerNumber::DATA_ENTRY_LSB.get(), 38);
        assert_eq!(ControllerNumber::EFFECTS_1_DEPTH.get(), 91);
        assert_eq!(ControllerNumber::EFFECTS_3_DEPTH.get(), 93);

        assert_eq!(ControllerNumber::DAMPER_PEDAL.get(), 64);
        assert_eq!(ControllerNumber::PORTAMENTO_ON_OFF.get(), 65);
        assert_eq!(ControllerNumber::SOSTENUTO.get(), 66);
        assert_eq!(ControllerNumber::SOFT_PEDAL.get(), 67);
        assert_eq!(ControllerNumber::LEGATO_FOOTSWITCH.get(), 68);
        assert_eq!(ControllerNumber::HOLD_2.get(), 69);
        assert_eq!(ControllerNumber::PORTAMENTO_CONTROL.get(), 84);
        assert_eq!(ControllerNumber::HIGH_RESOLUTION_VELOCITY_PREFIX.get(), 88);

        assert_eq!(ControllerNumber::SOUND_CONTROLLER_2.get(), 71);
        assert_eq!(ControllerNumber::SOUND_CONTROLLER_3.get(), 72);
        assert_eq!(ControllerNumber::SOUND_CONTROLLER_4.get(), 73);
        assert_eq!(ControllerNumber::SOUND_CONTROLLER_5.get(), 74);

        assert_eq!(ControllerNumber::EFFECT_CONTROL_1.get(), 12);
        assert_eq!(ControllerNumber::EFFECT_CONTROL_2.get(), 13);
        for (i, cc) in [
            ControllerNumber::GENERAL_PURPOSE_CONTROLLER_1,
            ControllerNumber::GENERAL_PURPOSE_CONTROLLER_2,
            ControllerNumber::GENERAL_PURPOSE_CONTROLLER_3,
            ControllerNumber::GENERAL_PURPOSE_CONTROLLER_4,
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(usize::from(cc.get()), 16 + i);
        }
        for (i, cc) in [
            ControllerNumber::GENERAL_PURPOSE_CONTROLLER_5,
            ControllerNumber::GENERAL_PURPOSE_CONTROLLER_6,
            ControllerNumber::GENERAL_PURPOSE_CONTROLLER_7,
            ControllerNumber::GENERAL_PURPOSE_CONTROLLER_8,
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(usize::from(cc.get()), 80 + i);
        }
        assert_eq!(ControllerNumber::SOUND_CONTROLLER_1.get(), 70);
        for (i, cc) in [
            ControllerNumber::SOUND_CONTROLLER_6,
            ControllerNumber::SOUND_CONTROLLER_7,
            ControllerNumber::SOUND_CONTROLLER_8,
            ControllerNumber::SOUND_CONTROLLER_9,
            ControllerNumber::SOUND_CONTROLLER_10,
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(usize::from(cc.get()), 75 + i);
        }
        assert_eq!(ControllerNumber::EFFECTS_2_DEPTH.get(), 92);
        assert_eq!(ControllerNumber::EFFECTS_4_DEPTH.get(), 94);
        assert_eq!(ControllerNumber::EFFECTS_5_DEPTH.get(), 95);
        assert_eq!(ControllerNumber::DATA_INCREMENT.get(), 96);
        assert_eq!(ControllerNumber::DATA_DECREMENT.get(), 97);

        assert_eq!(ControllerNumber::NRPN_LSB.get(), 98);
        assert_eq!(ControllerNumber::NRPN_MSB.get(), 99);
        assert_eq!(ControllerNumber::RPN_LSB.get(), 100);
        assert_eq!(ControllerNumber::RPN_MSB.get(), 101);

        assert_eq!(ControllerNumber::ALL_SOUND_OFF.get(), 120);
        assert_eq!(ControllerNumber::RESET_ALL_CONTROLLERS.get(), 121);
        assert_eq!(ControllerNumber::ALL_NOTES_OFF.get(), 123);
    }

    /// The MSB/LSB pairs are adjacent in the way the (N)RPN decoder assumes:
    /// LSB is the lower number of each pair. Getting this backwards silently
    /// swaps bank and index in every RPN sequence.
    #[test]
    fn the_rpn_select_pairs_are_lsb_then_msb() {
        assert_eq!(
            ControllerNumber::NRPN_LSB.get() + 1,
            ControllerNumber::NRPN_MSB.get()
        );
        assert_eq!(
            ControllerNumber::RPN_LSB.get() + 1,
            ControllerNumber::RPN_MSB.get()
        );
        // Data Entry MSB (6) and its LSB (38) are 32 apart, the standard
        // MSB→LSB offset for the CC 0-31 continuous-controller block.
        assert_eq!(
            ControllerNumber::DATA_ENTRY_MSB.get() + 32,
            ControllerNumber::DATA_ENTRY_LSB.get()
        );
    }

    /// Only the continuous controllers 0 to 31 have an LSB, and it is 32
    /// above.
    /// Spec: m1/p.11#5, m1/p.12#11
    #[test]
    fn the_lsb_of_a_controller_is_32_above_for_0_to_31_only() {
        for raw in 0..=127u8 {
            let cc = ControllerNumber::new(raw).unwrap();
            let want = (raw < 32).then(|| ControllerNumber::new(raw + 32).unwrap());
            assert_eq!(cc.lsb(), want, "CC {raw}");
        }
        assert_eq!(
            ControllerNumber::BANK_SELECT.lsb(),
            Some(ControllerNumber::BANK_SELECT_LSB)
        );
        assert_eq!(
            ControllerNumber::DATA_ENTRY_MSB.lsb(),
            Some(ControllerNumber::DATA_ENTRY_LSB)
        );
    }

    /// M1 Channel Mode Messages and Mode Messages as All Notes Off Messages: 120 to
    /// 127 are the channel mode controllers, and 120 with 123 to 127 end the notes.
    ///
    /// Spec: m1/channel-mode-messages, m1/rx/mode-messages-end-notes
    #[test]
    fn channel_mode_is_120_to_127_and_ending_notes_is_all_but_121_and_122() {
        for raw in 0..=127u8 {
            let cc = ControllerNumber::new(raw).unwrap();
            assert_eq!(cc.is_channel_mode(), raw >= 120, "CC {raw}");
            assert_eq!(cc.ends_notes(), matches!(raw, 120 | 123..=127), "CC {raw}");
        }
    }
}
