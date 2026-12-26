# tutti-network-midi

[![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![rust 1.100+](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](https://github.com/tutti-audio/tutti-midi-spec/blob/main/Cargo.toml)

Send MIDI between two devices over a local network, as Network MIDI 2.0 describes it.

MIDI is the language instruments and music software use to say which notes to play. This crate
moves it between two machines over Wi-Fi or Ethernet.

- One side, the Client, asks to connect. The other, the Host, accepts, asks you, or checks a password.
- Both then send MIDI, and can recover messages that the network lost.
- Ping messages notice when the other side has gone.
- It sends nothing itself and reads no clock, so you can use any socket and test without one.

## Example

```toml
[dependencies]
tutti-network-midi = { git = "https://github.com/tutti-audio/tutti-midi-spec" }
tutti-ump = { git = "https://github.com/tutti-audio/tutti-midi-spec" }
```

A Client invites a Host, then sends it one note. The packets travel between them in
memory, where a real program would use a UDP socket. The time is a number that the program
passes in, measured here from the moment it started:

```rust
use std::net::SocketAddr;
use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
use std::time::Duration;
use tutti_ump::{Instant, Ump};
use tutti_network_midi::authentication::{
    Admission, Credentials, CryptoNonce, CryptoNonceError,
};
use tutti_network_midi::config::{
    AuthFailureDelay, AuthThrottle, EventCapacity, PendingTimeout, PingInterval, PingTimeout,
    RepeatDelay, RepeatTimeout, RetransmitRequestDelay, IdleIntervalLimit,
};
use tutti_network_midi::ump_data::{Fec, IdleInterval, RetransmitBuffer, RetransmitRequestLimit};
use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};

fn main() {
    // The specification leaves most timings to you. `new` takes those with no usual value,
    // and a method of each other one's name changes it.
    let millis = Duration::from_millis;
    let session_config = || {
        SessionConfig::new(
            PingInterval::new(millis(2_000)).unwrap(),
            PingTimeout::new(millis(6_000)).unwrap(),
            RepeatTimeout::new(millis(5_000)).unwrap(),
            PendingTimeout::new(millis(60_000)).unwrap(),
            IdleIntervalLimit::new(millis(2_000)).unwrap(),
            NonZeroU16::new(256).unwrap(),
            NonZeroUsize::new(8).unwrap(),
        )
        .fec(Some(Fec::new(2).unwrap()))
        .retransmit_buffer(Some(RetransmitBuffer::new(256).unwrap()))
        .retransmit_request_limit(Some(RetransmitRequestLimit::new(5).unwrap()))
        .idle_interval(IdleInterval::new(millis(10)).unwrap())
        .retransmit_request_delay(RetransmitRequestDelay::new(millis(10)).unwrap())
        .repeat_delay(RepeatDelay::new(millis(500)).unwrap())
    };

    // A real Host draws random bytes from the operating system. This one gives the same
    // string every time.
    fn nonce() -> Result<CryptoNonce, CryptoNonceError> {
        Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap())
    }

    let identity = |name: &str, id: &str| {
        EndpointIdentity::new(name, id).unwrap()
    };
    let (host_addr, client_addr): (SocketAddr, SocketAddr) =
        ("127.0.0.1:5673".parse().unwrap(), "127.0.0.1:50000".parse().unwrap());
    let origin = std::time::Instant::now();
    let clock = || Instant::from_micros(origin.elapsed().as_micros() as u64);
    let now = clock();

    let mut host = Host::new(
        HostConfig::new(
            identity("Studio", "HOST-1"),
            Admission::Open,
            NonZeroUsize::new(16).unwrap(),
            EventCapacity::new(4096).unwrap(),
            session_config(),
            AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::new(millis(100)).unwrap()),
        ),
        nonce as fn() -> Result<CryptoNonce, CryptoNonceError>,
    );
    let mut client = Client::new(
        identity("Laptop", "CLIENT-1"),
        Credentials::default(),
        session_config(),
        host_addr,
        EventCapacity::new(4096).unwrap(),
        now,
    );
    client.connect(now);
    // The invitation travels to the Host, and the answer comes back.
    while let Some(sent) = client.next_transmit() {
        host.on_udp_packet(client_addr, &sent.udp_packet, now);
    }
    while let Some(sent) = host.next_transmit() {
        client.on_udp_packet(host_addr, &sent.udp_packet, now);
    }
    assert_eq!(client.state(), session::State::EstablishedSession);
    assert!(matches!(
        client.next_event().map(|arrival| arrival.event),
        Some(Event::Established { .. })
    ));

    // Send one UMP: a note on, channel 0, note 60.
    let note_on = Ump::masked([0x4090_3C00, 0x8000_0000, 0, 0]);
    client.send(clock(), &[note_on]).unwrap();

    // The loop a program writes: carry UDP packets, and call `on_timeout` once `deadline` has passed.
    let mut received = None;
    for _ in 0..100 {
        let now = clock();
        while let Some(sent) = client.next_transmit() {
            host.on_udp_packet(client_addr, &sent.udp_packet, now);
        }
        while let Some(sent) = host.next_transmit() {
            client.on_udp_packet(host_addr, &sent.udp_packet, now);
        }
        while let Some(arrival) = host.next_event() {
            if let Event::Ump { packet, .. } = arrival.event {
                received = Some(packet);
            }
        }
        if received.is_some() {
            break;
        }
        // A real program waits here for a UDP packet or for `deadline`, whichever is first.
        if client.deadline().is_some_and(|deadline| deadline <= now) {
            client.on_timeout(now);
        }
        if host.deadline().is_some_and(|deadline| deadline <= now) {
            host.on_timeout(now);
        }
    }
    assert_eq!(received, Some(note_on));
}
```

To open a socket and find Hosts on the network, use
[`tutti-network-midi-udp`](https://github.com/tutti-audio/tutti-midi).
The [documentation of the crate](https://github.com/tutti-audio/tutti-midi-spec/blob/main/crates/tutti-network-midi/src/lib.rs)
says which type to use for what. Build it with `cargo doc --open -p tutti-network-midi`.

The crate is `no_std` (with `alloc`). It needs Rust 1.100 or later.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
