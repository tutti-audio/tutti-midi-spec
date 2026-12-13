//! Iteration, collection and extension.

use tutti_midi_set::MidiSet;
use tutti_midi1::MidiChannel;

/// A set collects from, extends with and iterates both ways like a
/// `BTreeSet`, and its iterator knows its length.
#[test]
fn a_set_collects_extends_and_iterates_from_either_end() {
    fn channels<const N: usize>(raw: [u8; N]) -> [MidiChannel; N] {
        raw.map(|r| MidiChannel::new(r).unwrap())
    }
    let mut set: MidiSet<MidiChannel> = MidiSet::from_iter(channels([9, 1, 9, 12]));
    set.extend(channels([0]));
    let forward: Vec<_> = (&set).into_iter().map(MidiChannel::get).collect();
    assert_eq!(forward, [0, 1, 9, 12]);
    let backward: Vec<_> = set.iter().rev().map(MidiChannel::get).collect();
    assert_eq!(backward, [12, 9, 1, 0]);
    assert_eq!(set.iter().len(), 4);
    let mut ends = set.iter();
    assert_eq!(ends.next().map(MidiChannel::get), Some(0));
    assert_eq!(ends.next_back().map(MidiChannel::get), Some(12));
    assert_eq!(ends.len(), 2);
}
