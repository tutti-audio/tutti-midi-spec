#![no_main]
//! Any stream of Stream messages pushed through a `StreamTextAssembler` must not panic, and
//! `dropped` never decreases and grows by at most two a packet.

use libfuzzer_sys::fuzz_target;
use tutti_ump::stream::StreamTextAssembler;
use tutti_ump::{Message, Ump};

fuzz_target!(|packets: Vec<[u32; 4]>| {
    let mut assembler = StreamTextAssembler::new();
    let mut dropped = assembler.dropped().total();
    for mut w in packets {
        // Half the packets are UMP Stream, with a text status (3, 4 or 0x12).
        if w[3] & 1 == 1 {
            let status = [0x03, 0x04, 0x12][(w[3] >> 1) as usize % 3];
            w[0] = 0xF000_0000 | (w[0] & 0x0C00_FFFF) | status << 16;
        }
        if let Ok(Message::Stream(stream)) = Ump::masked(w).decode() {
            assembler.push(stream);
        }
        let now = assembler.dropped().total();
        // A packet loses at most two messages: the open one and the new one.
        assert!(now >= dropped && now - dropped <= 2);
        dropped = now;
    }
});
