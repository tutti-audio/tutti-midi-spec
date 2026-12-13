#![no_main]
//! UDP packets given to `Client::on_udp_packet` at one fixed instant, after the Client has begun
//! its invitation, must not panic, and what the Client answers with and reports can be
//! drained.
//!
//! The input is records: a length byte, then that many bytes as one UDP packet.

use libfuzzer_sys::fuzz_target;
use tutti_midi_spec_fuzz::{PEER, client, udp_packets};
use tutti_network_midi::tutti_ump::Instant;

fuzz_target!(|input: &[u8]| {
    let now = Instant::from_micros(0);
    let from = PEER.parse().unwrap();
    let mut client = client(from, now);
    while client.next_transmit().is_some() {}
    for udp_packet in udp_packets(input) {
        client.on_udp_packet(from, udp_packet, now);
        while client.next_transmit().is_some() {}
        while client.next_event().is_some() {}
    }
});
