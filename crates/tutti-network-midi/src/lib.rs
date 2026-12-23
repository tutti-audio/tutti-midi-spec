#![doc = include_str!("../README.md")]
//! The words follow M2-124: a *UDP packet* is a UDP packet (it starts with the signature, section 5),
//! a *command* is a Command Packet (a header word and its Command Payload of words), and a
//! *packet* is one UMP.
//!
//! # Endpoint discovery
//!
//! A Session only carries UMPs. To find out what Endpoint and Function Blocks the other side has,
//! exchange UMP Stream messages yourself: send them with [`Client::send`] and read them from
//! [`Event::Ump`].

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
mod machine;
mod session_config;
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
