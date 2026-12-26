//! `Message::to_midi1`: a message at MIDI 1.0.
//!
//! The expected bytes are written out from M2-104 Appendix D and M2-115, or
//! follow from `tutti_ump::midi2::ChannelVoice::try_from` and the figures pinned below.

use tutti_ump::flex;
use tutti_ump::flex::Data;
use tutti_ump::midi2;
use tutti_ump::midi2::OtherAttribute;
use tutti_ump::mixed_data_set::{ChunkUmps, MfrId};
use tutti_ump::stream::Stream;
use tutti_ump::sysex7;
use tutti_ump::sysex8;
use tutti_ump::translation::{IgnoredInMidi2Error, Translation, Untranslatable};

use tutti_midi1::data_types::U4;
use tutti_midi1::parameter_number::Rpn;
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::system::{self, Common, RealTime};
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_midi1::{channel_voice::NoteNumber, control_change::ControllerNumber};
use tutti_ump::Form;
use tutti_ump::midi2::{Attribute, PerNoteManagement, Pitch, RegisteredPerNoteController};
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::utility::{DeltaClockstamp, Jr, Ticks, TicksPerQuarterNote, Timestamp, Utility};
use tutti_ump::{Address, Group, Message};
use tutti_ump::{midi2::Bank, midi2::Velocity};
use tutti_ump::{midi2::BendValue, midi2::ControlValue};

fn address(channel: u8) -> Address {
    Address {
        group: Group::MIN,
        channel: MidiChannel::new(channel).unwrap(),
    }
}

fn bytes(message: Message) -> Vec<Vec<u8>> {
    message
        .to_midi1(Translation::Default)
        .unwrap()
        .map(|b| b.as_slice().to_vec())
        .collect()
}

/// Why `message` has no MIDI 1.0 bytes.
fn refusal(message: Message) -> Option<Untranslatable> {
    message.to_midi1(Translation::Default).err()
}

/// The one MIDI 1.0 voice message `voice` is under `mode`, read back from its bytes: for a
/// Note On or Off, the note after its High Resolution Velocity Prefix if it has one.
fn voice1(
    mode: Translation,
    voice: midi2::ChannelVoice,
) -> Result<tutti_midi1::channel_voice::Message, Untranslatable> {
    let mut sent = Message::Midi2ChannelVoice(address(0), voice).to_midi1(mode)?;
    let mut bytes = sent.next().expect("one MIDI 1.0 message");
    let is_note = matches!(
        voice,
        midi2::ChannelVoice::NoteOn { .. } | midi2::ChannelVoice::NoteOff { .. }
    );
    if is_note && bytes.as_slice()[..2] == [0xB0, 88] {
        bytes = sent.next().expect("the note after its prefix");
    }
    assert!(sent.next().is_none(), "{voice:?}");
    let mut parser = tutti_midi1::data_format::Parser::new();
    let mut read = bytes.as_slice().iter().filter_map(|&b| parser.push(b));
    let Some(tutti_midi1::Message::ChannelVoice(_, voice)) = read.next() else {
        panic!("{bytes:?} is not a channel voice message");
    };
    Ok(voice)
}

/// M2-104 section 7.4.2: a translated velocity that would be
/// zero is replaced by 1. Every
/// 16-bit velocity that downscales to 0, and 0 itself.
/// Spec: m2-104/7.4.2#1
#[test]
fn a_note_on_never_translates_to_velocity_zero() {
    for velocity in 0..=u16::MAX {
        let Ok(tutti_midi1::channel_voice::Message::NoteOn { velocity: got, .. }) = voice1(
            Translation::Default,
            midi2::ChannelVoice::NoteOn {
                note: NoteNumber::new(60).unwrap(),
                velocity: Velocity::new(velocity),
                attribute: Attribute::NoAttributeData,
            },
        ) else {
            panic!("{velocity:#x}");
        };
        assert_eq!(
            u16::from(got.get()),
            (velocity >> 9).max(1),
            "{velocity:#x}"
        );
    }
}

/// A Note Off at velocity 0 is a Note Off at release velocity 0: the rule is
/// the Note On's.
#[test]
fn a_note_off_keeps_a_zero_velocity() {
    for (velocity, want) in [(0, 0), (0x01FF, 0), (0x0200, 1), (0xFFFF, 127)] {
        let off = voice1(
            Translation::Default,
            midi2::ChannelVoice::NoteOff {
                note: NoteNumber::new(60).unwrap(),
                velocity: Velocity::new(velocity),
                attribute: Attribute::NoAttributeData,
            },
        );
        assert_eq!(
            off,
            Ok(tutti_midi1::channel_voice::Message::NoteOff {
                note: NoteNumber::new(60).unwrap(),
                velocity: U7::new(want).unwrap()
            }),
            "{velocity:#x}"
        );
    }
}

/// The attribute does not exist in MIDI 1.0: a note with one, reserved types
/// included, still sends its bytes.
#[test]
fn a_note_with_any_attribute_type_sends_bytes() {
    let attributes = [
        Attribute::NoAttributeData,
        Attribute::ManufacturerSpecific(0x1234),
        Attribute::ProfileSpecific(7),
        Attribute::Pitch7_9(Pitch::from_q7_9(0x3C00)),
        Attribute::Other(OtherAttribute::new(4, 1).unwrap()),
        Attribute::Other(OtherAttribute::new(255, 0xFFFF).unwrap()),
    ];
    for attribute in attributes {
        let on = Message::Midi2ChannelVoice(
            address(2),
            midi2::ChannelVoice::NoteOn {
                note: NoteNumber::new(60).unwrap(),
                velocity: Velocity::new(0x8000),
                attribute,
            },
        );
        assert_eq!(bytes(on), [[0x92, 60, 64]], "{attribute:?}");
        let off = Message::Midi2ChannelVoice(
            address(2),
            midi2::ChannelVoice::NoteOff {
                note: NoteNumber::new(60).unwrap(),
                velocity: Velocity::new(0x8000),
                attribute,
            },
        );
        assert_eq!(bytes(off), [[0x82, 60, 64]], "{attribute:?}");
    }
}

/// M2-104 Appendix D: a Program Change with a valid bank is Bank Select MSB
/// (CC 0), Bank Select LSB (CC 32), then the Program Change.
/// Spec: m1/p.13#7, dls-2.2/1.4.6#2
#[test]
fn a_bank_is_three_messages() {
    let banked = Message::Midi2ChannelVoice(
        address(5),
        midi2::ChannelVoice::ProgramChange {
            program: U7::new(9).unwrap(),
            bank: Some(Bank {
                msb: U7::new(3).unwrap(),
                lsb: U7::new(4).unwrap(),
            }),
        },
    );
    assert_eq!(
        bytes(banked),
        [vec![0xB5, 0, 3], vec![0xB5, 32, 4], vec![0xC5, 9]]
    );
    let plain = Message::Midi2ChannelVoice(
        address(5),
        midi2::ChannelVoice::ProgramChange {
            program: U7::new(9).unwrap(),
            bank: None,
        },
    );
    assert_eq!(bytes(plain), [[0xC5, 9]]);
}

/// MIDI 1.0 voice and System messages are their own bytes; a MIDI 2.0
/// controller, pressure and bend downscale to the top bits.
#[test]
fn the_other_messages_are_their_bytes() {
    let channel = MidiChannel::new(1).unwrap();
    let cc = tutti_midi1::channel_voice::Message::ControlChange {
        controller: ControllerNumber::new(7).unwrap(),
        value: U7::new(100).unwrap(),
    };
    assert_eq!(
        bytes(Message::Midi1ChannelVoice(address(1), cc)),
        [cc.to_bytes(channel).as_slice()]
    );
    assert_eq!(
        bytes(Message::System(
            Group::MIN,
            system::Message::Common(Common::SongPositionPointer(U14::new(0x101).unwrap()))
        )),
        [[0xF2, 0x01, 0x02]]
    );
    assert_eq!(
        bytes(Message::Midi2ChannelVoice(
            address(1),
            midi2::ChannelVoice::ControlChange {
                controller: ControllerNumber::new(7).unwrap(),
                value: ControlValue::new(0x8000_0000)
            }
        )),
        [[0xB1, 7, 64]]
    );
    assert_eq!(
        bytes(Message::Midi2ChannelVoice(
            address(1),
            midi2::ChannelVoice::PitchBend(BendValue::new(0x8000_0000))
        )),
        [[0xE1, 0x00, 0x40]]
    );
    assert_eq!(
        bytes(Message::Midi2ChannelVoice(
            address(1),
            midi2::ChannelVoice::ChannelPressure(ControlValue::new(u32::MAX))
        )),
        [[0xD1, 127]]
    );
    assert_eq!(
        bytes(Message::Midi2ChannelVoice(
            address(1),
            midi2::ChannelVoice::PolyPressure {
                note: NoteNumber::new(60).unwrap(),
                value: ControlValue::new(0)
            }
        )),
        [[0xA1, 60, 0]]
    );
}

/// Translating a MIDI 1.0 voice message to MIDI 2.0 and back returns it, for
/// every value on every channel, except the Note On at velocity 0 that
/// `tutti_ump::midi2::ChannelVoice::try_from` turns into a Note Off (Appendix D.3.1), and the Control Changes a MIDI 2.0
/// receiver ignores, which it refuses.
/// Spec: m2-104/d.1.1#2, m2-104/d.1.2#1, m2-104/d#1
#[test]
fn to_midi1_returns_what_to_midi2_was_given() {
    // The Default Translation Mode is the one that needs no asking for.
    assert_eq!(Translation::default(), Translation::Default);
    for d1 in 0..128u8 {
        for d2 in 0..128u8 {
            let (note, v) = (NoteNumber::new(d1).unwrap(), U7::new(d2).unwrap());
            let voices = [
                tutti_midi1::channel_voice::Message::NoteOff { note, velocity: v },
                tutti_midi1::channel_voice::Message::PolyphonicKeyPressure { note, pressure: v },
                tutti_midi1::channel_voice::Message::ProgramChange(U7::new(d1).unwrap()),
                tutti_midi1::channel_voice::Message::ChannelPressure(U7::new(d1).unwrap()),
                tutti_midi1::channel_voice::Message::PitchBend(
                    U14::new(u16::from(d1) << 7 | u16::from(d2)).unwrap(),
                ),
            ];
            for voice in voices {
                assert_eq!(
                    voice1(
                        Translation::Default,
                        midi2::ChannelVoice::try_from(voice).unwrap()
                    ),
                    Ok(voice),
                    "{voice:?}"
                );
            }
            let controller = ControllerNumber::new(d1).unwrap();
            let change = tutti_midi1::channel_voice::Message::ControlChange {
                controller,
                value: v,
            };
            if tutti_ump::translation::is_ignored_by_midi2_receivers(controller) {
                assert_eq!(
                    Message::Midi1ChannelVoice(address(0), change).to_midi2(),
                    Err(IgnoredInMidi2Error::from_controller(controller).unwrap()),
                    "{change:?}"
                );
            } else {
                assert_eq!(
                    voice1(
                        Translation::Default,
                        midi2::ChannelVoice::try_from(change).unwrap()
                    ),
                    Ok(change),
                    "{change:?}"
                );
            }
            let on = tutti_midi1::channel_voice::Message::NoteOn { note, velocity: v };
            let want = if d2 == 0 {
                tutti_midi1::channel_voice::Message::NoteOff {
                    note,
                    velocity: U7::new(64).unwrap(),
                }
            } else {
                on
            };
            assert_eq!(
                voice1(
                    Translation::Default,
                    midi2::ChannelVoice::try_from(on).unwrap()
                ),
                Ok(want),
                "{on:?}"
            );
        }
    }
}

/// A message with no single MIDI 1.0 message is refused, and the refusal names its kind (M2-104
/// Appendix D.2):
#[test]
fn a_message_without_a_midi1_form_is_refused_by_its_kind() {
    let note = NoteNumber::new(60).unwrap();
    let per_note_bend = midi2::ChannelVoice::PerNotePitchBend {
        note,
        value: BendValue::new(0x8000_0000),
    };
    let per_note_controller = midi2::ChannelVoice::RegisteredPerNoteController {
        note,
        controller: MaybeReserved::Value(RegisteredPerNoteController::Volume),
        value: ControlValue::new(1),
    };
    let relative = midi2::ChannelVoice::RelativeRegisteredController {
        controller: Rpn::new(U7::new(0).unwrap(), U7::new(0).unwrap()),
        data: 1,
    };
    let management = midi2::ChannelVoice::PerNoteManagement {
        note,
        management: PerNoteManagement::Detach,
    };
    for (voice, kind) in [
        (per_note_bend, Untranslatable::PerNote),
        (per_note_controller, Untranslatable::PerNote),
        (relative, Untranslatable::Relative),
        (management, Untranslatable::PerNoteManagement),
    ] {
        assert_eq!(voice1(Translation::Default, voice), Err(kind), "{voice:?}");
        assert_eq!(
            refusal(Message::Midi2ChannelVoice(address(0), voice)),
            Some(kind),
            "{voice:?}"
        );
    }
    // An absolute controller is no single message, but the sequence of four Control Changes.
    let registered = midi2::ChannelVoice::RegisteredController {
        controller: Rpn::new(U7::new(0).unwrap(), U7::new(0).unwrap()),
        value: ControlValue::new(0),
    };
    assert_eq!(
        refusal(Message::Midi2ChannelVoice(address(0), registered)),
        None
    );
    let packet = sysex7::Packet::new(Form::Complete, &[1, 2]).unwrap();
    assert_eq!(
        refusal(Message::SysEx7(Group::MIN, packet)),
        Some(Untranslatable::SysEx7)
    );
    assert_eq!(
        refusal(Message::Utility(Utility::Noop)),
        Some(Untranslatable::Utility)
    );
    assert_eq!(
        refusal(Message::Stream(Stream::StartOfClip)),
        Some(Untranslatable::Stream)
    );
    let text = Data::from(flex::Packet {
        address: flex::Address::Group,
        status: flex::Status::Performance(flex::PerformanceStatus::Lyrics),
        form: Form::Complete,
        bytes: [b'a'; 12],
    });
    assert_eq!(
        refusal(Message::FlexData(Group::MIN, text)),
        Some(Untranslatable::FlexData)
    );
}

/// **SysEx 8, Mixed Data Set and Utility messages have no MIDI 1.0 bytes.**
/// M2-104 Appendix D.2.9: outside the UMP Format these messages are not used
/// with MIDI 1.0, so the byte stream an output writes holds none of them: every
/// packet of a SysEx 8 message, of a Mixed Data Set of several chunks, and each
/// Utility message is nothing.
/// Spec: m2-104/d.2.9#1
#[test]
fn sysex8_mixed_data_and_utility_have_no_midi1_bytes() {
    let g = Group::MIN;
    let sysex8: Vec<_> = sysex8::Packets::new(g, sysex8::StreamId::new(0), &[0x80; 30]).collect();
    assert!(sysex8.len() > 1, "a message of several packets");
    let data = [0xAAu8; 40];
    let set = tutti_ump::mixed_data_set::Message {
        group: g,
        mds_id: U4::new(1).unwrap(),
        manufacturer_id: MfrId::from(ManufacturerId::NON_COMMERCIAL),
        device_id: 0xFFFF,
        sub_id_1: 1,
        sub_id_2: 2,
        data: &data,
    };
    let mixed: Vec<_> = set.packets(ChunkUmps::new(1).unwrap()).unwrap().collect();
    assert!(mixed.len() > 2, "a set of several chunks");
    let utility = [
        Utility::Noop,
        Utility::Jr(Jr::Clock(Timestamp::new(0x1234))),
        Utility::Jr(Jr::Timestamp(Timestamp::new(0x0100))),
        Utility::DeltaClockstamp(DeltaClockstamp::TicksPerQuarterNote(
            TicksPerQuarterNote::new(96).unwrap(),
        )),
        Utility::DeltaClockstamp(DeltaClockstamp::Ticks(Ticks::masked(5))),
    ]
    .map(|u| tutti_ump::Ump::from(Message::Utility(u)));
    for (packets, expected) in [
        (sysex8, Untranslatable::SysEx8),
        (mixed, Untranslatable::MixedDataSet),
    ] {
        for packet in packets {
            let message = packet.decode().unwrap();
            assert_eq!(refusal(message), Some(expected), "{packet:?}");
        }
    }
    for packet in utility {
        let message = packet.decode().unwrap();
        assert_eq!(
            refusal(message),
            Some(Untranslatable::Utility),
            "{packet:?}"
        );
    }
}

/// Table 8, downscale 16 to 7 bits. `0x15FF` is not in the table: it is the
/// value Table 10's rounding method sends to 11, which the plain shift of
/// section 3.4 sends to 10.
/// Spec: m2-115/2.2#2, m2-115/2.3#1
#[test]
fn velocity_downscales_as_m2_115_table_8() {
    for (v, want) in [
        (5120, 10),
        (32768, 64),
        (44730, 87),
        (65535, 127),
        (0x15FF, 10),
    ] {
        assert_eq!(Velocity::new(v).to_u7().get(), want, "{v:#x}");
    }
}

/// The centre and the extremes land on the centre and the extremes (section
/// 3.2), at every width.
#[test]
fn the_extremes_and_the_centre_keep_their_places() {
    assert_eq!(
        [0, 0x8000, 0xFFFF].map(|v| Velocity::new(v).to_u7().get()),
        [0, 64, 127]
    );
    assert_eq!(
        [0, 0x8000_0000, u32::MAX].map(|v| ControlValue::new(v).to_u7().get()),
        [0, 64, 127]
    );
    assert_eq!(
        [0, 0x8000_0000, u32::MAX].map(|v| BendValue::new(v).to_u14().get()),
        [0, 8192, 16383]
    );
}

/// Section 3.4 stated bit by bit: the result is the source's top bits, so the
/// value is exact on the multiple of the step and constant over the step.
/// Spec: m2-115/2.2#2, m2-115/2.2#1, m2-115/2.3#2
#[test]
fn the_top_bits_are_kept() {
    for v in 0..=127u32 {
        let step = 1u32 << 9;
        assert_eq!(Velocity::new((v * step) as u16).to_u7().get(), v as u8);
        assert_eq!(
            Velocity::new((v * step + step - 1) as u16).to_u7().get(),
            v as u8
        );
        let step = 1u32 << 25;
        assert_eq!(ControlValue::new(v * step).to_u7().get(), v as u8);
        assert_eq!(
            ControlValue::new(v * step + (step - 1)).to_u7().get(),
            v as u8
        );
    }
    for v in 0..=16383u32 {
        let step = 1u32 << 18;
        assert_eq!(BendValue::new(v * step).to_u14().get(), v as u16);
        assert_eq!(
            BendValue::new(v * step + (step - 1)).to_u14().get(),
            v as u16
        );
    }
}

/// Spec: m2-115/2#1
#[test]
fn to_midi2_then_to_midi1_returns_every_seven_bit_value() {
    for v in 0..=127u8 {
        let off = midi2::ChannelVoice::try_from(tutti_midi1::channel_voice::Message::NoteOff {
            note: NoteNumber::new(60).unwrap(),
            velocity: U7::new(v).unwrap(),
        })
        .unwrap();
        let midi2::ChannelVoice::NoteOff { velocity, .. } = off else {
            panic!("{off:?}")
        };
        assert_eq!(velocity.to_u7(), U7::new(v).unwrap(), "velocity {v}");

        let cc =
            midi2::ChannelVoice::try_from(tutti_midi1::channel_voice::Message::ControlChange {
                controller: ControllerNumber::new(7).unwrap(),
                value: U7::new(v).unwrap(),
            })
            .unwrap();
        let midi2::ChannelVoice::ControlChange { value, .. } = cc else {
            panic!("{cc:?}")
        };
        assert_eq!(value.to_u7(), U7::new(v).unwrap(), "value {v}");
    }
}

#[test]
fn to_midi2_then_to_midi1_returns_every_fourteen_bit_bend() {
    for v in 0..=16383u16 {
        let bend = U14::new(v).unwrap();
        let midi2::ChannelVoice::PitchBend(wide) =
            midi2::ChannelVoice::try_from(tutti_midi1::channel_voice::Message::PitchBend(bend))
                .unwrap()
        else {
            panic!("{v}")
        };
        assert_eq!(wide.to_u14(), bend, "bend {v}");
    }
}

/// M2-104 section 7.4.2: a MIDI 1.0 Note On at velocity 0 is a Note Off, so a
/// nonzero 16-bit Note On velocity never downscales to 0. Velocity 0 itself and the
/// range at and above `0x0200` are the plain shift's.
#[test]
fn a_note_on_velocity_never_translates_to_a_note_off() {
    for v in 1..0x0200 {
        assert_eq!(Velocity::new(v).to_u7().get(), 0, "{v:#x}");
        assert_eq!(Velocity::new(v).to_note_on_u7().get(), 1, "{v:#x}");
    }
    for v in [0x0200, 0x8000, 0xFFFF] {
        assert_eq!(
            Velocity::new(v).to_note_on_u7(),
            Velocity::new(v).to_u7(),
            "{v:#x}"
        );
    }
}

/// **`Message::to_midi1` applies D.1.5 to every value it translates**: with the extremes
/// avoided a value above 0 never downscales to 0, and one below its maximum never to
/// the maximum, at each width; the minimum and maximum downscale to themselves.
/// The Default Translation is the plain shift.
/// Spec: m2-104/d.1.5#1
#[test]
fn to_midi1_keeps_values_off_the_extremes_only_when_avoided() {
    use tutti_midi1::{U7, U14};
    use tutti_midi1::{channel_voice::NoteNumber, control_change::ControllerNumber};
    use tutti_ump::translation::Translation;
    use tutti_ump::{midi2::BendValue, midi2::ControlValue, midi2::Velocity};

    let modulation = |value: u32| midi2::ChannelVoice::ControlChange {
        controller: ControllerNumber::MODULATION_WHEEL,
        value: ControlValue::new(value),
    };
    let cc_of = |voice| match voice {
        Ok(tutti_midi1::channel_voice::Message::ControlChange { value, .. }) => value.get(),
        other => panic!("{other:?}"),
    };
    // Just above the minimum, just below the maximum, and the extremes.
    for (value, scaled, avoided) in [
        (0x0000_0001, 0, 1),
        (0xFFFF_FFFE, 127, 126),
        (0, 0, 0),
        (u32::MAX, 127, 127),
    ] {
        assert_eq!(
            cc_of(voice1(Translation::Default, modulation(value))),
            scaled
        );
        assert_eq!(
            cc_of(voice1(
                Translation::SpecialConsiderations,
                modulation(value)
            )),
            avoided
        );
        assert_eq!(
            cc_of(voice1(Translation::Default, modulation(value))),
            scaled
        );
    }

    let note = NoteNumber::new(60).unwrap();
    let note_on = |velocity: u16| midi2::ChannelVoice::NoteOn {
        note,
        velocity: Velocity::new(velocity),
        attribute: midi2::Attribute::NoAttributeData,
    };
    let velocity_of = |voice| match voice {
        Ok(tutti_midi1::channel_voice::Message::NoteOn { velocity, .. }) => velocity,
        other => panic!("{other:?}"),
    };
    // A Note On velocity never downscales to 0 (D.2.1), and one below the maximum
    // is off the maximum when avoided.
    assert_eq!(
        velocity_of(voice1(Translation::SpecialConsiderations, note_on(1))),
        U7::new(1).unwrap()
    );
    assert_eq!(
        velocity_of(voice1(Translation::SpecialConsiderations, note_on(0xFFFE))),
        U7::new(126).unwrap()
    );
    assert_eq!(
        velocity_of(voice1(Translation::Default, note_on(0xFFFE))),
        U7::new(127).unwrap()
    );

    let bend = |value: u32| midi2::ChannelVoice::PitchBend(BendValue::new(value));
    let bend_of = |voice| match voice {
        Ok(tutti_midi1::channel_voice::Message::PitchBend(value)) => value,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        bend_of(voice1(Translation::SpecialConsiderations, bend(1))),
        U14::new(1).unwrap()
    );
    assert_eq!(
        bend_of(voice1(
            Translation::SpecialConsiderations,
            bend(u32::MAX - 1)
        )),
        U14::new(0x3FFE).unwrap()
    );
    assert_eq!(
        bend_of(voice1(Translation::Default, bend(1))),
        U14::new(0).unwrap()
    );
}

/// M2-115 section 4.1: a Registered Controller whose index (RPN LSB) is 0 to 31 is zero-extended
/// (the 14 bits shifted left 18, in every bank); any other index is scaled Min-Center-Max.
/// Spec: m2-115/4.1
#[test]
fn registered_controller_data_is_zero_extended_below_index_32_and_scaled_from_32() {
    let from = |index: u8, data: u16| {
        ControlValue::from_registered(U7::new(index).unwrap(), U14::new(data).unwrap()).get()
    };
    for index in [0, 1, 31] {
        assert_eq!(from(index, 0), 0, "index {index}");
        assert_eq!(from(index, 1), 1 << 18, "index {index}");
        assert_eq!(from(index, 0x2000), 0x2000 << 18, "index {index}");
        assert_eq!(from(index, 0x3FFF), 0xFFFC_0000, "index {index}");
    }
    for index in [32, 33, 127] {
        assert_eq!(from(index, 0), 0, "index {index}");
        // The 14-bit centre is the 32-bit centre, and the maximum is the maximum.
        assert_eq!(from(index, 0x2000), 0x8000_0000, "index {index}");
        assert_eq!(from(index, 0x3FFF), 0xFFFF_FFFF, "index {index}");
    }
}

/// M2-115 section 4.4.1: the data of a zero-extended Registered Controller goes back to 14 bits
/// with `scaleDownRounding(value, 32, 14)`, which adds half the scaled range before the shift and
/// clamps to 0x3FFF; any other index takes the top 14 bits. An avoided extreme moves only the
/// scaled values.
/// Spec: m2-115/4.4.1
#[test]
fn registered_controller_data_rounds_to_14_bits_below_index_32() {
    let back = |mode: Translation, index: u8, value: u32| {
        mode.registered(U7::new(index).unwrap(), ControlValue::new(value))
            .get()
    };
    let scaled = Translation::Default;
    // Half of the 2^18 range rounds up: 0x1_FFFF is below it and 0x2_0000 is at it.
    assert_eq!(back(scaled, 0, 0x1_FFFF), 0);
    assert_eq!(back(scaled, 0, 0x2_0000), 1);
    assert_eq!(back(scaled, 0, 0xFFFC_0000), 0x3FFF);
    // 0xFFFE_0000 rounds to 0x4000, which the clamp holds at the maximum.
    assert_eq!(back(scaled, 0, 0xFFFE_0000), 0x3FFF);
    assert_eq!(back(scaled, 31, u32::MAX), 0x3FFF);
    // Index 32 and up truncates to the top 14 bits.
    assert_eq!(back(scaled, 32, 0x2_0000), 0);
    assert_eq!(back(scaled, 32, 0x8000_0000), 0x2000);
    assert_eq!(back(scaled, 32, u32::MAX), 0x3FFF);
    // D.1.5: avoiding the extremes keeps a value above 0 off 0 where the data is scaled, and
    // leaves the zero-extended index as it was.
    assert_eq!(back(Translation::SpecialConsiderations, 32, 1), 1);
    assert_eq!(back(Translation::SpecialConsiderations, 0, 1), 0);
}

/// `Message::to_midi2` turns a MIDI 1.0 channel voice message into the MIDI 2.0 one that M2-115
/// section 3 and M2-104 D.3.1 give (7 bits scaled Min-Center-Max, a Note On at velocity 0 a Note
/// Off at 0x8000), keeps its address, and gives every other message back as it was.
/// Spec: m2-115/3.1, m2-104/d.3.1
#[test]
fn to_midi2_scales_a_midi1_voice_and_leaves_every_other_message() {
    let at = address(5);
    let note = NoteNumber::new(60).unwrap();
    let midi1 = |voice| Message::Midi1ChannelVoice(at, voice);
    assert_eq!(
        midi1(tutti_midi1::channel_voice::Message::note_on(
            note,
            U7::new(127).unwrap()
        ))
        .to_midi2(),
        Ok(Message::Midi2ChannelVoice(
            at,
            midi2::ChannelVoice::note_on(note, Velocity::new(0xFFFF))
        ))
    );
    assert_eq!(
        midi1(tutti_midi1::channel_voice::Message::note_on(
            note,
            U7::new(0).unwrap()
        ))
        .to_midi2(),
        Ok(Message::Midi2ChannelVoice(
            at,
            midi2::ChannelVoice::note_off(note, Velocity::new(0x8000))
        ))
    );
    assert_eq!(
        midi1(tutti_midi1::channel_voice::Message::control_change(
            ControllerNumber::new(7).unwrap(),
            U7::new(64).unwrap()
        ))
        .to_midi2(),
        Ok(Message::Midi2ChannelVoice(
            at,
            midi2::ChannelVoice::control_change(
                ControllerNumber::new(7).unwrap(),
                ControlValue::CENTER
            )
        ))
    );
    for other in [
        Message::System(Group::MIN, system::Message::RealTime(RealTime::TimingClock)),
        Message::Utility(Utility::Noop),
        Message::Midi2ChannelVoice(
            at,
            midi2::ChannelVoice::note_on(note, Velocity::new(0x1234)),
        ),
    ] {
        assert_eq!(other.to_midi2(), Ok(other));
    }
}

/// M2-104 section 7.4.6: a MIDI 2.0 Protocol receiver ignores Bank Select (0 and 32), Data Entry
/// (6 and 38) and the RPN and NRPN selects (98 to 101), which the Program Change and the
/// Registered and Assignable Controller messages carry. A stateless translation refuses each of
/// them with the controller, `Message::to_midi2` as well, and converts every other Control Change.
#[test]
fn a_control_change_a_midi2_receiver_ignores_is_refused_not_converted() {
    let at = address(5);
    let mut refused = Vec::new();
    for number in 0..=127u8 {
        let controller = ControllerNumber::new(number).unwrap();
        let change =
            tutti_midi1::channel_voice::Message::control_change(controller, U7::new(9).unwrap());
        match Message::Midi1ChannelVoice(at, change).to_midi2() {
            Ok(message) => assert_eq!(
                message,
                Message::Midi2ChannelVoice(
                    at,
                    midi2::ChannelVoice::control_change(
                        controller,
                        ControlValue::from(U7::new(9).unwrap())
                    )
                )
            ),
            Err(error) => {
                assert_eq!(
                    Some(error),
                    IgnoredInMidi2Error::from_controller(controller)
                );
                refused.push(number);
            }
        }
    }
    assert_eq!(refused, [0, 6, 32, 38, 98, 99, 100, 101]);
}

/// A MIDI 2.0 receiver ignores a Control Change of CC 0, 6, 32, 38 or 98 to 101 (M2-104
/// section 7.4.6), so D.2 sends no MIDI 1.0 controller for it, in either mode, and says so.
/// Every other number is sent.
/// Spec: m2-104/7.4.6#5, m2-104/rx/ignored-control-changes
#[test]
fn a_control_change_a_midi2_receiver_ignores_is_not_sent_as_midi1() {
    for number in 0..128u8 {
        let controller = ControllerNumber::new(number).unwrap();
        let change = Message::Midi2ChannelVoice(
            address(0),
            midi2::ChannelVoice::ControlChange {
                controller,
                value: ControlValue::new(0x8000_0000),
            },
        );
        let ignored = [0, 6, 32, 38, 98, 99, 100, 101].contains(&number);
        for mode in [Translation::Default, Translation::SpecialConsiderations] {
            let sent: Result<Vec<Vec<u8>>, Untranslatable> = change
                .to_midi1(mode)
                .map(|sent| sent.map(|bytes| bytes.as_slice().to_vec()).collect());
            let want = if ignored {
                Err(Untranslatable::Ignored(
                    IgnoredInMidi2Error::from_controller(controller).unwrap(),
                ))
            } else {
                Ok(vec![vec![0xB0, number, 64]])
            };
            assert_eq!(sent, want, "CC {number}, {mode:?}");
        }
    }
}
