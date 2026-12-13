#![doc = include_str!("../README.md")]
//! Network MIDI 2.0 over UDP (M2-124).
//!
//! The words follow M2-124: a *datagram* is a UDP packet (it starts with the
//! signature, section 5), a *command* is a Command Packet (a header word and its
//! Command Payload of words), and a *packet* is one UMP.
//!
//! The crate has two layers, each usable without the one above it. The socket loop and mDNS that
//! run them are `tutti-network-midi-udp`'s.
//!
//! - The wire format: [`Command`] is one Command Packet as a value, written by
//!   [`Command::encode`] and read by [`Command::decode`]; [`Commands::new`] reads a UDP
//!   payload's signature and yields its commands, [`DatagramBuilder`] writes one.
//!   Every refusal is a named [`ParseError`] or [`SignatureError`].
//! - The session machines: [`Client`] and [`Host`] hold the session states of
//!   section 6, authentication, keep-alive Pings, Session Reset, forward error
//!   correction, retransmit and the idle declaration. They take datagrams and
//!   an [`Instant`](web_time::Instant), and hand back [`Transmit`]s and
//!   [`Event`]s ([`NetworkEndpoint`]); they own no socket and read no clock.
//!   A [`Host`] takes its nonces from a [`NonceSource`], so the crate reads no random bytes.
//!
//! ```
//! use std::net::SocketAddr;
//! use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
//! use std::time::Duration;
//! use web_time::Instant;
//! use tutti_ump::stream::{EndpointName, ProductInstanceId};
//! use tutti_network_midi::{
//!     AuthDelay, AuthThrottle, Client, CommandTimeout, Credentials, EndpointIdentity, Event, EventCapacity,
//!     Fec, Host, HostConfig, IdleInterval, IdleStop, LivenessTimeout, NetworkEndpoint, Nonce,
//!     NonceError, PendingTimeout, PingInterval, RepeatInterval, ReorderWait, Requests,
//!     Retransmit, SessionConfig, SessionState,
//! };
//!
//! // An application chooses its session figures: M2-124 gives none of them but a few bounds.
//! let ms = Duration::from_millis;
//! let session_config = || {
//!     SessionConfig::new(
//!         Fec::Repeats(NonZeroU8::new(2).unwrap()),
//!         Retransmit::Buffer(NonZeroUsize::new(256).unwrap()),
//!         Requests::UpTo(NonZeroU8::new(5).unwrap()),
//!         IdleInterval::new(Duration::from_millis(10)).unwrap(),
//!         ReorderWait::new(ms(10)).unwrap(),
//!         PingInterval::new(ms(2_000)).unwrap(),
//!         LivenessTimeout::new(ms(6_000)).unwrap(),
//!         RepeatInterval::new(ms(500)).unwrap(),
//!         CommandTimeout::new(ms(5_000)).unwrap(),
//!         PendingTimeout::new(ms(60_000)).unwrap(),
//!         IdleStop::new(ms(2_000)).unwrap(),
//!         NonZeroU16::new(256).unwrap(),
//!         NonZeroUsize::new(8).unwrap(),
//!     )
//! };
//!
//! // An application passes a source of random bytes; this one issues a fixed nonce.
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
//! let now = Instant::now();
//!
//! let mut host = Host::new(
//!     HostConfig::new(
//!         identity("Studio", "HOST-1"),
//!         NonZeroUsize::new(16).unwrap(),
//!         EventCapacity::new(NonZeroUsize::new(4096).unwrap()),
//!         session_config(),
//!         AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthDelay::new(ms(100)).unwrap()),
//!     ),
//!     nonce as fn() -> Result<Nonce, NonceError>,
//! );
//! let mut client = Client::new(
//!     identity("Laptop", "CLIENT-1"),
//!     Credentials::none(),
//!     session_config(),
//!     host_addr,
//!     EventCapacity::new(NonZeroUsize::new(4096).unwrap()),
//!     now,
//! );
//! client.connect(now);
//! // The invitation travels to the host, the acceptance back.
//! while let Some(sent) = client.poll_transmit() {
//!     host.on_message(client_addr, &sent.datagram, now);
//! }
//! while let Some(sent) = host.poll_transmit() {
//!     client.on_message(host_addr, &sent.datagram, now);
//! }
//! assert_eq!(client.state(), SessionState::Established);
//! assert!(matches!(client.poll_event(), Some(Event::Established { .. })));
//! ```
//!
//! # Not here
//!
//! A Session carries UMPs and nothing else; the UMP Stream conversation of Endpoint and Function Block
//! discovery is the application's, over [`Event::Ump`] and [`Client::send`].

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
mod text;
mod ump_data;

// The types the public signatures name, so a caller's versions always agree with this crate's.
pub use tutti_ump;
pub use tutti_units;
pub use web_time;

pub use auth::{Digest, Nonce, NonceError, NonceSource};
pub use command::{
    AuthChallenge, AuthMethods, Bye, Command, Invitation, Nak, ParseError, PingId, RetransmitCount,
    RetransmitRefusal, RetransmitRequest, UserAuthChallenge, UserAuthentication,
};
pub use config::{
    AuthDelay, AuthThrottle, CommandTimeout, Fec, IdleInterval, IdleStop, LivenessTimeout,
    PendingTimeout, PingInterval, ReorderWait, RepeatInterval, Requests, Retransmit, SessionConfig,
};
pub use datagram::{
    Commands, DatagramBuilder, MAX_DATAGRAM_BYTES, Refused, SIGNATURE, SignatureError,
};
pub use discovery::{
    DiscoveryError, HostnameError, InstanceName, KEY_ENDPOINT_NAME, KEY_PRODUCT_INSTANCE_ID,
    SERVICE_TTL, SERVICE_TYPE, identity_from_txt, instance_name, local_hostname, read_txt,
    txt_properties,
};
pub use endpoint::{Client, EventCapacity, Host, HostConfig, NetworkEndpoint};
pub use event::{AuthFailure, EndedBy, Event, SendError, SessionState, Transmit};
pub use header::{CommandCode, Header};
pub use identity::{EndpointIdentity, IdentityError};
pub use policy::{Admission, Credentials};
pub use reason::{AuthState, ByeReason, NakReason, RetransmitErrorReason, UserAuthState};
pub use sequence::SequenceNumber;
pub use text::{AdvisoryText, ByeText, NakText, Username};
pub use ump_data::{MAX_UMP_DATA_WORDS, UmpData, UmpDataError};
