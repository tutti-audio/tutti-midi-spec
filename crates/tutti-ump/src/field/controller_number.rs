//! [`ControllerNumber`]: which Control Change controller a message addresses.
//!
//! An address, not a quantity: the index selects a controller, and the value
//! it carries is a [`ControlValue`](crate::ControlValue) (MIDI 2.0) or a
//! [`U7`](crate::U7) (MIDI 1.0). The index is 7 bits in both protocols
//! (M2-104 §7.4.6), so the range is `0..=127`.

use tutti_units::Unit;

/// One of the 128 MIDI Control Change controllers.
///
/// Always in `0..=MAX`: [`new`](Self::new) refuses a larger number, and
/// [`masked`](Self::masked) is the one constructor that masks. Serialized
/// as the bare number, read back through `TryFrom<u8>`, so a document
/// cannot carry a value the type refuses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 7))]
pub struct ControllerNumber(u8);

impl ControllerNumber {
    // --- The named roster ---------------------------------------------------
    //
    // These live on the type rather than as loose module constants so that
    // `MOD_WHEEL` cannot be handed to something expecting a channel: that is
    // the whole payoff of the newtype.
    //
    // Numbers are from the MIDI 1.0 Control Change table (and carried forward
    // unchanged by M2-104 §7.4.6). This is the registry the MIDI 1.0
    // specification defines, with the names it gives: a controller it leaves
    // undefined has no constant, and an app's own meaning for a number is the
    // app's.

    // Continuous controllers (MSB).
    /// CC 0.
    pub const BANK_SELECT: ControllerNumber = ControllerNumber(0);
    /// CC 1.
    pub const MOD_WHEEL: ControllerNumber = ControllerNumber(1);
    /// CC 2.
    pub const BREATH: ControllerNumber = ControllerNumber(2);
    /// CC 4.
    pub const FOOT: ControllerNumber = ControllerNumber(4);
    /// CC 5.
    pub const PORTAMENTO_TIME: ControllerNumber = ControllerNumber(5);
    /// CC 6 — the MSB of an (N)RPN value.
    pub const DATA_ENTRY: ControllerNumber = ControllerNumber(6);
    /// CC 7.
    pub const VOLUME: ControllerNumber = ControllerNumber(7);
    /// CC 8.
    pub const BALANCE: ControllerNumber = ControllerNumber(8);
    /// CC 10.
    pub const PAN: ControllerNumber = ControllerNumber(10);
    /// CC 11.
    pub const EXPRESSION: ControllerNumber = ControllerNumber(11);

    /// CC 32 — Bank Select LSB, the low 7 bits of a bank
    /// (MSB is [`BANK_SELECT`](Self::BANK_SELECT)).
    pub const BANK_SELECT_LSB: ControllerNumber = ControllerNumber(32);

    /// CC 38 — Data Entry LSB, the low 7 bits of an (N)RPN value
    /// (MSB is [`DATA_ENTRY`](Self::DATA_ENTRY)).
    pub const DATA_ENTRY_LSB: ControllerNumber = ControllerNumber(38);

    // Sound controllers.
    /// CC 71 — Sound Controller 2 (filter resonance).
    pub const RESONANCE: ControllerNumber = ControllerNumber(71);
    /// CC 72 — Sound Controller 3 (release time).
    pub const RELEASE_TIME: ControllerNumber = ControllerNumber(72);
    /// CC 73 — Sound Controller 4 (attack time).
    pub const ATTACK_TIME: ControllerNumber = ControllerNumber(73);
    /// CC 74 — Sound Controller 5 (brightness). Under MPE this is the *slide*
    /// dimension, which is why it is routed per-note rather than per-channel.
    pub const BRIGHTNESS: ControllerNumber = ControllerNumber(74);

    // Switches.
    /// CC 64 — sustain (damper) pedal.
    pub const SUSTAIN: ControllerNumber = ControllerNumber(64);
    /// CC 65.
    pub const PORTAMENTO_SWITCH: ControllerNumber = ControllerNumber(65);
    /// CC 66.
    pub const SOSTENUTO: ControllerNumber = ControllerNumber(66);
    /// CC 67.
    pub const SOFT_PEDAL: ControllerNumber = ControllerNumber(67);
    /// CC 68 — Legato Footswitch.
    pub const LEGATO: ControllerNumber = ControllerNumber(68);
    /// CC 69 — Hold 2 (MIDI 1.0 Detailed Specification, Table III).
    pub const HOLD_2: ControllerNumber = ControllerNumber(69);

    /// CC 84 — Portamento Control: the source key of the next note's glide.
    pub const PORTAMENTO_CONTROL: ControllerNumber = ControllerNumber(84);

    /// CC 88 — High Resolution Velocity Prefix (CA-031): the low 7 bits of the
    /// next Note On or Off's 14-bit velocity.
    pub const VELOCITY_PREFIX: ControllerNumber = ControllerNumber(88);

    // Channel mode.
    /// CC 120.
    pub const ALL_SOUND_OFF: ControllerNumber = ControllerNumber(120);
    /// CC 121 — Reset All Controllers.
    pub const RESET_ALL: ControllerNumber = ControllerNumber(121);
    /// CC 122 — Local Control.
    pub const LOCAL_CONTROL: ControllerNumber = ControllerNumber(122);
    /// CC 123.
    pub const ALL_NOTES_OFF: ControllerNumber = ControllerNumber(123);
    /// CC 124 — Omni Mode Off.
    pub const OMNI_MODE_OFF: ControllerNumber = ControllerNumber(124);
    /// CC 125 — Omni Mode On.
    pub const OMNI_MODE_ON: ControllerNumber = ControllerNumber(125);
    /// CC 126 — Mono Mode On (Omni-Off/Mono): its value is the
    /// number of channels (`0..=16`).
    pub const MONO_MODE_ON: ControllerNumber = ControllerNumber(126);
    /// CC 127 — Poly Mode On.
    pub const POLY_MODE_ON: ControllerNumber = ControllerNumber(127);
    /// CC 96 — Data Increment (an event, not a value).
    pub const DATA_INCREMENT: ControllerNumber = ControllerNumber(96);
    /// CC 97 — Data Decrement (an event, not a value).
    pub const DATA_DECREMENT: ControllerNumber = ControllerNumber(97);

    // Effects depths.
    /// CC 91 — Effects 1 Depth (reverb send level).
    pub const REVERB_SEND: ControllerNumber = ControllerNumber(91);
    /// CC 93 — Effects 3 Depth (chorus send level).
    pub const CHORUS_SEND: ControllerNumber = ControllerNumber(93);

    // RPN / NRPN parameter select.
    /// CC 98.
    pub const NRPN_LSB: ControllerNumber = ControllerNumber(98);
    /// CC 99.
    pub const NRPN_MSB: ControllerNumber = ControllerNumber(99);
    /// CC 100.
    pub const RPN_LSB: ControllerNumber = ControllerNumber(100);
    /// CC 101.
    pub const RPN_MSB: ControllerNumber = ControllerNumber(101);

    /// The controller that carries the low 7 bits of this one's 14-bit value:
    /// controllers 0 to 31 are the MSBs and 32 to 63 their LSBs, 32 apart (MIDI
    /// 1.0 Control Change table). `None` for any other controller, an LSB
    /// included.
    ///
    /// ```
    /// use tutti_ump::ControllerNumber;
    ///
    /// assert_eq!(ControllerNumber::DATA_ENTRY.lsb(), Some(ControllerNumber::DATA_ENTRY_LSB));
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

    /// The controllers Reset All Controllers (CC 121) sets to a normal position, by
    /// the order of RP-015 "Response to Reset All Controllers": Modulation (CC 1),
    /// Expression (CC 11) and the pedals (CC 64 to 67), with Hold 2 (CC 69) as the
    /// RP's last paragraph has it ("any other controllers that a device can respond
    /// to should be set to 0"; owner ruling for CC 69, which no "do not reset" line
    /// names), and the LSB of Modulation (CC 33) and Expression (CC 43), which go
    /// with their MSBs (a receiver that gets an MSB sets its concept of the LSB to
    /// zero, MIDI 1.0 Detailed Specification, Control Change messages). The RP also
    /// resets the channel pressure and the pitch bend, which are no controller, and
    /// nulls the RPN and NRPN ([`Midi2Translator`](crate::midi1::Midi2Translator) does).
    /// It keeps Bank Select, Volume, Pan, the effects and sound controllers, the
    /// program and the parameters.
    pub const RESET_ALL_TARGETS: [ControllerNumber; 9] = [
        ControllerNumber::MOD_WHEEL,
        match ControllerNumber::MOD_WHEEL.lsb() {
            Some(lsb) => lsb,
            None => unreachable!(),
        },
        ControllerNumber::EXPRESSION,
        match ControllerNumber::EXPRESSION.lsb() {
            Some(lsb) => lsb,
            None => unreachable!(),
        },
        ControllerNumber::SUSTAIN,
        ControllerNumber::PORTAMENTO_SWITCH,
        ControllerNumber::SOSTENUTO,
        ControllerNumber::SOFT_PEDAL,
        ControllerNumber::HOLD_2,
    ];

    /// The value Reset All Controllers sets this controller to (RP-015), or `None` for a
    /// controller it keeps (not in [`RESET_ALL_TARGETS`](Self::RESET_ALL_TARGETS)):
    /// Expression to 127, full scale, and the others to 0.
    ///
    /// ```
    /// use tutti_ump::{ControlValue, ControllerNumber};
    ///
    /// assert_eq!(ControllerNumber::EXPRESSION.reset_all_value(), Some(ControlValue::MAX));
    /// assert_eq!(ControllerNumber::HOLD_2.reset_all_value(), Some(ControlValue::MIN));
    /// assert_eq!(ControllerNumber::VOLUME.reset_all_value(), None);
    /// ```
    #[must_use]
    pub fn reset_all_value(self) -> Option<crate::ControlValue> {
        if !Self::RESET_ALL_TARGETS.contains(&self) {
            return None;
        }
        Some(if self == Self::EXPRESSION {
            crate::ControlValue::MAX
        } else {
            crate::ControlValue::MIN
        })
    }

    /// Whether this is a Channel Mode controller, 120 to 127 (MIDI 1.0 Detailed
    /// Specification, Channel Mode Messages): All Sound Off, Reset All Controllers, Local
    /// Control, All Notes Off and the Omni, Mono and Poly modes.
    ///
    /// ```
    /// use tutti_ump::ControllerNumber;
    ///
    /// assert!(ControllerNumber::POLY_MODE_ON.is_channel_mode());
    /// assert!(!ControllerNumber::DATA_DECREMENT.is_channel_mode());
    /// ```
    #[inline]
    #[must_use]
    pub const fn is_channel_mode(self) -> bool {
        self.0 >= 120
    }

    /// Whether the message turns off the channel's sounding notes: All Sound Off (120),
    /// All Notes Off (123) and the messages that "also function as All Notes Off", Omni
    /// Off, Omni On, Mono Mode On and Poly Mode On (124 to 127; MIDI 1.0 Detailed
    /// Specification, Mode Messages as All Notes Off Messages). Reset All Controllers (121)
    /// and Local Control (122) end no note.
    ///
    /// ```
    /// use tutti_ump::ControllerNumber;
    ///
    /// assert!(ControllerNumber::ALL_SOUND_OFF.ends_notes());
    /// assert!(ControllerNumber::MONO_MODE_ON.ends_notes());
    /// assert!(!ControllerNumber::RESET_ALL.ends_notes());
    /// ```
    #[inline]
    #[must_use]
    pub const fn ends_notes(self) -> bool {
        matches!(self.0, 120 | 123..=127)
    }

    /// Whether a MIDI 2.0 Protocol receiver ignores this controller as a
    /// Control Change (M2-104 §7.4.6): Bank Select (0 and 32), Data Entry (6
    /// and 38) and the RPN and NRPN selects (98 to 101), which the Program
    /// Change, Registered Controller and Assignable Controller messages
    /// carry instead.
    ///
    /// ```
    /// use tutti_ump::ControllerNumber;
    ///
    /// assert!(ControllerNumber::BANK_SELECT.is_ignored_in_midi2());
    /// assert!(ControllerNumber::RPN_MSB.is_ignored_in_midi2());
    /// assert!(!ControllerNumber::VOLUME.is_ignored_in_midi2());
    /// ```
    #[inline]
    #[must_use]
    pub const fn is_ignored_in_midi2(self) -> bool {
        matches!(self.0, 0 | 6 | 32 | 38 | 98..=101)
    }
}

// Deliberately no infallible `From<u8> for ControllerNumber`, for the same reason `MidiChannel`
// refuses one: the conversion would mask or fail, and a lossy conversion inside
// a trait that promises not to lose data is exactly what `ChannelLayout`
// refused a reverse `From` for.

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ControlValue;

    /// The named roster against the MIDI 1.0 Control Change table. A wrong
    /// number here is silent at runtime — the synth just responds to the wrong
    /// knob — so the table is asserted rather than trusted.
    #[test]
    fn the_named_controllers_have_their_spec_numbers() {
        assert_eq!(ControllerNumber::BANK_SELECT.get(), 0);
        assert_eq!(ControllerNumber::MOD_WHEEL.get(), 1);
        assert_eq!(ControllerNumber::BREATH.get(), 2);
        assert_eq!(ControllerNumber::FOOT.get(), 4);
        assert_eq!(ControllerNumber::PORTAMENTO_TIME.get(), 5);
        assert_eq!(ControllerNumber::DATA_ENTRY.get(), 6);
        assert_eq!(ControllerNumber::VOLUME.get(), 7);
        assert_eq!(ControllerNumber::BALANCE.get(), 8);
        assert_eq!(ControllerNumber::PAN.get(), 10);
        assert_eq!(ControllerNumber::EXPRESSION.get(), 11);
        assert_eq!(ControllerNumber::BANK_SELECT_LSB.get(), 32);
        assert_eq!(ControllerNumber::DATA_ENTRY_LSB.get(), 38);
        assert_eq!(ControllerNumber::REVERB_SEND.get(), 91);
        assert_eq!(ControllerNumber::CHORUS_SEND.get(), 93);

        assert_eq!(ControllerNumber::SUSTAIN.get(), 64);
        assert_eq!(ControllerNumber::PORTAMENTO_SWITCH.get(), 65);
        assert_eq!(ControllerNumber::SOSTENUTO.get(), 66);
        assert_eq!(ControllerNumber::SOFT_PEDAL.get(), 67);
        assert_eq!(ControllerNumber::LEGATO.get(), 68);
        assert_eq!(ControllerNumber::HOLD_2.get(), 69);
        assert_eq!(ControllerNumber::PORTAMENTO_CONTROL.get(), 84);
        assert_eq!(ControllerNumber::VELOCITY_PREFIX.get(), 88);

        assert_eq!(ControllerNumber::RESONANCE.get(), 71);
        assert_eq!(ControllerNumber::RELEASE_TIME.get(), 72);
        assert_eq!(ControllerNumber::ATTACK_TIME.get(), 73);
        assert_eq!(ControllerNumber::BRIGHTNESS.get(), 74);

        assert_eq!(ControllerNumber::NRPN_LSB.get(), 98);
        assert_eq!(ControllerNumber::NRPN_MSB.get(), 99);
        assert_eq!(ControllerNumber::RPN_LSB.get(), 100);
        assert_eq!(ControllerNumber::RPN_MSB.get(), 101);

        assert_eq!(ControllerNumber::ALL_SOUND_OFF.get(), 120);
        assert_eq!(ControllerNumber::RESET_ALL.get(), 121);
        assert_eq!(ControllerNumber::ALL_NOTES_OFF.get(), 123);
    }

    /// The MSB/LSB pairs are adjacent in the way the (N)RPN decoder assumes:
    /// LSB is the lower number of each pair. Getting this backwards silently
    /// swaps bank and index in every RPN run.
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
            ControllerNumber::DATA_ENTRY.get() + 32,
            ControllerNumber::DATA_ENTRY_LSB.get()
        );
    }

    /// Only the continuous controllers 0 to 31 have an LSB, and it is 32
    /// above.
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
            ControllerNumber::DATA_ENTRY.lsb(),
            Some(ControllerNumber::DATA_ENTRY_LSB)
        );
    }

    /// Spec: M1 Channel Mode Messages and Mode Messages as All Notes Off Messages: 120 to
    /// 127 are the channel mode controllers, and 120 with 123 to 127 end the notes.
    #[test]
    fn channel_mode_is_120_to_127_and_ending_notes_is_all_but_121_and_122() {
        for raw in 0..=127u8 {
            let cc = ControllerNumber::new(raw).unwrap();
            assert_eq!(cc.is_channel_mode(), raw >= 120, "CC {raw}");
            assert_eq!(cc.ends_notes(), matches!(raw, 120 | 123..=127), "CC {raw}");
        }
    }

    /// Spec: RP-015 Response to Reset All Controllers: Expression to 127, Modulation and the
    /// pedals 64 to 67 to 0, the LSBs of the first two with their MSBs, Hold 2 by the RP's
    /// catch-all, and every other controller kept.
    #[test]
    fn reset_all_sets_the_rp015_controllers_and_keeps_the_rest() {
        let reset: alloc::vec::Vec<u8> = (0..=127u8)
            .filter(|&raw| {
                ControllerNumber::new(raw)
                    .unwrap()
                    .reset_all_value()
                    .is_some()
            })
            .collect();
        assert_eq!(reset, [1, 11, 33, 43, 64, 65, 66, 67, 69]);
        for raw in reset {
            let want = if raw == 11 {
                ControlValue::MAX
            } else {
                ControlValue::MIN
            };
            assert_eq!(
                ControllerNumber::new(raw).unwrap().reset_all_value(),
                Some(want)
            );
        }
        assert_eq!(
            ControllerNumber::MOD_WHEEL.lsb(),
            Some(ControllerNumber::new(33).unwrap())
        );
        assert_eq!(
            ControllerNumber::EXPRESSION.lsb(),
            Some(ControllerNumber::new(43).unwrap())
        );
    }
}
