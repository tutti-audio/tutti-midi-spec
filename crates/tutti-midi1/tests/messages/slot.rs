//! `Slot` of the channel and the note number: a `Set` of each.

use tutti_midi_set::Set;
use tutti_midi1::MidiChannel;
use tutti_midi1::channel_voice::NoteNumber;

#[test]
fn a_set_holds_each_channel_once_and_iterates_them_in_order() {
    let mut set = Set::<MidiChannel>::EMPTY;
    assert!(set.is_empty());
    set.insert(MidiChannel::new(0).unwrap());
    set.insert(MidiChannel::new(15).unwrap());
    set.insert(MidiChannel::new(7).unwrap());
    assert!(
        set.iter()
            .eq([0, 7, 15].map(|raw| MidiChannel::new(raw).unwrap()))
    );
    assert!(set.remove(MidiChannel::new(7).unwrap()));
    assert!(!set.remove(MidiChannel::new(7).unwrap()));
    assert!(!set.contains(MidiChannel::new(7).unwrap()));
    assert!(set.contains(MidiChannel::new(15).unwrap()));
    assert_eq!(Set::<MidiChannel>::ALL.iter().count(), 16);
}

/// A channel set is its bits: bit n is channel n.
#[test]
fn a_channel_set_names_the_channels_of_its_bits() {
    let set = Set::<MidiChannel>::new(0b1000_0000_0000_0101).unwrap();
    let named: Vec<u8> = set.iter().map(MidiChannel::get).collect();
    assert_eq!(named, [0, 2, 15]);
    assert!(set.contains(MidiChannel::new(15).unwrap()));
    assert!(!set.contains(MidiChannel::new(1).unwrap()));
    assert_eq!(set.bits(), 0x8005);
}

/// A channel set collects, extends and iterates from either end.
#[test]
fn a_channel_set_collects_extends_and_iterates_from_either_end() {
    let channels = |raw: &[u8]| -> Vec<MidiChannel> {
        raw.iter().map(|&r| MidiChannel::new(r).unwrap()).collect()
    };
    let mut set: Set<MidiChannel> = Set::from_iter(channels(&[9, 1, 9, 12]));
    set.extend(channels(&[0]));
    let forward: Vec<_> = (&set).into_iter().map(MidiChannel::get).collect();
    assert_eq!(forward, [0, 1, 9, 12]);
    let backward: Vec<_> = set.iter().rev().map(MidiChannel::get).collect();
    assert_eq!(backward, [12, 9, 1, 0]);
    assert_eq!(set.iter().len(), 4);
}

/// A set over the 128 notes holds each across its word boundary, counts, and finds the first
/// member at or above a slot.
#[test]
fn a_note_set_holds_every_note_across_the_word_boundary() {
    let notes: Vec<_> = (0..=127).map(|n| NoteNumber::new(n).unwrap()).collect();
    let mut keys = Set::<NoteNumber>::EMPTY;
    for note in [0, 63, 64, 127] {
        assert!(keys.insert(NoteNumber::new(note).unwrap()));
    }
    assert_eq!(keys.len(), 4);
    assert_eq!(
        keys.iter().map(NoteNumber::get).collect::<Vec<_>>(),
        [0, 63, 64, 127]
    );
    assert_eq!(keys.iter_from(notes[1]).next(), Some(notes[63]));
    assert_eq!(keys.iter_from(notes[64]).next(), Some(notes[64]));
    assert_eq!(keys.iter_from(notes[127]).next(), Some(notes[127]));
    keys.remove(notes[127]);
    assert_eq!(keys.iter_from(notes[65]).next(), None);
    assert_eq!(Set::<NoteNumber>::ALL.len(), 128);
}
