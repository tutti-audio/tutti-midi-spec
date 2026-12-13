//! [`CiPayload`]: the bytes of one encoded CI message, seven-bit by construction.

use core::ops::Deref;

use tutti_ump::MidiGroup;
use tutti_ump::sysex::{SysEx7Packets, SysEx7Payload};

/// The payload of one CI message: the bytes between `F0` and `F7`, starting at `7E`, each below
/// 128. [`CiMessage::encode`](crate::CiMessage::encode) and
/// [`ProfileOnRequest::encode`](crate::ProfileOnRequest::encode) make one, from fields that are
/// seven-bit by type, so it is never short and never refused.
///
/// [`payload`](Self::payload) is the `tutti_ump` type the codec's other edge takes
/// ([`CiMessage::decode`](crate::CiMessage::decode)), and [`packets`](Self::packets) cuts it
/// into SysEx7 packets without allocating; a MIDI 1.0 byte stream frames
/// its bytes (it derefs to `[u8]`) with `tutti_ump::midi1::frame`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CiPayload(Vec<u8>);

impl CiPayload {
    /// The payload of `bytes`, which the encoders write seven-bit.
    ///
    /// # Panics
    ///
    /// When a byte is 128 or more: an encoder wrote a field that is not seven-bit, a codec fault
    /// that is not sent short.
    pub(crate) fn new(bytes: Vec<u8>) -> Self {
        assert!(
            SysEx7Payload::try_from(&bytes[..]).is_ok(),
            "a CI message encodes seven-bit bytes"
        );
        Self(bytes)
    }

    /// The bytes as a SysEx7 payload.
    #[must_use]
    pub fn payload(&self) -> SysEx7Payload<'_> {
        SysEx7Payload::of(&self.0)
    }

    /// The payload as SysEx7 packets on `group` (M2-104 section 7.7): a `Complete`, or a `Start`,
    /// `Continue`s and an `End`. Nothing is allocated.
    #[must_use]
    pub fn packets(&self, group: MidiGroup) -> SysEx7Packets<'_> {
        SysEx7Packets::from_payload(group, self.payload())
    }
}

impl Deref for CiPayload {
    type Target = [u8];

    /// The bytes, each below 128.
    fn deref(&self) -> &[u8] {
        &self.0
    }
}
