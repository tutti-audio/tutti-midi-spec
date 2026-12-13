//! The 128-bit data messages (M2-104 sections 7.8 and 7.9).

use crate::U4;
use crate::mds::MixedDataHeader;
use crate::sysex::{SysEx8Packet, SysEx8StreamId};

/// Message type `0x5` (M2-104 §7.8 and §7.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Data128 {
    /// A System Exclusive 8 packet.
    SysEx8(SysEx8Packet),
    /// An End packet with `# of bytes` `0xF`: a sender aborts with
    /// [`SysEx8Packets::abort`](crate::sysex::SysEx8Packets::abort). The
    /// sender ran out of data, and the earlier data of this stream is
    /// incomplete (§7.8.1).
    /// The stream id is read from byte 3; §7.8.1 does not say it is kept, so a
    /// sender that zeroes it aborts stream 0.
    SysEx8Abort {
        /// The stream being aborted.
        stream_id: SysEx8StreamId,
    },
    /// A Mixed Data Set chunk header.
    MixedDataHeader(MixedDataHeader),
    /// A Mixed Data Set payload packet: 14 bytes, zero-padded.
    MixedDataPayload {
        /// The set this belongs to.
        mds_id: U4,
        /// The payload.
        bytes: [u8; 14],
    },
}
