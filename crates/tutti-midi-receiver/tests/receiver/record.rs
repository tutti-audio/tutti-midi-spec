//! A record of what a target was sent is what the target keeps.

use tutti_midi_receiver::{
    Checkpoint, ParameterCapacity, PerNoteCapacity, Reset, ResetList, ResetLists, ResetValues,
    Unlisted,
};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::Nrpn;
use tutti_ump::midi2::Bank;
use tutti_ump::midi2::{BendValue, PerNoteManagement, RegisteredPerNoteController};
use tutti_ump::reserved::MaybeReserved;

use super::*;

static KEEPS_MODULATION: ResetList = ResetList {
    controllers: &[(ControllerNumber::MODULATION_WHEEL, Reset::Keep)],
    parameters: &[],
    settings: &[],
    unlisted: Unlisted::Start,
    values: ResetValues::Any,
};

/// Little room, so that a stream fills it.
pub(super) fn small() -> Config {
    Config {
        parameters: ParameterCapacity::new(8).unwrap(),
        per_note_values: PerNoteCapacity::new(24).unwrap(),
        ..POLY
    }
}

/// The lists on channel 1, in a receiver and in a record of it.
pub(super) fn lists() -> ResetLists {
    let mut lists = ResetLists::NONE;
    lists.push(&KEEPS_MODULATION).unwrap();
    lists
}

/// Any channel voice message on one of four channels.
pub(super) fn any(random: &mut SplitMix64) -> (MidiChannel, ChannelVoice) {
    let on = channel(random.below(4) as u8);
    let note = key(60 + random.below(5) as u8);
    let word = random.below(1 << 32) as u32;
    let value = ControlValue::new(word);
    let seven = random.below(128) as u8;
    let nrpn =
        |bank: u8, index: u64| Nrpn::new(U7::new(bank).unwrap(), U7::new(index as u8).unwrap());
    let message = match random.below(20) {
        0 => note_on(note.get()),
        1 => note_off(note.get()),
        2..=4 => {
            let numbers = [
                1, 7, 10, 11, 33, 39, 42, 64, 65, 66, 67, 68, 69, 71, 84, 91, 121, 123, 124, 125,
                126, 127, 5, 37,
            ];
            let number = numbers[random.below(numbers.len() as u64) as usize];
            let value = match number {
                126 => 1 + random.below(3) as u8,
                84 => 60 + random.below(5) as u8,
                _ => seven,
            };
            control_change(number, value)
        }
        5 => bend(word),
        6 => ChannelVoice::ChannelPressure(value),
        7 => registered(random.below(6) as u8, word),
        8 => relative(
            random.below(6) as u8,
            random.below(1 << 24) as i32 - (1 << 23),
        ),
        9 => ChannelVoice::AssignableController {
            controller: nrpn(3, random.below(12)),
            value,
        },
        10 => ChannelVoice::RelativeAssignableController {
            controller: nrpn(3, random.below(12)),
            data: word as i32,
        },
        11 => ChannelVoice::AssignableController {
            controller: nrpn(120, random.below(10)),
            value,
        },
        12 => ChannelVoice::ProgramChange {
            program: U7::new(seven).unwrap(),
            bank: (random.below(2) == 0).then(|| Bank {
                msb: U7::new(seven % 3).unwrap(),
                lsb: U7::MIN,
            }),
        },
        13 => ChannelVoice::PerNotePitchBend {
            note,
            value: BendValue::new(word),
        },
        14 => ChannelVoice::PolyPressure { note, value },
        15 => ChannelVoice::RegisteredPerNoteController {
            note,
            controller: MaybeReserved::Value(RegisteredPerNoteController::Volume),
            value,
        },
        16 => ChannelVoice::AssignablePerNoteController {
            note,
            controller: seven,
            value,
        },
        17 => match random.below(3) {
            0 => PerNoteManagement::Reset.voice(note),
            1 => PerNoteManagement::Detach.voice(note),
            _ => PerNoteManagement::DetachAndReset.voice(note),
        },
        18 => ChannelVoice::RegisteredController {
            controller: Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND,
            value: ControlValue::new((random.below(96) as u32) << 25),
        },
        _ => control_change(121, 0),
    };
    (on, message)
}

/// A receiver that got a stream, and a record that was told each message of it, keep the same:
/// values, modes, pedals, the reset lists' work and what there was no room for.
#[test]
fn a_record_of_what_was_sent_is_the_receivers_checkpoint() {
    let config = small();
    for stream in 0..30_u64 {
        let mut random = SplitMix64(0x0BAD_5EED ^ (stream + 1));
        let mut receiver = Receiver::<u32>::new(Group::MIN, config);
        let mut record = Checkpoint::new(config);
        let mut kept = Checkpoint::new(config);
        receiver.set_reset_lists(channel(1), lists());
        record.set_reset_lists(channel(1), lists());
        for id in 0..250 {
            let (on, message) = any(&mut random);
            receiver.receive(on, message, id, |_| None);
            record.record_sent(on, message);
            receiver.checkpoint_into(&mut kept).unwrap();
            assert_eq!(
                record, kept,
                "stream {stream}, message {id}: {message:?} on {on:?}"
            );
        }
    }
}
