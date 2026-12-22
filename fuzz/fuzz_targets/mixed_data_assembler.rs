#![no_main]
//! Any stream of packets pushed through a `Assembler` over a small buffer must not
//! panic, a set it completes is no longer than `max_payload`, and `dropped` never decreases and grows by at most two a packet.

use libfuzzer_sys::fuzz_target;
use tutti_ump::mixed_data_set::Assembler;
use tutti_ump::{Ump};
use tutti_ump::assembler::Step;

fuzz_target!(|input: (u16, u8, u8, Vec<[u32; 4]>)| {
    let (room, max_payload, simultaneous, packets) = input;
    let max_payload = usize::from(max_payload);
    // The buffer holds the regions and a little more, as a constructor needs.
    let simultaneous = usize::from(simultaneous % 17);
    let Ok(mut assembler) = Assembler::new(
        vec![0u8; usize::from(room % 200) + simultaneous * max_payload],
        max_payload,
        simultaneous,
    ) else {
        return;
    };
    let mut dropped = assembler.dropped().total();
    for mut w in packets {
        // Half the packets are Data 128 with a Mixed Data Set status (8 or 9).
        if w[3] & 1 == 1 {
            w[0] = 0x5000_0000 | (w[0] & 0x0F0F_FFFF) | (8 + (w[3] >> 1 & 1)) << 20;
        }
        if let Step::Complete(set) = assembler.push(Ump::masked(w)) {
            assert!(set.data.len() <= max_payload);
        }
        let now = assembler.dropped().total();
        // A packet loses at most two messages: the open one and the new one.
        assert!(now >= dropped && now - dropped <= 2);
        dropped = now;
        if w[3] & 4 == 4 {
            assembler.reset();
            // `reset` counts every open message at once: a new baseline.
            dropped = assembler.dropped().total();
        }
    }
});
