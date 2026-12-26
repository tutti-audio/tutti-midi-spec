//! What a System On leaves of the tuning (GM2 sections 2.7.1.1 and 4.9.1).

use tutti_universal_sysex::tuning::KeyTable;

use tutti_midi_receiver::{ChannelItem, DataController};

use super::*;

/// A Bulk Tuning Dump of `table` into `program`.
fn dump(program: u8, table: KeyTable) -> Universal {
    non_real_time(NonRealTime::BulkDumpReply {
        program: U7::new(program).unwrap(),
        name: tutti_universal_sysex::tuning::Name::BLANK,
        table,
    })
}

/// Equal temperament with key 60 at note `note`'s pitch.
fn with_key_60_at(note: u8) -> KeyTable {
    let mut table = KeyTable::equal_temperament();
    table.set(key(60), frequency_data(note, 0));
    table
}

/// A receiver whose program 0, which every channel starts on, was dumped over with key 60 a
/// semitone up, and then reset.
fn reset_after_a_dump() -> Rig {
    let mut rig = Rig::new(config(poly(16)));
    rig.universal(dump(0, with_key_60_at(61)));
    assert_eq!(rig.strike_tuning(0, 60), 1.0);
    rig.receiver.reset();
    rig
}

/// GM2 section 2.7.1.1 (p.3): the initial tuning is equal temperament, and System On returns
/// the device to its initial status (section 4.9.1, p.22). A channel plays equal temperament
/// afterwards, though the program it starts on holds another tuning.
#[test]
fn a_reset_channel_plays_equal_temperament_whatever_program_0_holds() {
    let mut rig = reset_after_a_dump();
    assert_eq!(rig.strike_tuning(0, 60), 0.0);
    assert_eq!(rig.receiver.key_tuning(channel(3), key(60)).get(), 0.0);
}

/// Neither specification says a System On clears the tuning memory, so the programs are kept:
/// a channel that selects program 0 again plays what was stored in it.
#[test]
fn a_reset_keeps_the_tuning_programs() {
    let mut rig = reset_after_a_dump();
    let table = rig.receiver.tuning().table(U7::MIN, U7::MIN);
    assert_eq!(table, Some(&with_key_60_at(61)));
    rig.select(0, Rpn::TUNING_PROGRAM_SELECT, 0);
    assert_eq!(rig.strike_tuning(0, 60), 1.0);
    assert_eq!(rig.strike_tuning(1, 60), 0.0, "the channel that did not");
}

/// What is stored in program 0 after the reset is what the channels on it play again: a dump,
/// a Single Note Tuning Change that names a frequency, or a host's table. One of another
/// program, or a change that says "no change" (MTS p.1), is not.
#[test]
fn a_later_write_of_program_0_is_played_again() {
    let mut rig = reset_after_a_dump();
    rig.universal(dump(1, with_key_60_at(70)));
    let no_change = key_change(60, FrequencyData::NO_CHANGE);
    rig.universal(note_change(Timing::RealTime, None, 0, &[no_change]));
    assert_eq!(rig.strike_tuning(0, 60), 0.0);

    rig.universal(dump(0, with_key_60_at(62)));
    assert_eq!(rig.strike_tuning(0, 60), 2.0);

    rig.receiver.reset();
    let other_key = key_change(64, frequency_data(65, 0));
    rig.universal(note_change(Timing::NonRealTime, Some(0), 0, &[other_key]));
    assert_eq!(rig.strike_tuning(0, 60), 2.0);

    rig.receiver.reset();
    rig.receiver
        .set_table(U7::MIN, U7::MIN, with_key_60_at(63))
        .unwrap();
    assert_eq!(rig.strike_tuning(0, 60), 3.0);
}

/// A layer that keeps some of the Master settings across a reset puts them back: the channels
/// are told the pitch the tuning moves them to, and a volume or balance moves none.
#[test]
fn master_settings_put_back_retune_the_channels() {
    let mut rig = Rig::new(config(poly(16)));
    rig.universal(coarse_tuning(0x4C));
    let kept = *rig.receiver.master();
    rig.receiver.reset();
    rig.receiver.set_master(kept);
    let pitches = rig
        .receiver
        .events()
        .iter()
        .filter(|event| {
            matches!(
                event,
                Event::ChannelPitch { channel_tuning, .. }
                    if channel_tuning.get() == 12.0
            )
        })
        .count();
    assert_eq!(pitches, 16);
    assert_eq!(*rig.receiver.master(), kept);
    assert!(
        {
            rig.receiver.set_master(kept);
            rig.receiver.events().is_empty()
        },
        "nothing moves"
    );
}

/// Clearing a channel stops its notes and drops their tuning; another channel's note keeps its
/// own.
#[test]
fn a_cleared_channel_no_longer_keeps_the_tuning_of_its_notes() {
    let mut rig = Rig::new(config(poly(16)));
    let first = rig.strike(1, 60);
    let second = rig.strike(2, 60);
    let events = {
        rig.receiver.clear_channel(channel(1));
        rig.receiver.events()
    };
    assert!(!events.is_empty());
    assert_eq!(rig.tuning_of(first), None);
    assert_eq!(rig.tuning_of(second), Some(0.0));
}

/// One controller returned to its default releases what a lifted damper had down.
#[test]
fn returning_the_damper_to_its_default_releases_its_notes() {
    let mut rig = Rig::new(config(poly(16)));
    let damper = ControllerNumber::DAMPER_PEDAL;
    rig.send(0, control_change(damper, 127));
    rig.strike(0, 60);
    rig.send(0, ChannelVoice::note_off(key(60), Velocity::CENTER));
    let events = {
        rig.receiver.return_item(
            channel(0),
            ChannelItem::Controller(DataController::new(damper).unwrap()),
            &INITIAL,
        );
        rig.receiver.events()
    };
    assert!(
        matches!(
            events[..],
            [Event::Note(midi1::Event::Release { id: 1, .. })]
        ),
        "{events:?}"
    );
}

/// A channel given another's state is in equal temperament as that one is: the other selected
/// program 0 again after the reset, or had not, and a sounding note takes its key's tuning.
#[test]
fn a_copied_channel_takes_the_others_temperament() {
    let mut rig = reset_after_a_dump();
    rig.select(0, Rpn::TUNING_PROGRAM_SELECT, 0);
    let id = rig.strike(1, 60);
    assert_eq!(rig.tuning_of(id), Some(0.0));
    let events = {
        rig.receiver.copy_channel(channel(0), channel(1));
        rig.receiver.events()
    };
    assert_eq!(retunes(&events), [(id, 61.0)]);
    assert_eq!(rig.receiver.key_tuning(channel(1), key(60)).get(), 1.0);
    rig.receiver.copy_channel(channel(2), channel(1));
    assert_eq!(rig.tuning_of(id), Some(0.0));
}
