# tutti-network-midi

[![crates.io](https://img.shields.io/crates/v/tutti-network-midi.svg)](https://crates.io/crates/tutti-network-midi)
[![docs.rs](https://docs.rs/tutti-network-midi/badge.svg)](https://docs.rs/tutti-network-midi)
[![license](https://img.shields.io/crates/l/tutti-network-midi.svg)](#license)

Network MIDI 2.0 (M2-124): send and receive Universal MIDI Packets (UMPs) between two devices over UDP.

A `Client` invites a `Host` to a Session; once the Host accepts, both can send UMPs to each other. The Session is kept alive with Pings, can be reset or ended with a Bye, and can repair lost datagrams with forward error correction and retransmission.

Neither type does any input or output, reads the system clock or generates random numbers. You feed each one the UDP datagrams you receive (`Client::on_message`, `Host::on_message`) and the current time, then send the datagrams it queues (`Client::next_transmit`) and handle the `Event`s it reports (`Client::next_event`). A Host needs a `NonceSource` to make the random challenges for authentication.

This crate also names the DNS-SD service type and TXT keys a Host is published under. It does not open the socket or find Hosts on the network: for that, use [`tutti-network-midi-udp`](https://docs.rs/tutti-network-midi-udp), which runs a Client or Host over a UDP socket, publishes and browses Hosts by mDNS and supplies the operating system's random nonces. It builds on [`tutti-ump`](https://docs.rs/tutti-ump) and [`tutti-units`](https://docs.rs/tutti-units), so you can use it on its own.

Part of [tutti-midi-spec](https://github.com/tutti-audio/tutti-midi-spec): the MIDI specification crates for Rust.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
