# tutti-network-midi

[![crates.io](https://img.shields.io/crates/v/tutti-network-midi.svg)](https://crates.io/crates/tutti-network-midi)
[![docs.rs](https://docs.rs/tutti-network-midi/badge.svg)](https://docs.rs/tutti-network-midi)
[![license](https://img.shields.io/crates/l/tutti-network-midi.svg)](#license)

Network MIDI 2.0 (M2-124): send and receive Universal MIDI Packets (UMPs) between two devices over UDP.

The modules follow the chapters of M2-124 (`discovery`, `udp_payload`, `session`, `invitation`, `authentication`, `nak`, `bye`, `ump_data`, and `config` for the timers it leaves to the implementation); `Client`, `Host`, `Event`, `Transmit`, `HostConfig`, `SessionConfig` and `EndpointIdentity` are at the root.

A `Client` invites a `Host` to a Session; once the Host accepts, both can send UMPs to each other. The Session is kept alive with Pings, can be reset or ended with a Bye, and can repair lost UDP packets with forward error correction and retransmission.

Neither type does any input or output, reads the system clock or generates random numbers. You feed each one the UDP packets you receive (`Client::on_udp_packet`, `Host::on_udp_packet`) and the current time, then send the UDP packets it queues (`Client::next_transmit`) and handle the `Event`s it reports, each with the time it was queued (`Client::next_event`). A Host needs a `CryptoNonceSource` to make the random challenges for authentication.

This crate also names the DNS-SD service type and TXT keys a Host is published under (the `discovery` module). It does not open the socket or find Hosts on the network: for that, use [`tutti-network-midi-udp`](https://docs.rs/tutti-network-midi-udp), which runs a Client or Host over a UDP socket, publishes and browses Hosts by mDNS and supplies the operating system's random CryptoNonces. It builds on [`tutti-ump`](https://docs.rs/tutti-ump) and [`tutti-units`](https://docs.rs/tutti-units), so you can use it on its own.

## Example

A Client and a Host set up a Session, then the Client sends one UMP. The program gives the
endpoints the time as an `Instant` measured from an origin it chooses,
here the moment it starts, and carries UDP packets between them in memory where a real program
would use a UDP socket.

```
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

// M2-124 leaves most timings to the implementation: choose the ones `new` asks for, and
// change any other by the method of its name.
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

// A real Host would draw random bytes from the operating system. This one always returns the same CryptoNonce.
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
// The invitation travels to the host, the acceptance back.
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
```

Part of [tutti-midi-spec](https://github.com/tutti-audio/tutti-midi-spec): the MIDI specification crates for Rust.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
