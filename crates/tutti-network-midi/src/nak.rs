//! Refusing a command, which the specification calls a *NAK* (M2-124 section 6.15).
//!
//! A NAK says why, as a [`Reason`], and quotes the header of the command it refuses.

use tutti_midi_derive::WireEnum;

/// Why a command was refused (M2-124 section 6.15, Table 25).
///
/// # Examples
///
/// ```
/// use tutti_network_midi::nak::Reason;
///
/// assert_ne!(Reason::CommandMalformed, Reason::CommandNotSupported);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum Reason {
    /// 0x00, "Other": the text message says why.
    #[wire(0x00)]
    Other,
    /// 0x01: the receiver does not implement the command.
    #[wire(0x01)]
    CommandNotSupported,
    /// 0x02: the receiver knows the command but did not expect it now, such as an unasked Ping
    /// Reply.
    #[wire(0x02)]
    CommandNotExpected,
    /// 0x03: the command's content is missing or cannot be read.
    #[wire(0x03)]
    CommandMalformed,
    /// 0x20: a Ping Reply carried a number that was never sent.
    #[wire(0x20)]
    BadPingReply,
}
