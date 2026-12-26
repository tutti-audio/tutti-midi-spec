//! Send MIDI between two devices over a local network, as Network MIDI 2.0 describes it.
//!
//! MIDI is the language instruments and music software use to say which notes to play, how hard and
//! for how long. Network MIDI 2.0 (M2-124) carries it over a local network with *UDP*, a fast way
//! of sending packets that may arrive late, out of order or not at all. This crate has the rules of
//! that exchange.
//!
//! One side, the [`Client`], asks to connect. The other, the [`Host`], waits for Clients. A
//! connection is a *Session*, and each MIDI message in it is a *UMP* (Universal MIDI Packet).
//!
//! Neither side sends or receives anything itself, reads a clock or makes random numbers. You give
//! it the packets that arrived and the time, and it gives back packets to send and events.
//!
//! # Examples
//!
//! A Client invites a Host, then sends it one note. The packets travel between them in
//! memory, where a real program would use a UDP socket. The time is a number that the program
//! passes in, measured here from the moment it started:
//!
//! ```
//! use std::net::SocketAddr;
//! use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
//! use std::time::Duration;
//! use tutti_network_midi::authentication::{
//!     Admission, Credentials, CryptoNonce, CryptoNonceError,
//! };
//! use tutti_network_midi::config::{
//!     AuthFailureDelay, AuthThrottle, EventCapacity, PendingTimeout, PingInterval, PingTimeout,
//!     RepeatDelay, RepeatTimeout, RetransmitRequestDelay, IdleIntervalLimit,
//! };
//! use tutti_network_midi::tutti_ump::{Instant, Ump};
//! use tutti_network_midi::ump_data::{Fec, IdleInterval, RetransmitBuffer, RetransmitRequestLimit};
//! use tutti_network_midi::{
//!     Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session,
//! };
//!
//! // The specification leaves most timings to you. `new` takes those with no usual value,
//! // and a method of each other one's name changes it.
//! let millis = Duration::from_millis;
//! let session_config = || {
//!     SessionConfig::new(
//!         PingInterval::new(millis(2_000)).unwrap(),
//!         PingTimeout::new(millis(6_000)).unwrap(),
//!         RepeatTimeout::new(millis(5_000)).unwrap(),
//!         PendingTimeout::new(millis(60_000)).unwrap(),
//!         IdleIntervalLimit::new(millis(2_000)).unwrap(),
//!         NonZeroU16::new(256).unwrap(),
//!         NonZeroUsize::new(8).unwrap(),
//!     )
//!     .fec(Some(Fec::new(2).unwrap()))
//!     .retransmit_buffer(Some(RetransmitBuffer::new(256).unwrap()))
//!     .retransmit_request_limit(Some(RetransmitRequestLimit::new(5).unwrap()))
//!     .idle_interval(IdleInterval::new(millis(10)).unwrap())
//!     .retransmit_request_delay(RetransmitRequestDelay::new(millis(10)).unwrap())
//!     .repeat_delay(RepeatDelay::new(millis(500)).unwrap())
//! };
//!
//! // A real Host draws random bytes from the operating system. This one gives the same
//! // string every time.
//! fn nonce() -> Result<CryptoNonce, CryptoNonceError> {
//!     Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap())
//! }
//!
//! let identity = |name: &str, id: &str| {
//!     EndpointIdentity::new(name, id).unwrap()
//! };
//! let (host_addr, client_addr): (SocketAddr, SocketAddr) =
//!     ("127.0.0.1:5673".parse().unwrap(), "127.0.0.1:50000".parse().unwrap());
//! let origin = std::time::Instant::now();
//! let clock = || Instant::from_micros(origin.elapsed().as_micros() as u64);
//! let now = clock();
//!
//! let mut host = Host::new(
//!     HostConfig::new(
//!         identity("Studio", "HOST-1"),
//!         Admission::Open,
//!         NonZeroUsize::new(16).unwrap(),
//!         EventCapacity::new(4096).unwrap(),
//!         session_config(),
//!         AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::new(millis(100)).unwrap()),
//!     ),
//!     nonce as fn() -> Result<CryptoNonce, CryptoNonceError>,
//! );
//! let mut client = Client::new(
//!     identity("Laptop", "CLIENT-1"),
//!     Credentials::default(),
//!     session_config(),
//!     host_addr,
//!     EventCapacity::new(4096).unwrap(),
//!     now,
//! );
//! client.connect(now);
//! // The invitation travels to the Host, and the answer comes back.
//! while let Some(sent) = client.next_transmit() {
//!     host.on_udp_packet(client_addr, &sent.udp_packet, now);
//! }
//! while let Some(sent) = host.next_transmit() {
//!     client.on_udp_packet(host_addr, &sent.udp_packet, now);
//! }
//! assert_eq!(client.state(), session::State::EstablishedSession);
//! assert!(matches!(
//!     client.next_event().map(|arrival| arrival.event),
//!     Some(Event::Established { .. })
//! ));
//!
//! // Send one UMP: a note on, channel 0, note 60.
//! let note_on = Ump::masked([0x4090_3C00, 0x8000_0000, 0, 0]);
//! client.send(clock(), &[note_on]).unwrap();
//!
//! // The loop a program writes: carry UDP packets, and call `on_timeout` once `deadline` has passed.
//! let mut received = None;
//! for _ in 0..100 {
//!     let now = clock();
//!     while let Some(sent) = client.next_transmit() {
//!         host.on_udp_packet(client_addr, &sent.udp_packet, now);
//!     }
//!     while let Some(sent) = host.next_transmit() {
//!         client.on_udp_packet(host_addr, &sent.udp_packet, now);
//!     }
//!     while let Some(arrival) = host.next_event() {
//!         if let Event::Ump { packet, .. } = arrival.event {
//!             received = Some(packet);
//!         }
//!     }
//!     if received.is_some() {
//!         break;
//!     }
//!     // A real program waits here for a UDP packet or for `deadline`, whichever is first.
//!     if client.deadline().is_some_and(|deadline| deadline <= now) {
//!         client.on_timeout(now);
//!     }
//!     if host.deadline().is_some_and(|deadline| deadline <= now) {
//!         host.on_timeout(now);
//!     }
//! }
//! assert_eq!(received, Some(note_on));
//! ```
//!
//! # What a login protects against
//!
//! A Host can ask for a shared secret or for a username and password before it connects a
//! Client ([`authentication::Admission`]). This keeps out someone who does not know the secret
//! and can only guess at it over the network: after each wrong guess the Host makes the guesser
//! wait longer ([`config::AuthThrottle`]).
//!
//! It does not protect against these:
//!
//! - **Many addresses.** The waits are counted per network address. Someone who can use many
//!   addresses gets guesses from each of them.
//! - **Forged addresses.** A sender can put another device's address on its packets. That makes
//!   the other device wait to log in. With enough made-up addresses it fills the Host's table,
//!   and new devices then share one wait and may not get in for as long as this goes on.
//! - **Listening in.** Someone who can see the network traffic of one login can try secrets
//!   against it on their own computer, as fast as that computer allows. A 4-digit code is found
//!   at once.
//! - **No encryption.** MIDI and names cross the network in the clear, and the login is checked
//!   once. Someone on the path between the two devices can read, change or add messages in a
//!   connection, or take it over.
//! - **Names.** A Host says whether a username exists. The name and ID of a device are sent to
//!   anyone, before any login.
//!
//! Choose a long random secret, and use Network MIDI on a network you trust.
//!
//! # Which type do you need?
//!
//! **Running a connection**
//!
//! - [`Client`] asks to connect. [`Host`] accepts Clients.
//! - [`Event`] tells you what happened, such as a connection or a MIDI message. Each comes with the
//!   time it was queued, as an [`Arrival`].
//! - [`Transmit`] is a packet to send, with its destination.
//!
//! **Setting one up**
//!
//! - [`EndpointIdentity`]: the name and ID that a device shows.
//! - [`SessionConfig`]: the waits and recovery choices. The [`config`] module has their types.
//! - [`HostConfig`]: how many Clients, and who may connect.
//! - [`authentication`]: passwords. [`authentication::Admission`] says what the Host asks for.
//!
//! **Recovering lost messages**
//!
//! - [`ump_data`]: repeating and resending MIDI packets.
//!
//! **Finding each other**
//!
//! - [`discovery`]: the names that a Host publishes on the network. This crate does not look them
//!   up; `tutti-network-midi-udp` does. It also runs a Client or Host over a UDP socket and gives a
//!   Host random CryptoNonces from the operating system.
//!
//! **Details of the exchange**
//!
//! The modules follow the chapters of M2-124: [`udp_payload`], [`session`], [`invitation`], [`nak`]
//! and [`bye`].
//!
//! # The words of the specification
//!
//! M2-124 calls a packet that starts with the signature a *UDP packet* (section 5). A *command* is
//! a Command Packet inside it, and a *packet* is one UMP.
//!
//! # Finding out what the other side has
//!
//! A connection carries only MIDI messages. To learn which Endpoint and Function Blocks the other
//! side has, send the discovery messages yourself with [`Client::send`] and read the replies from
//! [`Event::Ump`].
//!
//! The other crates whose types appear here are re-exported, such as [`tutti_units`], so your
//! `Cargo.toml` does not have to list them.
//!
//! # Crate features
//!
//! This crate has no features. It is `no_std` (with `alloc`).

#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod authentication;
pub mod bye;
pub mod config;
pub mod discovery;
pub mod invitation;
pub mod nak;
pub mod session;
pub mod udp_payload;
pub mod ump_data;

mod challenge;
mod command;
mod endpoint;
mod event;
mod header;
mod identity;
mod link;
mod login_guard;
mod machine;
mod session_config;
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

#[cfg(test)]
mod tests;
mod text;

// The types the public signatures name, so a caller's versions always agree with this crate's.
pub use tutti_ump;
pub use tutti_units;

pub use endpoint::{Client, Host, HostConfig};
pub use event::{Arrival, Event, Transmit};
pub use identity::{EndpointIdentity, IdentityError};
pub use session_config::SessionConfig;

// The wire layer: the commands, UDP packets and texts the session machines speak.
pub(crate) use command::{
    AuthChallenge, Bye, Command, Invitation, Nak, ParseError, PingId, RetransmitError,
    RetransmitRequest, UserAuthChallenge, UserAuthentication,
};
pub(crate) use header::Header;
pub(crate) use text::{AdvisoryText, ByeText, NakText};
