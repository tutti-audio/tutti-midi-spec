#![no_main]
//! Any stream of packets pushed through a `FlexTextAssembler` over a small buffer must not
//! panic, a text it completes is no longer than `max_text`, and `dropped` and `invalid` never
//! decrease.

use libfuzzer_sys::fuzz_target;
use tutti_ump::flex::FlexTextAssembler;
use tutti_ump::{Step, Ump};

fuzz_target!(|input: (u16, u8, u8, Vec<[u32; 4]>)| {
    let (room, max_text, lanes, packets) = input;
    let max_text = usize::from(max_text);
    let mut assembler = FlexTextAssembler::new(
        vec![0u8; usize::from(room % 600)],
        max_text,
        usize::from(lanes % 17),
    );
    let (mut dropped, mut invalid) = (assembler.dropped().total(), assembler.invalid().total());
    for mut w in packets {
        // Half the packets are Flex Data, with a text bank (1 or 2).
        if w[3] & 1 == 1 {
            w[0] = 0xD000_0000 | (w[0] & 0x0FFF_00FF) | (1 + (w[3] >> 1 & 1)) << 8;
        }
        if let Step::Complete(text) = assembler.push(Ump(w)) {
            assert!(text.text.len() <= max_text.max(12));
        }
        let (now_dropped, now_invalid) = (assembler.dropped().total(), assembler.invalid().total());
        assert!(now_dropped >= dropped && now_invalid >= invalid);
        (dropped, invalid) = (now_dropped, now_invalid);
        if w[3] & 4 == 4 {
            assembler.lost_tail();
        }
    }
});
