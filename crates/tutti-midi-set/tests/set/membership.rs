//! Membership of the slot types of ump.

use tutti_midi_set::MidiSet;
use tutti_midi1::MidiChannel;
use tutti_ump::MidiGroup;
use tutti_ump::function_block;

#[test]
fn a_set_holds_each_member_once_and_iterates_them_in_order() {
    let mut set = MidiSet::<MidiChannel>::EMPTY;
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
    assert_eq!(MidiSet::<MidiChannel>::ALL.iter().count(), 16);
    assert_eq!(MidiSet::<MidiGroup>::ALL.iter().count(), 16);
    let mut groups = MidiSet::<MidiGroup>::EMPTY;
    assert!(groups.insert(MidiGroup::new(3).unwrap()));
    assert!(!groups.insert(MidiGroup::new(3).unwrap()));
    assert_eq!(groups.iter().count(), 1);
}

/// A Function Block set collects, removes and iterates from either end.
#[test]
fn a_function_block_set_has_the_same_set_operations() {
    let id = |raw| function_block::Id::new(raw).unwrap();
    let mut set: MidiSet<function_block::Id> = [31, 0, 7, 7].map(id).into_iter().collect();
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

/// A channel set is its bits: bit n is channel n.
#[test]
fn a_channel_set_names_the_channels_of_its_bits() {
    let set = MidiSet::<MidiChannel>::new(0b1000_0000_0000_0101).unwrap();
    let named: Vec<u8> = set.iter().map(MidiChannel::get).collect();
    assert_eq!(named, [0, 2, 15]);
    assert!(set.contains(MidiChannel::new(15).unwrap()));
    assert!(!set.contains(MidiChannel::new(1).unwrap()));
    assert_eq!(set.bits(), 0x8005);
}
