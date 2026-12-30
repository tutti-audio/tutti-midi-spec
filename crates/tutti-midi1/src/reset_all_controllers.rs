//! What the Reset All Controllers message (controller 121) resets, and what it keeps.
//!
//! The rules are the MIDI Association's recommended practice RP-015, "Response to Reset All
//! Controllers" (MIDI 1.0 Detailed Specification, Channel Mode Messages). M2-104 Appendix B.2
//! leaves the function as MIDI 1.0 has it.
//!
//! It sets Modulation to 0, Expression to 127 and the pedals (64 to 67) to 0 ([`SET`]). Hold 2
//! (69) is not among the pedals RP-015 names: [`SET`] has it under the rule that any other
//! controller goes to 0 unless the device documents otherwise, so a sender must not count on
//! a receiver to reset it. RP-015 does not name the Legato Footswitch (68) either: it falls to the
//! same rule, and the receivers of these crates keep it, as it keeps no note sounding. It also sets
//! these:
//!
//! - channel pressure to 0 ([`CHANNEL_PRESSURE`]);
//! - every note's polyphonic pressure to 0 ([`POLYPHONIC_PRESSURE`]);
//! - pitch bend to the centre ([`PITCH_BEND`]);
//! - the selected RPN and NRPN to "none" ([`RPN`], [`NRPN`]).
//!
//! It keeps Bank Select, Volume, Pan, the program, the effect controllers (91 to 95), the sound
//! controllers (70 to 79), the other mode messages (120 to 127) and the parameter values.
//!
//! The MIDI 2.0 per-note controllers and Per-Note Pitch Bend are kept too (M2-104 Appendix B.2).
//!
//! # Examples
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
    /// The controller is set to this value, as RP-015 has Expression set to 127.
    Set(U7),
    /// The controller is kept (RP-015 lists it among those a reset leaves alone).
    NotReset,
    /// RP-015 names it in no line, so the device decides.
    ///
    /// A controller no line of RP-015 names: the recommendation has a device set it to 0 or
    /// document what it does instead.
    Other,
}

/// The controllers that are set.
///
/// They are Modulation (1), Expression (11) and the pedals Hold, Portamento, Sostenuto and Soft
/// (64 to 67). Hold 2 (69) is set too, under RP-015's rule that any other controller a device
/// responds to goes to 0.
///
/// The low halves of Modulation (33) and Expression (43) go with their high halves: a receiver that
/// gets a high half sets its low half to zero (MIDI 1.0, Control Change messages).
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

/// The controllers of [`SET`] that RP-015 names, which are all but Hold 2: what a sender can
/// count on a receiver to set.
///
/// # Examples
///
/// ```
/// use tutti_midi1::control_change::ControllerNumber;
/// use tutti_midi1::reset_all_controllers::NAMED;
///
/// assert!(NAMED.contains(&ControllerNumber::DAMPER_PEDAL));
/// assert!(!NAMED.contains(&ControllerNumber::HOLD_2));
/// ```
pub const NAMED: [ControllerNumber; 8] = {
    let mut named = [SET[0]; 8];
    let mut next = 0;
    // Hold 2 is the last of `SET`.
    while next < named.len() {
        named[next] = SET[next];
        next += 1;
    }
    named
};

/// Every controller RP-015 says to keep (its lines on what stays).
///
/// They are Bank Select (0 and 32), Volume (7), Pan (10), the Sound Controllers (70 to 79), the
/// Effect Controllers (91 to 95) and the Channel Mode messages (120 to 127). The program and the
/// parameter values are kept too, but are not controllers. The MIDI-CI Profiles that restate part
/// of this are M2-121 section 5.1.4.2 and M2-125 section 5.3.2.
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

/// What every note's polyphonic pressure is reset to: 0.
pub const POLYPHONIC_PRESSURE: U7 = U7::MIN;

/// What the pitch bend is reset to: the centre, `0x2000` (64/0).
pub const PITCH_BEND: U14 = U14::new(0x2000).unwrap();

/// The selected Registered Parameter Number afterwards: none (RP-015 sets controllers 100 and 101
/// to 127).
///
/// The parameter's value is kept.
pub const RPN: Rpn = Rpn::NULL;

/// The selected Non-Registered Parameter Number afterwards: none (RP-015 sets controllers 98 and 99
/// to 127).
///
/// The parameter's value is kept.
pub const NRPN: Nrpn = Nrpn::NULL;

/// Returns what the reset does to controller `number`.
///
/// # Examples
///
/// ```
/// use tutti_midi1::control_change::ControllerNumber;
/// use tutti_midi1::reset_all_controllers::{controller, Reset};
///
/// assert_eq!(controller(ControllerNumber::DATA_ENTRY_MSB), Reset::Other);
/// ```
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

/// Returns the value the reset gives `number`, or `None` if it keeps it or leaves it to the device.
///
/// # Examples
///
/// ```
/// use tutti_midi1::U7;
/// use tutti_midi1::control_change::ControllerNumber;
/// use tutti_midi1::reset_all_controllers::controller_value;
///
/// assert_eq!(controller_value(ControllerNumber::DAMPER_PEDAL), Some(U7::MIN));
/// assert_eq!(controller_value(ControllerNumber::PAN), None);
/// ```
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

    /// RP-015 Details: a reset leaves Bank Select (0/32), Volume (7), Pan (10), the Effect
    /// Controllers (91-95), the Sound Controllers (70-79) and the other channel mode messages
    /// (120-127) as they are.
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

    /// RP-015 Details, every line on what stays that names controllers: Bank Select (0 and 32),
    /// Volume (7), Pan (10), Sound Controllers 1 to 10 (70 to 79), Effect Controllers 1 to 5 (91 to
    /// 95) and the other Channel Mode messages (120 to 127).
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

    /// RP-015 Details: the selected RPN and NRPN go to the null function (127), which makes CC 98
    /// to 101 resets, not ones a reset leaves alone.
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

    /// RP-015 Details: a controller no line names is the device's (to be set to 0 or else
    /// documented).
    ///
    /// Spec: rp-015/details#1
    #[test]
    fn a_controller_no_line_names_is_the_devices() {
        assert_eq!(controller(controller_number(16)), Reset::Other);
        assert_eq!(controller(ControllerNumber::DATA_ENTRY_MSB), Reset::Other);
    }
}
