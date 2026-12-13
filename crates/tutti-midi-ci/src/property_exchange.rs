//! The Property Exchange messages (M2-101 Table 4): one struct for each row of its table, and the
//! [`Message`] that holds them.

use crate::{Muid, PeCiMessage, header::Header};

/// A Property Exchange message (M2-101 §8): the Capabilities pair, or a chunk
/// of Get, Set or Subscription or of its reply. To one device.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Message {
    /// Addressing preamble; its Device ID is the Function Block (§8.2).
    pub header: Header,
    /// The device it is for.
    pub destination: Muid,
    /// The message.
    pub message: PeCiMessage,
}
