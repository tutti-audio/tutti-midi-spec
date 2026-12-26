//! The per-note state allocates nothing once it is made.

use assert_no_alloc::assert_no_alloc;
use tutti_midi_receiver::PerNoteState;
use tutti_midi1::MidiChannel;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::parameter_number::Rpn;
use tutti_ump::function_block::GroupsSpanned;
use tutti_ump::midi2::{
    Attribute, BendValue, ChannelVoice, ControlValue, PerNoteManagement, Pitch,
    RegisteredPerNoteController, Velocity,
};
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::{Address, Group};
use tutti_units::Semitones;

/// `PerNoteState` allocates nothing after `new`, on every path: a start with
/// its stored values and attribute, each controller, Per-Note Management, a
/// sensitivity that resizes a channel's bends, `clear`, and across Groups.
#[test]
fn per_note_state_is_allocation_free() {
    let mut state = PerNoteState::<u32>::new(GroupsSpanned::new(16).unwrap(), Semitones::new(48.0));
    let mut twin = state.clone();
    assert_no_alloc(|| {
        for round in 0..400u32 {
            let address = Address {
                group: Group::new((round % 16) as u8).unwrap(),
                channel: MidiChannel::new((round % 5) as u8).unwrap(),
            };
            let note = NoteNumber::new((round % 128) as u8).unwrap();
            let messages = [
                ChannelVoice::RegisteredPerNoteController {
                    note,
                    controller: MaybeReserved::Value(RegisteredPerNoteController::Pitch7_25),
                    value: ControlValue::new(60 << 25),
                },
                ChannelVoice::AssignablePerNoteController {
                    note,
                    controller: (round % 9) as u8,
                    value: ControlValue::new(1 << 30),
                },
                ChannelVoice::PerNotePitchBend {
                    note,
                    value: BendValue::new(round.wrapping_mul(0x0101_0101)),
                },
                ChannelVoice::PolyPressure {
                    note,
                    value: ControlValue::new(1 << 30),
                },
                ChannelVoice::NoteOn {
                    note,
                    velocity: Velocity::CENTER,
                    attribute: Attribute::Pitch7_9(Pitch::from_q7_9(60 << 9)),
                },
                ChannelVoice::PerNoteManagement {
                    note,
                    management: [
                        PerNoteManagement::Detach,
                        PerNoteManagement::Reset,
                        PerNoteManagement::DetachAndReset,
                    ][(round % 3) as usize],
                },
                ChannelVoice::RegisteredController {
                    controller: Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND,
                    value: ControlValue::new((round % 48) << 25),
                },
            ];
            for &message in &messages {
                std::hint::black_box(state.receive(address, message));
                std::hint::black_box(twin.receive(address, message));
            }
            std::hint::black_box(state.start(address, note, Attribute::NoAttributeData, round));
            std::hint::black_box(state.receive_note_off(address, note));
            std::hint::black_box(state.reset_pressure(address));
            state.end(address, note, round);
            if round % 131 == 130 {
                state.clear();
            }
        }
    });
}
