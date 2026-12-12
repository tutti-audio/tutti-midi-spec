//! The 128-bit data messages (M2-104 sections 7.8 and 7.9).

use crate::U4;
use crate::mds::MixedDataHeader;
use crate::sysex::{Sysex8Packet, Sysex8StreamId};

/// Message type `0x5` (M2-104 §7.8 and §7.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Data128 {
    /// A System Exclusive 8 packet.
    Sysex8(Sysex8Packet),
    /// What a decoder returns for an End packet with `# of bytes` `0xF`, and the
    /// one SysEx 8 variant a caller builds with any Stream ID. A sender aborts
    /// with [`Sysex8Packets::abort`](crate::sysex::Sysex8Packets::abort) or
    /// [`Sysex8StreamIds::take_abort`](crate::sysex::Sysex8StreamIds::take_abort). The
    /// sender ran out of data, and the earlier data of this stream is
    /// incomplete (§7.8.1).
    /// The stream id is read from byte 3; §7.8.1 does not say it is kept, so a
    /// sender that zeroes it aborts stream 0.
    Sysex8Abort {
        /// The stream being aborted.
        stream_id: Sysex8StreamId,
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
