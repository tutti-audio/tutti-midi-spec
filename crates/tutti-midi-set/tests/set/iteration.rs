//! Iteration, collection and extension.

use crate::slots::Slot16;
use tutti_midi_set::{Set, Slot};

/// A set collects from, extends with and iterates both ways like a
/// `BTreeSet`, and its iterator knows its length.
#[test]
fn a_set_collects_extends_and_iterates_from_either_end() {
    fn channels<const N: usize>(raw: [u8; N]) -> [Slot16; N] {
        raw.map(|r| Slot16::from_position(r).unwrap())
    }
    let mut set: Set<Slot16> = Set::from_iter(channels([9, 1, 9, 12]));
    set.extend(channels([0]));
    let forward: Vec<_> = (&set).into_iter().map(|c| c.0).collect();
    assert_eq!(forward, [0, 1, 9, 12]);
    let backward: Vec<_> = set.iter().rev().map(|c| c.0).collect();
    assert_eq!(backward, [12, 9, 1, 0]);
    assert_eq!(set.iter().len(), 4);
    let mut ends = set.iter();
    assert_eq!(ends.next().map(|c| c.0), Some(0));
    assert_eq!(ends.next_back().map(|c| c.0), Some(12));
    assert_eq!(ends.len(), 2);
}
