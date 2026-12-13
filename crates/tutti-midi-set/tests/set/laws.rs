//! A set answers as std's sets do: the algebra, the membership answers and the order of
//! iteration, over channels, Function Blocks and a range of an implementor's own.

use tutti_midi_set::{MidiSet, MidiSlot};
use tutti_midi1::MidiChannel;
use tutti_ump::function_block;

use crate::partial_range::Slot62;

/// A fixed-seed generator of bit patterns: SplitMix64.
fn patterns(count: usize) -> impl Iterator<Item = u64> {
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    (0..count).map(move |_| {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    })
}

fn channels(bits: u64) -> MidiSet<MidiChannel> {
    MidiSet::masked(bits as u16)
}

fn slots<T: MidiSlot>(set: MidiSet<T>) -> Vec<u8> {
    set.iter().map(T::slot).collect()
}

/// `insert` answers whether the member was new and `remove` whether it was there, as `BTreeSet`'s
/// do, and each leaves the set holding or lacking the member.
#[test]
fn insert_and_remove_answer_as_btreeset_does() {
    for bits in patterns(64) {
        let mut set = channels(bits);
        let mut model: std::collections::BTreeSet<u8> = slots(set).into_iter().collect();
        for raw in 0..16 {
            let channel = MidiChannel::new(raw).unwrap();
            assert_eq!(set.insert(channel), model.insert(raw));
            assert!(set.contains(channel));
            assert_eq!(set.remove(channel), model.remove(&raw));
            assert!(!set.contains(channel));
            assert_eq!(set.remove(channel), model.remove(&raw));
        }
    }
}

/// The members come out in ascending order, once each, as many as `len` says, from either end,
/// and collecting them gives the set back.
#[test]
fn iteration_is_ascending_unique_and_sized() {
    for bits in patterns(64) {
        let set = channels(bits);
        let walked = slots(set);
        assert!(walked.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(walked.len(), set.len());
        assert_eq!(set.iter().len(), set.len());
        let mut backward = set.iter().rev().map(MidiChannel::get).collect::<Vec<_>>();
        backward.reverse();
        assert_eq!(backward, walked);
        assert_eq!(set.into_iter().collect::<MidiSet<_>>(), set);
        assert_eq!(set.first().map(MidiChannel::get), walked.first().copied());
        assert_eq!(set.last().map(MidiChannel::get), walked.last().copied());
        assert_eq!(set.is_empty(), walked.is_empty());
    }
}

/// `iter_from` is the members at or above a slot.
#[test]
fn iter_from_is_the_members_at_or_above() {
    for bits in patterns(32) {
        let set = channels(bits);
        for raw in 0..16 {
            let from = MidiChannel::new(raw).unwrap();
            let expected: Vec<u8> = slots(set).into_iter().filter(|&s| s >= raw).collect();
            assert_eq!(
                set.iter_from(from)
                    .map(MidiChannel::get)
                    .collect::<Vec<_>>(),
                expected
            );
        }
    }
}

/// Union, intersection and difference obey the laws of sets, and their operators agree with the
/// methods.
#[test]
fn the_algebra_obeys_the_laws_of_sets() {
    let all = MidiSet::<MidiChannel>::ALL;
    for (a, b) in patterns(48).zip(patterns(96).skip(48)) {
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
        assert!(a.is_subset(all) && a.is_superset(MidiSet::EMPTY));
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

/// A set from an array, from an iterator and extended member by member is the same set, and
/// compares and hashes by its members.
#[test]
fn every_way_to_build_a_set_gives_the_same_set() {
    let id = |raw| function_block::Id::new(raw).unwrap();
    let from_array = MidiSet::from([id(31), id(0), id(7), id(7)]);
    let collected: MidiSet<_> = [id(7), id(0), id(31)].into_iter().collect();
    let mut extended = MidiSet::default();
    extended.extend([id(0), id(31)]);
    extended.extend([id(7)]);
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
    let set = MidiSet::from([MidiChannel::new(2).unwrap(), MidiChannel::MAX]);
    assert_eq!(
        format!("{set:?}"),
        format!(
            "{{{:?}, {:?}}}",
            MidiChannel::new(2).unwrap(),
            MidiChannel::MAX
        )
    );
    assert_eq!(format!("{:?}", MidiSet::<MidiChannel>::EMPTY), "{}");
}

/// The laws hold on a range that does not fill its word too, and `ALL` is its own complement of
/// `EMPTY`.
#[test]
fn the_laws_hold_on_a_partial_range() {
    for bits in patterns(32) {
        let set = MidiSet::<Slot62>::masked(bits);
        assert_eq!(set.union(MidiSet::ALL), MidiSet::ALL);
        assert_eq!(
            MidiSet::<Slot62>::ALL.difference(set).union(set),
            MidiSet::ALL
        );
        assert_eq!(set.iter().count(), set.len());
    }
}
