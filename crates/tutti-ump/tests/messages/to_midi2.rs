//! `tutti_ump::midi2::ChannelVoice::try_from` of a `tutti_midi1::channel_voice::Message` against
//! figures that do not come from its own code: the tables of M2-115 section 3.3.3, a bit-by-bit
//! statement of the repeat rule, and the core rules of section 3.2, each over every value (128
//! seven-bit values and 16,384 fourteen-bit values).

use crate::common::parse_exact;
use tutti_midi1::system;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_midi1::{channel_voice::NoteNumber, control_change::ControllerNumber};
use tutti_ump::midi2;
use tutti_ump::midi2::Attribute;
use tutti_ump::translation::IgnoredInMidi2Error;
use tutti_ump::{Address, Group, Message, MessageType, Ump};
use tutti_ump::{midi2::BendValue, midi2::ControlValue, midi2::Velocity};

/// M2-115 section 3.3 stated bit by bit: up to the centre a left shift; above
/// it, the low `src - 1` bits repeated, most significant first, into the
/// `dst - src` new low bits.
fn repeat_rule(v: u32, src: u32, dst: u32) -> u32 {
    let s = dst - src;
    let w = src - 1;
    if v <= 1 << w {
        return v << s;
    }
    let r = v & ((1 << w) - 1);
    let mut out = v << s;
    for k in 0..s {
        let source_bit = w - 1 - (k % w);
        if r >> source_bit & 1 == 1 {
            out |= 1 << (s - 1 - k);
        }
    }
    out
}

fn velocity(v: u8) -> u16 {
    match midi2::ChannelVoice::try_from(tutti_midi1::channel_voice::Message::NoteOff {
        note: NoteNumber::new(60).unwrap(),
        velocity: U7::new(v).unwrap(),
    })
    .unwrap()
    {
        midi2::ChannelVoice::NoteOff { velocity, .. } => velocity.get(),
        other => panic!("{other:?}"),
    }
}
fn value(v: u8) -> u32 {
    match midi2::ChannelVoice::try_from(tutti_midi1::channel_voice::Message::ControlChange {
        controller: ControllerNumber::new(74).unwrap(),
        value: U7::new(v).unwrap(),
    })
    .unwrap()
    {
        midi2::ChannelVoice::ControlChange { value, .. } => value.get(),
        other => panic!("{other:?}"),
    }
}
fn bend(v: u16) -> u32 {
    match midi2::ChannelVoice::try_from(tutti_midi1::channel_voice::Message::PitchBend(
        U14::new(v).unwrap(),
    ))
    .unwrap()
    {
        midi2::ChannelVoice::PitchBend(b) => b.get(),
        other => panic!("{other:?}"),
    }
}

/// Table 5, upscale 7 to 16 bits.
/// Spec: m2-115/2.1#1, m2-115/2.3#1, m2-115/3.1#1
#[test]
fn velocity_upscales_as_m2_115_table_5() {
    for (v, want) in [
        (0, 0x0000),
        (5, 0x0A00),
        (30, 0x3C00),
        (32, 0x4000),
        (64, 0x8000),
        (70, 0x8C30),
        (96, 0xC104),
        (120, 0xF1C7),
        (127, 0xFFFF),
    ] {
        assert_eq!(velocity(v), want, "velocity {v}");
    }
}

/// `Velocity::from`, the public door of the same scaling, at the anchors of
/// M2-115 section 3.2 (the minimum, the centre and the maximum keep their
/// places) and at Table 5's rows; `Velocity::to_u7` inverts it on every 7-bit
/// value.
#[test]
fn velocity_from_u7_keeps_the_anchors_and_to_u7_inverts_it() {
    for (v, want) in [(0, 0x0000), (5, 0x0A00), (64, 0x8000), (127, 0xFFFF)] {
        assert_eq!(
            Velocity::from(U7::new(v).unwrap()),
            Velocity::new(want),
            "{v}"
        );
    }
    assert_eq!(Velocity::from(U7::new(64).unwrap()), Velocity::CENTER);
    for v in 0..=127 {
        assert_eq!(
            Velocity::from(U7::new(v).unwrap()).to_u7(),
            U7::new(v).unwrap()
        );
        assert_eq!(
            Velocity::from(U7::new(v).unwrap()).get(),
            velocity(v),
            "{v}"
        );
    }
}

/// Table 6, upscale 7 to 32 bits.
/// Spec: m2-115/2.1#1, m2-115/2.3#1, m2-115/3.1#1
#[test]
fn a_controller_value_upscales_as_m2_115_table_6() {
    for (v, want) in [
        (0, 0x0000_0000),
        (5, 0x0A00_0000),
        (30, 0x3C00_0000),
        (32, 0x4000_0000),
        (64, 0x8000_0000),
        (70, 0x8C30_C30C),
        (96, 0xC104_1041),
        (120, 0xF1C7_1C71),
        (127, 0xFFFF_FFFF),
    ] {
        assert_eq!(value(v), want, "value {v}");
    }
}

#[test]
fn seven_bit_values_match_the_repeat_rule() {
    for v in 0..=127u8 {
        assert_eq!(velocity(v), repeat_rule(v.into(), 7, 16) as u16, "{v}");
        assert_eq!(value(v), repeat_rule(v.into(), 7, 32), "{v}");
    }
}

/// Spec: m2-115/3.1#1
#[test]
fn fourteen_bit_bends_match_the_repeat_rule() {
    for v in 0..=16383u16 {
        assert_eq!(bend(v), repeat_rule(v.into(), 14, 32), "{v}");
    }
}

/// Section 3.2: the minimum, centre and maximum land on the same points, a
/// higher value never maps lower, and shifting back down recovers the value.
#[test]
fn the_core_rules_hold() {
    assert_eq!(
        (velocity(0), velocity(64), velocity(127)),
        (0, 0x8000, 0xFFFF)
    );
    assert_eq!(
        (value(0), value(64), value(127)),
        (0, 0x8000_0000, u32::MAX)
    );
    assert_eq!(
        (bend(0), bend(0x2000), bend(0x3FFF)),
        (0, 0x8000_0000, u32::MAX)
    );
    for v in 0..127u8 {
        assert!(velocity(v) < velocity(v + 1), "{v}");
        assert!(value(v) < value(v + 1), "{v}");
    }
    for v in 0..16383u16 {
        assert!(bend(v) < bend(v + 1), "{v}");
    }
    for v in 0..=127u8 {
        assert_eq!(velocity(v) >> 9, u16::from(v), "{v}");
        assert_eq!(value(v) >> 25, u32::from(v), "{v}");
    }
    for v in 0..=16383u16 {
        assert_eq!(bend(v) >> 18, u32::from(v), "{v}");
    }
}

/// D.3.1: a Note On at velocity 0 is a Note Off at `0x8000`, and 1 to 127 are
/// scaled (velocity 1 is `0x0200`).
#[test]
fn a_note_on_at_velocity_0_is_a_note_off_at_the_centre() {
    assert_eq!(
        midi2::ChannelVoice::try_from(tutti_midi1::channel_voice::Message::NoteOn {
            note: NoteNumber::new(60).unwrap(),
            velocity: U7::new(0).unwrap()
        })
        .unwrap(),
        midi2::ChannelVoice::NoteOff {
            note: NoteNumber::new(60).unwrap(),
            velocity: Velocity::new(0x8000),
            attribute: Attribute::NoAttributeData,
        }
    );
    assert_eq!(
        midi2::ChannelVoice::try_from(tutti_midi1::channel_voice::Message::NoteOn {
            note: NoteNumber::new(60).unwrap(),
            velocity: U7::new(1).unwrap()
        })
        .unwrap(),
        midi2::ChannelVoice::NoteOn {
            note: NoteNumber::new(60).unwrap(),
            velocity: Velocity::new(0x0200),
            attribute: Attribute::NoAttributeData,
        }
    );
    for v in 1..=127u8 {
        assert_eq!(
            midi2::ChannelVoice::try_from(tutti_midi1::channel_voice::Message::NoteOn {
                note: NoteNumber::new(61).unwrap(),
                velocity: U7::new(v).unwrap()
            })
            .unwrap(),
            midi2::ChannelVoice::NoteOn {
                note: NoteNumber::new(61).unwrap(),
                velocity: Velocity::new(velocity(v)),
                attribute: Attribute::NoAttributeData,
            },
            "{v}"
        );
    }
}

/// A Note Off is not the velocity-0 rule: its release velocity is scaled, so 0
/// stays 0.
#[test]
fn a_note_off_keeps_its_velocity() {
    assert_eq!(velocity(0), 0);
    assert_eq!(velocity(64), 0x8000);
    assert_eq!(velocity(1), 0x0200);
}

#[test]
fn every_variant_translates_and_keeps_its_fields() {
    let n = NoteNumber::new(72).unwrap();
    assert_eq!(
        midi2::ChannelVoice::try_from(tutti_midi1::channel_voice::Message::PolyphonicKeyPressure {
            note: n,
            pressure: U7::new(96).unwrap()
        })
        .unwrap(),
        midi2::ChannelVoice::PolyPressure {
            note: n,
            value: ControlValue::new(0xC104_1041)
        }
    );
    assert_eq!(
        midi2::ChannelVoice::try_from(tutti_midi1::channel_voice::Message::ChannelPressure(
            U7::new(120).unwrap()
        ))
        .unwrap(),
        midi2::ChannelVoice::ChannelPressure(ControlValue::new(0xF1C7_1C71))
    );
    // No bank: choosing one needs the latched Bank Select.
    assert_eq!(
        midi2::ChannelVoice::try_from(tutti_midi1::channel_voice::Message::ProgramChange(
            U7::new(33).unwrap()
        ))
        .unwrap(),
        midi2::ChannelVoice::ProgramChange {
            program: U7::new(33).unwrap(),
            bank: None
        }
    );
    // Every controller translates by value and stays a Control Change on the same controller,
    // except the ones a MIDI 2.0 Protocol receiver ignores (M2-104 §7.4.6: Bank Select,
    // Data Entry, the RPN and NRPN selects), which are refused for a translator that sees the
    // whole sequence to assemble.
    let ignored = [0u8, 6, 32, 38, 98, 99, 100, 101];
    for c in 0..=127u8 {
        for v in [0u8, 1, 63, 64, 65, 127] {
            let controller = ControllerNumber::new(c).unwrap();
            let translated = Message::midi1(
                MidiChannel::MIN,
                tutti_midi1::channel_voice::Message::ControlChange {
                    controller,
                    value: U7::new(v).unwrap(),
                },
            )
            .to_midi2();
            if ignored.contains(&c) {
                assert_eq!(
                    translated,
                    Err(IgnoredInMidi2Error::from_controller(controller).unwrap()),
                    "CC {c}"
                );
            } else {
                assert_eq!(
                    translated,
                    Ok(Message::midi2(
                        MidiChannel::MIN,
                        midi2::ChannelVoice::ControlChange {
                            controller,
                            value: ControlValue::new(value(v))
                        }
                    )),
                    "CC {c} = {v}"
                );
            }
        }
    }
}

/// The result is a message the codec writes and reads back, and the address is
/// the caller's: translating never touches it.
#[test]
fn the_translated_message_is_a_message() {
    let address = Address {
        group: tutti_ump::Group::new(5).unwrap(),
        channel: tutti_midi1::MidiChannel::new(9).unwrap(),
    };
    let voice = midi2::ChannelVoice::try_from(tutti_midi1::channel_voice::Message::NoteOn {
        note: NoteNumber::new(60).unwrap(),
        velocity: U7::new(64).unwrap(),
    })
    .unwrap();
    let ump = Ump::from(Message::Midi2ChannelVoice(address, voice));
    // Group 5, channel 9, Note On, note 60, velocity 0x8000, no attribute.
    assert_eq!(ump, Ump::masked([0x4599_3C00, 0x8000_0000, 0, 0]));
    assert_eq!(ump.decode(), Ok(Message::Midi2ChannelVoice(address, voice)));
}

/// `ControlValue::from` and `BendValue::from` are M2-115 section 3's Min-Center-Max
/// scaling of the one value: the minimum, the centre and the maximum land on
/// the 32-bit minimum, centre and maximum, and the repeat rule fills the rest.
/// Spec: m2-115/3.1#1
#[test]
fn from_u7_and_u14_land_on_the_32_bit_corners() {
    assert_eq!(ControlValue::from(U7::new(0).unwrap()), ControlValue::MIN);
    assert_eq!(
        ControlValue::from(U7::new(64).unwrap()),
        ControlValue::CENTER
    );
    assert_eq!(ControlValue::from(U7::new(127).unwrap()), ControlValue::MAX);
    assert_eq!(BendValue::from(U14::new(0).unwrap()), BendValue::MIN);
    assert_eq!(
        BendValue::from(U14::new(0x2000).unwrap()),
        BendValue::CENTER
    );
    assert_eq!(BendValue::from(U14::MAX), BendValue::MAX);
    for v in 0..=127u8 {
        assert_eq!(
            ControlValue::from(U7::new(v).unwrap()).get(),
            repeat_rule(u32::from(v), 7, 32),
            "{v}"
        );
    }
}

/// The MIDI 2.0 packet of the one MIDI 1.0 message at the start of `bytes`.
fn packet_of(group: Group, bytes: &[u8]) -> Option<Ump> {
    parse_exact(group, bytes)
        .and_then(|message| message.to_midi2().ok())
        .map(Ump::from)
}

/// A note-on at velocity 100 on channel 9 of group 5, padded as a plugin's
/// three-byte MIDI field is, comes out as the MIDI 2.0 packet; a velocity-0 one
/// is a Note Off at release velocity 0x8000 (App. D.3.1); a System message is
/// the System packet.
/// Spec: m2-104/d.3.1#1, m2-104/d.3.1#2
#[test]
fn bytes_become_a_midi_2_packet() {
    let group = Group::new(5).unwrap();
    let address = Address {
        group,
        channel: tutti_midi1::MidiChannel::new(9).unwrap(),
    };
    let on = packet_of(group, &[0x99, 60, 100, 0]).unwrap();
    assert_eq!(
        on,
        Ump::from(Message::Midi2ChannelVoice(
            address,
            midi2::ChannelVoice::try_from(tutti_midi1::channel_voice::Message::NoteOn {
                note: NoteNumber::new(60).unwrap(),
                velocity: U7::new(100).unwrap()
            })
            .unwrap()
        ))
    );
    assert_eq!(on.message_type(), MessageType::Midi2ChannelVoice);
    let off = packet_of(group, &[0x99, 60, 0]).unwrap();
    assert_eq!(off.words()[0], 0x4589_3C00);
    assert_eq!(off.words()[1], 0x8000_0000);
    let clock = packet_of(group, &[0xF8, 0, 0]).unwrap();
    assert_eq!(clock, Ump::masked([0x15F8_0000, 0, 0, 0]));
}

/// A SysEx, an undefined status, a cut-short message and a data byte with its
/// top bit set are not one message.
#[test]
fn bytes_that_are_not_one_message_are_none() {
    let group = Group::new(0).unwrap();
    for bytes in [
        &[0xF0u8, 1, 2, 0xF7][..],
        &[0xF4, 0, 0],
        &[0x90, 60],
        &[0x90, 0xC0, 1],
        &[],
    ] {
        assert_eq!(packet_of(group, bytes), None, "{bytes:02x?}");
    }
}

/// **`Message::channel_voice` reads a channel voice message whichever protocol carried it**:
/// a MIDI 1.0 Note On at velocity 0 is a Note Off at release velocity 0x8000 (M2-104 D.3.1) and
/// a MIDI 2.0 Note On at velocity 0 stays a Note On (section 7.4.2).
/// Spec: m2-104/d.3.1#1
#[test]
fn channel_voice_is_one_enum_for_both_protocols() {
    let note = NoteNumber::new(60).unwrap();
    let at = Address {
        group: Group::new(2).unwrap(),
        channel: MidiChannel::new(5).unwrap(),
    };
    assert_eq!(
        Message::midi1(
            at,
            tutti_midi1::channel_voice::Message::note_on(note, U7::new(0).unwrap())
        )
        .channel_voice(),
        Some((
            at,
            midi2::ChannelVoice::NoteOff {
                note,
                velocity: Velocity::new(0x8000),
                attribute: Attribute::NoAttributeData
            }
        ))
    );
    let on = midi2::ChannelVoice::NoteOn {
        note,
        velocity: Velocity::new(0),
        attribute: Attribute::NoAttributeData,
    };
    assert_eq!(Message::midi2(at, on).channel_voice(), Some((at, on)));
}

/// **A MIDI 1.0 Control Change a MIDI 2.0 receiver ignores, and any message that is no channel
/// voice message, are no `channel_voice`** (M2-104 section 7.4.6).
#[test]
fn channel_voice_is_none_for_a_parameter_controller_and_for_other_types() {
    let at = Address {
        group: Group::MIN,
        channel: MidiChannel::MIN,
    };
    let bank = tutti_midi1::channel_voice::Message::control_change(
        ControllerNumber::BANK_SELECT,
        U7::new(3).unwrap(),
    );
    assert_eq!(Message::midi1(at, bank).channel_voice(), None);
    assert_eq!(
        Message::System(
            Group::MIN,
            system::Message::RealTime(system::RealTime::Start)
        )
        .channel_voice(),
        None
    );
}

/// **`TryFrom<Ump> for Message` is `Ump::decode`**, with the packet in the error.
#[test]
fn a_packet_converts_to_a_message_or_is_unknown() {
    let on = Ump::masked([0x2090_3C64, 0, 0, 0]);
    assert_eq!(Message::try_from(on), on.decode());
    let reserved = Ump::masked([0x6000_0000, 0, 0, 0]);
    assert_eq!(Message::try_from(reserved).unwrap_err().ump(), reserved);
}

/// One Control Change on its own, translated through `TryFrom`.
fn convert_lone_control_change(controller: u8) -> Result<midi2::ChannelVoice, IgnoredInMidi2Error> {
    midi2::ChannelVoice::try_from(tutti_midi1::channel_voice::Message::ControlChange {
        controller: ControllerNumber::new(controller).unwrap(),
        value: U7::new(64).unwrap(),
    })
}

/// M2-104 Appendix D.3.3: "Individual use of controllers CC 6, 38, 98, 99, 100, and 101 do
/// not translate to the MIDI 2.0 Protocol, unless they are properly formed RPN/NRPN
/// messages": each alone is refused, with its cause.
#[test]
fn d33_rpn_nrpn_controllers_alone_do_not_translate() {
    let controller = |c| ControllerNumber::new(c).unwrap();
    assert_eq!(
        convert_lone_control_change(6),
        Err(IgnoredInMidi2Error::DataEntry(controller(6)))
    );
    assert_eq!(
        convert_lone_control_change(38),
        Err(IgnoredInMidi2Error::DataEntry(controller(38)))
    );
    assert_eq!(
        convert_lone_control_change(98),
        Err(IgnoredInMidi2Error::Nrpn(controller(98)))
    );
    assert_eq!(
        convert_lone_control_change(99),
        Err(IgnoredInMidi2Error::Nrpn(controller(99)))
    );
    assert_eq!(
        convert_lone_control_change(100),
        Err(IgnoredInMidi2Error::Rpn(controller(100)))
    );
    assert_eq!(
        convert_lone_control_change(101),
        Err(IgnoredInMidi2Error::Rpn(controller(101)))
    );
}

/// M2-104 Appendix D.3.3: "Individual use of controllers CC 0 and CC 32 shall not translate
/// to the MIDI 2.0 Protocol, unless they are used in a MIDI 2.0 Protocol Program Change
/// message with the Bank Valid bit set": each alone is refused as Bank Select.
#[test]
fn d33_bank_select_controllers_alone_do_not_translate() {
    let controller = |c| ControllerNumber::new(c).unwrap();
    assert_eq!(
        convert_lone_control_change(0),
        Err(IgnoredInMidi2Error::BankSelect(controller(0)))
    );
    assert_eq!(
        convert_lone_control_change(32),
        Err(IgnoredInMidi2Error::BankSelect(controller(32)))
    );
}

/// M2-104 Appendix D.3.3 names only CC 0, 6, 32, 38, 98, 99, 100 and 101: an ordinary
/// Control Change still translates.
#[test]
fn d33_an_ordinary_control_change_translates() {
    assert_eq!(
        convert_lone_control_change(7),
        Ok(midi2::ChannelVoice::control_change(
            ControllerNumber::new(7).unwrap(),
            ControlValue::new(value(64)),
        ))
    );
}
