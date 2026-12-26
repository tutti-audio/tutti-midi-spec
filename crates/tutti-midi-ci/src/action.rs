//! [`Action`]: what a device or initiator asks your code to do.

use crate::message;

/// Something a [`Device`](crate::device::Device) or an initiator asks your code to do: send a
/// message, or note that something happened.
///
/// `E` is the event type, such as [`device::Event`](crate::device::Event). Handle every action in
/// the list.
///
/// Each message is one of M2-101 §5 to §9 or M2-103 §5 to §12.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::Action;
/// use tutti_midi_ci::device::Event;
///
/// let actions: [Action<Event>; 1] = [Action::Event(Event::DiscoveryTimeout)];
/// assert!(actions[0].message().is_none());
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Action<E> {
    /// Send this message on the connection.
    Send(message::Message),
    /// Something happened.
    Event(E),
}

impl<E> Action<E> {
    /// Returns the message to send, or `None` for an event.
    #[must_use]
    pub fn message(&self) -> Option<&message::Message> {
        match self {
            Self::Send(message) => Some(message),
            Self::Event(_) => None,
        }
    }
}
