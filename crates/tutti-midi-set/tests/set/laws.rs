//! A set answers as std's sets do: the algebra, the membership answers and the order of
//! iteration, over sixteen slots, thirty-two slots and a range of an implementor's own.

use crate::slots::{Slot16, Slot32, Slot62};
use proptest::prelude::*;
use tutti_midi_set::{Set, Slot};
use tutti_midi_testing::fixed_seed;

fn channels(bits: u64) -> Set<Slot16> {
    Set::masked(bits as u16)
}

fn slots<T: Slot>(set: Set<T>) -> Vec<u8> {
    set.iter().map(T::position).collect()
}

proptest! {
#![proptest_config(fixed_seed(0x5E7_0001, 64))]
/// `insert` answers whether the member was new and `remove` whether it was there, as `BTreeSet`'s
/// do, and each leaves the set holding or lacking the member.
#[test]
fn insert_and_remove_answer_as_btreeset_does(bits in any::<u64>()) {
    {
        let mut set = channels(bits);
        let mut model: std::collections::BTreeSet<u8> = slots(set).into_iter().collect();
        for raw in 0..16 {
            let channel = Slot16(raw);
            assert_eq!(set.insert(channel), model.insert(raw));
            assert!(set.contains(channel));
            assert_eq!(set.remove(channel), model.remove(&raw));
            assert!(!set.contains(channel));
            assert_eq!(set.remove(channel), model.remove(&raw));
        }
    }
}
}

proptest! {
#![proptest_config(fixed_seed(0x5E7_0002, 64))]
/// The members come out in ascending order, once each, as many as `len` says, from either end,
/// and collecting them gives the set back.
#[test]
fn iteration_is_ascending_unique_and_sized(bits in any::<u64>()) {
    {
        let set = channels(bits);
        let walked = slots(set);
        assert!(walked.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(walked.len(), set.len());
        assert_eq!(set.iter().len(), set.len());
        let mut backward = set.iter().rev().map(|c| c.0).collect::<Vec<_>>();
        backward.reverse();
        assert_eq!(backward, walked);
        assert_eq!(set.into_iter().collect::<Set<_>>(), set);
        assert_eq!(set.first().map(|c| c.0), walked.first().copied());
        assert_eq!(set.last().map(|c| c.0), walked.last().copied());
        assert_eq!(set.is_empty(), walked.is_empty());
    }
}
}

proptest! {
#![proptest_config(fixed_seed(0x5E7_0003, 32))]
/// `iter_from` is the members at or above a slot.
#[test]
fn iter_from_is_the_members_at_or_above(bits in any::<u64>()) {
    {
        let set = channels(bits);
        for raw in 0..16 {
            let from = Slot16(raw);
            let expected: Vec<u8> = slots(set).into_iter().filter(|&s| s >= raw).collect();
            assert_eq!(
                set.iter_from(from).map(|c| c.0).collect::<Vec<_>>(),
                expected
            );
        }
    }
}
}

proptest! {
#![proptest_config(fixed_seed(0x5E7_0004, 48))]
/// Union, intersection and difference obey the laws of sets, and their operators agree with the
/// methods.
#[test]
fn the_algebra_obeys_the_laws_of_sets((a, b) in (any::<u64>(), any::<u64>())) {
    let all = Set::<Slot16>::ALL;
    {
        let (a, b, c) = (channels(a), channels(b), channels(a ^ b));
        assert_eq!(a.union(b), b.union(a));
        assert_eq!(a.intersection(b), b.intersection(a));
        assert_eq!(a.union(a), a);
        assert_eq!(a.union(b).union(c), a.union(b.union(c)));
        assert_eq!(
            a.intersection(b.union(c)),
            a.intersection(b).union(a.intersection(c))
        );
        assert_eq!(
            a.len() + b.len(),
            a.union(b).len() + a.intersection(b).len()
        );
        assert_eq!(
            all.difference(a.union(b)),
            all.difference(a).intersection(all.difference(b))
        );
        assert!(a.difference(b).is_disjoint(b));
        assert_eq!(a.difference(b).union(a.intersection(b)), a);
        assert_eq!(a.is_subset(b), a.intersection(b) == a);
        assert_eq!(a.is_subset(b), b.is_superset(a));
        assert_eq!(a.is_disjoint(b), a.intersection(b).is_empty());
        assert!(a.is_subset(all) && a.is_superset(Set::EMPTY));
        assert_eq!(
            (a | b, a & b, a - b),
            (a.union(b), a.intersection(b), a.difference(b))
        );
        let (mut u, mut i, mut d) = (a, a, a);
        u |= b;
        i &= b;
        d -= b;
        assert_eq!((u, i, d), (a | b, a & b, a - b));
    }
}
}

/// A set from an array, from an iterator and extended member by member is the same set, and
/// compares and hashes by its members.
#[test]
fn every_way_to_build_a_set_gives_the_same_set() {
    let slot = |raw| Slot32(raw);
    let from_array = Set::from([slot(31), slot(0), slot(7), slot(7)]);
    let collected: Set<_> = [slot(7), slot(0), slot(31)].into_iter().collect();
    let mut extended = Set::default();
    extended.extend([slot(0), slot(31)]);
    extended.extend([slot(7)]);
    assert_eq!(from_array, collected);
    assert_eq!(collected, extended);
    assert_eq!(from_array.len(), 3);
    let state = std::hash::RandomState::new();
    assert_eq!(
        std::hash::BuildHasher::hash_one(&state, from_array),
        std::hash::BuildHasher::hash_one(&state, collected)
    );
}

/// A set prints as its members, as a std set does.
#[test]
fn a_set_prints_as_its_members() {
    let set = Set::from([Slot16(2), Slot16(15)]);
    assert_eq!(
        format!("{set:?}"),
        format!("{{{:?}, {:?}}}", Slot16(2), Slot16(15))
    );
    assert_eq!(format!("{:?}", Set::<Slot16>::EMPTY), "{}");
}

proptest! {
#![proptest_config(fixed_seed(0x5E7_0005, 32))]
/// The laws hold on a range that does not fill its word too, and `ALL` is its own complement of
/// `EMPTY`.
#[test]
fn the_laws_hold_on_a_partial_range(bits in any::<u64>()) {
    {
        let set = Set::<Slot62>::masked(bits);
        assert_eq!(set.union(Set::ALL), Set::ALL);
        assert_eq!(Set::<Slot62>::ALL.difference(set).union(set), Set::ALL);
        assert_eq!(set.iter().count(), set.len());
    }
}
}
