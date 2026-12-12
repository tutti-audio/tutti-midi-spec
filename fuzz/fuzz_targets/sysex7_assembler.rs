#![no_main]
//! Any stream of packets pushed through a `Sysex7Assembler` over a small buffer must not panic,
//! what it completes is a framed message no longer than `max_message`, and `dropped` never
//! decreases and grows by at most two a packet.

use libfuzzer_sys::fuzz_target;
use tutti_ump::sysex::Sysex7Assembler;
use tutti_ump::{Step, Ump};

fuzz_target!(|input: (u16, u8, u8, Vec<[u32; 4]>)| {
    let (room, max_message, lanes, packets) = input;
    let max_message = usize::from(max_message % 40);
    // The buffer holds the lanes and a little more, as a constructor needs.
    let lanes = usize::from(lanes % 17);
    let Ok(mut assembler) = Sysex7Assembler::new(
        vec![0u8; usize::from(room % 200) + lanes * max_message],
        max_message,
        lanes,
    ) else {
        return;
    };
    let mut dropped = assembler.dropped().total();
    for mut w in packets {
        // Half the packets are SysEx7, so the assembler is reached.
        if w[3] & 1 == 1 {
            w[0] = 0x3000_0000 | (w[0] & 0x0FFF_FFFF);
        }
        if w[3] & 2 == 2 {
            assembler.begin_block();
        }
        match assembler.push(Ump(w)) {
            Step::Complete(done) => {
                let message: &[u8] = assembler.message(done).into();
                assert!(message.len() >= 2 && message.len() <= max_message);
                assert_eq!((message[0], message[message.len() - 1]), (0xF0, 0xF7));
            }
            Step::Unrelated | Step::Held => {}
        }
        let now = assembler.dropped().total();
        // A packet loses at most two messages: the open one and the new one.
        assert!(now >= dropped && now - dropped <= 2);
        dropped = now;
        if w[3] & 4 == 4 {
            assembler.lost_tail();
            // `lost_tail` counts every open message at once: a new baseline.
            dropped = assembler.dropped().total();
        }
    }
    assembler.reset();
});
