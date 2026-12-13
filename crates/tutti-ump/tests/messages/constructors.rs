//! The constructors that spell a packet's parts: `Address::first`, the
//! `tutti_midi1::channel_voice::ChannelVoice` and `tutti_ump::midi2::ChannelVoice` constructors, `Message::midi1` and `midi2`, and the
//! Timing Clock rate.

use tutti_ump::byte_stream::parse_exact;
use tutti_ump::midi2;
use tutti_ump::sysex7;

use tutti_midi1::system::System;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_midi1::{
    channel_voice::ControllerNumber, channel_voice::NoteNumber, channel_voice::Nrpn,
    channel_voice::Rpn,
};
use tutti_ump::midi2::Attribute;
use tutti_ump::{Address, Message, MidiGroup, Ump, Unknown};
use tutti_ump::{
    channel_voice::BendValue, channel_voice::ControlValue, channel_voice::NoteVelocity,
};
use tutti_units::OutOfRange;

#[test]
fn first_is_the_first_group_with_the_channel() {
    for c in 0..16 {
        let channel = MidiChannel::new(c).unwrap();
        let a = Address::from(channel);
        assert_eq!(a.group, MidiGroup::new(0).unwrap());
        assert_eq!(a.channel, channel);
    }
}

/// M2-104 section 7.4.2: Note On and Note Off carry a 16-bit velocity and an
/// attribute type, and no attribute is type 0.
/// Spec: m2-104/7.4.14#3
#[test]
fn note_constructors_are_the_no_attribute_messages() {
    let note = NoteNumber::new(60).unwrap();
    assert_eq!(
        midi2::ChannelVoice::note_on(note, NoteVelocity::new(0x8000)),
        midi2::ChannelVoice::NoteOn {
            note,
            velocity: NoteVelocity::new(0x8000),
            attribute: Attribute::None
        }
    );
    assert_eq!(
        midi2::ChannelVoice::note_off(note, NoteVelocity::new(0x1234)),
        midi2::ChannelVoice::NoteOff {
            note,
            velocity: NoteVelocity::new(0x1234),
            attribute: Attribute::None
        }
    );
    // On the wire: group 0, channel 3, note 60, no attribute (Table 4's words).
    let address = Address::from(MidiChannel::new(3).unwrap());
    let on = Ump::from(Message::Midi2ChannelVoice(
        address,
        midi2::ChannelVoice::note_on(note, NoteVelocity::new(0x8000)),
    ));
    assert_eq!(on, Ump::masked([0x4093_3C00, 0x8000_0000, 0, 0]));
    let off = Ump::from(Message::Midi2ChannelVoice(
        address,
        midi2::ChannelVoice::note_off(note, NoteVelocity::new(0x1234)),
    ));
    assert_eq!(off, Ump::masked([0x4083_3C00, 0x1234_0000, 0, 0]));
    assert!(matches!(
        on.decode(),
        Ok(Message::Midi2ChannelVoice(
            _,
            midi2::ChannelVoice::NoteOn { velocity, .. }
        )) if velocity == NoteVelocity::new(0x8000)
    ));
}

/// M2-104 section 7.4.14, Table 8: the one attribute a sender writes for data
/// that fits no defined Attribute Type, or of a type it does not know, is type
/// 0x01 (Manufacturer Specific): byte 4 of the first word is 0x01 and the low
/// half of the second word is the data, whatever the 16 bits are. No other
/// free-form type is writable: `OtherAttribute` has no public
/// field (a `compile_fail` doctest in `attribute.rs`).
/// Spec: m2-104/7.4.14#4, m2-104/7.4.14#5
#[test]
fn attribute_data_that_fits_no_defined_type_is_type_one() {
    let address = Address::from(MidiChannel::new(3).unwrap());
    let note = NoteNumber::new(60).unwrap();
    let velocity = NoteVelocity::new(0x8000);
    for data in [0x0000u16, 0x0001, 0x1234, 0x8000, 0xFFFF] {
        let attribute = Attribute::Manufacturer(data);
        let on = Ump::from(Message::Midi2ChannelVoice(
            address,
            midi2::ChannelVoice::NoteOn {
                note,
                velocity,
                attribute,
            },
        ));
        let off = Ump::from(Message::Midi2ChannelVoice(
            address,
            midi2::ChannelVoice::NoteOff {
                note,
                velocity,
                attribute,
            },
        ));
        let low = 0x8000_0000 | u32::from(data);
        assert_eq!(on, Ump::masked([0x4093_3C01, low, 0, 0]), "{data:#06x}");
        assert_eq!(off, Ump::masked([0x4083_3C01, low, 0, 0]), "{data:#06x}");
    }
}

/// MIDI 1.0 Detailed Specification: 24 Timing Clocks per quarter note.
#[test]
fn a_quarter_note_is_24_timing_clocks() {
    assert_eq!(System::TIMING_CLOCKS_PER_QUARTER, 24);
}

/// `Address::new` is the pair, and a bare channel is an address in the first
/// Group (`From<MidiChannel>`), the one a single-group sender uses.
#[test]
fn an_address_is_a_group_and_a_channel_and_a_bare_channel_is_in_the_first_group() {
    let a = Address {
        group: MidiGroup::new(5).unwrap(),
        channel: MidiChannel::new(9).unwrap(),
    };
    assert_eq!(
        (a.group, a.channel),
        (MidiGroup::new(5).unwrap(), MidiChannel::new(9).unwrap())
    );
    for c in 0..16 {
        let channel = MidiChannel::new(c).unwrap();
        assert_eq!(
            Address::from(channel),
            Address {
                group: MidiGroup::new(0).unwrap(),
                channel
            }
        );
    }
}

/// M2-104 section 7.3 (MIDI 1.0 Channel Voice, type 2): each message's words,
/// written from the figures, for group 0 channel 2 and for group 3 channel 2.
/// Spec: m2-104/msg/2/8, m2-104/msg/2/9, m2-104/msg/2/a, m2-104/msg/2/b, m2-104/msg/2/c, m2-104/msg/2/d, m2-104/msg/2/e
#[test]
fn the_midi1_constructors_are_the_section_7_3_words() {
    let ch = MidiChannel::new(2).unwrap();
    let (note, v) = (NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    let cc = ControllerNumber::new(7).unwrap();
    let words = |m: Message| Ump::from(m).words()[0];
    assert_eq!(
        words(Message::midi1(
            ch,
            tutti_midi1::channel_voice::ChannelVoice::note_on(note, v)
        )),
        0x2092_3C64
    );
    assert_eq!(
        words(Message::midi1(
            ch,
            tutti_midi1::channel_voice::ChannelVoice::note_off(note, U7::new(64).unwrap())
        )),
        0x2082_3C40
    );
    assert_eq!(
        words(Message::midi1(
            ch,
            tutti_midi1::channel_voice::ChannelVoice::control_change(cc, v)
        )),
        0x20B2_0764
    );
    assert_eq!(
        words(Message::midi1(
            ch,
            tutti_midi1::channel_voice::ChannelVoice::ProgramChange(U7::new(5).unwrap())
        )),
        0x20C2_0500
    );
    // 0x2000 is centred: LSB 0x00, MSB 0x40 (two 7-bit bytes, LSB first).
    assert_eq!(
        words(Message::midi1(
            ch,
            tutti_midi1::channel_voice::ChannelVoice::PitchBend(U14::new(0x2000).unwrap())
        )),
        0x20E2_0040
    );
    // The Group is the second nibble.
    let g3 = Address {
        group: MidiGroup::new(3).unwrap(),
        channel: ch,
    };
    assert_eq!(
        words(Message::midi1(
            g3,
            tutti_midi1::channel_voice::ChannelVoice::note_on(note, v)
        )),
        0x2392_3C64
    );
}

/// M2-104 section 7.4 (MIDI 2.0 Channel Voice, type 4): the 2.0 forms carry
/// the wire's wider integers, no attribute and no bank.
#[test]
fn the_midi2_constructors_are_the_section_7_4_words() {
    let ch = MidiChannel::new(2).unwrap();
    let note = NoteNumber::new(60).unwrap();
    let cc = ControllerNumber::new(7).unwrap();
    let words = |m: Message| {
        let w = <[u32; 4]>::from(Ump::from(m));
        (w[0], w[1])
    };
    assert_eq!(
        words(Message::Midi2ChannelVoice(
            ch.into(),
            midi2::ChannelVoice::note_on(note, NoteVelocity::new(0x8000))
        )),
        (0x4092_3C00, 0x8000_0000)
    );
    assert_eq!(
        words(Message::Midi2ChannelVoice(
            ch.into(),
            midi2::ChannelVoice::note_off(note, NoteVelocity::new(0x1234))
        )),
        (0x4082_3C00, 0x1234_0000)
    );
    assert_eq!(
        words(Message::Midi2ChannelVoice(
            ch.into(),
            midi2::ChannelVoice::ControlChange {
                controller: cc,
                value: ControlValue::new(0xDEAD_BEEF)
            }
        )),
        (0x40B2_0700, 0xDEAD_BEEF)
    );
    // The program is the top byte of the second word; Bank Valid is clear.
    assert_eq!(
        words(Message::Midi2ChannelVoice(
            ch.into(),
            midi2::ChannelVoice::ProgramChange {
                program: U7::new(5).unwrap(),
                bank: None
            }
        )),
        (0x40C2_0000, 0x0500_0000)
    );
    assert_eq!(
        words(Message::Midi2ChannelVoice(
            ch.into(),
            midi2::ChannelVoice::PitchBend(BendValue::new(0x8000_0000))
        )),
        (0x40E2_0000, 0x8000_0000)
    );
}

/// A constructed message is the one its packet decodes to, in both protocols.
#[test]
fn a_constructed_message_decodes_back_to_itself() {
    let ch = MidiChannel::new(15).unwrap();
    let (note, v) = (NoteNumber::new(127).unwrap(), U7::new(127).unwrap());
    let cc = ControllerNumber::new(64).unwrap();
    for m in [
        Message::midi1(
            ch,
            tutti_midi1::channel_voice::ChannelVoice::note_on(note, v),
        ),
        Message::midi1(
            ch,
            tutti_midi1::channel_voice::ChannelVoice::note_off(note, v),
        ),
        Message::midi1(
            ch,
            tutti_midi1::channel_voice::ChannelVoice::control_change(cc, v),
        ),
        Message::midi1(
            ch,
            tutti_midi1::channel_voice::ChannelVoice::ProgramChange(v),
        ),
        Message::midi1(
            ch,
            tutti_midi1::channel_voice::ChannelVoice::PitchBend(U14::MAX),
        ),
        Message::Midi2ChannelVoice(
            ch.into(),
            midi2::ChannelVoice::note_on(note, NoteVelocity::new(0xFFFF)),
        ),
        Message::Midi2ChannelVoice(
            ch.into(),
            midi2::ChannelVoice::note_off(note, NoteVelocity::MIN),
        ),
        Message::Midi2ChannelVoice(
            ch.into(),
            midi2::ChannelVoice::ControlChange {
                controller: cc,
                value: ControlValue::new(u32::MAX),
            },
        ),
        Message::Midi2ChannelVoice(
            ch.into(),
            midi2::ChannelVoice::ProgramChange {
                program: v,
                bank: None,
            },
        ),
        Message::Midi2ChannelVoice(
            ch.into(),
            midi2::ChannelVoice::PitchBend(BendValue::new(u32::MAX)),
        ),
    ] {
        assert_eq!(Ump::from(m).decode(), Ok(m));
    }
}

/// A packet that holds no defined message is an error that names its words,
/// and is an `Error` a caller can `?`.
#[test]
fn an_unknown_packet_says_which_words_it_could_not_read() {
    // Message type 0x6 is reserved.
    let packet = Ump::masked([0x6000_1234, 0, 0, 0]);
    let err: Box<dyn std::error::Error> = Box::new(packet.decode().unwrap_err());
    assert_eq!(packet.decode().map_err(Unknown::ump), Err(packet));
    assert!(err.to_string().contains("60001234"), "{err}");
}

/// M2-104 section 7.3: the MIDI 1.0 constructors at other channels and data
/// than the figures above, and the MIDI 1.0 bytes of the same messages.
/// Spec: m2-104/msg/2/8, m2-104/msg/2/9, m2-104/msg/2/b
#[test]
fn the_midi1_constructors_agree_with_the_midi1_byte_stream() {
    let note = NoteNumber::new(60).unwrap();
    let words = |channel: u8, voice: tutti_midi1::channel_voice::ChannelVoice| {
        Ump::from(Message::midi1(MidiChannel::new(channel).unwrap(), voice))
    };
    assert_eq!(
        <[u32; 4]>::from(words(
            0,
            tutti_midi1::channel_voice::ChannelVoice::note_on(note, U7::new(100).unwrap())
        )),
        [0x2090_3C64, 0, 0, 0]
    );
    assert_eq!(
        <[u32; 4]>::from(words(
            3,
            tutti_midi1::channel_voice::ChannelVoice::note_off(note, U7::new(0).unwrap())
        )),
        [0x2083_3C00, 0, 0, 0]
    );
    assert_eq!(
        <[u32; 4]>::from(words(
            2,
            tutti_midi1::channel_voice::ChannelVoice::control_change(
                ControllerNumber::VOLUME,
                U7::new(100).unwrap()
            )
        )),
        [0x20B2_0764, 0, 0, 0]
    );
    assert_eq!(
        parse_exact(MidiGroup::MIN, &[0x90, 60, 100]).map(Ump::from),
        Some(words(
            0,
            tutti_midi1::channel_voice::ChannelVoice::note_on(note, U7::new(100).unwrap())
        ))
    );
    assert_eq!(parse_exact(MidiGroup::MIN, &[0xF0, 1, 0xF7]), None);
    // Polyphonic key pressure is status 0xA, key then pressure.
    assert_eq!(
        words(
            1,
            tutti_midi1::channel_voice::ChannelVoice::PolyPressure {
                note,
                pressure: U7::new(9).unwrap()
            }
        )
        .words()[0],
        0x20A1_3C09
    );
}

/// M2-104 Table 34: a MIDI 2.0 Note On at group 2, channel 5 puts the 16-bit
/// velocity in the high half of the second word.
/// Spec: m2-104/msg/4/9
#[test]
fn the_midi2_note_constructors_have_the_note_layout_in_any_group() {
    let address = Address {
        group: MidiGroup::new(2).unwrap(),
        channel: MidiChannel::new(5).unwrap(),
    };
    let note = NoteNumber::new(60).unwrap();
    let on = Ump::from(Message::midi2(
        address,
        midi2::ChannelVoice::note_on(note, NoteVelocity::new(0x8000)),
    ));
    let off = Ump::from(Message::midi2(
        address,
        midi2::ChannelVoice::note_off(note, NoteVelocity::new(0x1234)),
    ));
    assert_eq!(<[u32; 4]>::from(on), [0x4295_3C00, 0x8000_0000, 0, 0]);
    assert_eq!(<[u32; 4]>::from(off), [0x4285_3C00, 0x1234_0000, 0, 0]);
    assert_eq!(NoteVelocity::CENTER.get(), 0x8000);
}

/// M2-104 section 7.4: each MIDI 2.0 voice message is the one whose status
/// nibble the section gives it, with its fields in the words the figures show.
/// Spec: m2-104/msg/4/0, m2-104/msg/4/2, m2-104/msg/4/3, m2-104/msg/4/4, m2-104/msg/4/5, m2-104/msg/4/6, m2-104/msg/4/a, m2-104/msg/4/b, m2-104/msg/4/c
#[test]
fn the_midi2_voice_messages_are_the_section_7_4_words_for_every_status() {
    let ch = MidiChannel::new(1).unwrap();
    let note = NoteNumber::new(60).unwrap();
    let value = ControlValue::new(0x1234_5678);
    let words = |voice: midi2::ChannelVoice| {
        let w = <[u32; 4]>::from(Ump::from(Message::midi2(ch, voice)));
        (w[0], w[1])
    };
    assert_eq!(
        words(midi2::ChannelVoice::control_change(
            ControllerNumber::VOLUME,
            value
        )),
        (0x40B1_0700, 0x1234_5678)
    );
    assert_eq!(
        words(midi2::ChannelVoice::PolyPressure { note, value }),
        (0x40A1_3C00, 0x1234_5678)
    );
    assert_eq!(
        words(midi2::ChannelVoice::PerNotePitchBend {
            note,
            value: BendValue::CENTER
        }),
        (0x4061_3C00, 0x8000_0000)
    );
    assert_eq!(
        words(midi2::ChannelVoice::ProgramChange {
            program: U7::new(5).unwrap(),
            bank: None
        }),
        (0x40C1_0000, 0x0500_0000)
    );
    assert_eq!(
        words(midi2::ChannelVoice::Registered {
            controller: Rpn::PER_NOTE_PITCH_BEND_SENSITIVITY,
            value
        }),
        (0x4021_0007, 0x1234_5678)
    );
    let nrpn = Nrpn::new(U7::new(10).unwrap(), U7::new(5).unwrap());
    assert_eq!(
        words(midi2::ChannelVoice::Assignable {
            controller: nrpn,
            value
        }),
        (0x4031_0A05, 0x1234_5678)
    );
    assert_eq!(
        words(midi2::ChannelVoice::RelativeRegistered {
            controller: Rpn::CHANNEL_FINE_TUNING,
            delta: -1
        }),
        (0x4041_0001, 0xFFFF_FFFF)
    );
    assert_eq!(
        words(midi2::ChannelVoice::RelativeAssignable {
            controller: nrpn,
            delta: 2
        }),
        (0x4051_0A05, 2)
    );
}

/// M2-104 Table 34: a payload of 6 bytes or fewer fits one Complete packet;
/// one more byte takes two packets.
/// Spec: m2-104/msg/3/0
#[test]
fn a_sysex7_payload_of_seven_bytes_is_two_packets() {
    let packets = |payload: &[u8]| {
        sysex7::Packets::from_payload(MidiGroup::MIN, sysex7::Payload::try_from(payload).unwrap())
            .count()
    };
    assert_eq!(packets(&[1, 2, 3]), 1);
    assert_eq!(packets(&[1, 2, 3, 4, 5, 6]), 1);
    assert_eq!(packets(&[1, 2, 3, 4, 5, 6, 7]), 2);
}

#[test]
fn a_note_number_past_127_is_refused() {
    assert_eq!(NoteNumber::new(128), None);
    assert_eq!(
        NoteNumber::try_from(128),
        Err(OutOfRange::<NoteNumber>(128))
    );
}
