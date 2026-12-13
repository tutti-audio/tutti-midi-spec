//! `Slot` of the group and the Function Block number: a `Set` of each.

use tutti_midi_set::Set;
use tutti_ump::MidiGroup;
use tutti_ump::function_block;

#[test]
fn a_group_set_holds_each_group_once() {
    assert_eq!(Set::<MidiGroup>::ALL.iter().count(), 16);
    let mut groups = Set::<MidiGroup>::EMPTY;
    assert!(groups.insert(MidiGroup::new(3).unwrap()));
    assert!(!groups.insert(MidiGroup::new(3).unwrap()));
    assert_eq!(groups.iter().count(), 1);
}

/// A Function Block set collects, removes and iterates from either end.
#[test]
fn a_function_block_set_has_the_same_set_operations() {
    let id = |raw| function_block::Id::new(raw).unwrap();
    let mut set: Set<function_block::Id> = [31, 0, 7, 7].map(id).into_iter().collect();
    assert_eq!(
        set.iter().map(function_block::Id::get).collect::<Vec<_>>(),
        [0, 7, 31]
    );
    assert_eq!(
        (&set)
            .into_iter()
            .rev()
            .map(function_block::Id::get)
            .collect::<Vec<_>>(),
        [31, 7, 0]
    );
    assert!(set.contains(id(7)));
    assert!(set.remove(id(7)));
    assert!(!set.remove(id(7)));
    assert!(set.insert(id(7)));
    assert!(!set.insert(id(7)));
    assert_eq!(set.iter().len(), 3);
}

/// A Function Block set holds all the declared blocks when it is a superset of the ids a count
/// numbers from 0.
/// Spec: m2-104/7.1.2#1
#[test]
fn a_function_block_set_holds_the_blocks_below_a_count() {
    let declared = |count: u8| -> Set<function_block::Id> {
        function_block::Count::new(count).unwrap().ids().collect()
    };
    let mut set = Set::<function_block::Id>::EMPTY;
    assert!(set.is_superset(declared(0)));
    assert!(!set.is_superset(declared(1)));
    set.insert(function_block::Id::new(1).unwrap());
    assert!(!set.is_superset(declared(2)));
    set.insert(function_block::Id::new(0).unwrap());
    assert!(set.is_superset(declared(2)));
    assert!(!set.is_superset(declared(3)));
    for id in 0..32 {
        set.insert(function_block::Id::new(id).unwrap());
    }
    assert!(set.is_superset(declared(32)));
    assert_eq!(set, Set::ALL);
}

/// A Function Block set is its bits: bit n is block n.
#[test]
fn a_function_block_set_is_its_bits() {
    let set = Set::<function_block::Id>::new(0x8000_0005).unwrap();
    let named: Vec<u8> = set.iter().map(function_block::Id::get).collect();
    assert_eq!(named, [0, 2, 31]);
    assert_eq!(set.bits(), 0x8000_0005);
}
