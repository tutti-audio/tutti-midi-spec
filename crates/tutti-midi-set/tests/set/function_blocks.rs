//! The Function Block set.

use tutti_midi_set::MidiSet;
use tutti_ump::stream::{FunctionBlockCount, FunctionBlockId};

/// A Function Block set holds all the declared blocks when it is a superset of the ids a count
/// numbers from 0.
/// Spec: m2-104/7.1.2#1
#[test]
fn a_function_block_set_holds_the_blocks_below_a_count() {
    let declared = |count: u8| -> MidiSet<FunctionBlockId> {
        FunctionBlockCount::new(count).unwrap().ids().collect()
    };
    let mut set = MidiSet::<FunctionBlockId>::EMPTY;
    assert!(set.is_superset(declared(0)));
    assert!(!set.is_superset(declared(1)));
    set.insert(FunctionBlockId::new(1).unwrap());
    assert!(!set.is_superset(declared(2)));
    set.insert(FunctionBlockId::new(0).unwrap());
    assert!(set.is_superset(declared(2)));
    assert!(!set.is_superset(declared(3)));
    for id in 0..32 {
        set.insert(FunctionBlockId::new(id).unwrap());
    }
    assert!(set.is_superset(declared(32)));
    assert_eq!(set, MidiSet::ALL);
}
