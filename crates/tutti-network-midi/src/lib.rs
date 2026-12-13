#![doc = include_str!("../README.md")]
//! The words follow M2-124: a *datagram* is a UDP packet (it starts with the signature, section 5),
//! a *command* is a Command Packet (a header word and its Command Payload of words), and a
//! *packet* is one UMP.
//!
//! # Examples
//!
//! A Client and a Host set up a Session, then the Client sends one UMP. The program gives the
//! endpoints the time as an [`Instant`](tutti_ump::Instant) measured from an origin it chooses,
//! here the moment it starts, and carries datagrams between them in memory where a real program
//! would use a UDP socket.
//!
//! ```
//! use std::net::SocketAddr;
//! use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
//! use std::time::Duration;
//! use tutti_ump::{Instant, Ump};
//! use tutti_ump::stream::{EndpointName, ProductInstanceId};
//! use tutti_network_midi::{
//!     AuthFailureDelay, AuthThrottle, Client, RepeatTimeout, Credentials, EndpointIdentity, Event, EventCapacity,
//!     Fec, Host, HostConfig, IdleInterval, IdleIntervalLimit, PingTimeout, Nonce,
//!     NonceError, PendingTimeout, PingInterval, RepeatInterval, RetransmitRequestDelay, RetransmitRequestLimit,
//!     RetransmitBuffer, SessionConfig, SessionState,
//! };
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
//!     .retransmit(Some(RetransmitBuffer::new(NonZeroUsize::new(256).unwrap())))
//!     .requests(Some(RetransmitRequestLimit::new(NonZeroU8::new(5).unwrap())))
//!     .idle_interval(IdleInterval::new(ms(10)).unwrap())
//!     .retransmit_request_delay(RetransmitRequestDelay::new(ms(10)).unwrap())
//!     .repeat_interval(RepeatInterval::new(ms(500)).unwrap())
//! };
//!
//! // A real Host would draw random bytes from the operating system. This one always returns the same nonce.
//! fn nonce() -> Result<Nonce, NonceError> {
//!     Ok(Nonce::new(*b"0123456789abcdef").unwrap())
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
//!         NonZeroUsize::new(16).unwrap(),
//!         EventCapacity::new(NonZeroUsize::new(4096).unwrap()),
//!         session_config(),
//!         AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::new(ms(100)).unwrap()),
//!     ),
//!     nonce as fn() -> Result<Nonce, NonceError>,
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
//!     host.on_message(client_addr, &sent.datagram, now);
//! }
//! while let Some(sent) = host.next_transmit() {
//!     client.on_message(host_addr, &sent.datagram, now);
//! }
//! assert_eq!(client.state(), SessionState::Established);
//! assert!(matches!(client.next_event(), Some(Event::Established { .. })));
//!
//! // Send one UMP: a note on, channel 0, note 60.
//! let note_on = Ump::masked([0x4090_3C00, 0x8000_0000, 0, 0]);
//! client.send(clock(), &[note_on]).unwrap();
//!
//! // The loop a program writes: carry datagrams, and call `on_timeout` once `deadline` has passed.
//! let mut received = None;
//! for _ in 0..100 {
//!     let now = clock();
//!     while let Some(sent) = client.next_transmit() {
//!         host.on_message(client_addr, &sent.datagram, now);
//!     }
//!     while let Some(sent) = host.next_transmit() {
//!         client.on_message(host_addr, &sent.datagram, now);
//!     }
//!     while let Some(event) = host.next_event() {
//!         if let Event::Ump { packet, .. } = event {
//!             received = Some(packet);
//!         }
//!     }
//!     if received.is_some() {
//!         break;
//!     }
//!     // A real program waits here for a datagram or for `deadline`, whichever is first.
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

mod auth;
mod challenge;
mod command;
mod config;
mod datagram;
mod discovery;
mod endpoint;
mod event;
mod header;
mod identity;
mod link;
mod policy;
mod reason;
mod sequence;
mod session;
#[cfg(test)]
mod tests;
mod text;
mod ump_data;

// The types the public signatures name, so a caller's versions always agree with this crate's.
pub use tutti_ump;
pub use tutti_units;

pub use auth::{Nonce, NonceError, NonceSource};
pub use command::AuthMethods;
pub use config::{
    AuthFailureDelay, AuthThrottle, Fec, IdleInterval, IdleIntervalLimit, PendingTimeout,
    PingInterval, PingTimeout, RepeatInterval, RepeatTimeout, RetransmitBuffer,
    RetransmitRequestDelay, RetransmitRequestLimit, SessionConfig,
};
pub use datagram::MAX_UDP_PACKET_SIZE;
pub use discovery::{
    DiscoveryError, HostnameError, InstanceName, KEY_ENDPOINT_NAME, KEY_PRODUCT_INSTANCE_ID,
    SERVICE_TTL, SERVICE_TYPE, identity_from_txt, instance_name, local_hostname, read_txt,
    txt_properties,
};
pub use endpoint::{Client, EventCapacity, Host, HostConfig};
pub use event::{AuthFailure, EndedBy, Event, SendError, SessionState, Transmit};
pub use header::CommandCode;
pub use identity::{EndpointIdentity, IdentityError};
pub use policy::{Admission, Credentials};
pub use reason::{ByeReason, NakReason};
pub use sequence::SequenceNumber;
pub use text::Username;

// The wire layer: the commands, datagrams and texts the session machines speak.
pub(crate) use auth::Digest;
pub(crate) use command::{
    AuthChallenge, Bye, Command, Invitation, Nak, ParseError, PingId, RetransmitError,
    RetransmitRequest, UserAuthChallenge, UserAuthentication,
};
pub(crate) use datagram::Commands;
#[cfg(test)]
pub(crate) use datagram::{DatagramBuilder, Refused, SIGNATURE, SignatureError};
pub(crate) use header::Header;
pub(crate) use reason::{AuthenticationState, RetransmitErrorReason, UserAuthenticationState};
pub(crate) use text::{AdvisoryText, ByeText, NakText};
pub(crate) use ump_data::{UmpData, UmpDataError};
