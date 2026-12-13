#![doc = include_str!("../README.md")]
//! The words follow M2-124: a *UDP packet* is a UDP packet (it starts with the signature, section 5),
//! a *command* is a Command Packet (a header word and its Command Payload of words), and a
//! *packet* is one UMP.
//!
//! # Examples
//!
//! A Client and a Host set up a Session, then the Client sends one UMP. The program gives the
//! endpoints the time as an [`Instant`](tutti_ump::Instant) measured from an origin it chooses,
//! here the moment it starts, and carries UDP packets between them in memory where a real program
//! would use a UDP socket.
//!
//! ```
//! use std::net::SocketAddr;
//! use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
//! use std::time::Duration;
//! use tutti_ump::{Instant, Ump};
//! use tutti_ump::stream::{EndpointName, ProductInstanceId};
//! use tutti_network_midi::authentication::{
//!     Admission, Credentials, CryptoNonce, CryptoNonceError,
//! };
//! use tutti_network_midi::config::{
//!     AuthFailureDelay, AuthThrottle, EventCapacity, PendingTimeout, PingInterval, PingTimeout,
//!     RepeatDelay, RepeatTimeout, RetransmitRequestDelay, IdleIntervalLimit,
//! };
//! use tutti_network_midi::ump_data::{Fec, IdleInterval, RetransmitBuffer, RetransmitRequestLimit};
//! use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
//!
//! // M2-124 leaves most timings to the implementation: choose the ones `new` asks for, and
//! // change any other by the method of its name.
//! let ms = Duration::from_millis;
//! let session_config = || {
//!     SessionConfig::new(
//!         PingInterval::new(ms(2_000)).unwrap(),
//!         PingTimeout::new(ms(6_000)).unwrap(),
//!         RepeatTimeout::new(ms(5_000)).unwrap(),
//!         PendingTimeout::new(ms(60_000)).unwrap(),
//!         IdleIntervalLimit::new(ms(2_000)).unwrap(),
//!         NonZeroU16::new(256).unwrap(),
//!         NonZeroUsize::new(8).unwrap(),
//!     )
//!     .fec(Some(Fec::new(NonZeroU8::new(2).unwrap())))
//!     .retransmit_buffer(Some(RetransmitBuffer::new(NonZeroUsize::new(256).unwrap())))
//!     .retransmit_request_limit(Some(RetransmitRequestLimit::new(NonZeroU8::new(5).unwrap())))
//!     .idle_interval(IdleInterval::new(ms(10)).unwrap())
//!     .retransmit_request_delay(RetransmitRequestDelay::new(ms(10)).unwrap())
//!     .repeat_delay(RepeatDelay::new(ms(500)).unwrap())
//! };
//!
//! // A real Host would draw random bytes from the operating system. This one always returns the same CryptoNonce.
//! fn nonce() -> Result<CryptoNonce, CryptoNonceError> {
//!     Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap())
//! }
//!
//! let identity = |name: &str, id: &str| {
//!     EndpointIdentity::new(EndpointName::new(name).unwrap(), ProductInstanceId::new(id).unwrap())
//!         .unwrap()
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
//!         EventCapacity::new(NonZeroUsize::new(4096).unwrap()),
//!         session_config(),
//!         AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::new(ms(100)).unwrap()),
//!     ),
//!     nonce as fn() -> Result<CryptoNonce, CryptoNonceError>,
//! );
//! let mut client = Client::new(
//!     identity("Laptop", "CLIENT-1"),
//!     Credentials::default(),
//!     session_config(),
//!     host_addr,
//!     EventCapacity::new(NonZeroUsize::new(4096).unwrap()),
//!     now,
//! );
//! client.connect(now);
//! // The invitation travels to the host, the acceptance back.
//! while let Some(sent) = client.next_transmit() {
//!     host.on_udp_packet(client_addr, &sent.udp_packet, now);
//! }
//! while let Some(sent) = host.next_transmit() {
//!     client.on_udp_packet(host_addr, &sent.udp_packet, now);
//! }
//! assert_eq!(client.state(), session::State::EstablishedSession);
//! assert!(matches!(client.next_event(), Some(Event::Established { .. })));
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
//!     while let Some(event) = host.next_event() {
//!         if let Event::Ump { packet, .. } = event {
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
//! # Endpoint discovery
//!
//! A Session only carries UMPs. To find out what Endpoint and Function Blocks the other side has,
//! exchange UMP Stream messages yourself: send them with [`Client::send`] and read them from
//! [`Event::Ump`].

#![forbid(unsafe_code)]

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
mod machine;
mod session_config;
#[cfg(test)]
mod tests;
mod text;

// The types the public signatures name, so a caller's versions always agree with this crate's.
pub use tutti_ump;
pub use tutti_units;

pub use endpoint::{Client, Host, HostConfig};
pub use event::{Event, Transmit};
pub use identity::{EndpointIdentity, IdentityError};
pub use session_config::SessionConfig;

// The wire layer: the commands, UDP packets and texts the session machines speak.
pub(crate) use command::{
    AuthChallenge, Bye, Command, Invitation, Nak, ParseError, PingId, RetransmitError,
    RetransmitRequest, UserAuthChallenge, UserAuthentication,
};
pub(crate) use header::Header;
pub(crate) use text::{AdvisoryText, ByeText, NakText};
