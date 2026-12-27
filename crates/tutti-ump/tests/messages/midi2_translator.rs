//! The `tutti_ump::translation::Translator` against M2-104 Appendix D.3 and M2-115, with figures
//! written here from the spec, never read from the code under test.
//!
//! `midi_2_packets_pass_through_unchanged` has no line here: the translator
//! has no MIDI 2.0 path to break (it decodes a MIDI 1.0 voice message or
//! returns the packet), so the test pins that a fold is never added; the one
//! MIDI 2.0 packet it drops is the Control Change of a controller the Protocol
//! ignores.

use crate::common::{ADDRESS, cc_on, control_change};
use tutti_ump::midi2;
use tutti_ump::midi2::ControlValue;
use tutti_ump::translation;

use tutti_midi1::{MidiChannel, U7};
use tutti_midi1::{channel_voice, system, system::RealTime};
use tutti_midi1::{
    channel_voice::NoteNumber, control_change::ControllerNumber, parameter_number::Nrpn,
    parameter_number::Rpn,
};
use tutti_ump::midi2::Attribute;
use tutti_ump::{Address, Group, Message, Ump};
use tutti_ump::{midi2::Bank, midi2::Velocity};
use tutti_units::Losses;

/// What each input became, one entry per input: a sequence's controller is sent
/// on the trigger that ends it, so the position says which input sent it.
fn run(t: &mut translation::Translator, input: &[Ump]) -> Vec<Vec<Message>> {
    input
        .iter()
        .map(|&ump| {
            t.push(ump)
                .packet()
                .map(|u| u.decode().expect("the translator sends defined packets"))
                .into_iter()
                .collect()
        })
        .collect()
}

fn registered(bank: u8, index: u8, value: u32) -> Message {
    Message::Midi2ChannelVoice(
        ADDRESS,
        midi2::ChannelVoice::RegisteredController {
            controller: Rpn::new(U7::new(bank).unwrap(), U7::new(index).unwrap()),
            value: ControlValue::new(value),
        },
    )
}

fn assignable(bank: u8, index: u8, value: u32) -> Message {
    Message::Midi2ChannelVoice(
        ADDRESS,
        midi2::ChannelVoice::AssignableController {
            controller: Nrpn::new(U7::new(bank).unwrap(), U7::new(index).unwrap()),
            value: ControlValue::new(value),
        },
    )
}

/// RPN 0/0 data zero-extended: `MSB << 7 | LSB` in the top 14 bits.
fn zero_extended(msb: u8, lsb: u8) -> u32 {
    // M2-115 §3: a 14-bit value is left-justified in the 32-bit field (shift 18).
    ((u32::from(msb) << 7) | u32::from(lsb)) << 18
}

// D.3.3: a sequence is sent on a CC 38, a later CC 6, or a new parameter select.

/// Spec: m2-104/7.4.6#1, m2-104/7.4.6#2, m2-104/d.3.3#7, m1/rx/parameter-selection
#[test]
fn cc_6_then_cc_38_is_one_controller() {
    let mut t = translation::Translator::new();
    let out = run(
        &mut t,
        &[
            control_change(ControllerNumber::RPN_MSB, 0),
            control_change(ControllerNumber::RPN_LSB, 0),
            control_change(ControllerNumber::DATA_ENTRY_MSB, 12),
            control_change(ControllerNumber::DATA_ENTRY_LSB, 50),
        ],
    );
    assert_eq!(
        out,
        vec![
            vec![],
            vec![],
            vec![],
            vec![registered(0, 0, zero_extended(12, 50))]
        ]
    );
}

/// Spec: m2-104/d.3.3#5
#[test]
fn a_cc_6_alone_waits_for_a_trigger() {
    let mut t = translation::Translator::new();
    // Nothing at the CC 6; the Null Function's first byte is a select, which
    // ends the sequence with an LSB of 0.
    let out = run(
        &mut t,
        &[
            control_change(ControllerNumber::RPN_MSB, 0),
            control_change(ControllerNumber::RPN_LSB, 0),
            control_change(ControllerNumber::DATA_ENTRY_MSB, 12),
            control_change(ControllerNumber::RPN_MSB, 127),
            control_change(ControllerNumber::RPN_LSB, 127),
        ],
    );
    assert_eq!(
        out,
        vec![
            vec![],
            vec![],
            vec![],
            vec![registered(0, 0, zero_extended(12, 0))],
            vec![]
        ]
    );
}

/// Spec: m2-104/d.3.3#7
#[test]
fn cc_38_then_cc_6_is_one_controller() {
    let mut t = translation::Translator::new();
    let out = run(
        &mut t,
        &[
            control_change(ControllerNumber::RPN_MSB, 0),
            control_change(ControllerNumber::RPN_LSB, 0),
            control_change(ControllerNumber::DATA_ENTRY_LSB, 50),
            control_change(ControllerNumber::DATA_ENTRY_MSB, 12),
        ],
    );
    assert_eq!(
        out,
        vec![
            vec![],
            vec![],
            vec![],
            vec![registered(0, 0, zero_extended(12, 50))]
        ]
    );
}

#[test]
fn a_later_cc_6_ends_the_sequence_before_it() {
    let mut t = translation::Translator::new();
    let out = run(
        &mut t,
        &[
            control_change(ControllerNumber::RPN_MSB, 0),
            control_change(ControllerNumber::RPN_LSB, 0),
            control_change(ControllerNumber::DATA_ENTRY_MSB, 12),
            control_change(ControllerNumber::DATA_ENTRY_MSB, 24),
        ],
    );
    assert_eq!(out[3], vec![registered(0, 0, zero_extended(12, 0))]);
    // And the second is pending: the next select sends it.
    assert_eq!(
        run(&mut t, &[control_change(ControllerNumber::RPN_LSB, 1)]),
        vec![vec![registered(0, 0, zero_extended(24, 0))]]
    );
}

#[test]
fn a_new_cc_6_never_reuses_an_old_lsb() {
    let mut t = translation::Translator::new();
    let out = run(
        &mut t,
        &[
            control_change(ControllerNumber::RPN_MSB, 0),
            control_change(ControllerNumber::RPN_LSB, 0),
            control_change(ControllerNumber::DATA_ENTRY_MSB, 12),
            control_change(ControllerNumber::DATA_ENTRY_LSB, 50),
            control_change(ControllerNumber::DATA_ENTRY_MSB, 3),
            control_change(ControllerNumber::RPN_LSB, 1),
        ],
    );
    assert_eq!(out[3], vec![registered(0, 0, zero_extended(12, 50))]);
    assert!(out[4].is_empty(), "a CC 6 waits for its own LSB");
    assert_eq!(out[5], vec![registered(0, 0, zero_extended(3, 0))]);
}

#[test]
fn a_cc_38_after_a_sent_sequence_refines_it() {
    let mut t = translation::Translator::new();
    let out = run(
        &mut t,
        &[
            control_change(ControllerNumber::RPN_MSB, 0),
            control_change(ControllerNumber::RPN_LSB, 0),
            control_change(ControllerNumber::DATA_ENTRY_MSB, 12),
            control_change(ControllerNumber::DATA_ENTRY_LSB, 50),
            control_change(ControllerNumber::DATA_ENTRY_LSB, 51),
        ],
    );
    assert_eq!(out[4], vec![registered(0, 0, zero_extended(12, 51))]);
}

/// The sixteen states read out of one translator carry a stream on in another, the selection and
/// the MSB it is waiting on included.
#[test]
fn group_channels_put_back_carry_a_stream_on() {
    let mut first = translation::Translator::new();
    run(
        &mut first,
        &[
            control_change(ControllerNumber::RPN_MSB, 0),
            control_change(ControllerNumber::RPN_LSB, 0),
            control_change(ControllerNumber::DATA_ENTRY_MSB, 12),
        ],
    );
    let mut second = translation::Translator::new();
    second.set_group_channels(ADDRESS.group, &first.group_channels(ADDRESS.group));
    let out = run(
        &mut second,
        &[control_change(ControllerNumber::DATA_ENTRY_LSB, 50)],
    );
    assert_eq!(out[0], vec![registered(0, 0, zero_extended(12, 50))]);
}

/// M2-104 Appendix D.3.3: a CC 38 after a new selection completes the latest CC 6, the one sent
/// for the setting before. `set_data_msb` gives it another.
/// Spec: m2-104/d.3.3#4
#[test]
fn a_lone_cc_38_completes_the_latest_cc_6_unless_an_msb_is_set() {
    let select_fine_after_a_range_of_12 = [
        control_change(ControllerNumber::RPN_MSB, 0),
        control_change(ControllerNumber::RPN_LSB, 0),
        control_change(ControllerNumber::DATA_ENTRY_MSB, 12),
        control_change(ControllerNumber::RPN_LSB, 1),
    ];
    let lone = [control_change(ControllerNumber::DATA_ENTRY_LSB, 5)];

    let mut t = translation::Translator::new();
    run(&mut t, &select_fine_after_a_range_of_12);
    assert_eq!(
        run(&mut t, &lone)[0],
        vec![registered(0, 1, zero_extended(12, 5))]
    );

    let mut t = translation::Translator::new();
    run(&mut t, &select_fine_after_a_range_of_12);
    t.set_data_msb(ADDRESS, U7::new(64).unwrap());
    assert_eq!(
        run(&mut t, &lone)[0],
        vec![registered(0, 1, zero_extended(64, 5))]
    );
}

/// An MSB that was read and not yet sent is not replaced.
#[test]
fn set_data_msb_leaves_a_waiting_msb() {
    let mut t = translation::Translator::new();
    run(
        &mut t,
        &[
            control_change(ControllerNumber::RPN_MSB, 0),
            control_change(ControllerNumber::RPN_LSB, 0),
            control_change(ControllerNumber::DATA_ENTRY_MSB, 12),
        ],
    );
    t.set_data_msb(ADDRESS, U7::new(64).unwrap());
    let out = run(
        &mut t,
        &[control_change(ControllerNumber::DATA_ENTRY_LSB, 5)],
    );
    assert_eq!(out[0], vec![registered(0, 0, zero_extended(12, 5))]);
}

/// Spec: m1/rx/parameter-selection
#[test]
fn the_null_function_ends_a_sequence_and_drops_data_entry_after_it() {
    let mut t = translation::Translator::new();
    let out = run(
        &mut t,
        &[
            control_change(ControllerNumber::RPN_MSB, 0),
            control_change(ControllerNumber::RPN_LSB, 0),
            control_change(ControllerNumber::DATA_ENTRY_LSB, 9),
            control_change(ControllerNumber::RPN_MSB, 127),
            control_change(ControllerNumber::RPN_LSB, 127),
            control_change(ControllerNumber::DATA_ENTRY_MSB, 1),
            control_change(ControllerNumber::DATA_ENTRY_LSB, 2),
        ],
    );
    // A CC 38 with no CC 6 is sent at the select that ends it, MSB 0.
    assert_eq!(out[3], vec![registered(0, 0, zero_extended(0, 9))]);
    assert!(out[4..].iter().all(Vec::is_empty), "{out:?}");
}

#[test]
fn data_entry_with_nothing_selected_is_dropped() {
    let mut t = translation::Translator::new();
    assert_eq!(
        run(
            &mut t,
            &[
                control_change(ControllerNumber::DATA_ENTRY_MSB, 1),
                control_change(ControllerNumber::DATA_ENTRY_LSB, 2)
            ]
        ),
        vec![vec![], vec![]]
    );
}

/// Spec: m2-104/d.3.3#4, m1/p.17#4
#[test]
fn a_select_of_one_half_keeps_the_other() {
    let mut t = translation::Translator::new();
    // A full select of RPN 1/2, then of the LSB alone: the number is 1/5.
    let out = run(
        &mut t,
        &[
            control_change(ControllerNumber::RPN_MSB, 1),
            control_change(ControllerNumber::RPN_LSB, 2),
            control_change(ControllerNumber::DATA_ENTRY_MSB, 0),
            control_change(ControllerNumber::DATA_ENTRY_LSB, 0),
            control_change(ControllerNumber::RPN_LSB, 5),
            control_change(ControllerNumber::DATA_ENTRY_MSB, 7),
            control_change(ControllerNumber::DATA_ENTRY_LSB, 0),
        ],
    );
    // M2-115 §3: a 7-bit value is left-justified in the 32-bit field (shift 25).
    let scaled = |msb: u32| msb << 25;
    assert_eq!(out[3], vec![registered(1, 2, scaled(0))]);
    assert_eq!(out[6], vec![registered(1, 5, scaled(7))]);
    // The same for NRPN, MSB alone this time.
    let out = run(
        &mut t,
        &[
            control_change(ControllerNumber::NRPN_MSB, 3),
            control_change(ControllerNumber::NRPN_LSB, 4),
            control_change(ControllerNumber::DATA_ENTRY_MSB, 0),
            control_change(ControllerNumber::DATA_ENTRY_LSB, 0),
            control_change(ControllerNumber::NRPN_MSB, 6),
            control_change(ControllerNumber::DATA_ENTRY_MSB, 7),
            control_change(ControllerNumber::DATA_ENTRY_LSB, 0),
        ],
    );
    assert_eq!(out[3], vec![assignable(3, 4, 0)]);
    assert_eq!(out[6], vec![assignable(6, 4, 7 << 25)]);
}

/// MIDI 1.0, Registered and Non-Registered Parameter Numbers: a number is acted on once both its
/// halves have arrived, after which either half alone changes it. The registered and the
/// assignable numbers are apart: the other's half completes neither.
///
/// Spec: m1/rx/parameter-selection, m1/p.17#3
#[test]
fn a_number_needs_both_halves_once_and_one_after() {
    use ControllerNumber as C;
    for (msb, lsb, sent) in [
        (
            C::RPN_MSB,
            C::RPN_LSB,
            registered as fn(u8, u8, u32) -> Message,
        ),
        (
            C::NRPN_MSB,
            C::NRPN_LSB,
            assignable as fn(u8, u8, u32) -> Message,
        ),
    ] {
        for first in [msb, lsb] {
            let mut t = translation::Translator::new();
            let out = run(
                &mut t,
                &[
                    control_change(first, 3),
                    control_change(C::DATA_ENTRY_MSB, 1),
                    control_change(C::DATA_ENTRY_LSB, 0),
                ],
            );
            assert!(out.iter().all(Vec::is_empty), "{first:?}: {out:?}");
        }
        let mut t = translation::Translator::new();
        let entry = [
            control_change(C::DATA_ENTRY_MSB, 1),
            control_change(C::DATA_ENTRY_LSB, 0),
        ];
        run(&mut t, &[control_change(msb, 3), control_change(lsb, 4)]);
        assert_eq!(run(&mut t, &entry)[1], vec![sent(3, 4, 1 << 25)]);
        run(&mut t, &[control_change(lsb, 9)]);
        assert_eq!(run(&mut t, &entry)[1], vec![sent(3, 9, 1 << 25)]);
        run(&mut t, &[control_change(msb, 5)]);
        assert_eq!(run(&mut t, &entry)[1], vec![sent(5, 9, 1 << 25)]);
    }
    // An NRPN half alone selects nothing, whatever RPN was selected.
    let mut t = translation::Translator::new();
    let out = run(
        &mut t,
        &[
            control_change(C::RPN_MSB, 3),
            control_change(C::RPN_LSB, 4),
            control_change(C::NRPN_LSB, 9),
            control_change(C::DATA_ENTRY_MSB, 0),
            control_change(C::DATA_ENTRY_LSB, 0),
        ],
    );
    assert!(out.iter().all(Vec::is_empty), "{out:?}");
}

// M2-115 section 4.1: registered controllers whose index is 0 to 31, in any
// bank, are zero-extended; every other is a 14-bit number, scaled
// Min-Center-Max (section 3: maximum to maximum, centre to centre).

/// **Zero-extension keys on the index alone**: M2-115 section 4.1 zero-extends every Registered
/// Controller whose index, the RPN LSB, is 0 to 31. MSB 127, LSB 127 is 0x3FFF, which zero-extended
/// is `0x3FFF << 18` (0xFFFC_0000), not the scaled 0xFFFF_FFFF.
/// Spec: m2-115/4.1#1, m2-115/4.3#1, m2-115/4#1, m2-104/d.1#1
#[test]
fn registered_controllers_0_to_31_are_zero_extended_in_every_bank() {
    for (bank, index) in [(0, 0), (0, 1), (0, 6), (0, 31), (1, 0), (1, 31), (127, 7)] {
        let mut t = translation::Translator::new();
        let out = run(
            &mut t,
            &[
                control_change(ControllerNumber::RPN_MSB, bank),
                control_change(ControllerNumber::RPN_LSB, index),
                control_change(ControllerNumber::DATA_ENTRY_MSB, 127),
                control_change(ControllerNumber::DATA_ENTRY_LSB, 127),
            ],
        );
        assert_eq!(
            out[3],
            vec![registered(bank, index, 0xFFFC_0000)],
            "bank {bank} index {index}"
        );
    }
}

/// Spec: m2-104/d.1.1#1, m2-115/3.1#1, m2-113/2.7#1
#[test]
fn other_controllers_are_scaled_min_center_max() {
    // Registered index 32 in bank 0 and bank 1 (section 3.1: index 32 to 127
    // is Min-Center-Max, the boundary above zero-extension), and every NRPN.
    for (selects, make) in [
        (
            [
                control_change(ControllerNumber::RPN_MSB, 0),
                control_change(ControllerNumber::RPN_LSB, 32),
            ],
            registered as fn(u8, u8, u32) -> Message,
        ),
        (
            [
                control_change(ControllerNumber::RPN_MSB, 1),
                control_change(ControllerNumber::RPN_LSB, 32),
            ],
            registered,
        ),
        (
            [
                control_change(ControllerNumber::RPN_MSB, 1),
                control_change(ControllerNumber::RPN_LSB, 127),
            ],
            registered,
        ),
        (
            [
                control_change(ControllerNumber::NRPN_MSB, 0),
                control_change(ControllerNumber::NRPN_LSB, 0),
            ],
            assignable,
        ),
    ] {
        let number = |t: &mut translation::Translator| {
            let mut n = (0, 0);
            for &s in &selects {
                let _ = t.push(s);
                let Ok(Message::Midi1ChannelVoice(
                    _,
                    tutti_midi1::channel_voice::Message::ControlChange { controller, value },
                )) = s.decode()
                else {
                    unreachable!()
                };
                if matches!(controller.get(), 101 | 99) {
                    n.0 = value.get();
                } else {
                    n.1 = value.get();
                }
            }
            n
        };
        for (msb, lsb, want) in [(127, 127, 0xFFFF_FFFF), (64, 0, 0x8000_0000), (0, 0, 0)] {
            let mut t = translation::Translator::new();
            let (bank, index) = number(&mut t);
            let out = run(
                &mut t,
                &[
                    control_change(ControllerNumber::DATA_ENTRY_MSB, msb),
                    control_change(ControllerNumber::DATA_ENTRY_LSB, lsb),
                ],
            );
            assert_eq!(out[1], vec![make(bank, index, want)], "{msb}/{lsb}");
        }
    }
}

#[test]
fn the_group_and_channel_are_kept() {
    let mut t = translation::Translator::new();
    let a = Address {
        group: Group::new(5).unwrap(),
        channel: MidiChannel::new(3).unwrap(),
    };
    let mut out = Vec::new();
    for ump in [
        cc_on(a, ControllerNumber::RPN_MSB, 0),
        cc_on(a, ControllerNumber::RPN_LSB, 0),
        cc_on(a, ControllerNumber::DATA_ENTRY_MSB, 2),
        cc_on(a, ControllerNumber::DATA_ENTRY_LSB, 0),
    ] {
        out.extend(t.push(ump).packet().map(|u| u.decode().unwrap()));
    }
    assert_eq!(
        out,
        vec![Message::Midi2ChannelVoice(
            a,
            midi2::ChannelVoice::RegisteredController {
                controller: Rpn::new(U7::new(0).unwrap(), U7::new(0).unwrap()),
                value: ControlValue::new(zero_extended(2, 0)),
            }
        )]
    );
}

/// Spec: m2-104/2.1.2#2
#[test]
fn groups_keep_their_own_sequences() {
    let mut t = translation::Translator::new();
    let (g0, g1) = (
        Address {
            group: Group::new(0).unwrap(),
            channel: MidiChannel::new(0).unwrap(),
        },
        Address {
            group: Group::new(1).unwrap(),
            channel: MidiChannel::new(0).unwrap(),
        },
    );
    let mut out = Vec::new();
    // Interleaved sequences on the same channel of two groups.
    for ump in [
        cc_on(g0, ControllerNumber::RPN_MSB, 0),
        cc_on(g1, ControllerNumber::NRPN_MSB, 1),
        cc_on(g0, ControllerNumber::RPN_LSB, 0),
        cc_on(g1, ControllerNumber::NRPN_LSB, 2),
        cc_on(g0, ControllerNumber::DATA_ENTRY_MSB, 4),
        cc_on(g1, ControllerNumber::DATA_ENTRY_MSB, 0),
        cc_on(g0, ControllerNumber::DATA_ENTRY_LSB, 0),
        cc_on(g1, ControllerNumber::DATA_ENTRY_LSB, 0),
    ] {
        out.extend(t.push(ump).packet().map(|u| u.decode().unwrap()));
    }
    assert_eq!(
        out,
        vec![
            Message::Midi2ChannelVoice(
                g0,
                midi2::ChannelVoice::RegisteredController {
                    controller: Rpn::new(U7::new(0).unwrap(), U7::new(0).unwrap()),
                    value: ControlValue::new(zero_extended(4, 0)),
                }
            ),
            Message::Midi2ChannelVoice(
                g1,
                midi2::ChannelVoice::AssignableController {
                    controller: Nrpn::new(U7::new(1).unwrap(), U7::new(2).unwrap()),
                    value: ControlValue::new(0),
                }
            ),
        ]
    );
}

/// **The valid Bank Select stays until a Bank Select changes it** (D.3.4: every Program Change
/// carries the bank now in force, and B=0 when there is none): a Program Change before any Bank
/// Select has no bank, bank select then two Program Changes sends the same bank (B=1) on both, and
/// a lone CC 32 pairs with the CC 0 last sent.
/// Spec: m2-104/7.4.6#3, m2-104/7.4.6#4, m2-104/d.3.3#8, m2-115/1.3#1, m1/p.13#8, m1/p.13#10
#[test]
fn the_valid_bank_select_rides_on_every_program_change_until_changed() {
    let mut t = translation::Translator::new();
    let midi1_program_change = |p: u8| -> Ump {
        Message::Midi1ChannelVoice(
            ADDRESS,
            tutti_midi1::channel_voice::Message::ProgramChange(U7::new(p).unwrap()),
        )
        .into()
    };
    let program = |p: u8, bank: Option<(u8, u8)>| {
        Message::Midi2ChannelVoice(
            ADDRESS,
            midi2::ChannelVoice::ProgramChange {
                program: U7::new(p).unwrap(),
                bank: bank.map(|(msb, lsb)| Bank {
                    msb: U7::new(msb).unwrap(),
                    lsb: U7::new(lsb).unwrap(),
                }),
            },
        )
    };
    let out = run(
        &mut t,
        &[
            midi1_program_change(4),
            control_change(ControllerNumber::BANK_SELECT, 1),
            control_change(ControllerNumber::BANK_SELECT_LSB, 2),
            midi1_program_change(5),
            midi1_program_change(6),
            control_change(ControllerNumber::BANK_SELECT_LSB, 3),
            midi1_program_change(7),
            midi1_program_change(8),
        ],
    );
    assert_eq!(
        out,
        vec![
            vec![program(4, None)],
            vec![],
            vec![],
            vec![program(5, Some((1, 2)))],
            vec![program(6, Some((1, 2)))],
            vec![],
            // A lone CC 32 pairs with the CC 0 last sent.
            vec![program(7, Some((1, 3)))],
            vec![program(8, Some((1, 3)))],
        ]
    );
}

fn program_change(address: Address, p: u8, bank: Option<(u8, u8)>) -> Message {
    Message::Midi2ChannelVoice(
        address,
        midi2::ChannelVoice::ProgramChange {
            program: U7::new(p).unwrap(),
            bank: bank.map(|(msb, lsb)| Bank {
                msb: U7::new(msb).unwrap(),
                lsb: U7::new(lsb).unwrap(),
            }),
        },
    )
}

/// **Only a Bank Select changes the valid bank** (D.3.4: the Program Change takes the bank in
/// force): Reset All Controllers (CC 121) and other Control Changes between two Program Changes
/// leave it valid.
/// Spec: m2-104/d.3.3#8
#[test]
fn an_unrelated_control_change_leaves_the_bank_valid() {
    let mut t = translation::Translator::new();
    let midi1_program_change = |p: u8| -> Ump {
        Message::Midi1ChannelVoice(
            ADDRESS,
            tutti_midi1::channel_voice::Message::ProgramChange(U7::new(p).unwrap()),
        )
        .into()
    };
    let out = run(
        &mut t,
        &[
            control_change(ControllerNumber::BANK_SELECT, 1),
            control_change(ControllerNumber::BANK_SELECT_LSB, 2),
            midi1_program_change(5),
            control_change(ControllerNumber::RESET_ALL_CONTROLLERS, 0),
            control_change(ControllerNumber::new(7).unwrap(), 100),
            midi1_program_change(6),
        ],
    );
    assert_eq!(out[2], vec![program_change(ADDRESS, 5, Some((1, 2)))]);
    assert_eq!(out[5], vec![program_change(ADDRESS, 6, Some((1, 2)))]);
}

/// **A Bank Select is valid for its own channel and Group** (D.3.4: with no bank in force for it, a
/// Program Change has B=0): a Program Change on another channel, or on the same channel of another
/// Group, is B=0 while the first channel's bank holds.
#[test]
fn the_valid_bank_is_per_channel_and_group() {
    let mut t = translation::Translator::new();
    let other_channel = Address {
        group: Group::MIN,
        channel: MidiChannel::new(1).unwrap(),
    };
    let other_group = Address {
        group: Group::new(1).unwrap(),
        channel: MidiChannel::MIN,
    };
    let midi1_program_change = |address: Address, p: u8| -> Ump {
        Message::Midi1ChannelVoice(
            address,
            tutti_midi1::channel_voice::Message::ProgramChange(U7::new(p).unwrap()),
        )
        .into()
    };
    let out = run(
        &mut t,
        &[
            control_change(ControllerNumber::BANK_SELECT, 1),
            control_change(ControllerNumber::BANK_SELECT_LSB, 2),
            midi1_program_change(other_channel, 3),
            midi1_program_change(other_group, 4),
            midi1_program_change(ADDRESS, 5),
        ],
    );
    assert_eq!(out[2], vec![program_change(other_channel, 3, None)]);
    assert_eq!(out[3], vec![program_change(other_group, 4, None)]);
    assert_eq!(out[4], vec![program_change(ADDRESS, 5, Some((1, 2)))]);
}

/// Spec: m2-104/d.3.1#1, m2-104/d.3.1#2, m2-115/3.1#1, m2-104/6.2#4
#[test]
fn stateless_messages_are_translated() {
    let mut t = translation::Translator::new();
    let note = NoteNumber::new(60).unwrap();
    let on0: Ump = Message::Midi1ChannelVoice(
        ADDRESS,
        tutti_midi1::channel_voice::Message::NoteOn {
            note,
            velocity: U7::new(0).unwrap(),
        },
    )
    .into();
    // D.3.1: a Note On at velocity 0 is a Note Off at release velocity 0x8000.
    assert_eq!(
        run(&mut t, &[on0]),
        vec![vec![Message::Midi2ChannelVoice(
            ADDRESS,
            midi2::ChannelVoice::NoteOff {
                note,
                velocity: Velocity::new(0x8000),
                attribute: Attribute::NoAttributeData,
            }
        )]]
    );
    // Data Increment stays a Control Change, upscaled (M2-115: 127 to max).
    assert_eq!(
        run(
            &mut t,
            &[control_change(ControllerNumber::new(96).unwrap(), 127)]
        ),
        vec![vec![Message::Midi2ChannelVoice(
            ADDRESS,
            midi2::ChannelVoice::ControlChange {
                controller: ControllerNumber::new(96).unwrap(),
                value: ControlValue::new(0xFFFF_FFFF),
            }
        )]]
    );
}

#[test]
fn midi_2_packets_pass_through_unchanged() {
    let mut t = translation::Translator::new();
    let note = NoteNumber::new(60).unwrap();
    // M2-104 7.4.2: a MIDI 2.0 Note On at velocity 0 is a Note On.
    let on0: Ump = Message::Midi2ChannelVoice(
        Address {
            group: Group::new(2).unwrap(),
            channel: MidiChannel::new(4).unwrap(),
        },
        midi2::ChannelVoice::NoteOn {
            note,
            velocity: Velocity::MIN,
            attribute: Attribute::NoAttributeData,
        },
    )
    .into();
    // A reserved message type (0xE) no definition covers.
    let reserved = Ump::masked([0xE000_0000, 1, 2, 3]);
    for ump in [on0, reserved] {
        assert_eq!(t.push(ump).packet(), Some(ump));
    }
}

/// M2-104 §7.4.6: a MIDI 2.0 Protocol receiver ignores Control Change 0, 6, 32,
/// 38 and 98 to 101, which Program Change, Registered Controller and Assignable
/// Controller carry instead. A native MIDI 2.0 Control Change of each of the
/// 128 controllers is dropped exactly when it is one of those eight, so a CC 6
/// after a CC 101 and 100 is no Registered Controller, and any other controller
/// passes unchanged.
/// Spec: m2-104/7.4.6#5, m2-104/rx/ignored-control-changes
#[test]
fn a_midi_2_control_change_the_protocol_ignores_is_dropped() {
    let native = |controller: u8| -> Ump {
        Message::midi2(
            ADDRESS,
            midi2::ChannelVoice::control_change(
                ControllerNumber::new(controller).unwrap(),
                ControlValue::new(0x1234_5678),
            ),
        )
        .into()
    };
    let mut t = translation::Translator::new();
    for controller in 0..=127u8 {
        let ump = native(controller);
        let ignored = matches!(controller, 0 | 6 | 32 | 38 | 98..=101);
        assert_eq!(
            t.push(ump).packet(),
            (!ignored).then_some(ump),
            "controller {controller}"
        );
    }
    // The sequence a MIDI 1.0 sender would make of them builds nothing from MIDI 2.0
    // Control Changes: the Data Entry has no parameter selected.
    let mut t = translation::Translator::new();
    let out: Vec<Option<Ump>> = [(101, 0), (100, 0), (6, 12), (38, 0)]
        .into_iter()
        .map(|(controller, value)| {
            let ump: Ump = Message::midi2(
                ADDRESS,
                midi2::ChannelVoice::control_change(
                    ControllerNumber::new(controller).unwrap(),
                    ControlValue::new(value << 25),
                ),
            )
            .into();
            t.push(ump).packet()
        })
        .collect();
    assert_eq!(out, [None; 4]);
}

#[test]
fn reset_all_controllers_nulls_the_selection() {
    let mut t = translation::Translator::new();
    // RP-015: CC 121 sets the RPN to null; it passes on, and Data Entry after
    // it is dropped. The CC 6 before it was never sent, and is dropped too.
    let out = run(
        &mut t,
        &[
            control_change(ControllerNumber::RPN_MSB, 0),
            control_change(ControllerNumber::RPN_LSB, 0),
            control_change(ControllerNumber::DATA_ENTRY_MSB, 12),
            control_change(ControllerNumber::RESET_ALL_CONTROLLERS, 0),
            control_change(ControllerNumber::DATA_ENTRY_MSB, 3),
            control_change(ControllerNumber::DATA_ENTRY_LSB, 0),
        ],
    );
    assert_eq!(
        out,
        vec![
            vec![],
            vec![],
            vec![],
            vec![Message::Midi2ChannelVoice(
                ADDRESS,
                midi2::ChannelVoice::ControlChange {
                    controller: ControllerNumber::RESET_ALL_CONTROLLERS,
                    value: ControlValue::new(0),
                }
            )],
            vec![],
            vec![],
        ]
    );
}

/// **RP-015: Reset All Controllers sets the Registered and Non-registered
/// parameter number LSB and MSB (#98-#101) to the null value (127)**, both halves.
/// A select of the LSB alone afterwards therefore pairs with an MSB of 127, not
/// with the MSB the channel had before the reset: RPN 0 (pitch bend
/// sensitivity) must not come back from a lone `CC 100 = 0`.
#[test]
fn reset_all_controllers_nulls_both_halves_of_the_number() {
    let mut t = translation::Translator::new();
    let out = run(
        &mut t,
        &[
            control_change(ControllerNumber::RPN_MSB, 0),
            control_change(ControllerNumber::RPN_LSB, 0),
            control_change(ControllerNumber::RESET_ALL_CONTROLLERS, 0),
            control_change(ControllerNumber::RPN_LSB, 0),
            control_change(ControllerNumber::DATA_ENTRY_MSB, 12),
            control_change(ControllerNumber::DATA_ENTRY_LSB, 0),
        ],
    );
    assert_eq!(out[5], vec![registered(127, 0, zero_extended(12, 0))]);
}

/// **CA-031: `Bn 58 vv` gives the low 7 bits of the velocity of the next Note On or Note Off**; the
/// velocity byte is the higher 7 bits. The 14-bit velocity is scaled Min-Center-Max to the 16 bits
/// of the MIDI 2.0 Note On (M2-115 section 3), so `0x3FFF` is `0xFFFF` and `0x2000` the centre
/// `0x8000`. The CC 88 itself is absorbed (M2-104 section 7.4.6: it is not used for High Resolution
/// Velocity in the MIDI 2.0 Protocol).
/// Spec: m2-104/7.4.6#6, ca-031/rx/velocity-prefix, m2-115/1.3#1
#[test]
fn a_velocity_prefix_is_the_low_seven_bits_of_the_next_note_on() {
    let note_on = |v: u8| -> Ump {
        Message::Midi1ChannelVoice(
            ADDRESS,
            tutti_midi1::channel_voice::Message::NoteOn {
                note: NoteNumber::new(60).unwrap(),
                velocity: U7::new(v).unwrap(),
            },
        )
        .into()
    };
    let midi2_note_on = |velocity: u16| {
        Message::Midi2ChannelVoice(
            ADDRESS,
            midi2::ChannelVoice::NoteOn {
                note: NoteNumber::new(60).unwrap(),
                velocity: Velocity::new(velocity),
                attribute: Attribute::NoAttributeData,
            },
        )
    };
    let mut t = translation::Translator::new();
    let out = run(
        &mut t,
        &[
            control_change(ControllerNumber::HIGH_RESOLUTION_VELOCITY_PREFIX, 127),
            note_on(127),
            control_change(ControllerNumber::HIGH_RESOLUTION_VELOCITY_PREFIX, 1),
            note_on(64),
            // The prefix was cleared after the first parse: this is 7-bit.
            note_on(64),
        ],
    );
    assert_eq!(out[0], vec![]);
    assert_eq!(out[1], vec![midi2_note_on(0xFFFF)]);
    // 0x2001 is one step above the 14-bit centre.
    assert_ne!(out[3], vec![midi2_note_on(0x8000)]);
    assert_eq!(out[4], vec![midi2_note_on(0x8000)]);
    // 0x3F81 (high 0x7F, low 0x01) is not the 7-bit maximum.
    let out = run(
        &mut t,
        &[
            control_change(ControllerNumber::HIGH_RESOLUTION_VELOCITY_PREFIX, 1),
            note_on(127),
        ],
    );
    assert_ne!(out[1], vec![midi2_note_on(0xFFFF)]);
}

/// **CA-031: a High Resolution Velocity Prefix reaches the next Note On or Note Off of its
/// channel and no other, past whatever comes between**, and the smallest 14-bit Note On
/// velocity is `0x0080`, so `Bn 58 00` then `9n kk 01` is the quietest Note On, the one the
/// 7-bit message already was. A prefix on another channel does not apply.
#[test]
fn a_velocity_prefix_waits_across_other_messages_on_its_channel_only() {
    let note_on = |channel: u8, v: u8| -> Ump {
        Message::Midi1ChannelVoice(
            Address {
                group: Group::MIN,
                channel: MidiChannel::new(channel).unwrap(),
            },
            tutti_midi1::channel_voice::Message::NoteOn {
                note: NoteNumber::new(60).unwrap(),
                velocity: U7::new(v).unwrap(),
            },
        )
        .into()
    };
    let mut t = translation::Translator::new();
    let out = run(
        &mut t,
        &[
            cc_on(
                Address {
                    group: Group::new(0).unwrap(),
                    channel: MidiChannel::new(0).unwrap(),
                },
                ControllerNumber::HIGH_RESOLUTION_VELOCITY_PREFIX,
                0x40,
            ),
            cc_on(
                Address {
                    group: Group::new(0).unwrap(),
                    channel: MidiChannel::new(0).unwrap(),
                },
                ControllerNumber::MODULATION_WHEEL,
                5,
            ),
            note_on(1, 1),
            note_on(0, 1),
        ],
    );
    let velocity = |m: &Vec<Message>| match m[..] {
        [Message::Midi2ChannelVoice(_, midi2::ChannelVoice::NoteOn { velocity, .. })] => velocity,
        _ => panic!("not one Note On: {m:?}"),
    };
    // Channel 1 carries no prefix: 7-bit 1 is 0x0200 (1 << 9).
    assert_eq!(velocity(&out[2]), Velocity::new(0x0200));
    // Channel 0: 14-bit 0x00C0 (1 << 7 | 0x40) is 0x0300 at 16 bits.
    assert_eq!(velocity(&out[3]), Velocity::new(0x0300));
}

/// **CA-031: `9n kk 00` stays a Note Off, which a `Bn 58 xx` before it does not change.** The
/// Note Off is the one `tutti_ump::midi2::ChannelVoice::try_from` makes (release velocity
/// `0x8000`, M2-104 D.3.1), and the prefix does not carry over to the Note On after it.
/// Spec: m2-104/d.3.1#1
#[test]
fn a_velocity_prefix_has_no_effect_on_a_note_on_at_zero() {
    let note = |v: u8| -> Ump {
        Message::Midi1ChannelVoice(
            ADDRESS,
            tutti_midi1::channel_voice::Message::NoteOn {
                note: NoteNumber::new(60).unwrap(),
                velocity: U7::new(v).unwrap(),
            },
        )
        .into()
    };
    let mut t = translation::Translator::new();
    let out = run(
        &mut t,
        &[
            control_change(ControllerNumber::HIGH_RESOLUTION_VELOCITY_PREFIX, 0x55),
            note(0),
            note(64),
        ],
    );
    assert_eq!(
        out[1],
        vec![Message::Midi2ChannelVoice(
            ADDRESS,
            midi2::ChannelVoice::NoteOff {
                note: NoteNumber::new(60).unwrap(),
                velocity: Velocity::new(0x8000),
                attribute: Attribute::NoAttributeData,
            }
        )]
    );
    assert_eq!(
        out[2],
        vec![Message::Midi2ChannelVoice(
            ADDRESS,
            midi2::ChannelVoice::NoteOn {
                note: NoteNumber::new(60).unwrap(),
                velocity: Velocity::new(0x8000),
                attribute: Attribute::NoAttributeData,
            }
        )]
    );
}

// A stream that ends: `flush` sends what a trigger would have.

/// **`flush` sends a CC 6 that no CC 38 followed, at LSB 0** (D.3.3's
/// triggers are a CC 38, a later CC 6 or a new select; the end of a stream is
/// the fourth a clip's loader supplies), and a second flush sends nothing.
#[test]
fn flush_sends_a_lone_cc_6_once() {
    let mut t = translation::Translator::new();
    run(
        &mut t,
        &[
            control_change(ControllerNumber::RPN_MSB, 0),
            control_change(ControllerNumber::RPN_LSB, 0),
            control_change(ControllerNumber::DATA_ENTRY_MSB, 12),
        ],
    );
    let mut flushed: Vec<Ump> = Vec::new();
    t.flush(&mut flushed);
    let sent: Vec<Message> = flushed.iter().map(|ump| ump.decode().unwrap()).collect();
    assert_eq!(sent, [registered(0, 0, zero_extended(12, 0))]);
    let mut again: Vec<Ump> = Vec::new();
    t.flush(&mut again);
    assert!(again.is_empty());
}

/// **`flush` sends a CC 38 that had no CC 6, at MSB 0**, and names the
/// channel's own group and channel.
#[test]
fn flush_sends_a_lone_cc_38_on_its_own_channel() {
    let mut t = translation::Translator::new();
    let a = Address {
        group: Group::new(3).unwrap(),
        channel: MidiChannel::new(5).unwrap(),
    };
    for ump in [
        cc_on(a, ControllerNumber::NRPN_MSB, 1),
        cc_on(a, ControllerNumber::NRPN_LSB, 2),
        cc_on(a, ControllerNumber::DATA_ENTRY_LSB, 9),
    ] {
        let _ = t.push(ump);
    }
    let mut flushed: Vec<Ump> = Vec::new();
    t.flush(&mut flushed);
    let sent: Vec<Message> = flushed.iter().map(|ump| ump.decode().unwrap()).collect();
    let Message::Midi2ChannelVoice(_, midi2::ChannelVoice::AssignableController { controller, .. }) =
        sent[0]
    else {
        panic!("an Assignable Controller, got {:?}", sent[0]);
    };
    assert_eq!(
        (
            sent.len(),
            match sent[0] {
                Message::Midi2ChannelVoice(address, _) => address,
                other => panic!("{other:?}"),
            },
            controller.bank().get(),
            controller.index().get()
        ),
        (1, a, 1, 2)
    );
}

/// **`flush_channel` sends one channel's kept CC 6**, and leaves another's waiting for its
/// CC 38.
#[test]
fn flush_channel_leaves_the_other_channels_waiting() {
    let mut t = translation::Translator::new();
    let other = Address {
        group: Group::MIN,
        channel: MidiChannel::new(5).unwrap(),
    };
    for address in [ADDRESS, other] {
        for (controller, value) in [
            (ControllerNumber::RPN_MSB, 0),
            (ControllerNumber::RPN_LSB, 0),
            (ControllerNumber::DATA_ENTRY_MSB, 12),
        ] {
            let _ = t.push(cc_on(address, controller, value));
        }
    }
    let first = t.flush_channel(ADDRESS).map(|ump| ump.decode().unwrap());
    assert_eq!(first, Some(registered(0, 0, zero_extended(12, 0))));
    assert_eq!(t.flush_channel(ADDRESS), None);
    let completed = t
        .push(cc_on(other, ControllerNumber::DATA_ENTRY_LSB, 50))
        .packet()
        .map(|ump| ump.decode().unwrap());
    let Some(Message::Midi2ChannelVoice(
        address,
        midi2::ChannelVoice::RegisteredController { value, .. },
    )) = completed
    else {
        panic!("a Registered Controller, got {completed:?}");
    };
    assert_eq!((address, value.get()), (other, zero_extended(12, 50)));
}

/// **CC 96 and 97 stay Control Changes after an RPN select** (D.3.3: they are not
/// translated to MIDI 2.0 Relative Registered Controller or Relative
/// Assignable Controller messages).
/// Spec: m2-104/d.3.3#3
#[test]
fn increment_and_decrement_stay_control_changes() {
    let mut t = translation::Translator::new();
    let out = run(
        &mut t,
        &[
            control_change(ControllerNumber::RPN_MSB, 0),
            control_change(ControllerNumber::RPN_LSB, 0),
            control_change(ControllerNumber::new(96).unwrap(), 1),
            control_change(ControllerNumber::new(97).unwrap(), 1),
        ],
    );
    for sent in &out[2..] {
        assert!(
            matches!(
                sent[..],
                [Message::Midi2ChannelVoice(
                    _,
                    midi2::ChannelVoice::ControlChange { .. }
                )]
            ),
            "{sent:?}"
        );
    }
}

/// **`reset_group` forgets one Group's half-sent sequence and no other's** (M2-104
/// section 2.1.2: a Group is a channel space of its own). RPN 0/0 is selected
/// on channel 0 of Groups 1 and 2; Group 2 is reset; a Data Entry then
/// completes Group 1's sequence, and Group 2's finds no select to complete.
/// Spec: m2-104/2.1.2#2
#[test]
fn reset_group_forgets_that_groups_selection_alone() {
    let mut t = translation::Translator::new();
    let (g1, g2) = (
        Address {
            group: Group::new(0).unwrap(),
            channel: MidiChannel::new(0).unwrap(),
        },
        Address {
            group: Group::new(1).unwrap(),
            channel: MidiChannel::new(0).unwrap(),
        },
    );
    for a in [g1, g2] {
        let _ = t.push(cc_on(a, ControllerNumber::RPN_MSB, 0));
        let _ = t.push(cc_on(a, ControllerNumber::RPN_LSB, 0));
    }
    t.reset_group(Group::new(1).unwrap());
    let entry = |t: &mut translation::Translator, a: Address| {
        let _ = t.push(cc_on(a, ControllerNumber::DATA_ENTRY_MSB, 12));
        t.push(cc_on(a, ControllerNumber::DATA_ENTRY_LSB, 0))
            .packet()
    };
    let kept = entry(&mut t, g1).map(|u| u.decode());
    assert!(
        matches!(
            kept,
            Some(Ok(Message::Midi2ChannelVoice(
                _,
                midi2::ChannelVoice::RegisteredController { .. }
            )))
        ),
        "{kept:?}"
    );
    let gone = entry(&mut t, g2).map(|u| u.decode());
    assert!(
        !matches!(
            gone,
            Some(Ok(Message::Midi2ChannelVoice(
                _,
                midi2::ChannelVoice::RegisteredController { .. }
            )))
        ),
        "{gone:?}"
    );
}

/// Appendix D.3.3: a 14-bit controller's MSB (1 to 31) and LSB (33 to 63) are
/// not merged into one 32-bit value: each is its own Control Change, upscaled
/// on its own, and neither is a relative controller.
/// Spec: m2-104/d.3.3#1, m2-104/d.3.3#2
#[test]
fn a_14_bit_controller_pair_stays_two_control_changes() {
    let mut t = translation::Translator::new();
    let control = |number: u8, value: u32| {
        Message::Midi2ChannelVoice(
            ADDRESS,
            midi2::ChannelVoice::ControlChange {
                controller: ControllerNumber::new(number).unwrap(),
                value: ControlValue::new(value),
            },
        )
    };
    let out = run(
        &mut t,
        &[
            control_change(ControllerNumber::new(1).unwrap(), 64),
            control_change(ControllerNumber::new(33).unwrap(), 127),
            control_change(ControllerNumber::new(31).unwrap(), 0),
            control_change(ControllerNumber::new(63).unwrap(), 64),
        ],
    );
    assert_eq!(
        out,
        vec![
            vec![control(1, 0x8000_0000)],
            vec![control(33, 0xFFFF_FFFF)],
            vec![control(31, 0)],
            vec![control(63, 0x8000_0000)],
        ]
    );
}

/// **D.1.5 up-scaling needs no special case**: the near-zero 7-bit value 1
/// upscales above 0 (to 0x0200 at 16 bits, D.1.3's `1 << 9`) and the near-maximum
/// 126 below 0xFFFF (to 0xFDF7, from the scaleUp7to16 code), so a value never
/// lands on an extreme it was not.
/// Spec: m2-104/d.1.5#1
#[test]
fn near_extreme_midi_1_values_translate_off_the_extremes() {
    let mut t = translation::Translator::new();
    for (velocity, wide) in [(1, 0x0200), (126, 0xFDF7), (127, 0xFFFF)] {
        let on = Message::midi1(
            ADDRESS,
            tutti_midi1::channel_voice::Message::note_on(
                NoteNumber::new(60).unwrap(),
                U7::new(velocity).unwrap(),
            ),
        );
        let out = t.push(on.into()).packet().and_then(|u| u.decode().ok());
        assert!(
            matches!(out, Some(Message::Midi2ChannelVoice(_, midi2::ChannelVoice::NoteOn { velocity, .. })) if velocity.get() == wide),
            "{velocity}: {out:?}"
        );
    }
}

/// **The latest CC 6 is kept across a new parameter select** (D.3.3: the Default Translation keeps
/// the last CC 6, 98, 99, 100 and 101): after RPN 0/0 is sent with CC 6 = 12, a select of RPN 0/1
/// and a CC 38 alone is RPN 0/1 at MSB 12.
/// Spec: m2-104/d.3.3#6
#[test]
fn the_latest_cc_6_is_kept_across_a_select() {
    let mut t = translation::Translator::new();
    let out = run(
        &mut t,
        &[
            control_change(ControllerNumber::RPN_MSB, 0),
            control_change(ControllerNumber::RPN_LSB, 0),
            control_change(ControllerNumber::DATA_ENTRY_MSB, 12),
            control_change(ControllerNumber::DATA_ENTRY_LSB, 50),
            control_change(ControllerNumber::RPN_LSB, 1),
            control_change(ControllerNumber::DATA_ENTRY_LSB, 7),
        ],
    );
    assert_eq!(out[3], vec![registered(0, 0, zero_extended(12, 50))]);
    assert_eq!(out[4], vec![]);
    assert_eq!(out[5], vec![registered(0, 1, zero_extended(12, 7))]);
}

/// A CC 38 with no CC 6 ever received has no MSB to pair with, so it waits for the CC 6 (the
/// translation sends once nothing is missing from the RPN or NRPN, D.3.3).
/// Spec: m2-104/d.3.3#7
#[test]
fn a_cc_38_with_no_cc_6_yet_waits_for_one() {
    let mut t = translation::Translator::new();
    let out = run(
        &mut t,
        &[
            control_change(ControllerNumber::NRPN_MSB, 3),
            control_change(ControllerNumber::NRPN_LSB, 4),
            control_change(ControllerNumber::DATA_ENTRY_LSB, 9),
            control_change(ControllerNumber::DATA_ENTRY_MSB, 2),
        ],
    );
    assert_eq!(out[2], vec![]);
    assert_eq!(out[3], vec![assignable(3, 4, ((2 << 7) | 9) << 18)]);
}

/// `reset` forgets every selection and Bank Select of every group and sends nothing; `finish`
/// sends what still waits and nothing else.
/// Spec: m2-104/d.3.3#5, m2-104/d.3.4#1
#[test]
fn reset_forgets_every_group_and_flush_sends_what_waits() {
    let other = Address {
        group: Group::new(9).unwrap(),
        channel: MidiChannel::new(2).unwrap(),
    };
    let feed = |t: &mut translation::Translator| {
        for ump in [
            control_change(ControllerNumber::RPN_MSB, 0),
            control_change(ControllerNumber::RPN_LSB, 0),
            control_change(ControllerNumber::DATA_ENTRY_MSB, 12),
            cc_on(other, ControllerNumber::BANK_SELECT, 1),
        ] {
            assert_eq!(t.push(ump).packet(), None);
        }
    };
    let mut t = translation::Translator::new();
    feed(&mut t);
    t.reset();
    let mut sent: Vec<Ump> = Vec::new();
    t.flush(&mut sent);
    assert_eq!(sent.len(), 0, "reset drops the waiting CC 6");
    // The Bank Select is forgotten too: the Program Change carries no bank.
    let program: Ump = Message::midi1(
        other,
        tutti_midi1::channel_voice::Message::ProgramChange(U7::new(3).unwrap()),
    )
    .into();
    assert_eq!(
        t.push(program).packet().unwrap().decode().unwrap(),
        Message::Midi2ChannelVoice(
            other,
            midi2::ChannelVoice::ProgramChange {
                program: U7::new(3).unwrap(),
                bank: None
            }
        )
    );

    let mut t = translation::Translator::new();
    feed(&mut t);
    let mut flushed: Vec<Ump> = Vec::new();
    t.flush(&mut flushed);
    let sent: Vec<Message> = flushed.iter().map(|ump| ump.decode().unwrap()).collect();
    assert_eq!(sent, [registered(0, 0, zero_extended(12, 0))]);
}

/// **A call sends at most one packet, and a Control Change the translation does not absorb
/// converts** (the `debug_assert`s of `translate` and of its conversion fail the test
/// otherwise): every controller number, at every value class, in every state a sequence can be in.
/// Spec: m2-104/d.3.3#1
#[test]
fn every_control_change_in_every_state_is_one_packet_at_most() {
    let selects = [
        (ControllerNumber::RPN_MSB, 0),
        (ControllerNumber::RPN_LSB, 0),
        (ControllerNumber::NRPN_MSB, 1),
        (ControllerNumber::NRPN_LSB, 2),
    ];
    // A state is a prefix of messages: nothing, a select, a select with a CC 6, a select with a
    // CC 38 alone, and a select with both.
    let states: [&[(ControllerNumber, u8)]; 5] = [
        &[],
        &selects[..2],
        &[
            selects[0],
            selects[1],
            (ControllerNumber::DATA_ENTRY_MSB, 5),
        ],
        &[
            selects[2],
            selects[3],
            (ControllerNumber::DATA_ENTRY_LSB, 6),
        ],
        &[
            selects[0],
            selects[1],
            (ControllerNumber::DATA_ENTRY_MSB, 5),
            (ControllerNumber::DATA_ENTRY_LSB, 6),
        ],
    ];
    for state in states {
        for controller in 0..=127u8 {
            for value in [0, 63, 64, 127] {
                let mut t = translation::Translator::new();
                for &(c, v) in state {
                    let _ = t.push(control_change(c, v));
                }
                let controller = ControllerNumber::new(controller).unwrap();
                let sent = t.push(control_change(controller, value)).packet();
                // A controller no sequence, bank or prefix absorbs comes out as the Control Change
                // of the same controller; an absorbed one is a Control Change in no state.
                let absorbed = [0, 6, 32, 38, 88, 98, 99, 100, 101].contains(&controller.get());
                let expected = (!absorbed).then(|| {
                    Message::Midi2ChannelVoice(
                        ADDRESS,
                        midi2::ChannelVoice::control_change(
                            controller,
                            ControlValue::from(U7::new(value).unwrap()),
                        ),
                    )
                });
                let decoded = sent.map(|ump| ump.decode().unwrap());
                if absorbed {
                    assert!(
                        !matches!(
                            decoded,
                            Some(Message::Midi2ChannelVoice(
                                _,
                                midi2::ChannelVoice::ControlChange { .. }
                            ))
                        ),
                        "{controller:?} {value}"
                    );
                } else {
                    assert_eq!(decoded, expected, "{controller:?} {value}");
                }
            }
        }
    }
}

/// **A CC 6 or a CC 38 that a reset or a Reset All Controllers discards is counted once in
/// `losses`**, as is a Data Entry the Null Function leaves untranslated (D.3.3), and `reset`
/// keeps the count. A sequence that was sent and a select with no Data Entry are no loss.
/// Spec: m2-104/d.3.3#1
#[test]
fn a_waiting_data_entry_that_a_reset_discards_is_counted() {
    let other = Address {
        group: Group::new(9).unwrap(),
        channel: MidiChannel::new(2).unwrap(),
    };
    let select = |t: &mut translation::Translator, at| {
        for (controller, value) in [
            (ControllerNumber::RPN_MSB, 0),
            (ControllerNumber::RPN_LSB, 0),
        ] {
            assert_eq!(t.push(cc_on(at, controller, value)).packet(), None);
        }
    };
    let mut t = translation::Translator::new();
    assert_eq!(t.losses(), Losses::ZERO);

    // A select alone, and a Data Entry the Null Function leaves untranslated.
    select(&mut t, ADDRESS);
    for (controller, value) in [
        (ControllerNumber::RPN_MSB, 127),
        (ControllerNumber::RPN_LSB, 127),
    ] {
        assert_eq!(t.push(cc_on(ADDRESS, controller, value)).packet(), None);
    }
    assert_eq!(
        t.push(control_change(ControllerNumber::DATA_ENTRY_MSB, 5))
            .packet(),
        None
    );
    t.reset();
    assert_eq!(t.losses(), Losses::lost(1), "nothing comes of it");

    // A CC 6 waiting on one channel and a CC 38 waiting on another.
    select(&mut t, ADDRESS);
    assert_eq!(
        t.push(control_change(ControllerNumber::DATA_ENTRY_MSB, 5))
            .packet(),
        None
    );
    select(&mut t, other);
    assert_eq!(
        t.push(cc_on(other, ControllerNumber::DATA_ENTRY_LSB, 5))
            .packet(),
        None
    );
    t.reset_group(other.group);
    assert_eq!(t.losses(), Losses::lost(2));
    t.reset();
    assert_eq!(t.losses(), Losses::lost(3), "reset keeps the count");

    // A sequence already sent is not waiting.
    select(&mut t, ADDRESS);
    assert_eq!(
        t.push(control_change(ControllerNumber::DATA_ENTRY_MSB, 5))
            .packet(),
        None
    );
    assert!(
        t.push(control_change(ControllerNumber::DATA_ENTRY_LSB, 5))
            .packet()
            .is_some()
    );
    t.reset();
    assert_eq!(t.losses(), Losses::lost(3));

    // Reset All Controllers discards the waiting CC 6 and passes on as a Control Change.
    select(&mut t, ADDRESS);
    assert_eq!(
        t.push(control_change(ControllerNumber::DATA_ENTRY_MSB, 5))
            .packet(),
        None
    );
    let passed = t
        .push(control_change(ControllerNumber::RESET_ALL_CONTROLLERS, 0))
        .packet()
        .unwrap();
    assert!(matches!(
        passed.decode(),
        Ok(Message::Midi2ChannelVoice(
            _,
            midi2::ChannelVoice::ControlChange { .. }
        ))
    ));
    assert_eq!(t.losses(), Losses::lost(4));
    let mut waiting: Vec<Ump> = Vec::new();
    t.flush(&mut waiting);
    assert!(waiting.is_empty());
}

/// M2-104 Appendix D.3.3: Data Increment passes through as a Control Change, and the
/// registered parameter it steps in a MIDI 1.0 receiver is the one selected; none after an
/// NRPN select, the Null Function, or on a channel that selected nothing.
#[test]
fn the_selected_registered_parameter_is_read_from_the_translator() {
    let mut t = translation::Translator::new();
    assert_eq!(t.selected_registered(ADDRESS), None);
    run(
        &mut t,
        &[
            control_change(ControllerNumber::RPN_MSB, 0),
            control_change(ControllerNumber::RPN_LSB, 3),
            control_change(ControllerNumber::DATA_INCREMENT, 0),
        ],
    );
    assert_eq!(
        t.selected_registered(ADDRESS),
        Some(Rpn::TUNING_PROGRAM_SELECT)
    );
    run(&mut t, &[control_change(ControllerNumber::NRPN_MSB, 1)]);
    assert_eq!(t.selected_registered(ADDRESS), None);
    run(
        &mut t,
        &[
            control_change(ControllerNumber::RPN_MSB, 127),
            control_change(ControllerNumber::RPN_LSB, 127),
        ],
    );
    assert_eq!(t.selected_registered(ADDRESS), None);
}

/// M2-104 appendix D.3.3 p.104: the Null Function, both bytes 7F, is not translated, and Data
/// Entry after it names no parameter.
///
/// Spec: m2-104/d.3.3
#[test]
fn the_null_function_and_the_data_entry_after_it_translate_to_nothing() {
    for (msb, lsb) in [
        (ControllerNumber::RPN_MSB, ControllerNumber::RPN_LSB),
        (ControllerNumber::NRPN_MSB, ControllerNumber::NRPN_LSB),
    ] {
        let mut t = translation::Translator::new();
        let out = run(
            &mut t,
            &[
                control_change(msb, 127),
                control_change(lsb, 127),
                control_change(ControllerNumber::DATA_ENTRY_MSB, 12),
                control_change(ControllerNumber::DATA_ENTRY_LSB, 50),
            ],
        );
        assert_eq!(out, vec![vec![]; 4]);
    }
}

/// MIDI 1.0 System Reset returns a device to its power-up condition, where no parameter is
/// selected and no bank or velocity prefix has arrived. On every channel of its Group, what
/// follows it takes nothing from before it; another Group keeps what it had.
/// Spec: m1/rx/system-reset-parameters, m2-104/2.1.2#4
#[test]
fn system_reset_forgets_its_groups_selection_data_entry_bank_and_prefix() {
    let on = |group: u8, channel: u8| Address {
        group: Group::new(group).unwrap(),
        channel: MidiChannel::new(channel).unwrap(),
    };
    let (here, waiting, elsewhere) = (on(0, 0), on(0, 15), on(1, 0));
    let note = NoteNumber::new(60).unwrap();
    let midi1 = |at, voice| Ump::from(Message::Midi1ChannelVoice(at, voice));
    let program = tutti_midi1::channel_voice::Message::ProgramChange(U7::new(9).unwrap());
    let note_on = tutti_midi1::channel_voice::Message::note_on(note, U7::new(64).unwrap());
    let reset: Ump = Message::System(
        Group::new(0).unwrap(),
        system::Message::RealTime(RealTime::Reset),
    )
    .into();

    let mut t = translation::Translator::new();
    for at in [here, elsewhere] {
        for (controller, value) in [
            (ControllerNumber::RPN_MSB, 0),
            (ControllerNumber::RPN_LSB, 0),
            (ControllerNumber::DATA_ENTRY_MSB, 12),
            (ControllerNumber::DATA_ENTRY_LSB, 0),
            (ControllerNumber::BANK_SELECT, 3),
            (ControllerNumber::HIGH_RESOLUTION_VELOCITY_PREFIX, 127),
        ] {
            let _ = t.push(cc_on(at, controller, value));
        }
    }
    // A CC 6 with no CC 38 yet, on the last channel of the Group.
    for (controller, value) in [
        (ControllerNumber::NRPN_MSB, 1),
        (ControllerNumber::NRPN_LSB, 2),
        (ControllerNumber::DATA_ENTRY_MSB, 5),
    ] {
        assert_eq!(t.push(cc_on(waiting, controller, value)).packet(), None);
    }

    assert_eq!(
        t.push(reset).packet(),
        Some(reset),
        "the Reset passes through"
    );
    assert_eq!(t.losses(), Losses::lost(1), "the waiting CC 6");
    assert_eq!(t.selected_registered(here), None);

    let mut kept = Vec::new();
    t.flush(&mut kept);
    assert_eq!(kept, [], "nothing waits");
    let out = run(
        &mut t,
        &[
            cc_on(here, ControllerNumber::DATA_ENTRY_MSB, 7),
            cc_on(here, ControllerNumber::DATA_ENTRY_LSB, 0),
            midi1(here, program),
            midi1(here, note_on),
        ],
    );
    let expected_on = |at, velocity| {
        Message::Midi2ChannelVoice(
            at,
            midi2::ChannelVoice::NoteOn {
                note,
                velocity: Velocity::new(velocity),
                attribute: Attribute::NoAttributeData,
            },
        )
    };
    // M2-115 §3: velocity 64 is the centre, 0x8000.
    assert_eq!(
        out,
        vec![
            vec![],
            vec![],
            vec![program_change(here, 9, None)],
            vec![expected_on(here, 0x8000)],
        ]
    );

    // Group 1 still has its selection and its bank.
    assert_eq!(
        t.selected_registered(elsewhere),
        Some(Rpn::PITCH_BEND_SENSITIVITY)
    );
    assert_eq!(
        run(&mut t, &[midi1(elsewhere, program)]),
        vec![vec![program_change(elsewhere, 9, Some((3, 0)))]]
    );
}

/// M2-104 Appendix D.3.3 suggests a short timeout after a CC 6 with no CC 38: the setting is sent
/// with an LSB of 0 once it has passed, and not before. A CC 38 in time ends the wait, a later
/// CC 6 starts it anew, and each channel has its own.
///
/// Spec: m2-104/d.3.3#6
#[test]
fn a_timed_translator_sends_a_lone_data_entry_msb_at_its_deadline() {
    use ControllerNumber as C;
    let start = std::time::Instant::now();
    let at = |micros| start + core::time::Duration::from_micros(micros);
    let timeout = core::time::Duration::from_micros(500);
    let other = Address {
        channel: MidiChannel::new(1).unwrap(),
        ..ADDRESS
    };
    let cc = |address, controller, value| {
        let change = channel_voice::Message::control_change(controller, U7::new(value).unwrap());
        Ump::from(Message::Midi1ChannelVoice(address, change))
    };
    let mut t = translation::TimedTranslator::new(timeout);
    for address in [ADDRESS, other] {
        for (controller, value) in [(C::RPN_MSB, 0), (C::RPN_LSB, 0)] {
            assert_eq!(t.push(cc(address, controller, value), at(0)), [None, None]);
        }
    }
    assert_eq!(t.deadline(), None);
    assert_eq!(
        t.push(cc(ADDRESS, C::DATA_ENTRY_MSB, 12), at(100)),
        [None, None]
    );
    assert_eq!(
        t.push(cc(other, C::DATA_ENTRY_MSB, 7), at(200)),
        [None, None]
    );
    assert_eq!(t.deadline(), Some(at(600)));
    assert_eq!(t.pop_due(at(599)), None);
    let (due, packet) = t.pop_due(at(600)).unwrap();
    assert_eq!(due, at(600));
    assert_eq!(packet.decode().unwrap(), registered(0, 0, 12 << 25));
    assert_eq!(t.pop_due(at(600)), None);
    assert_eq!(t.deadline(), Some(at(700)));
    let [due, sent] = t.push(cc(other, C::DATA_ENTRY_LSB, 0), at(650));
    assert!(due.is_none() && sent.is_some());
    assert_eq!(t.deadline(), None);

    // A later CC 6 sends the one before it and waits from its own arrival.
    assert_eq!(
        t.push(cc(ADDRESS, C::DATA_ENTRY_MSB, 2), at(1_000)),
        [None, None]
    );
    let [due, sent] = t.push(cc(ADDRESS, C::DATA_ENTRY_MSB, 3), at(1_400));
    assert!(due.is_none() && sent.is_some());
    assert_eq!(t.deadline(), Some(at(1_900)));
    t.reset_group(ADDRESS.group);
    assert_eq!(t.deadline(), None);
    assert_eq!(t.losses(), Losses::lost(1));
}

/// The channels whose MSB waits, each with its value, its place and its time.
fn selected(timeout: u64) -> translation::TimedTranslator<u64, u64> {
    let mut t = translation::TimedTranslator::new(timeout);
    for address in waiting_addresses() {
        for controller in [ControllerNumber::RPN_MSB, ControllerNumber::RPN_LSB] {
            assert_eq!(t.push(control_on(address, controller, 0), 0), [None, None]);
        }
    }
    t
}

fn waiting_addresses() -> [Address; 3] {
    let at = |group, channel| Address {
        group: Group::new(group).unwrap(),
        channel: MidiChannel::new(channel).unwrap(),
    };
    [at(15, 15), at(0, 0), at(0, 7)]
}

fn control_on(address: Address, controller: ControllerNumber, value: u8) -> Ump {
    let change = channel_voice::Message::control_change(controller, U7::new(value).unwrap());
    Ump::from(Message::Midi1ChannelVoice(address, change))
}

fn entry(address: Address, value: u8) -> Ump {
    control_on(address, ControllerNumber::DATA_ENTRY_MSB, value)
}

/// The channel and the 7-bit value of a setting sent, with its time.
fn setting((at, packet): (u64, Ump)) -> (u64, Address, u32) {
    let Ok(Message::Midi2ChannelVoice(
        address,
        midi2::ChannelVoice::RegisteredController { value, .. },
    )) = packet.decode()
    else {
        panic!("{packet:?}");
    };
    (at, address, value.get() >> 25)
}

fn drain(t: &mut translation::TimedTranslator<u64, u64>, now: u64) -> Vec<(u64, Address, u32)> {
    core::iter::from_fn(|| t.pop_due(now))
        .map(setting)
        .collect()
}

/// What is due comes out earliest first, equal deadlines in the order pushed, whatever the
/// channels' numbers, and a CC 6 again moves its channel to the end.
#[test]
fn what_is_due_comes_out_in_the_order_it_fell_due() {
    let [high, low, middle] = waiting_addresses();
    let mut t = selected(100);
    for (address, value, now) in [(high, 1, 0), (low, 2, 5), (middle, 3, 5)] {
        let _ = t.push(entry(address, value), now);
    }
    assert_eq!(t.deadline(), Some(100));
    let [due, sent] = t.push(entry(high, 4), 50);
    assert!(due.is_none());
    assert_eq!(sent.map(setting), Some((50, high, 1)));
    assert_eq!(t.deadline(), Some(105));
    assert_eq!(
        drain(&mut t, 1_000),
        [(105, low, 2), (105, middle, 3), (150, high, 4)]
    );
    assert_eq!(t.deadline(), None);
}

/// What comes out of a channel is the same whether or not what was due was taken before the
/// next packet: the due value first, then the packet, read after it.
#[test]
fn a_due_value_comes_before_the_next_packet_of_its_channel_taken_or_not() {
    let [address, ..] = waiting_addresses();
    let next = [
        control_on(address, ControllerNumber::DATA_ENTRY_LSB, 9),
        entry(address, 8),
        control_on(address, ControllerNumber::CHANNEL_VOLUME, 7),
        control_on(address, ControllerNumber::RPN_LSB, 1),
        control_on(address, ControllerNumber::RESET_ALL_CONTROLLERS, 0),
    ];
    for packet in next {
        let heard = |take_first: bool| {
            let mut t = selected(100);
            let _ = t.push(entry(address, 5), 0);
            let mut heard = Vec::new();
            if take_first {
                heard.extend(t.pop_due(200));
            }
            heard.extend(t.push(packet, 200).into_iter().flatten());
            heard.extend(core::iter::from_fn(|| t.pop_due(1_000)));
            heard
        };
        let taken = heard(true);
        assert_eq!(setting(taken[0]), (100, address, 5));
        assert_eq!(heard(false), taken, "{packet:?}");
    }
}

/// A time that goes back gives a deadline earlier than one before it: it waits for that one and
/// follows it, with its own deadline, and nothing is lost.
#[test]
fn a_time_that_goes_back_waits_for_what_was_pushed_before() {
    let [first, second, _] = waiting_addresses();
    let mut t = selected(100);
    let _ = t.push(entry(first, 1), 500);
    let _ = t.push(entry(second, 2), 10);
    assert_eq!(t.deadline(), Some(600));
    assert_eq!(drain(&mut t, 599), []);
    assert_eq!(drain(&mut t, 600), [(600, first, 1), (110, second, 2)]);
    assert_eq!(t.losses(), Losses::ZERO);
}

/// What a `flush`, a `reset_group` and a System Reset take is no longer due.
#[test]
fn what_is_flushed_or_reset_is_no_longer_due() {
    let [high, low, middle] = waiting_addresses();
    let waiting = || {
        let mut t = selected(100);
        // The Group that is reset has the earlier deadlines.
        for (address, now) in [(low, 0), (middle, 0), (high, 10)] {
            let _ = t.push(entry(address, 1), now);
        }
        t
    };
    let mut t = waiting();
    let mut out = Vec::new();
    t.flush(&mut out);
    assert_eq!((out.len(), t.deadline()), (3, None));

    let mut t = waiting();
    t.reset_group(low.group);
    assert_eq!(t.deadline(), Some(110));
    assert_eq!(drain(&mut t, 110), [(110, high, 1)]);

    let mut t = waiting();
    let reset = system::Message::RealTime(system::RealTime::Reset);
    let _ = t.push(Ump::from(Message::System(low.group, reset)), 50);
    assert_eq!(t.deadline(), Some(110));
    assert_eq!(drain(&mut t, 110), [(110, high, 1)]);
    assert_eq!(t.losses(), Losses::lost(2));
}

/// M2-104 appendix D.3.3 translates no Data Entry after the Null Function (RPN 127/127) or with
/// nothing selected, and a MIDI 2.0 receiver ignores Control Change 6 (section 7.4.6): nothing
/// comes of either, and each is counted. A select, a Data Entry that waits, a Bank Select and a
/// High Resolution Velocity Prefix (CA-031) are part of a later message.
#[test]
fn a_packet_is_given_kept_or_discarded() {
    let mut t = translation::Translator::new();
    let entry = control_change(ControllerNumber::DATA_ENTRY_MSB, 2);
    let fine = control_change(ControllerNumber::DATA_ENTRY_LSB, 5);
    assert_eq!(t.push(entry), translation::Pushed::Discarded);
    assert_eq!(t.push(fine), translation::Pushed::Discarded);
    for number in [ControllerNumber::RPN_MSB, ControllerNumber::RPN_LSB] {
        assert_eq!(
            t.push(control_change(number, 127)),
            translation::Pushed::Kept
        );
    }
    assert_eq!(t.push(entry), translation::Pushed::Discarded);
    assert_eq!(t.losses(), Losses::lost(3));

    for number in [
        ControllerNumber::RPN_MSB,
        ControllerNumber::RPN_LSB,
        ControllerNumber::DATA_ENTRY_MSB,
        ControllerNumber::BANK_SELECT,
        ControllerNumber::HIGH_RESOLUTION_VELOCITY_PREFIX,
    ] {
        assert_eq!(
            t.push(control_change(number, 0)),
            translation::Pushed::Kept,
            "{number:?}"
        );
    }
    assert!(matches!(t.push(fine), translation::Pushed::Packet(_)));
    assert_eq!(t.losses(), Losses::lost(3));

    let ignored =
        midi2::ChannelVoice::control_change(ControllerNumber::DATA_ENTRY_MSB, ControlValue::MAX);
    let ignored = Message::Midi2ChannelVoice(ADDRESS, ignored).into();
    assert_eq!(t.push(ignored), translation::Pushed::Discarded);
    assert_eq!(t.losses(), Losses::lost(4));
}
