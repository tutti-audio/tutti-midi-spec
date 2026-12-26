//! [`Payload`]: the bytes of one encoded message.

use alloc::vec::Vec;
use tutti_ump::sysex7;

use tutti_ump::Group;

/// The bytes of one MIDI-CI message, from `7E` to the end, each below 128.
///
/// [`message::Message::encode`](crate::message::Message::encode) makes one. It does not hold the
/// `F0` and `F7` of a System Exclusive message.
///
/// See M2-101 §5.2.1 (Universal System Exclusive format).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::Muid;
/// use tutti_midi_ci::header::Header;
/// use tutti_midi_ci::management::InvalidateMuid;
/// use tutti_midi_ci::message::Message;
/// use tutti_ump::Group;
///
/// let me = Muid::new(0x42).unwrap();
/// let payload = Message::Management(
///     InvalidateMuid { header: Header::new(me), target: me }.into(),
/// )
/// .encode();
/// assert_eq!(payload.as_bytes()[0], 0x7E);
/// assert_eq!(payload.as_bytes(), payload.payload().bytes());
/// // Cut into packets for Group 1.
/// assert!(payload.packets(Group::new(0).unwrap()).count() > 1);
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Payload(Vec<u8>);

impl Payload {
    /// The payload of `bytes`, which the encoders write seven-bit.
    ///
    /// # Panics
    ///
    /// When a byte is 128 or more: an encoder wrote a field that is not seven-bit, a codec fault
    /// that is not sent short.
    pub(crate) fn new(bytes: Vec<u8>) -> Self {
        assert!(
            sysex7::Payload::try_from(&bytes[..]).is_ok(),
            "a CI message encodes seven-bit bytes"
        );
        Self(bytes)
    }

    /// Returns the bytes. See the [type page](Payload) for an example.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// Returns the bytes as the type [`Message::decode`](crate::message::Message::decode) takes.
    ///
    /// # Panics
    ///
    /// Never: the bytes were checked when this value was made.
    #[must_use]
    pub fn payload(&self) -> sysex7::Payload<'_> {
        sysex7::Payload::try_from(&self.0[..]).expect("`new` checked the bytes are seven-bit")
    }

    /// Returns the message as MIDI 2.0 packets on `group` (M2-104 §7.7): one packet, or a start, some
    /// middle ones and an end. Nothing is allocated.
    ///
    /// See the [`Payload`] example.
    #[must_use]
    pub fn packets(&self, group: Group) -> sysex7::Packets<'_> {
        sysex7::Packets::from_payload(group, self.payload())
    }
}

impl AsRef<[u8]> for Payload {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}
