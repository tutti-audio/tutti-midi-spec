#![no_main]
//! Any stream of packets pushed through a `TextAssembler` over a small buffer must not
//! panic, a text it completes is no longer than its capacity `N`, and `dropped` and `invalid` never
//! decrease, and `dropped` grows by at most two a packet.

use libfuzzer_sys::fuzz_target;
use tutti_ump::flex::TextAssembler;
use tutti_ump::{Ump};
use tutti_ump::assembler::Step;

fuzz_target!(|input: (u16, u8, Vec<[u32; 4]>)| {
    /// The most bytes of a text.
    const N: usize = 40;
    let (room, simultaneous, packets) = input;
    // The buffer holds the regions and a little more, as a constructor needs.
    let simultaneous = usize::from(simultaneous % 17);
    let Ok(mut assembler) =
        TextAssembler::<_, N>::new(vec![0u8; usize::from(room % 200) + simultaneous * N], simultaneous)
    else {
        return;
    };
    let (mut dropped, mut invalid) = (assembler.dropped().total(), assembler.invalid().total());
    for mut w in packets {
        // Half the packets are Flex Data, with a text bank (1 or 2).
        if w[3] & 1 == 1 {
            w[0] = 0xD000_0000 | (w[0] & 0x0FFF_00FF) | (1 + (w[3] >> 1 & 1)) << 8;
        }
        if let Step::Complete(text) = assembler.push(Ump::masked(w)) {
            assert!(text.text.len() <= N);
        }
        let (now_dropped, now_invalid) = (assembler.dropped().total(), assembler.invalid().total());
        // A packet loses at most two messages: the open one and the new one.
        assert!(now_dropped >= dropped && now_dropped - dropped <= 2 && now_invalid >= invalid);
        (dropped, invalid) = (now_dropped, now_invalid);
        if w[3] & 4 == 4 {
            assembler.reset();
            // `reset` counts every open message at once: a new baseline.
            dropped = assembler.dropped().total();
        }
    }
});
