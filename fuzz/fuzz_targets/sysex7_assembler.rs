#![no_main]
//! Any stream of packets pushed through a `tutti_ump::sysex7::Assembler` over a small buffer must not panic,
//! what it completes is a payload no longer than `max_payload`, and `dropped` never
//! decreases and grows by at most two a packet.

use tutti_ump::sysex7;
use libfuzzer_sys::fuzz_target;

use tutti_ump::{Ump};
use tutti_ump::assembler::Step;

fuzz_target!(|input: (u16, u8, u8, Vec<[u32; 4]>)| {
    let (room, max_payload, simultaneous, packets) = input;
    let max_payload = usize::from(max_payload % 40);
    // The buffer holds the regions and a little more, as a constructor needs.
    let simultaneous = usize::from(simultaneous % 17);
    let Ok(mut assembler) = sysex7::Assembler::new(
        vec![0u8; usize::from(room % 200) + simultaneous * max_payload],
        max_payload,
        simultaneous,
    ) else {
        return;
    };
    let mut dropped = assembler.dropped().total();
    for mut w in packets {
        // Half the packets are SysEx7, so the assembler is reached.
        if w[3] & 1 == 1 {
            w[0] = 0x3000_0000 | (w[0] & 0x0FFF_FFFF);
        }
        match assembler.push(Ump::masked(w)) {
            Step::Complete(done) => {
                assert!(done.bytes().len() <= max_payload);
            }
            Step::Ignored | Step::Consumed => {}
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
    assembler.reset();
});
