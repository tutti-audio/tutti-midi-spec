//! [`Payload`]: the bytes of one encoded CI message, seven-bit by construction.

use alloc::vec::Vec;
use tutti_ump::sysex7;

use tutti_ump::Group;

/// The payload of one CI message: the bytes between `F0` and `F7`, starting at `7E`, each below
/// 128. [`message::Message::encode`](crate::message::Message::encode) and
/// [`SetProfileOn::encode`](crate::profile_configuration::clip_file::SetProfileOn::encode) make one, from fields that are
/// seven-bit by type, so it is never short and never refused.
///
/// [`payload`](Self::payload) is the `tutti_ump` type the codec's other edge takes
/// ([`message::Message::decode`](crate::message::Message::decode)), and [`packets`](Self::packets) cuts it
/// into SysEx7 packets without allocating; a MIDI 1.0 byte stream frames
/// its bytes ([`as_bytes`](Self::as_bytes)) with `tutti_midi1::data_format::system_exclusive`.
///
/// See M2-101 §5.2.1 (Universal System Exclusive format).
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

    /// Returns the bytes, each below 128.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// Returns the bytes as a SysEx7 payload, the type [`Message::decode`](crate::message::Message::decode) takes.
    ///
    /// # Panics
    ///
    /// Never: `new` refused any byte of 128 or more.
    #[must_use]
    pub fn payload(&self) -> sysex7::Payload<'_> {
        sysex7::Payload::try_from(&self.0[..]).expect("`new` checked the bytes are seven-bit")
    }

    /// Returns the payload as SysEx7 packets on `group` (M2-104 section 7.7): one `Complete`
    /// packet, or a `Start`, any number of `Continue`s and an `End`. Nothing is allocated.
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
