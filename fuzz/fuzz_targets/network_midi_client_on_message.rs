#![no_main]
//! Datagrams given to `Client::on_message` at one fixed instant, after the Client has begun
//! its invitation, must not panic, and what the Client answers with and reports can be
//! drained.
//!
//! The input is records: a length byte, then that many bytes as one datagram.

use libfuzzer_sys::fuzz_target;
use tutti_midi_spec_fuzz::{PEER, client, datagrams};
use tutti_network_midi::tutti_ump::Instant;

fuzz_target!(|input: &[u8]| {
    let now = Instant::from_micros(0);
    let from = PEER.parse().unwrap();
    let mut client = client(from, now);
    while client.next_transmit().is_some() {}
    for datagram in datagrams(input) {
        client.on_message(from, datagram, now);
        while client.next_transmit().is_some() {}
        while client.next_event().is_some() {}
    }
});
