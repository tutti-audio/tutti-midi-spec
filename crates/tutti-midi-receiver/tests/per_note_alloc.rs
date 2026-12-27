//! The per-note state allocates nothing once it is made.

use assert_no_alloc::assert_no_alloc;
use tutti_midi_receiver::{LIVE_NOTES, MAX_PER_NOTE_EVENTS, PerNoteCapacity, PerNoteState};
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
    let mut state = PerNoteState::<u32>::new(
        GroupsSpanned::new(16).unwrap(),
        Semitones::new(48.0),
        PerNoteCapacity::DEFAULT,
    );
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

/// The most each call reports fits the room made at the start: a start with every value of its
/// number, a Reset of every live note that was told them all, and a bend, a Pitch Control for
/// Poly Pressure, a pressure reset and a release of every note of a channel.
#[test]
fn the_longest_report_of_each_call_allocates_nothing() {
    let mut state = PerNoteState::<u32>::new(
        GroupsSpanned::MIN,
        Semitones::new(48.0),
        PerNoteCapacity::DEFAULT,
    );
    let address = Address::from(MidiChannel::MIN);
    let note = NoteNumber::new(60).unwrap();
    let value = ControlValue::new(1);
    let registered: Vec<_> = (0..=u8::MAX)
        .filter_map(|number| RegisteredPerNoteController::try_from(number).ok())
        .collect();
    assert_no_alloc(|| {
        for &controller in &registered {
            let message = ChannelVoice::RegisteredPerNoteController {
                note,
                controller: MaybeReserved::Value(controller),
                value,
            };
            state.receive(address, message);
        }
        for controller in 0..=u8::MAX {
            let message = ChannelVoice::AssignablePerNoteController {
                note,
                controller,
                value,
            };
            state.receive(address, message);
        }
        state.receive(address, ChannelVoice::PolyPressure { note, value });
        // Every value but the bend, which has no event of its own.
        let told = registered.len() + 256 + 1;
        for id in 0..LIVE_NOTES as u32 {
            assert_eq!(
                state
                    .start(address, note, Attribute::NoAttributeData, id)
                    .len(),
                1 + told
            );
        }
        // With the oldest put out first.
        assert_eq!(
            state
                .start(address, note, Attribute::NoAttributeData, 9)
                .len(),
            2 + told
        );
        let reset = PerNoteManagement::Reset.voice(note);
        assert_eq!(state.receive(address, reset).len(), LIVE_NOTES * told);
        assert_eq!(MAX_PER_NOTE_EVENTS, LIVE_NOTES * told);

        let every = (0..128u32).flat_map(|key| (0..LIVE_NOTES as u32).map(move |n| (key, n)));
        for (key, n) in every {
            let note = NoteNumber::new(key as u8).unwrap();
            state.start(address, note, Attribute::NoAttributeData, 100 + key * 8 + n);
        }
        for key in 0..128 {
            let note = NoteNumber::new(key).unwrap();
            state.receive(
                address,
                ChannelVoice::PerNotePitchBend {
                    note,
                    value: BendValue::MAX,
                },
            );
            state.receive(address, ChannelVoice::PolyPressure { note, value });
        }
        let all = 128 * LIVE_NOTES;
        let range = ChannelVoice::RegisteredController {
            controller: Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND,
            value: ControlValue::new(12 << 25),
        };
        assert_eq!(state.receive(address, range).len(), all);
        // With a Pitch Control for the pressure, taking it away moves each note too.
        let range = Semitones::new(2.0);
        let moved = state.set_poly_key_pressure_pitch_control(address, range);
        assert_eq!(moved.len(), all);
        assert_eq!(state.reset_pressure(address).len(), 2 * all);
        assert_eq!(state.release_channel(address).len(), all);
    });
}
