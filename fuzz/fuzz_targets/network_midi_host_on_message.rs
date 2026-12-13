#![no_main]
//! Datagrams given to `Host::on_message` at one fixed instant must not panic, and what the
//! Host answers with and reports can be drained.
//!
//! The input is records: a length byte, then that many bytes as one datagram.

use libfuzzer_sys::fuzz_target;
use tutti_midi_spec_fuzz::{PEER, datagrams, host};
use tutti_network_midi::tutti_ump::Instant;

fuzz_target!(|input: &[u8]| {
    let mut host = host();
    let now = Instant::from_micros(0);
    let from = PEER.parse().unwrap();
    for datagram in datagrams(input) {
        host.on_message(from, datagram, now);
        while host.next_transmit().is_some() {}
        while host.next_event().is_some() {}
    }
});
