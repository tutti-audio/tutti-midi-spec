//! The translators' guarantee that they allocate nothing, run under `assert_no_alloc`
//! (which aborts the test on an allocation), with the packet counts the spec's rules give.

use crate::common::{A, cc};
use assert_no_alloc::assert_no_alloc;
use tutti_ump::byte_stream;
use tutti_ump::byte_stream::ExtremeValues;
use tutti_ump::midi2;
use tutti_ump::sysex7;

use tutti_midi1::U7;
use tutti_midi1::{
    channel_voice::NoteNumber, control_change::ControllerNumber, parameter_number::Nrpn,
    parameter_number::Rpn,
};
use tutti_ump::Form;
use tutti_ump::{Message, MidiGroup};
use tutti_ump::{
    channel_voice::Bank, channel_voice::BendValue, channel_voice::ControlValue,
    channel_voice::NoteVelocity,
};

fn note() -> NoteNumber {
    NoteNumber::new(60).unwrap()
}

/// M2-104 D.3: one packet per message that translates alone and per run that ends, none per
/// absorbed select, Data Entry, Bank Select or prefix, and none for a MIDI 2.0 Control Change the
/// Protocol ignores (section 7.4.6). Reset All Controllers drops the run it finds waiting.
/// Spec: m2-104/d.3.3#7, m2-104/d.3.4#1
#[test]
fn the_midi_2_translator_allocates_nothing() {
    let mut translator = byte_stream::Translator::new();
    let input = [
        // RPN 0/0, Data Entry 12 then 0: one Registered Controller on the CC 38.
        cc(ControllerNumber::RPN_MSB, 0),
        cc(ControllerNumber::RPN_LSB, 0),
        cc(ControllerNumber::DATA_ENTRY_MSB, 12),
        cc(ControllerNumber::DATA_ENTRY_LSB, 0),
        // NRPN 1/2 with a CC 6 that waits for a trigger, which Reset All Controllers is not.
        cc(ControllerNumber::NRPN_MSB, 1),
        cc(ControllerNumber::NRPN_LSB, 2),
        cc(ControllerNumber::DATA_ENTRY_MSB, 5),
        // Bank Select 1/2 rides on the Program Change.
        cc(ControllerNumber::BANK_SELECT, 1),
        cc(ControllerNumber::BANK_SELECT_LSB, 2),
        Message::midi1(
            A,
            tutti_midi1::channel_voice::Message::ProgramChange(U7::new(3).unwrap()),
        )
        .into(),
        // A High Resolution Velocity Prefix, then its Note On.
        cc(ControllerNumber::HIGH_RESOLUTION_VELOCITY_PREFIX, 5),
        Message::midi1(
            A,
            tutti_midi1::channel_voice::Message::note_on(note(), U7::new(100).unwrap()),
        )
        .into(),
        // A Control Change with no state, a MIDI 2.0 message and an ignored MIDI 2.0 CC.
        cc(ControllerNumber::new(7).unwrap(), 90),
        Message::midi2(A, midi2::ChannelVoice::note_on(note(), NoteVelocity::MAX)).into(),
        Message::midi2(
            A,
            midi2::ChannelVoice::control_change(
                ControllerNumber::DATA_ENTRY_MSB,
                ControlValue::MIN,
            ),
        )
        .into(),
        // Reset All Controllers passes on and drops the waiting CC 6.
        cc(ControllerNumber::RESET_ALL_CONTROLLERS, 0),
        // A run that only `flush` sends.
        cc(ControllerNumber::RPN_MSB, 0),
        cc(ControllerNumber::RPN_LSB, 1),
        cc(ControllerNumber::DATA_ENTRY_MSB, 9),
    ];
    let mut translated = 0;
    let mut flushed = Count(0);
    assert_no_alloc(|| {
        for ump in input {
            translated += usize::from(translator.push(ump).is_some());
        }
        translator.flush(&mut flushed);
        translator.reset_group(MidiGroup::MIN);
        translator.reset();
    });
    // The Registered Controller, the Program Change, the Note On, the CC 7, the MIDI 2.0
    // Note On and the Reset All Controllers.
    assert_eq!(translated, 6);
    assert_eq!(flushed.0, 1);
}

/// M2-104 D.2: a controller is the four Control Changes of D.2.3, a Program Change with a bank
/// three messages (D.2.4), a note one, and a per-note message or a System Exclusive none (D.2.8).
/// Spec: m2-104/d.2.3#1, m2-104/d.2.4#1, m2-104/d.2.8#1
#[test]
fn to_midi1_allocates_nothing() {
    let sysex = sysex7::Packet::new(Form::Complete, &[0x7E, 0x7F, 0x06, 0x01]).unwrap();
    let input: [Message; 6] = [
        Message::midi2(
            A,
            midi2::ChannelVoice::Registered {
                controller: Rpn::PITCH_BEND_SENSITIVITY,
                value: ControlValue::new(12 << 25),
            },
        ),
        Message::midi2(
            A,
            midi2::ChannelVoice::Assignable {
                controller: Nrpn::new(U7::new(1).unwrap(), U7::new(2).unwrap()),
                value: ControlValue::new(1 << 31),
            },
        ),
        Message::midi2(
            A,
            midi2::ChannelVoice::ProgramChange {
                program: U7::new(3).unwrap(),
                bank: Some(Bank {
                    msb: U7::new(1).unwrap(),
                    lsb: U7::new(2).unwrap(),
                }),
            },
        ),
        Message::midi2(
            A,
            midi2::ChannelVoice::PerNotePitchBend {
                note: note(),
                value: BendValue::CENTER,
            },
        ),
        Message::SysEx7(A.group, sysex),
        Message::midi2(A, midi2::ChannelVoice::note_on(note(), NoteVelocity::MAX)),
    ];
    let mut messages = 0;
    let mut bytes = 0;
    assert_no_alloc(|| {
        for message in input {
            if let Ok(sent) = message.to_midi1(ExtremeValues::DefaultTranslation) {
                for sent in sent {
                    messages += 1;
                    bytes += sent.as_slice().len();
                }
            }
        }
    });
    // 4 + 4 + 3 + 0 + 0 + 1 messages; eleven of three bytes and a two-byte Program Change.
    assert_eq!((messages, bytes), (12, 35));
}

/// An `Extend` that counts and keeps nothing, so a flush into it allocates nothing.
struct Count(usize);

impl Extend<tutti_ump::Ump> for Count {
    fn extend<I: IntoIterator<Item = tutti_ump::Ump>>(&mut self, packets: I) {
        self.0 += packets.into_iter().count();
    }
}
