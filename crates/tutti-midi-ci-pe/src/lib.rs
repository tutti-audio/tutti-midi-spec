#![doc = include_str!("../README.md")]
//!
//! [`property::Data`] is the Property Data of a standard Resource, typed.
//!
//! # Examples
//!
//! A Property Exchange header, as the JSON the spec lays out:
//!
//! ```
//! use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
//! use tutti_midi_ci_pe::header::{self, ResourceName};
//!
//! let request = header::Request::new(ResourceName::new("ChannelList").unwrap());
//! let bytes = header::Data::Request(request.clone()).encode(ReceivableMaximumSysExMessageSize::new(512).unwrap()).unwrap();
//! assert_eq!(bytes, br#"{"resource":"ChannelList"}"#);
//! assert_eq!(header::Data::try_from(bytes.as_slice()), Ok(header::Data::Request(request)));
//! ```
//!
//! A message sent in chunks, and received:
//!
//! ```
//! use tutti_ump::Instant;
//! use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
//! use tutti_midi_ci::Muid;
//! use tutti_midi_ci::property_exchange::MessageKind;
//! use tutti_midi_ci::property_exchange::RequestId;
//! use tutti_midi_ci_pe::chunk::{self, BufferLimit, FlowControl, Reassembler, ReassemblyLimits, MessageLimit, split_message};
//! use tutti_midi_ci_pe::encoding::{BodyLimit, Mutual, decode_body, encode_body};
//! use tutti_midi_ci_pe::header::{self, ResourceName};
//!
//! let header = header::Data::Request(header::Request::new(ResourceName::new("State").unwrap()));
//! let body: Vec<u8> = (0..=255).cycle().take(400).collect();
//! let wire = encode_body(Mutual::Mcoded7, &body).unwrap();
//! let chunks =
//!     split_message(RequestId::new(1).unwrap(), &header, &wire, ReceivableMaximumSysExMessageSize::new(128).unwrap()).unwrap();
//! assert!(chunks.len() > 1);
//!
//! let mut inbox = Reassembler::new(ReassemblyLimits {
//!     streams: MessageLimit::new(4).unwrap(),
//!     bytes: BufferLimit::new(1 << 16).unwrap(),
//! });
//! let (peer, now) = (Muid::new(7).unwrap(), Instant::from_micros(0));
//! let mut done = None;
//! for chunk in chunks {
//!     let step = inbox.push(peer, MessageKind::SET_INQUIRY, chunk, FlowControl::Off, now);
//!     if let Ok(chunk::Step::Complete { message, .. }) = step {
//!         done = Some(message);
//!     }
//! }
//! let message = done.unwrap();
//! assert_eq!(message.header, header);
//! let limit = BodyLimit::new(4096).unwrap();
//! assert_eq!(decode_body(Mutual::Mcoded7, &message.body, limit).unwrap(), body);
//! ```

#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod cache;
pub mod chunk;
pub mod encoding;
pub mod header;
pub mod initiator;
pub mod inquiry;
pub mod property;
pub mod resource;
pub mod responder;
pub mod status;
pub mod store;
pub mod transaction;

pub use initiator::Initiator;
pub use responder::Responder;
pub use store::Store;

#[cfg(test)]
mod testing;
