//! The clip writer's gap and ordering rules.

use super::{DCS_MAX, push_delta, restart_bytes};
use crate::Tick;
use crate::ordered::Ordered;

/// Bytes of one Delta Clockstamp or one NOOP: each is a single 32-bit Utility
/// packet (M2-104 section 7.2).
const UTILITY_PACKET_BYTES: u64 = 4;

/// M2-116 section 3.2.2: a gap past the 20-bit Delta Clockstamp field is a
/// Delta Clockstamp of the field's maximum and a NOOP, repeated until the
/// remainder fits one Delta Clockstamp. A gap of `g` ticks takes
/// `ceil(g / DCS_MAX) - 1` pairs (none for 0), each two 32-bit packets, so a gap
/// that is an exact multiple of the field takes one pair fewer than
/// `g / DCS_MAX`.
#[test]
fn restart_bytes_counts_the_pairs_a_gap_needs() {
    let pair = 2 * UTILITY_PACKET_BYTES;
    for (gap, pairs) in [
        (0, 0),
        (1, 0),
        (DCS_MAX - 1, 0),
        (DCS_MAX, 0),
        (DCS_MAX + 1, 1),
        (2 * DCS_MAX, 1),
        (2 * DCS_MAX + 1, 2),
    ] {
        assert_eq!(restart_bytes(Tick::new(gap)), pairs * pair, "gap {gap}");
        let mut out = Vec::new();
        push_delta(&mut out, gap);
        let written = u64::try_from(out.len()).unwrap();
        assert_eq!(
            written,
            UTILITY_PACKET_BYTES + pairs * pair,
            "bytes written for gap {gap}"
        );
    }
}

/// Delta Clockstamps are the ticks since the event before: ticks 0, 10, 10, 25
/// give 0, 10, 0, 15, and the clip's end is a gap from the last event.
#[test]
fn ordered_events_give_the_ticks_since_the_event_before() {
    let mut ordered = Ordered::default();
    for tick in [0, 10, 10, 25] {
        ordered.push(Tick::new(tick), ()).unwrap();
    }
    ordered.end_at_least(Tick::new(40));
    let deltas: Vec<u64> = ordered.deltas().map(|(delta, _, ())| delta).collect();
    assert_eq!(deltas, [0, 10, 0, 15]);
    assert_eq!(ordered.end_delta(), 15);
    assert_eq!(Ordered::<()>::default().end_delta(), 0);
}
