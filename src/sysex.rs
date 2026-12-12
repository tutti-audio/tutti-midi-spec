//! System Exclusive, 7-bit (M2-104 section 7.7) and 8-bit (section 7.8).
//!
//! SysEx 7: [`Sysex7Message`] is a checked complete message, [`Sysex7Packets`] its
//! packets (`Sysex7Message::packets` and [`Sysex7Packets::from_payload`] write them),
//! and [`Sysex7Assembler`] reads packets back, one stream per Group, over a buffer the
//! caller owns.
//!
//! SysEx 8: [`Sysex8Message`] is a complete message, [`Sysex8Stream::packets`] writes
//! it as [`Sysex8Packets`] under a [`Sysex8StreamId`] the receiver's
//! [`Sysex8StreamIds`] hands out, and [`Sysex8Assembler`] reads packets back, one
//! message per Group and Stream ID.

mod packet;
mod sysex7;
mod sysex8;

#[cfg(feature = "serde")]
pub use packet::SysexPacketError;
pub use packet::{Sysex7Packet, Sysex8Packet, Sysex8StreamCount, Sysex8StreamId};
pub use sysex7::{
    SYSEX7_MAX_PAYLOAD, Sysex7Assembler, Sysex7Error, Sysex7Message, Sysex7Packets, Sysex7Part,
    Sysex7Payload, Sysex7Ref, first_non_seven_bit,
};
pub use sysex8::{Sysex8Assembler, Sysex8Message, Sysex8Packets, Sysex8Stream, Sysex8StreamIds};
