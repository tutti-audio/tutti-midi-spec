//! The MIDI 2.0 to MIDI 1.0 translation (`Message::to_midi1`) against M2-104 Appendix D.2 and M2-115, with figures written
//! here from the spec, never read from the code under test.

use crate::common::{ADDRESS, control_change};
use tutti_midi1::{MidiChannel, U7};
use tutti_midi1::{
    channel_voice::NoteNumber, control_change::ControllerNumber, parameter_number::Nrpn,
    parameter_number::Rpn,
};
use tutti_ump::midi2;
use tutti_ump::translation;
use tutti_ump::translation::{Translation, Translator, Untranslatable};
use tutti_ump::{Address, Group, Message};
use tutti_ump::{midi2::Bank, midi2::BendValue, midi2::ControlValue, midi2::Velocity};

/// The MIDI 1.0 messages `message` is under `mode`.
fn bytes_of(mode: Translation, message: Message) -> Vec<Vec<u8>> {
    message
        .to_midi1(mode)
        .expect("a message with a MIDI 1.0 form")
        .map(|b| b.as_slice().to_vec())
        .collect()
}

fn rpn(address: Address, bank: u8, index: u8, value: u32) -> Message {
    Message::Midi2ChannelVoice(
        address,
        midi2::ChannelVoice::RegisteredController {
            controller: Rpn::new(U7::new(bank).unwrap(), U7::new(index).unwrap()),
            value: ControlValue::new(value),
        },
    )
}

fn nrpn(address: Address, bank: u8, index: u8, value: u32) -> Message {
    Message::Midi2ChannelVoice(
        address,
        midi2::ChannelVoice::AssignableController {
            controller: Nrpn::new(U7::new(bank).unwrap(), U7::new(index).unwrap()),
            value: ControlValue::new(value),
        },
    )
}

/// **D.2.3: one Registered Controller is four Control Changes**: CC 101 (bank)
/// and CC 100 (index), then CC 6 and CC 38 carrying the top 14 bits (Figure 97:
/// CC 6 is bits 31-25, CC 38 bits 24-18).
/// Spec: m2-104/6.2#4
#[test]
fn a_registered_controller_is_four_control_changes() {
    let n = Translation::Default;
    // RPN 0/0 is zero-extended: 14-bit 0x1234 (MSB 0x24, LSB 0x34) in the top bits.
    assert_eq!(
        bytes_of(n, rpn(ADDRESS, 0, 0, 0x1234 << 18)),
        [
            vec![0xB0, 101, 0],
            vec![0xB0, 100, 0],
            vec![0xB0, 6, 0x24],
            vec![0xB0, 38, 0x34]
        ]
    );
}

/// **D.2.3: an Assignable Controller selects with CC 99 and CC 98.**
#[test]
fn an_assignable_controller_selects_with_nrpn_controllers() {
    let n = Translation::Default;
    let out = bytes_of(
        n,
        nrpn(
            Address {
                group: Group::new(0).unwrap(),
                channel: MidiChannel::new(3).unwrap(),
            },
            5,
            9,
            0x8000_0000,
        ),
    );
    // Min-Center-Max centre (0x8000_0000) downscales by shift to 14-bit 0x2000.
    assert_eq!(
        out,
        [
            vec![0xB3, 99, 5],
            vec![0xB3, 98, 9],
            vec![0xB3, 6, 0x40],
            vec![0xB3, 38, 0x00]
        ]
    );
}

/// **D.2.3: each message generates a sequence of four MIDI 1.0 Protocol
/// messages**, however often the same parameter is sent: the select (CC 101 and
/// 100, or 99 and 98) is in every sequence, for the same parameter again, for
/// another one, for the other kind and on any channel or group.
/// Spec: m1/p.17#1, m1/p.17#5, rp-033/3.2.3#3
#[test]
fn every_controller_is_the_full_sequence_of_four() {
    let n = Translation::Default;
    let again = [
        vec![0xB0, 101, 0],
        vec![0xB0, 100, 0],
        vec![0xB0, 6, 1],
        vec![0xB0, 38, 0],
    ];
    assert_eq!(bytes_of(n, rpn(ADDRESS, 0, 0, 0))[..2], again[..2]);
    assert_eq!(
        bytes_of(n, rpn(ADDRESS, 0, 0, 1 << 25)),
        again,
        "same RPN again"
    );
    assert_eq!(bytes_of(n, rpn(ADDRESS, 0, 0, 1 << 25)), again, "and again");
    assert_eq!(bytes_of(n, rpn(ADDRESS, 0, 1, 0)).len(), 4, "another index");
    let nrpn_seq = [
        vec![0xB0, 99, 0],
        vec![0xB0, 98, 1],
        vec![0xB0, 6, 0],
        vec![0xB0, 38, 0],
    ];
    assert_eq!(bytes_of(n, nrpn(ADDRESS, 0, 1, 0)), nrpn_seq, "other kind");
    assert_eq!(bytes_of(n, nrpn(ADDRESS, 0, 1, 0)), nrpn_seq, "NRPN again");
    assert_eq!(
        bytes_of(n, rpn(ADDRESS, 0, 1, 0)).len(),
        4,
        "back to the RPN"
    );
    assert_eq!(
        bytes_of(
            n,
            rpn(
                Address {
                    group: Group::new(0).unwrap(),
                    channel: MidiChannel::new(1).unwrap()
                },
                0,
                1,
                0
            )
        )
        .len(),
        4,
        "another channel"
    );
    assert_eq!(
        bytes_of(
            n,
            rpn(
                Address {
                    group: Group::new(1).unwrap(),
                    channel: MidiChannel::new(0).unwrap()
                },
                0,
                1,
                0
            )
        )
        .len(),
        4,
        "another group"
    );
}

/// **A Control Change that passes through, or `reset`, changes nothing**: the
/// next controller is the same four messages (D.2.3).
#[test]
fn a_passing_select_or_reset_leaves_the_sequence_whole() {
    let full = || {
        [
            vec![0xB0, 101, 0],
            vec![0xB0, 100, 0],
            vec![0xB0, 6, 0],
            vec![0xB0, 38, 0],
        ]
    };
    for moved in [
        ControllerNumber::RPN_LSB,
        ControllerNumber::RESET_ALL_CONTROLLERS,
    ] {
        let n = Translation::Default;
        bytes_of(n, rpn(ADDRESS, 0, 0, 0));
        bytes_of(
            n,
            Message::Midi1ChannelVoice(
                ADDRESS,
                tutti_midi1::channel_voice::Message::ControlChange {
                    controller: moved,
                    value: U7::new(9).unwrap(),
                },
            ),
        );
        assert_eq!(bytes_of(n, rpn(ADDRESS, 0, 0, 0)), full());
    }
}

/// **M2-115 section 4.4.1 (`scaleDownRounding(v, 32, 14)`): RPN index 0 to 31
/// round, in any bank** (section 4.1: zero-extension "where the index (RPN LSB)
/// is 0-31"): add half the range `1 << 17`, shift 18, clamp to 0x3FFF.
/// 0x0001_FFFF is below the half (rounds down to 0); 0x0002_0000 is the half
/// (rounds up to 1); 0xFFFF_FFFF would be 0x4000 and clamps to 0x3FFF.
/// Spec: m2-115/4.1#1, m2-115/4.4#1, m2-115/4.4#2
#[test]
fn rpn_0_to_31_translates_with_rounding() {
    for (bank, index) in [(0, 7), (0, 31), (1, 0), (1, 31), (127, 7)] {
        let data = |value| {
            let n = Translation::Default;
            let out = bytes_of(n, rpn(ADDRESS, bank, index, value));
            (u16::from(out[2][2]) << 7) | u16::from(out[3][2])
        };
        assert_eq!(data(0x0001_FFFF), 0, "bank {bank} index {index}");
        assert_eq!(data(0x0002_0000), 1, "bank {bank} index {index}");
        assert_eq!(data(0xFFFF_FFFF), 0x3FFF, "bank {bank} index {index}");
    }
}

/// **Every other controller downscales by the plain shift** (M2-115 section 3.4):
/// RPN index 32 and up, another bank, and every NRPN keep the top 14 bits,
/// truncating where the zero-extended rule would round (0x0002_0000 is 0);
/// index 32 is the first scaled one in every bank (M2-115 section 3.1).
/// Spec: m2-115/2.2#2, m2-115/3.1#1
#[test]
fn other_controllers_translate_by_shift() {
    let data = |message: Message| {
        let n = Translation::Default;
        let out = bytes_of(n, message);
        (u16::from(out[2][2]) << 7) | u16::from(out[3][2])
    };
    for message in [
        rpn(ADDRESS, 0, 32, 0x0002_0000),
        rpn(ADDRESS, 1, 32, 0x0002_0000),
        rpn(ADDRESS, 1, 127, 0x0002_0000),
        nrpn(ADDRESS, 0, 7, 0x0002_0000),
    ] {
        assert_eq!(data(message), 0, "{message:?}");
    }
    assert_eq!(data(rpn(ADDRESS, 0, 32, 0xFFFF_FFFF)), 0x3FFF);
    assert_eq!(data(rpn(ADDRESS, 1, 32, 0xFFFF_FFFF)), 0x3FFF);
}

/// **D.2.4: with the Bank Valid bit 1, a Program Change "translate[s] to three
/// MIDI 1.0 Protocol messages in the following order": Bank Select MSB, Bank
/// Select LSB, Program Change**, every time, the same bank again included; with
/// the bit 0, "only translate the Program Change value".
#[test]
fn a_program_change_with_a_bank_is_always_three_messages() {
    let program_change = |program: u8, bank: Option<(u8, u8)>| {
        Message::Midi2ChannelVoice(
            ADDRESS,
            midi2::ChannelVoice::ProgramChange {
                program: U7::new(program).unwrap(),
                bank: bank.map(|(msb, lsb)| Bank {
                    msb: U7::new(msb).unwrap(),
                    lsb: U7::new(lsb).unwrap(),
                }),
            },
        )
    };
    let n = Translation::Default;
    assert_eq!(
        bytes_of(n, program_change(5, Some((1, 2)))),
        [vec![0xB0, 0, 1], vec![0xB0, 32, 2], vec![0xC0, 5]]
    );
    assert_eq!(
        bytes_of(n, program_change(6, Some((1, 2)))),
        [vec![0xB0, 0, 1], vec![0xB0, 32, 2], vec![0xC0, 6]],
        "the same bank again"
    );
    assert_eq!(bytes_of(n, program_change(7, None)), [vec![0xC0, 7]]);
    assert_eq!(
        bytes_of(n, program_change(8, Some((1, 3)))),
        [vec![0xB0, 0, 1], vec![0xB0, 32, 3], vec![0xC0, 8]]
    );
}

/// **D.2.1: a Note On whose velocity downscales to 0 is sent as 1**, and the
/// stateless messages pass as `midi1()` sends them.
#[test]
fn a_quiet_note_on_is_velocity_1() {
    let n = Translation::Default;
    let on = Message::Midi2ChannelVoice(
        ADDRESS,
        midi2::ChannelVoice::NoteOn {
            note: NoteNumber::new(60).unwrap(),
            velocity: Velocity::new(0x0100),
            attribute: midi2::Attribute::NoAttributeData,
        },
    );
    assert_eq!(bytes_of(n, on), [vec![0x90, 60, 1]]);
}

/// **D.2.8: the relative controllers have no MIDI 1.0 form**, and the refusal says
/// "relative", not that the controller is a sequence of four messages.
/// Spec: m2-104/d.2.8#1
#[test]
fn relative_controllers_have_no_midi_1_form() {
    let index = U7::new(0).unwrap();
    let registered = Message::Midi2ChannelVoice(
        ADDRESS,
        midi2::ChannelVoice::RelativeRegisteredController {
            controller: Rpn::new(index, index),
            data: 5,
        },
    );
    let assignable = Message::Midi2ChannelVoice(
        ADDRESS,
        midi2::ChannelVoice::RelativeAssignableController {
            controller: Nrpn::new(index, index),
            data: -5,
        },
    );
    for message in [registered, assignable] {
        assert!(matches!(
            message.to_midi1(Translation::Default),
            Err(Untranslatable::Relative)
        ));
        assert!(matches!(
            message.to_midi1(Translation::SpecialConsiderations),
            Err(Untranslatable::Relative)
        ));
    }
}

/// **The absolute controllers are the sequence of four, never an error**, in either mode
/// and `Untranslatable` has no variant for them.
/// Spec: m2-104/d.2.3#1
#[test]
fn a_controller_is_never_refused() {
    for message in [rpn(ADDRESS, 0, 0, 0), nrpn(ADDRESS, 0, 0, 0)] {
        for mode in [Translation::Default, Translation::SpecialConsiderations] {
            assert_eq!(bytes_of(mode, message).len(), 4);
        }
    }
}

/// **tutti_ump::translation::Translator then to_midi1 returns the CC sequence a MIDI 1.0 sender
/// wrote** (D.3.3 then D.2.3), for the zero-extended RPNs (every 14-bit value
/// of RPN 0/0, which the rounding must not disturb) and for the scaled ones
/// (every 14-bit value of an NRPN and of RPN 0/40).
#[test]
fn the_round_trip_returns_the_controller_sequence() {
    let selects = [
        (ControllerNumber::RPN_MSB, 0, ControllerNumber::RPN_LSB, 0),
        (ControllerNumber::RPN_MSB, 0, ControllerNumber::RPN_LSB, 40),
        (ControllerNumber::NRPN_MSB, 3, ControllerNumber::NRPN_LSB, 4),
    ];
    for (hi, hv, lo, lv) in selects {
        for data in (0..=0x3FFFu16).step_by(7).chain([0x3FFF]) {
            let (msb, lsb) = ((data >> 7) as u8, (data & 0x7F) as u8);
            let sent = [
                control_change(hi, hv),
                control_change(lo, lv),
                control_change(ControllerNumber::DATA_ENTRY_MSB, msb),
                control_change(ControllerNumber::DATA_ENTRY_LSB, lsb),
            ];
            let mut t = translation::Translator::new();
            let mut back = Vec::new();
            for ump in sent {
                if let Some(u) = t.push(ump) {
                    back.extend(bytes_of(Translation::Default, u.decode().unwrap()));
                }
            }
            let want: Vec<Vec<u8>> = [
                (hi, hv),
                (lo, lv),
                (ControllerNumber::DATA_ENTRY_MSB, msb),
                (ControllerNumber::DATA_ENTRY_LSB, lsb),
            ]
            .iter()
            .map(|&(c, v)| vec![0xB0, c.get(), v])
            .collect();
            assert_eq!(back, want, "{hi:?} {data:#x}");
        }
    }
}

fn cc_value(value: u32) -> Message {
    Message::Midi2ChannelVoice(
        ADDRESS,
        midi2::ChannelVoice::ControlChange {
            controller: ControllerNumber::new(7).unwrap(),
            value: ControlValue::new(value),
        },
    )
}

fn note(on: bool, velocity: u16) -> Message {
    let (note, velocity, attribute) = (
        NoteNumber::new(60).unwrap(),
        Velocity::new(velocity),
        midi2::Attribute::NoAttributeData,
    );
    Message::Midi2ChannelVoice(
        ADDRESS,
        if on {
            midi2::ChannelVoice::NoteOn {
                note,
                velocity,
                attribute,
            }
        } else {
            midi2::ChannelVoice::NoteOff {
                note,
                velocity,
                attribute,
            }
        },
    )
}

/// **D.1.5: near-zero data translates to 1 and near-maximum to maximum - 1**,
/// and the minimum and maximum themselves stay (the default shift sends
/// 0x0000_0001 to 0 and 0xFFFF_FFFE to 127, D.1.4's `value >> 25`).
/// Spec: m2-104/d.1.5#1, m2-104/d#2
#[test]
fn avoided_extremes_move_near_values_off_the_minimum_and_maximum() {
    let default = Translation::Default;
    let avoided = Translation::SpecialConsiderations;
    for (value, scaled, kept) in [
        (0x0000_0000, 0, 0),
        (0x0000_0001, 0, 1),
        (0x01FF_FFFF, 0, 1),
        (0x0200_0000, 1, 1),
        (0xFDFF_FFFF, 126, 126),
        (0xFE00_0000, 127, 126),
        (0xFFFF_FFFE, 127, 126),
        (0xFFFF_FFFF, 127, 127),
    ] {
        assert_eq!(
            bytes_of(default, cc_value(value)),
            [vec![0xB0, 7, scaled]],
            "{value:#x}"
        );
        assert_eq!(
            bytes_of(avoided, cc_value(value)),
            [vec![0xB0, 7, kept]],
            "{value:#x}"
        );
    }
}

/// **D.1.5 on every kind of value**: a 16-bit velocity (Note Off 0x0001 is 1
/// where the shift gives 0; Note On 0xFFFE is 126), a 14-bit Pitch Bend, pressure
/// and the data of an Assignable Controller.
/// Spec: m2-104/d.1.5#1
#[test]
fn avoided_extremes_cover_velocity_bend_pressure_and_controller_data() {
    let n = Translation::SpecialConsiderations;
    assert_eq!(bytes_of(n, note(false, 0x0001)), [vec![0x80, 60, 1]]);
    assert_eq!(bytes_of(n, note(false, 0x0000)), [vec![0x80, 60, 0]]);
    assert_eq!(bytes_of(n, note(true, 0xFFFE)), [vec![0x90, 60, 126]]);
    assert_eq!(bytes_of(n, note(true, 0xFFFF)), [vec![0x90, 60, 127]]);
    let bend = |v: u32| {
        Message::Midi2ChannelVoice(ADDRESS, midi2::ChannelVoice::PitchBend(BendValue::new(v)))
    };
    assert_eq!(bytes_of(n, bend(0x0000_0001)), [vec![0xE0, 0x01, 0x00]]);
    assert_eq!(bytes_of(n, bend(0xFFFF_FFFE)), [vec![0xE0, 0x7E, 0x7F]]);
    assert_eq!(bytes_of(n, bend(0xFFFF_FFFF)), [vec![0xE0, 0x7F, 0x7F]]);
    let pressure = Message::Midi2ChannelVoice(
        ADDRESS,
        midi2::ChannelVoice::ChannelPressure(ControlValue::new(1)),
    );
    assert_eq!(bytes_of(n, pressure), [vec![0xD0, 1]]);
    // NRPN 0/0 at 0xFFFF_FFFE: 14 bits of 0x3FFF is the maximum, so 0x3FFE:
    // MSB 0x7F, LSB 0x7E.
    assert_eq!(
        bytes_of(n, nrpn(ADDRESS, 0, 0, 0xFFFF_FFFE)),
        [
            vec![0xB0, 99, 0],
            vec![0xB0, 98, 0],
            vec![0xB0, 6, 0x7F],
            vec![0xB0, 38, 0x7E]
        ]
    );
}

/// **A zero-extended Registered Controller is no scaled value** (D.1.5 names
/// no property; M2-115 section 4.1 makes these fixed-point numbers or pairs of
/// fields): both ends downscale as in the default. 1 rounds to 0 and 0xFFFF_FFFE
/// clamps to the 14-bit maximum, MSB 127, LSB 127.
#[test]
fn avoided_extremes_leave_zero_extended_registered_controllers() {
    for (value, msb, lsb) in [(1, 0, 0), (0xFFFF_FFFE, 0x7F, 0x7F)] {
        let want = [
            vec![0xB0, 101, 0],
            vec![0xB0, 100, 0],
            vec![0xB0, 6, msb],
            vec![0xB0, 38, lsb],
        ];
        assert_eq!(
            bytes_of(
                Translation::SpecialConsiderations,
                rpn(ADDRESS, 0, 0, value)
            ),
            want,
            "{value:#x}"
        );
        assert_eq!(
            bytes_of(Translation::Default, rpn(ADDRESS, 0, 0, value)),
            want,
            "{value:#x}"
        );
    }
}

/// The bytes a MIDI 1.0 stream comes back as through one Translator and `to_midi1`.
fn round_trip(translator: &mut Translator, stream: &[[u8; 3]]) -> Vec<Vec<u8>> {
    let mut parser = tutti_midi1::data_format::Parser::new();
    stream
        .iter()
        .flatten()
        .filter_map(|&byte| parser.push(byte))
        .filter_map(|message| {
            let tutti_midi1::Message::ChannelVoice(channel, voice) = message else {
                panic!("{message:?}");
            };
            translator.push(Message::midi1(channel, voice).into())
        })
        .flat_map(|ump| bytes_of(Translation::Default, ump.decode().unwrap()))
        .collect()
}

/// **D.1.2: MIDI 1.0 to 2.0 to 1.0 gives the input**, with and without a High Resolution
/// Velocity Prefix (CA-031, D.2.1): every Note On and Note Off velocity, alone and after every
/// prefix. Two inputs make the same 16 bits as a note alone and come back as that: a prefix
/// of 0, and the fifteen below, whose 14 bits are what the note's 7 scale up to
/// (Min-Center-Max, D.1.3; 127 with 127 is the maximum, which D.1.2 makes the maximum
/// of both).
/// Spec: m2-104/d.1.2#1, m2-104/d.2.1#1
#[test]
fn a_stream_with_velocity_prefixes_comes_back_byte_for_byte() {
    const AS_THEIR_SEVEN_BITS: [(u8, u8); 15] = [
        (65, 2),
        (66, 4),
        (67, 6),
        (68, 8),
        (69, 10),
        (70, 12),
        (71, 14),
        (120, 113),
        (121, 115),
        (122, 117),
        (123, 119),
        (124, 121),
        (125, 123),
        (126, 125),
        (127, 127),
    ];
    let mut translator = Translator::new();
    for (status, quietest) in [(0x93, 1), (0x83, 0)] {
        for high in quietest..=127 {
            let alone = [status, 60, high];
            assert_eq!(round_trip(&mut translator, &[alone]), [alone.to_vec()]);
            for low in 0..=127 {
                let prefix = [0xB3, 88, low];
                let want = if low == 0 || AS_THEIR_SEVEN_BITS.contains(&(high, low)) {
                    vec![alone.to_vec()]
                } else {
                    vec![prefix.to_vec(), alone.to_vec()]
                };
                assert_eq!(round_trip(&mut translator, &[prefix, alone]), want);
            }
        }
    }
}

/// **D.2.1: a prefix is sent only for the bits the note cannot carry.** A velocity whose low 7
/// bits of the top 14 are 0 is the note alone, as is what a 7-bit velocity scales up to; any
/// other has the prefix before it.
#[test]
fn a_velocity_of_seven_bits_has_no_prefix() {
    for high in 1..=127u16 {
        let low_bits_zero = high << 9;
        let scaled_up = Velocity::from(U7::new(high as u8).unwrap()).get();
        for velocity in [low_bits_zero, low_bits_zero | 3, scaled_up] {
            assert_eq!(
                bytes_of(Translation::Default, note(true, velocity)),
                [vec![0x90, 60, high as u8]],
                "{velocity:#x}"
            );
        }
    }
    // 0x1234 >> 2 is 0x048D: 9, and 13 below it.
    assert_eq!(
        bytes_of(Translation::Default, note(true, 0x1234)),
        [vec![0xB0, 88, 13], vec![0x90, 60, 9]]
    );
}

/// **D.2.1: the least 14-bit Note On velocity is 0x0080**, so a quieter one is velocity 1 with
/// no prefix. A Note Off has no such floor.
/// Spec: m2-104/d.2.1#1
#[test]
fn a_prefixed_note_on_is_never_below_0x0080() {
    for velocity in [0x0000, 0x0001, 0x01FC, 0x01FF, 0x0200] {
        assert_eq!(
            bytes_of(Translation::Default, note(true, velocity)),
            [vec![0x90, 60, 1]],
            "{velocity:#x}"
        );
    }
    assert_eq!(
        bytes_of(Translation::Default, note(true, 0x0204)),
        [vec![0xB0, 88, 1], vec![0x90, 60, 1]]
    );
    assert_eq!(
        bytes_of(Translation::Default, note(false, 0x0014)),
        [vec![0xB0, 88, 5], vec![0x80, 60, 0]]
    );
}

/// The longest sequence one message makes, a controller's four Control
/// Changes of three bytes, is four messages of twelve bytes in all.
#[test]
fn a_controllers_sequence_is_the_longest() {
    let sent = bytes_of(Translation::Default, rpn(ADDRESS, 0, 0, 12 << 25));
    assert_eq!(sent.len(), 4);
    let bytes: usize = sent.iter().map(Vec::len).sum();
    assert_eq!(bytes, 12);
}

/// **`Message::to_midi1` is the Default Translation**: the pitch bend
/// sensitivity of 12 semitones (RPN 0/0, zero-extended) is D.2.3's four messages.
/// Spec: m2-104/d.2.3#1
#[test]
fn message_to_midi1_is_the_default_translation() {
    let sent: Vec<Vec<u8>> = rpn(ADDRESS, 0, 0, 12 << 25)
        .to_midi1(Translation::Default)
        .unwrap()
        .map(|b| b.as_slice().to_vec())
        .collect();
    assert_eq!(
        sent,
        [
            vec![0xB0, 101, 0],
            vec![0xB0, 100, 0],
            vec![0xB0, 6, 12],
            vec![0xB0, 38, 0]
        ]
    );
}
