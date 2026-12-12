//! Ranges wider than a word and an implementor's own.

use tutti_midi_set::{MidiSet, MidiSlot};
use tutti_ump::{NoteNumber, sysex::Sysex8StreamId};

/// A set over the 128 notes or the 256 Stream IDs holds each across its word
/// boundary, counts, and finds the first member at or above a slot.
#[test]
fn wide_sets_hold_every_slot_of_their_range() {
    let notes: Vec<_> = (0..=127).map(|n| NoteNumber::new(n).unwrap()).collect();
    let mut keys = MidiSet::<NoteNumber>::EMPTY;
    for note in [0, 63, 64, 127] {
        assert!(keys.insert(NoteNumber::new(note).unwrap()));
    }
    assert_eq!(keys.len(), 4);
    assert_eq!(
        keys.iter().map(NoteNumber::get).collect::<Vec<_>>(),
        [0, 63, 64, 127]
    );
    assert_eq!(keys.next_from(notes[1]), Some(notes[63]));
    assert_eq!(keys.next_from(notes[64]), Some(notes[64]));
    assert_eq!(keys.next_from(notes[127]), Some(notes[127]));
    keys.remove(notes[127]);
    assert_eq!(keys.next_from(notes[65]), None);
    assert_eq!(MidiSet::<NoteNumber>::ALL.len(), 128);

    let mut ids = MidiSet::<Sysex8StreamId>::EMPTY;
    for id in [0u8, 127, 128, 255] {
        assert!(ids.insert(Sysex8StreamId::new(id)));
    }
    assert_eq!(
        ids.iter().map(Sysex8StreamId::get).collect::<Vec<_>>(),
        [0, 127, 128, 255]
    );
    assert_eq!(
        ids.iter()
            .rev()
            .map(Sysex8StreamId::get)
            .collect::<Vec<_>>(),
        [255, 128, 127, 0]
    );
    assert_eq!(
        ids.next_from(Sysex8StreamId::new(128)),
        Some(Sysex8StreamId::new(128))
    );
    assert_eq!(MidiSet::<Sysex8StreamId>::ALL.len(), 256);
}

/// A range of an implementor's own is a set over a `u64`: 64 slots, the first and
/// last of them held across the word, and the slot past the range refused.
#[test]
fn an_implementors_range_is_a_set_over_its_word() {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct Slot64(u8);

    impl MidiSlot for Slot64 {
        type Word = u64;

        fn slot(self) -> u8 {
            self.0
        }

        fn from_slot(slot: u8) -> Option<Self> {
            (slot < 64).then_some(Self(slot))
        }
    }

    let mut set = MidiSet::<Slot64>::EMPTY;
    assert!(set.insert(Slot64(0)));
    assert!(set.insert(Slot64(63)));
    assert_eq!(set.iter().map(|s| s.0).collect::<Vec<_>>(), [0, 63]);
    assert_eq!(MidiSet::<Slot64>::ALL.len(), 64);
    assert_eq!(Slot64::from_slot(64), None);
}
