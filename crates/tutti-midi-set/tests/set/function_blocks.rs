//! The Function Block set.

use tutti_midi_set::MidiSet;
use tutti_ump::stream::{FunctionBlockCount, FunctionBlockId};

/// A Function Block set covers the blocks numbered below a count.
#[test]
fn a_function_block_set_covers_the_blocks_below_a_count() {
    let mut set = MidiSet::<FunctionBlockId>::EMPTY;
    assert!(set.covers(FunctionBlockCount::new(0).unwrap()));
    assert!(!set.covers(FunctionBlockCount::new(1).unwrap()));
    set.insert(FunctionBlockId::new(1).unwrap());
    assert!(!set.covers(FunctionBlockCount::new(2).unwrap()));
    set.insert(FunctionBlockId::new(0).unwrap());
    assert!(set.covers(FunctionBlockCount::new(2).unwrap()));
    assert!(!set.covers(FunctionBlockCount::new(3).unwrap()));
    for id in 0..32 {
        set.insert(FunctionBlockId::new(id).unwrap());
    }
    assert!(set.covers(FunctionBlockCount::MAX));
    assert_eq!(set, MidiSet::ALL);
}
