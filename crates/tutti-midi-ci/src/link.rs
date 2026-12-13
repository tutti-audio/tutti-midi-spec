//! The two ends of an Initiator's connection.

use {
    super::{Destination, Muid},
    crate::{
        header::{DeviceId, Header},
        message,
    },
};

/// This device and the peer an Initiator talks to.
#[derive(Clone, Copy, Debug)]
pub struct Link {
    /// This device's MUID.
    pub own: Muid,
    /// The peer's MUID.
    pub peer: Muid,
}

impl Link {
    /// Whether `message` is from the peer.
    pub fn is_from_peer(&self, message: &message::Message) -> bool {
        message.header().source == self.peer
    }

    /// Whether `message` is addressed to this device alone.
    pub fn is_to_us(&self, message: &message::Message) -> bool {
        message.destination() == Destination::Muid(self.own)
    }

    /// The message `build` makes from a header of this device on `address` and
    /// the peer's MUID.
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
