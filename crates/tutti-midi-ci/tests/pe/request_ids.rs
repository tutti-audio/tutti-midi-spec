//! The Request IDs one device has in use toward one peer (M2-103 §5.3).

use tutti_midi_ci::property_exchange::{RequestId, RequestIds, SimultaneousRequests};

// M2-103 §5.3: there are 128 Request IDs, 0 to 127, each given to one request at
// a time; a peer takes at most 127 at once (M2-101 §8.5), so at the largest count
// the pool gives 127 distinct IDs and refuses the next, and a freed slot goes to
// the ID not yet given before the one just released.
/// Spec: m2-101/8.4#4
#[test]
fn the_pool_gives_distinct_ids_up_to_the_largest_count_and_refuses_the_next() {
    let most = SimultaneousRequests::new(SimultaneousRequests::MAX).unwrap();
    let mut ids = RequestIds::default();
    let mut given = std::collections::BTreeSet::new();
    for _ in 0..SimultaneousRequests::MAX {
        let id = ids.allocate(most).expect("an ID is free");
        assert!(given.insert(id.get()), "{id:?} given twice");
    }
    assert_eq!(given.len(), 127);
    assert_eq!(ids.allocate(most), None);
    ids.release(RequestId::new(77).unwrap());
    assert_eq!(ids.allocate(most), RequestId::new(127));
    assert_eq!(ids.allocate(most), None);
}

// M2-103 §5.3: an Initiator keeps to the number of requests the peer reported: the
// limit binds before the IDs run out, and an ID is not reused at once.
/// Spec: m2-103/5.3#4
#[test]
fn the_pool_stops_at_the_peers_count_and_reuses_an_id_after_the_others() {
    let mut ids = RequestIds::default();
    let first = ids.allocate(SimultaneousRequests::new(2).unwrap()).unwrap();
    let second = ids.allocate(SimultaneousRequests::new(2).unwrap()).unwrap();
    assert_eq!(ids.allocate(SimultaneousRequests::new(2).unwrap()), None);
    ids.release(first);
    let third = ids.allocate(SimultaneousRequests::new(2).unwrap()).unwrap();
    assert!(
        third != first && third != second,
        "the freed ID waits its turn"
    );
    ids.release(second);
    ids.release(third);
    let ids_seen: Vec<_> = (0..130)
        .map(|_| {
            let id = ids.allocate(SimultaneousRequests::ONE).unwrap();
            ids.release(id);
            id.get()
        })
        .collect();
    // All 128 come round, so a late reply to a recycled ID is as unlikely as the pool allows.
    assert_eq!(
        ids_seen
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        128
    );
}
