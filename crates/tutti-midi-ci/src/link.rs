//! [`Link`]: the addresses of the two ends of a conversation.

use crate::header::{Destination, DeviceId, Header, Muid};
use crate::message;

/// Your address and the other device's, for building and checking messages (M2-101 §3.3).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::Muid;
/// use tutti_midi_ci::header::DeviceId;
/// use tutti_midi_ci::link::Link;
/// use tutti_midi_ci::message::Message;
/// use tutti_midi_ci::process_inquiry::CapabilitiesInquiry;
///
/// let link = Link { own: Muid::new(0x42).unwrap(), peer: Muid::new(0x43).unwrap() };
/// let question = link.message(DeviceId::FunctionBlock, |header, destination| {
///     Message::ProcessInquiry(CapabilitiesInquiry { header, destination }.into())
/// });
/// // It is from us, not from the peer.
/// assert!(!link.is_from_peer(&question));
/// assert!(!link.is_addressed_to_this_device(&question));
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Link {
    /// Your MUID.
    pub own: Muid,
    /// The other device's MUID.
    pub peer: Muid,
}

impl Link {
    /// Returns `true` if the other device sent `message`.
    ///
    /// See the [`Link`] example.
    pub fn is_from_peer(&self, message: &message::Message) -> bool {
        message.header().source == self.peer
    }

    /// Returns `true` if `message` is for you alone.
    ///
    /// See the [`Link`] example.
    pub fn is_addressed_to_this_device(&self, message: &message::Message) -> bool {
        message.destination() == Destination::Muid(self.own)
    }

    /// Builds a message to the other device: calls `build` with a header from you on `address`, and
    /// the peer's MUID. See the [type page](Link).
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
