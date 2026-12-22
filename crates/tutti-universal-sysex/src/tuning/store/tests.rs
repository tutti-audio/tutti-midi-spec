use tutti_midi1::U14;
use tutti_test_support::range_contract::{RangeContract, check_range_contract};

use super::*;
use crate::tuning::{KeyChange, Name, Offsets, ScaleOctave, SingleNoteTuningChangeBank};

fn u7(value: u8) -> U7 {
    U7::new(value).unwrap()
}

fn key(value: u8) -> NoteNumber {
    NoteNumber::new(value).unwrap()
}

fn channel(value: u8) -> MidiChannel {
    MidiChannel::new(value).unwrap()
}

fn count(value: u8) -> Count {
    Count::new(value).unwrap()
}

fn store() -> Store {
    Store::new(Capacity::DEFAULT)
}

/// The offset of `note` on channel `on` playing `program` of bank 0.
fn offset(store: &Store, program: u8, on: u8, note: u8) -> f64 {
    store
        .offset(U7::MIN, u7(program), channel(on), key(note))
        .get()
}

/// The frequency data word of a pitch in semitones and steps of 1/16384.
fn word(semitone: u8, steps: u16) -> FrequencyData {
    FrequencyData::from_parts(u7(semitone), U14::new(steps).unwrap())
}

fn changes(of: &[(u8, FrequencyData)]) -> KeyChanges {
    let mut all = KeyChanges::new();
    for &(k, frequency) in of {
        all.push_within_capacity(KeyChange {
            key: key(k),
            frequency,
        })
        .expect("room");
    }
    all
}

/// A Single Note Tuning Change with a bank.
fn with_bank(bank: u8, program: u8, of: &[(u8, FrequencyData)]) -> NonRealTime {
    NonRealTime::SingleNoteTuningChangeWithBank(SingleNoteTuningChangeBank {
        bank: u7(bank),
        program: u7(program),
        changes: changes(of),
    })
}

/// 1-byte offsets: `cents` over C to B, `0x40` being zero.
fn octave_bytes(of: &[(usize, i8)]) -> [U7; 12] {
    let mut bytes = [u7(0x40); 12];
    for &(class, c) in of {
        bytes[class] = u7(0x40_u8.saturating_add_signed(c));
    }
    bytes
}

fn octave(channels: u16, of: &[(usize, i8)]) -> NonRealTime {
    NonRealTime::ScaleOctaveTuning1Byte(ScaleOctave {
        channels: Set::masked(channels),
        offsets: Offsets(octave_bytes(of)),
    })
}

/// RP-020: the initial tuning of the instrument is equal temperament: every key of every
/// program starts at its own number.
///
/// Spec: gm2/rx/temperament, m2-104/rx/default-temperament
#[test]
fn every_program_starts_in_equal_temperament() {
    let store = store();
    assert_eq!(offset(&store, 0, 0, 61), 0.0);
    assert_eq!(
        store.table(U7::MIN, u7(127)),
        Some(&KeyTable::equal_temperament())
    );
}

/// The fraction is a part of a semitone: `45 40 00` is half a semitone (50 cents) above note
/// 69's pitch. The change with no bank byte is for bank 0.
///
/// Spec: mts/frequency-data#1
#[test]
fn the_fraction_of_a_word_is_a_fraction_of_a_semitone() {
    let mut store = store();
    let changed = store.apply_real_time(&RealTime::NoteChange {
        program: U7::MIN,
        changes: changes(&[(69, word(69, 0x2000))]),
    });
    assert_eq!(
        changed,
        Some(Changed::Program {
            bank: U7::MIN,
            program: U7::MIN
        })
    );
    assert_eq!(offset(&store, 0, 0, 69), 0.5);
}

/// MTS: an instrument ignores a message for a tuning program or bank it does not have; it is
/// counted, and a host's own `set_table` answers with the error instead.
///
/// Spec: mts/rx/program-count
#[test]
fn a_change_for_a_program_there_is_no_room_for_is_refused_and_counted() {
    let mut store = Store::new(Capacity::new(count(1), count(4)));
    let mut refused = |bank, program| {
        let before = store.losses().refused;
        store.apply_non_real_time(&with_bank(bank, program, &[(60, word(70, 0))]));
        store.losses().refused - before
    };
    assert_eq!(refused(0, 4), 1);
    assert_eq!(refused(1, 0), 1);
    assert_eq!(refused(0, 99), 1);
    assert_eq!(refused(0, 3), 0, "the last one exists");
    assert_eq!(
        store.set_table(U7::MIN, u7(4), KeyTable::equal_temperament()),
        Err(NoSuchTuning {
            bank: U7::MIN,
            program: u7(4)
        })
    );
    assert_eq!(
        store.losses(),
        Losses::refused(3),
        "the host's call is not counted"
    );
    assert!(
        store
            .set_table(U7::MIN, u7(3), KeyTable::equal_temperament())
            .is_ok()
    );
    assert!(store.select_program(u7(3)) && store.select_bank(U7::MIN));
    assert!(!store.select_program(u7(4)));
    assert!(!store.select_bank(u7(1)));
    assert_eq!(store.losses(), Losses::refused(5));
}

/// A tuning count is 1 to 128: `new` and `TryFrom` agree.
#[test]
fn a_tuning_count_is_one_to_128() {
    check_range_contract(&RangeContract {
        new: Count::new,
        get: Count::get,
        valid: &[1, 2, 127, 128],
        invalid: &[0, 129, 255],
    });
    assert_eq!(Capacity::DEFAULT, Capacity::new(count(1), count(128)));
}

/// CA-021: the offsets repeat every octave (key 61 and key 73 are both C#), and each message
/// offsets from the original preset, not from the modified tuning: a second replaces the
/// first.
///
/// Spec: mts/rx/offsets-from-preset
#[test]
fn scale_octave_offsets_repeat_every_octave_and_replace_the_last_message() {
    let mut store = store();
    store.apply_non_real_time(&octave(0b1, &[(1, 30)]));
    assert!((offset(&store, 0, 0, 61) - 0.30).abs() < 1e-6);
    assert!((offset(&store, 0, 0, 73) - 0.30).abs() < 1e-6);
    assert_eq!(offset(&store, 0, 0, 62), 0.0);
    assert_eq!(offset(&store, 0, 1, 61), 0.0, "channel 2 is not named");
    store.apply_non_real_time(&octave(0b1, &[(2, -64)]));
    assert_eq!(offset(&store, 0, 0, 61), 0.0, "not accumulated");
    assert!((offset(&store, 0, 0, 62) + 0.64).abs() < 1e-6);
    store.clear_offsets();
    assert_eq!(offset(&store, 0, 0, 62), 0.0);
}

/// A key's tuning is its program's and its channel's offset, summed: key 60 up a semitone in
/// the table and 20 cents by the octave offset.
///
/// Spec: mts/rx/offsets-over-program
#[test]
fn the_programs_tuning_and_the_channels_octave_offset_add() {
    let mut store = store();
    store.apply_non_real_time(&with_bank(0, 0, &[(60, word(61, 0))]));
    store.apply_non_real_time(&octave(0b1, &[(0, 20)]));
    assert!((offset(&store, 0, 0, 60) - 1.2).abs() < 1e-6);
}

/// `08 01` and `08 04`, the dumps, store all 128 keys, with "no change" words leaving what is
/// stored.
///
/// Spec: mts/rx/dumps-stored, mts/rx/no-change
#[test]
fn a_key_dump_stores_the_table_and_no_change_keeps_a_key() {
    let mut store = store();
    store.apply_non_real_time(&with_bank(0, 5, &[(50, word(53, 0))]));
    let mut words = [FrequencyData::NO_CHANGE; 128];
    for k in 0..128u8 {
        if k != 50 {
            words[usize::from(k)] = word(k.saturating_sub(1), 0);
        }
    }
    let changed = store.apply_non_real_time(&NonRealTime::KeyBasedTuningDump {
        bank: U7::MIN,
        program: u7(5),
        name: Name::new([u7(b'a'); 16]),
        table: KeyTable::new(words),
    });
    assert_eq!(
        changed,
        Some(Changed::Program {
            bank: U7::MIN,
            program: u7(5)
        })
    );
    assert_eq!(offset(&store, 5, 0, 70), -1.0);
    assert_eq!(offset(&store, 5, 0, 50), 3.0, "no change kept it");
}

/// The Scale/Octave Tuning Dump stores a program as equal temperament with the twelve offsets.
///
/// Spec: mts/rx/dumps-stored
#[test]
fn an_octave_dump_stores_equal_temperament_plus_the_offsets() {
    let mut store = store();
    store.apply_non_real_time(&NonRealTime::ScaleOctaveTuningDump1Byte {
        bank: U7::MIN,
        program: u7(2),
        name: Name::new([u7(b'x'); 16]),
        offsets: Offsets(octave_bytes(&[(9, -20)])),
    });
    // A is class 9: key 69 is 20 cents flat, to the word's resolution.
    assert!((offset(&store, 2, 0, 69) + 0.20).abs() < 1e-3);
    assert_eq!(offset(&store, 2, 0, 70), 0.0);
}

/// A Bulk Tuning Dump Request asks for a reply: nothing is stored and nothing counted.
#[test]
fn a_dump_request_does_nothing_here() {
    let mut store = store();
    let changed = store.apply_non_real_time(&NonRealTime::BulkTuningDumpRequestBank {
        bank: U7::MIN,
        program: U7::MIN,
    });
    assert_eq!(changed, None);
    assert_eq!(store.losses(), Losses::ZERO);
}

/// The original Bulk Tuning Dump names no bank: it is stored in bank 0.
///
/// Spec: mts/rx/dumps-stored
#[test]
fn a_bulk_dump_reply_stores_its_table_in_bank_0() {
    let mut store = store();
    let mut table = KeyTable::equal_temperament();
    table.set(key(60), word(61, 0));
    store.apply_non_real_time(&NonRealTime::BulkDumpReply {
        program: u7(3),
        name: Name::new([u7(b'b'); 16]),
        table,
    });
    assert_eq!(store.table(U7::MIN, u7(3)), Some(&table));
}
