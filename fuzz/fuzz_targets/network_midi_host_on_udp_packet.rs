#![no_main]
//! UDP packets given to `Host::on_udp_packet` at one fixed instant must not panic, and what the
//! Host answers with and reports can be drained.
//!
//! The input is records: a length byte, then that many bytes as one UDP packet.

use libfuzzer_sys::fuzz_target;
use tutti_midi_spec_fuzz::{PEER, udp_packets, host};
use tutti_network_midi::tutti_ump::Instant;

fuzz_target!(|input: &[u8]| {
    let mut host = host();
    let now = Instant::from_micros(0);
    let from = PEER.parse().unwrap();
    for udp_packet in udp_packets(input) {
        host.on_udp_packet(from, udp_packet, now);
        while host.next_transmit().is_some() {}
        while host.next_event().is_some() {}
    }
});
