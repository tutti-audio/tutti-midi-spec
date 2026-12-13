//! Ranges wider than a word and an implementor's own.

use tutti_midi_set::MidiSet;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_ump::sysex8;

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
    assert_eq!(keys.iter_from(notes[1]).next(), Some(notes[63]));
    assert_eq!(keys.iter_from(notes[64]).next(), Some(notes[64]));
    assert_eq!(keys.iter_from(notes[127]).next(), Some(notes[127]));
    keys.remove(notes[127]);
    assert_eq!(keys.iter_from(notes[65]).next(), None);
    assert_eq!(MidiSet::<NoteNumber>::ALL.len(), 128);

    let mut ids = MidiSet::<sysex8::StreamId>::EMPTY;
    for id in [0u8, 127, 128, 255] {
        assert!(ids.insert(sysex8::StreamId::new(id)));
    }
    assert_eq!(
        ids.iter().map(sysex8::StreamId::get).collect::<Vec<_>>(),
        [0, 127, 128, 255]
    );
    assert_eq!(
        ids.iter()
            .rev()
            .map(sysex8::StreamId::get)
            .collect::<Vec<_>>(),
        [255, 128, 127, 0]
    );
    assert_eq!(
        ids.iter_from(sysex8::StreamId::new(128)).next(),
        Some(sysex8::StreamId::new(128))
    );
    assert_eq!(MidiSet::<sysex8::StreamId>::ALL.len(), 256);
}
