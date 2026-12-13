//! The two ends of an Initiator's connection.

use tutti_midi_ci::{CiMessage, Destination, Muid};

/// This device and the peer an Initiator talks to.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Link {
    pub(crate) own: Muid,
    pub(crate) peer: Muid,
}

impl Link {
    /// Whether `message` is from the peer.
    pub(crate) fn is_from_peer(&self, message: &CiMessage) -> bool {
        message.header().source == self.peer
    }

    /// Whether `message` is addressed to this device alone.
    pub(crate) fn is_to_us(&self, message: &CiMessage) -> bool {
        message.destination() == Destination::Muid(self.own)
    }
}
