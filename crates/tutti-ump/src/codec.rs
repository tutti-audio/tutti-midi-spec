//! Turning packets into messages and back: [`Ump::decode`](crate::Ump::decode) and
//! `From<Message> for Ump`, which hold the bit positions of every message.

mod decode;
mod encode;
