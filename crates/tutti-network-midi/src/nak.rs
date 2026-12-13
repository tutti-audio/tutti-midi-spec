//! NAK, the refusal of a command (M2-124 section 6.15, "NAK").
//!
//! A NAK carries a [`Reason`] from Table 25, and the header of the command it refuses.

use tutti_midi_derive::WireEnum;

/// The NAK Reason of a NAK Command, which says why a command was refused (M2-124 section 6.15,
/// Table 25 "List of NAK Reasons").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum Reason {
    /// 0x00, "Other": the Text Message field provides the NAK Reason.
    #[wire(0x00)]
    Other,
    /// 0x01, "Command Not Supported": the receiver does not implement the command.
    #[wire(0x01)]
    CommandNotSupported,
    /// 0x02, "Command Not Expected": the receiver implements the command but did not expect it
    /// now, for example an unsolicited Ping Reply.
    #[wire(0x02)]
    CommandNotExpected,
    /// 0x03, "Command Malformed": the command's payload is missing or holds a value that
    /// prevents parsing or using it.
    #[wire(0x03)]
    CommandMalformed,
    /// 0x20, "Bad Ping Reply": a Ping Reply carried an Id that was not sent.
    #[wire(0x20)]
    BadPingReply,
}
