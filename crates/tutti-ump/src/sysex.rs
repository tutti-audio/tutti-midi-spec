//! System Exclusive, 7-bit (M2-104 section 7.7) and 8-bit (section 7.8).
//!
//! SysEx 7: [`Sysex7Message`] is a checked complete message, [`Sysex7Packets`] its
//! packets (`Sysex7Message::packets` and [`Sysex7Packets::from_payload`] write them),
//! and [`Sysex7Assembler`] reads packets back, one stream per Group, over a buffer the
//! caller owns.
//!
//! SysEx 8: [`Sysex8Message`] is a complete message, [`Sysex8Packets`] writes it as
//! packets under the [`Sysex8StreamId`] the caller gives, and [`Sysex8Assembler`]
//! reads packets back, one message per Group and Stream ID. Which Stream ID a message
//! takes is the caller's.

mod packet;
mod sysex7;
mod sysex8;

#[cfg(feature = "serde")]
pub use packet::SysexPacketError;
pub use packet::{
    Sysex7Packet, Sysex7PacketError, Sysex8Packet, Sysex8PacketTooLong, Sysex8StreamCount,
    Sysex8StreamId,
};
pub use sysex7::{
    Sysex7Assembler, Sysex7Error, Sysex7Message, Sysex7Packets, Sysex7Part, Sysex7Payload,
    Sysex7Ref, first_non_seven_bit,
};
pub use sysex8::{Sysex8Assembler, Sysex8Message, Sysex8Packets};
