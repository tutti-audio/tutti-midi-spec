//! [`ResetAllControllers`]: everything Reset All Controllers (CC 121) resets, and what it keeps.

use crate::{BendValue, ControlValue, ControllerNumber, Nrpn, Rpn};

/// What a channel does with one controller on Reset All Controllers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ControllerReset {
    /// The controller is set to this value.
    Sets(ControlValue),
    /// The controller is not reset (a "Do NOT reset" line of RP-015).
    Keeps,
    /// RP-015 names the controller in no line: "any other controllers that a device can respond
    /// to should be set to 0, or the behavior should be specified and/or documented".
    DeviceDefined,
}

/// What Reset All Controllers (CC 121) resets on a channel and what it keeps, the one statement
/// of it (RP-015 "Response to Reset All Controllers"; M2-104 Appendix B.2 leaves the function as
/// MIDI 1.0 defines it).
///
/// It sets Modulation (CC 1) to 0, Expression (CC 11) to 127 and the pedals (CC 64 to 67) to 0
/// ([`CONTROLLERS`](Self::CONTROLLERS)); the channel pressure to 0
/// ([`CHANNEL_PRESSURE`](Self::CHANNEL_PRESSURE)); the polyphonic pressure of every note to 0
/// ([`POLY_PRESSURE`](Self::POLY_PRESSURE)); the pitch bend to the centre
/// ([`PITCH_BEND`](Self::PITCH_BEND)); and the selected RPN and NRPN to the null function
/// ([`SELECTED_RPN`](Self::SELECTED_RPN), [`SELECTED_NRPN`](Self::SELECTED_NRPN)).
///
/// It keeps Bank Select (CC 0 and 32), Volume (CC 7), Pan (CC 10), the program, the effect
/// controllers (CC 91 to 95), the sound controllers (CC 70 to 79), the other channel mode
/// messages (CC 120 to 127) and the values of the registered and non-registered parameters
/// ([`controller`](Self::controller) answers per controller). The MIDI 2.0 per-note controllers
/// (registered, assignable and Per-Note Pitch Bend) are not reset either
/// ([`KEEPS_PER_NOTE_CONTROLLERS`](Self::KEEPS_PER_NOTE_CONTROLLERS)).
///
/// ```
/// use tutti_ump::{ControlValue, ControllerNumber, ControllerReset, ResetAllControllers};
///
/// assert_eq!(
///     ResetAllControllers::controller(ControllerNumber::EXPRESSION),
///     ControllerReset::Sets(ControlValue::MAX)
/// );
/// assert_eq!(
///     ResetAllControllers::controller(ControllerNumber::VOLUME),
///     ControllerReset::Keeps
/// );
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ResetAllControllers;

impl ResetAllControllers {
    /// The controllers it sets: Modulation (CC 1), Expression (CC 11) and the pedals (CC 64 to
    /// 67: Hold, Portamento, Sostenuto, Soft), with Hold 2 (CC 69; owner ruling, as the RP's
    /// catch-all "any other controllers ... should be set to 0" has it) and the LSB of Modulation
    /// (CC 33) and Expression (CC 43), which go with their MSBs (a receiver that gets an MSB sets
    /// its concept of the LSB to zero, MIDI 1.0 Detailed Specification, Control Change
    /// messages).
    pub const CONTROLLERS: [ControllerNumber; 9] = [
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

    /// The Controllers RP-015 and the Profiles that restate it (M2-121 section 5.1.4.2, M2-125
    /// section 5.3.2) name as not reset: Bank Select (CC 0 and 32), Volume (CC 7) and Pan
    /// (CC 10). Program Change is not reset either, and is no controller.
    pub const KEPT_BY_NAME: [ControllerNumber; 4] = [
        ControllerNumber::BANK_SELECT,
        ControllerNumber::BANK_SELECT_LSB,
        ControllerNumber::VOLUME,
        ControllerNumber::PAN,
    ];

    /// What the channel pressure is reset to: 0.
    pub const CHANNEL_PRESSURE: ControlValue = ControlValue::MIN;

    /// What the polyphonic pressure of every note is reset to: 0.
    pub const POLY_PRESSURE: ControlValue = ControlValue::MIN;

    /// What the pitch bend is reset to: the centre (64/0 on MIDI 1.0).
    pub const PITCH_BEND: BendValue = BendValue::CENTER;

    /// The selected Registered Parameter Number after the reset: the null function (RP-015 sets
    /// CC 100 and 101 to 127). The value of a registered parameter is kept.
    pub const SELECTED_RPN: Rpn = Rpn::NULL;

    /// The selected Non-Registered Parameter Number after the reset: the null function (RP-015
    /// sets CC 98 and 99 to 127). The value of a non-registered parameter is kept.
    pub const SELECTED_NRPN: Nrpn = Nrpn::NULL;

    /// Whether the MIDI 2.0 per-note controllers keep their values: they do (M2-104 Appendix
    /// B.2: Registered Per-Note Controllers, Assignable Per-Note Controllers and Per-Note Pitch
    /// Bend are NOT reset).
    pub const KEEPS_PER_NOTE_CONTROLLERS: bool = true;

    /// What the reset does to `controller`.
    #[must_use]
    pub fn controller(controller: ControllerNumber) -> ControllerReset {
        if Self::CONTROLLERS.contains(&controller) {
            return ControllerReset::Sets(if controller == ControllerNumber::EXPRESSION {
                ControlValue::MAX
            } else {
                ControlValue::MIN
            });
        }
        if Self::KEPT_BY_NAME.contains(&controller)
            || matches!(controller.get(), 70..=79 | 91..=95 | 120..=127)
        {
            ControllerReset::Keeps
        } else {
            ControllerReset::DeviceDefined
        }
    }

    /// The value the reset sets `controller` to, or `None` for one it keeps or leaves to the
    /// device.
    #[must_use]
    pub fn controller_value(controller: ControllerNumber) -> Option<ControlValue> {
        match Self::controller(controller) {
            ControllerReset::Sets(value) => Some(value),
            ControllerReset::Keeps | ControllerReset::DeviceDefined => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cc(raw: u8) -> ControllerNumber {
        ControllerNumber::new(raw).unwrap()
    }

    /// Spec: RP-015 Details: Expression to 127; Modulation and the pedals 64 to 67 to 0; the
    /// LSBs of the first two with their MSBs; Hold 2 by the catch-all; no other controller set.
    #[test]
    fn the_controllers_it_sets_are_rp015_s() {
        let sets: alloc::vec::Vec<u8> = (0..=127u8)
            .filter(|&raw| ResetAllControllers::controller_value(cc(raw)).is_some())
            .collect();
        assert_eq!(sets, [1, 11, 33, 43, 64, 65, 66, 67, 69]);
        for raw in sets {
            let want = if raw == 11 {
                ControlValue::MAX
            } else {
                ControlValue::MIN
            };
            assert_eq!(ResetAllControllers::controller_value(cc(raw)), Some(want));
        }
    }

    /// Spec: RP-015 Details: "Do NOT reset" Bank Select (0/32), Volume (7), Pan (10), Effect
    /// Controllers (91-95), Sound Controllers (70-79), other channel mode messages (120-127).
    #[test]
    fn the_controllers_it_keeps_are_rp015_s() {
        let keeps: alloc::vec::Vec<u8> = (0..=127u8)
            .filter(|&raw| ResetAllControllers::controller(cc(raw)) == ControllerReset::Keeps)
            .collect();
        let mut want = alloc::vec![0, 7, 10, 32];
        want.extend(70..=79);
        want.extend(91..=95);
        want.extend(120..=127);
        assert_eq!(keeps, want);
    }

    /// Spec: RP-015 Details: channel pressure to 0, polyphonic pressure of all notes to 0, pitch
    /// bender to center (64/0), RPN and NRPN to null (127), M2-104 B.2 per-note controllers kept.
    #[test]
    fn pressure_bend_and_the_parameter_selection_are_reset() {
        assert_eq!(ResetAllControllers::CHANNEL_PRESSURE.get(), 0);
        assert_eq!(ResetAllControllers::POLY_PRESSURE.get(), 0);
        assert_eq!(ResetAllControllers::PITCH_BEND.get(), 0x8000_0000);
        assert!(ResetAllControllers::SELECTED_RPN.is_null());
        assert!(ResetAllControllers::SELECTED_NRPN.is_null());
        assert!(ResetAllControllers::KEEPS_PER_NOTE_CONTROLLERS);
    }

    /// Spec: RP-015 Details: a controller no line names is the device's ("set to 0, or the
    /// behavior should be specified").
    #[test]
    fn a_controller_no_line_names_is_the_devices() {
        assert_eq!(
            ResetAllControllers::controller(cc(16)),
            ControllerReset::DeviceDefined
        );
        assert_eq!(
            ResetAllControllers::controller(ControllerNumber::DATA_ENTRY),
            ControllerReset::DeviceDefined
        );
    }
}
