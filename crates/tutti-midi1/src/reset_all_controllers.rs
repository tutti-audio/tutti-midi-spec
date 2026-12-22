//! Reset All Controllers (CC 121, MIDI 1.0 Detailed Specification, Channel Mode Messages, Reset
//! All Controllers): what it resets and what it keeps, as MIDI Association recommended practice
//! RP-015 ("Response to Reset All Controllers") defines it. M2-104 Appendix B.2 leaves the
//! function as MIDI 1.0 defines it.
//!
//! It sets Modulation (CC 1) to 0, Expression (CC 11) to 127 and the pedals (CC 64 to 67) to 0
//! ([`SET`]); the channel pressure to 0 ([`CHANNEL_PRESSURE`]); the polyphonic pressure of every
//! note to 0 ([`POLYPHONIC_PRESSURE`]); the pitch bend to the centre ([`PITCH_BEND`]); and the
//! selected RPN and NRPN to the null function ([`RPN`], [`NRPN`]).
//!
//! It keeps Bank Select (CC 0 and 32), Volume (CC 7), Pan (CC 10), the program, the effect
//! controllers (CC 91 to 95), the sound controllers (CC 70 to 79), the other channel mode
//! messages (CC 120 to 127) and the values of the registered and non-registered parameters
//! ([`controller`] answers per controller). The MIDI 2.0 per-note controllers (Registered
//! Per-Note Controllers, Assignable Per-Note Controllers and Per-Note Pitch Bend) are not reset
//! either (M2-104 Appendix B.2).
//!
//! ```
//! use tutti_midi1::U7;
//! use tutti_midi1::control_change::ControllerNumber;
//! use tutti_midi1::reset_all_controllers::{self, Reset};
//!
//! assert_eq!(reset_all_controllers::controller(ControllerNumber::EXPRESSION), Reset::Set(U7::MAX));
//! assert_eq!(reset_all_controllers::controller(ControllerNumber::CHANNEL_VOLUME), Reset::NotReset);
//! ```

use crate::control_change::ControllerNumber;
use crate::parameter_number::{Nrpn, Rpn};
use crate::{U7, U14};

/// What a channel does with one controller on Reset All Controllers (RP-015, "Details").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reset {
    /// The controller is set to this value ("Set Expression (#11) to 127").
    Set(U7),
    /// The controller is not reset (a "Do NOT reset" line of RP-015).
    NotReset,
    /// RP-015 names the controller in no line: "Any other controllers that a device can respond
    /// to should be set to 0, or the behavior should be specified and/or documented".
    Other,
}

/// The controllers it sets: Modulation (CC 1), Expression (CC 11) and the pedals (CC 64 to
/// 67: Hold, Portamento, Sostenuto, Soft), with Hold 2 (CC 69, set to 0 too under RP-015's
/// rule that any other controller a device responds to is set to 0) and the LSB of Modulation
/// (CC 33) and Expression (CC 43), which go with their MSBs (a receiver that gets an MSB sets
/// its concept of the LSB to zero, MIDI 1.0 Detailed Specification, Control Change
/// messages).
pub const SET: [ControllerNumber; 9] = [
    ControllerNumber::MODULATION_WHEEL,
    match ControllerNumber::MODULATION_WHEEL.lsb() {
        Some(lsb) => lsb,
        None => unreachable!(),
    },
    ControllerNumber::EXPRESSION,
    match ControllerNumber::EXPRESSION.lsb() {
        Some(lsb) => lsb,
        None => unreachable!(),
    },
    ControllerNumber::DAMPER_PEDAL,
    ControllerNumber::PORTAMENTO_ON_OFF,
    ControllerNumber::SOSTENUTO,
    ControllerNumber::SOFT_PEDAL,
    ControllerNumber::HOLD_2,
];

/// Every controller RP-015 says is not reset ("Do NOT reset"): Bank Select (controllers 0 and
/// 32), Volume (7), Pan (10), the Sound Controllers (70 to 79), the Effect Controllers (91 to
/// 95) and the other Channel Mode messages (120 to 127). Program Change and the values of the
/// registered and non-registered parameters are kept as well, but they are not controllers
/// of this list. The MIDI-CI Profiles that restate part of this are M2-121 section 5.1.4.2 and
/// M2-125 section 5.3.2.
pub const NOT_RESET: [ControllerNumber; 27] = {
    let mut out = [ControllerNumber::BANK_SELECT; 27];
    let mut next = 1;
    let mut raw = 1;
    while raw < 128 {
        let kept = matches!(raw, 7 | 10 | 32 | 70..=79 | 91..=95 | 120..=127);
        if kept {
            out[next] = match ControllerNumber::new(raw) {
                Some(controller) => controller,
                None => unreachable!(),
            };
            next += 1;
        }
        raw += 1;
    }
    out
};

/// What the channel pressure is reset to: 0.
pub const CHANNEL_PRESSURE: U7 = U7::MIN;

/// What the polyphonic pressure of every note is reset to: 0.
pub const POLYPHONIC_PRESSURE: U7 = U7::MIN;

/// What the pitch bend is reset to: the centre, `0x2000` (64/0).
pub const PITCH_BEND: U14 = U14::new(0x2000).unwrap();

/// The selected Registered Parameter Number after the reset: the null function (RP-015 sets
/// CC 100 and 101 to 127). The value of a registered parameter is kept.
pub const RPN: Rpn = Rpn::NULL;

/// The selected Non-Registered Parameter Number after the reset: the null function (RP-015
/// sets CC 98 and 99 to 127). The value of a non-registered parameter is kept.
pub const NRPN: Nrpn = Nrpn::NULL;

/// What the reset does to `number`.
#[must_use]
pub fn controller(number: ControllerNumber) -> Reset {
    if SET.contains(&number) {
        return Reset::Set(if number == ControllerNumber::EXPRESSION {
            U7::MAX
        } else {
            U7::MIN
        });
    }
    if NOT_RESET.contains(&number) {
        Reset::NotReset
    } else {
        Reset::Other
    }
}

/// The value the reset sets `number` to, or `None` for one it keeps or leaves to the
/// device.
#[must_use]
pub fn controller_value(number: ControllerNumber) -> Option<U7> {
    match controller(number) {
        Reset::Set(value) => Some(value),
        Reset::NotReset | Reset::Other => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn controller_number(raw: u8) -> ControllerNumber {
        ControllerNumber::new(raw).unwrap()
    }

    /// RP-015 Details: Expression to 127; Modulation and the pedals 64 to 67 to 0; the
    /// LSBs of the first two with their MSBs; Hold 2 by the catch-all; no other controller set.
    ///
    /// Spec: rp-015/details#1
    #[test]
    fn the_controllers_it_sets_are_rp015_s() {
        let sets: Vec<u8> = (0..=127u8)
            .filter(|&raw| controller_value(controller_number(raw)).is_some())
            .collect();
        assert_eq!(sets, [1, 11, 33, 43, 64, 65, 66, 67, 69]);
        for raw in sets {
            let want = if raw == 11 { U7::MAX } else { U7::MIN };
            assert_eq!(controller_value(controller_number(raw)), Some(want));
        }
    }

    /// RP-015 Details: "Do NOT reset" Bank Select (0/32), Volume (7), Pan (10), Effect
    /// Controllers (91-95), Sound Controllers (70-79), other channel mode messages (120-127).
    ///
    /// Spec: rp-015/details#1, rp-015/rx/keeps
    #[test]
    fn the_controllers_it_keeps_are_rp015_s() {
        let keeps: Vec<u8> = (0..=127u8)
            .filter(|&raw| controller(controller_number(raw)) == Reset::NotReset)
            .collect();
        let mut want = vec![0, 7, 10, 32];
        want.extend(70..=79);
        want.extend(91..=95);
        want.extend(120..=127);
        assert_eq!(keeps, want);
    }

    /// RP-015 Details, every "Do NOT reset" line that names controllers: Bank Select (0
    /// and 32), Volume (7), Pan (10), Sound Controllers 1 to 10 (70 to 79), Effect Controllers
    /// 1 to 5 (91 to 95) and the other Channel Mode messages (120 to 127).
    ///
    /// Spec: rp-015/details#1
    #[test]
    fn not_reset_lists_each_controller_rp015_says_not_to_reset() {
        let named: Vec<u8> = [0, 32, 7, 10]
            .into_iter()
            .chain(70..=79)
            .chain(91..=95)
            .chain(120..=127)
            .collect();
        assert_eq!(named.len(), NOT_RESET.len());
        for raw in named {
            assert!(
                NOT_RESET.contains(&controller_number(raw)),
                "CC {raw} is in NOT_RESET"
            );
            assert_eq!(
                controller(controller_number(raw)),
                Reset::NotReset,
                "CC {raw} is kept"
            );
        }
    }

    /// RP-015 Details: the selected RPN and NRPN go to the null function (127), which makes
    /// CC 98 to 101 resets, not "Do NOT reset" entries.
    ///
    /// Spec: rp-015/details#1
    #[test]
    fn the_parameter_number_selectors_are_not_in_not_reset() {
        for raw in 98..=101 {
            assert!(!NOT_RESET.contains(&controller_number(raw)), "CC {raw}");
        }
    }

    /// RP-015 Details: channel pressure to 0, polyphonic pressure of all notes to 0, pitch
    /// bender to center (64/0), RPN and NRPN to null (127).
    ///
    /// Spec: rp-015/details#1
    #[test]
    fn pressure_bend_and_the_parameter_selection_are_reset() {
        assert_eq!(CHANNEL_PRESSURE.get(), 0);
        assert_eq!(POLYPHONIC_PRESSURE.get(), 0);
        assert_eq!(PITCH_BEND.get(), 0x2000);
        assert!(RPN.is_null());
        assert!(NRPN.is_null());
    }

    /// RP-015 Details: a controller no line names is the device's ("set to 0, or the
    /// behavior should be specified").
    ///
    /// Spec: rp-015/details#1
    #[test]
    fn a_controller_no_line_names_is_the_devices() {
        assert_eq!(controller(controller_number(16)), Reset::Other);
        assert_eq!(controller(ControllerNumber::DATA_ENTRY_MSB), Reset::Other);
    }
}
