//! [`Action`]: what a MIDI-CI device or initiator asks your code to do.

use crate::message;

/// An effect a [`Device`](crate::device::Device) or an initiator asks your code to carry
/// out: send a message, or note an event `E` (a [`device::Event`](crate::device::Event), a
/// [`profile_configuration::initiator::Event`](crate::profile_configuration::initiator::Event), a
/// [`process_inquiry::Event`](crate::process_inquiry::Event) or a Property Exchange event).
///
/// Each [`Action::Send`] is a message of M2-101 §5 to §9 or M2-103 §5 to §12.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Action<E> {
    /// Send this message to the peer(s) on the connection.
    Send(message::Message),
    /// A fact the machine reports.
    Event(E),
}

impl<E> Action<E> {
    /// The message to send, or `None` for an event.
    #[must_use]
    pub fn message(&self) -> Option<&message::Message> {
        match self {
            Self::Send(message) => Some(message),
            Self::Event(_) => None,
        }
    }
}
