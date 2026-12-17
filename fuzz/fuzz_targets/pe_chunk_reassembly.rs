#![no_main]
//! Chunks read from any bytes (`Chunk::try_from`) and pushed into a `Reassembler` at one
//! fixed instant must not panic, and the buffer it holds stays within its limits.
//!
//! The input is records: a length byte, then that many bytes read as one chunk's fields.
//! The first byte of a record's chunk picks the message kind.

use libfuzzer_sys::fuzz_target;
use tutti_midi_ci::Muid;
use tutti_midi_ci::property_exchange::Chunk;
use tutti_midi_ci::property_exchange::MessageKind;
use tutti_midi_ci_pe::chunk::BufferLimit;
use tutti_midi_ci_pe::chunk::FlowControl;
use tutti_midi_ci_pe::chunk::Reassembler;
use tutti_midi_ci_pe::chunk::ReassemblyLimits;
use tutti_midi_ci_pe::chunk::MessageLimit;
use tutti_network_midi::tutti_ump::Instant;

const KINDS: [MessageKind; 6] = [
    MessageKind::GET_INQUIRY,
    MessageKind::GET_REPLY,
    MessageKind::SET_INQUIRY,
    MessageKind::SET_REPLY,
    MessageKind::SUBSCRIPTION_INQUIRY,
    MessageKind::SUBSCRIPTION_REPLY,
];

fuzz_target!(|input: &[u8]| {
    let limits = ReassemblyLimits {
        streams: MessageLimit::new(4).unwrap(),
        bytes: BufferLimit::new(1 << 14).unwrap(),
    };
    let mut reassembler = Reassembler::new(limits);
    let peer = Muid::new(1).unwrap();
    let now = Instant::from_micros(0);
    let mut rest = input;
    while let Some((&length, tail)) = rest.split_first() {
        let (record, tail) = tail.split_at(usize::from(length).min(tail.len()));
        rest = tail;
        let Some((&pick, fields)) = record.split_first() else {
            continue;
        };
        let Ok(chunk) = Chunk::try_from(fields) else {
            continue;
        };
        let kind = KINDS[usize::from(pick) % KINDS.len()];
        let flow = if pick & 0x80 == 0 {
            FlowControl::Off
        } else {
            FlowControl::On
        };
        let _ = reassembler.push(peer, kind, chunk, flow, now);
        let kept = reassembler.buffered();
        assert!(kept.streams <= 4);
        assert!(kept.bytes <= 1 << 14);
    }
});
