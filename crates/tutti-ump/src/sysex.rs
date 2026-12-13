//! System Exclusive, 7-bit (M2-104 section 7.7) and 8-bit (section 7.8).
//!
//! SysEx 7: [`SysEx7Message`] is a checked complete message, [`SysEx7Packets`] its
//! packets (`SysEx7Message::packets` and [`SysEx7Packets::from_payload`] write them),
//! and [`SysEx7Assembler`] reads packets back, one stream per Group, over a buffer the
//! caller owns.
//!
//! SysEx 8: [`SysEx8Message`] is a complete message, [`SysEx8Packets`] writes it as
//! packets under the [`SysEx8StreamId`] the caller gives, and [`SysEx8Assembler`]
//! reads packets back, one message per Group and Stream ID. Which Stream ID a message
//! takes is the caller's.

mod packet;
mod sysex7;
mod sysex8;

#[cfg(feature = "serde")]
pub use packet::SysExPacketError;
pub use packet::{
    SysEx7Packet, SysEx7PacketError, SysEx8Packet, SysEx8PacketTooLong, SysEx8StreamCount,
    SysEx8StreamId,
};
pub use sysex7::{
    SysEx7Assembler, SysEx7Error, SysEx7Message, SysEx7Packets, SysEx7Part, SysEx7Payload,
    first_non_seven_bit,
};
pub use sysex8::{SysEx8Assembler, SysEx8Message, SysEx8Packets};
