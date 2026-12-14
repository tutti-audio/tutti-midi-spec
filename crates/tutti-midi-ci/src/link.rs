//! [`Link`]: the MUIDs of the two ends of an initiator's conversation.

use crate::header::{Destination, DeviceId, Header, Muid};
use crate::message;

/// The MUIDs of this device and of the peer it talks to.
///
/// See M2-101 §3.3 (the MUIDs of the two devices of a Transaction).
#[derive(Clone, Copy, Debug)]
pub struct Link {
    /// This device's MUID.
    pub own: Muid,
    /// The peer's MUID.
    pub peer: Muid,
}

impl Link {
    /// Returns `true` if `message` is from the peer.
    pub fn is_from_peer(&self, message: &message::Message) -> bool {
        message.header().source == self.peer
    }

    /// Returns `true` if `message` is addressed to this device alone.
    pub fn is_addressed_to_this_device(&self, message: &message::Message) -> bool {
        message.destination() == Destination::Muid(self.own)
    }

    /// Builds a message addressed to the peer: calls `build` with a header from this
    /// device on `address` and the peer's MUID.
    pub fn message(
        &self,
        address: DeviceId,
        build: impl FnOnce(Header, Muid) -> message::Message,
    ) -> message::Message {
        build(
            Header {
                device_id: address,
                ..Header::new(self.own)
            },
            self.peer,
        )
    }
}
