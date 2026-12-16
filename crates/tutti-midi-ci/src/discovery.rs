//! The fields of Discovery and the Reply to Discovery (M2-101 §5.5 and §5.6): the CI
//! categories, the Receivable Maximum SysEx Message Size, the Version 2 fields and the
//! Timeout for Discovery (§5.5.5).
//!
//! Discovery is the opening transaction: an Initiator broadcasts its identity and the CI
//! categories it supports, and each Responder replies in kind. The messages are
//! [`crate::management::Discovery`] and [`crate::management::ReplyToDiscovery`].

use std::time::Duration;

use bitflags::bitflags;
use tutti_midi1::U7;
use tutti_midi1::data_types::U28;
use tutti_midi1::device_inquiry::IdentityReply;
use tutti_ump::function_block;
use tutti_units::Unit;

use crate::read::NO_FUNCTION_BLOCK_WIRE;

/// How long a Discovery round waits for replies before it times out: 3 seconds (M2-101
/// §5.5.5, "Timeout for Discovery").
pub const TIMEOUT: Duration = Duration::from_secs(3);

bitflags! {
    /// The CI capability categories a device advertises in Discovery
    /// (M2-101 §5.5.2, the CI Category Supported bitmap).
    ///
    /// Bit D1, Protocol Negotiation, is deprecated (Table 7) and has no flag:
    /// a device built from this type cannot advertise it, and a peer's D1 is
    /// dropped when its bitmap is read.
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
    pub struct Categories: u8 {
        /// Supports Profile Configuration.
        const PROFILE_CONFIGURATION = 1 << 2;
        /// Supports Property Exchange.
        const PROPERTY_EXCHANGE = 1 << 3;
        /// Supports Process Inquiry.
        const PROCESS_INQUIRY = 1 << 4;
    }
}

/// The Receivable Maximum SysEx Message Size (M2-101 §5.5.3): 28 bits, and at
/// least 128.
///
/// Every device must support System Exclusive messages of at least 128 bytes,
/// so 128 is the smallest value. A device that can initiate Profile Configuration
/// or Property Exchange must support at least [`INITIATOR_MIN`](Self::INITIATOR_MIN)
/// (512) bytes. This type does not check that, because it cannot tell whether a device
/// starts those transactions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[unit(range(
    what = "a receivable SysEx size (128 to 2^28 - 1)",
    valid = |raw| raw >= 128 && raw <= U28::MAX.get()
))]
pub struct ReceivableMaximumSysExMessageSize(u32);

impl ReceivableMaximumSysExMessageSize {
    /// The smallest size, 128 bytes (§5.5.3).
    pub const MIN: u32 = 128;
    /// The smallest size of a device that initiates Profile Configuration or
    /// Property Exchange transactions, 512 bytes (§5.5.3).
    pub const INITIATOR_MIN: u32 = 512;
    /// The largest, 28 bits: four 7-bit bytes.
    pub const MAX: u32 = U28::MAX.get();

    /// The four 7-bit data bytes, least significant first (§5.5.3). The size
    /// is at most 28 bits, so each byte is the 7 bits its place holds.
    #[must_use]
    pub(crate) const fn to_le_bytes(self) -> [u8; 4] {
        // The size is at most 28 bits, so it is a U28.
        U28::masked(self.get()).to_le_bytes()
    }
}

/// The fields of a Discovery message (M2-101 Table 6): the sending device's identity, the CI
/// categories it supports, its Receivable Maximum SysEx Message Size and, in Message Format
/// Version 2, the Initiator's Output Path ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DiscoveryData {
    /// The device's SysEx identity: the 3-byte manufacturer id, the family and
    /// model (each a little-endian pair of 7-bit bytes) and the 4-byte software
    /// revision, the same ones a Device Inquiry reply carries (M2-101 §5.5.1).
    pub identity: IdentityReply,
    /// The CI categories this device supports (§5.5.2).
    pub categories: Categories,
    /// Maximum SysEx message size the device can receive (§5.5.3).
    pub receivable_maximum_sysex_message_size: ReceivableMaximumSysExMessageSize,
    /// **Initiator's Output Path ID** (Message Format Version 2): §5.5.4 has an initiator with
    /// several MIDI Out connections use a unique Output Path ID for each.
    ///
    /// `None` is a Message Format Version 1 body, which ends before the field:
    /// the peer sent no path id, which is not path 0.
    pub output_path_id: Option<U7>,
}

impl DiscoveryData {
    /// Creates the fields of a Message Format Version 2 Discovery of a device with `identity`,
    /// supporting `categories`, that can receive SysEx messages of up to
    /// `receivable_maximum_sysex_message_size` bytes, for an initiator with a single output,
    /// which uses Output Path ID 0 (§5.5.4).
    #[must_use]
    pub fn new(
        identity: IdentityReply,
        categories: Categories,
        receivable_maximum_sysex_message_size: ReceivableMaximumSysExMessageSize,
    ) -> Self {
        Self {
            identity,
            categories,
            receivable_maximum_sysex_message_size,
            output_path_id: Some(U7::MIN),
        }
    }

    pub(crate) fn encode_body(&self, out: &mut impl Extend<u8>) {
        encode_device(
            &self.identity,
            self.categories,
            self.receivable_maximum_sysex_message_size,
            out,
        );
        if let Some(path) = self.output_path_id {
            out.extend([path.get()]);
        }
    }

    /// Decode a Discovery body, or `None` when it is malformed: shorter than the
    /// common fields, a byte with its top bit set, a Receivable Maximum SysEx
    /// Message Size under 128 (§5.5.3), or a one-byte manufacturer id followed
    /// by a non-zero byte (M2-104 §7.1.3).
    ///
    /// A body that ends after the Receivable Maximum SysEx Message Size is a
    /// Message Format Version 1 body (§5.3, §5.4): no Output Path ID (`None`,
    /// not path 0).
    pub(crate) fn decode_body(b: &[u8]) -> Option<Self> {
        super::read::discovery_body(b)
    }
}

/// The fields of a Reply to Discovery message (M2-101 Table 8): the replying device's
/// identity, categories and Receivable Maximum SysEx Message Size and, in Message Format
/// Version 2, [`ReplyVersion2`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ReplyData {
    /// The device's SysEx identity (§5.5.1).
    pub identity: IdentityReply,
    /// The CI categories this device supports (§5.5.2).
    pub categories: Categories,
    /// Maximum SysEx message size the device can receive (§5.5.3).
    pub receivable_maximum_sysex_message_size: ReceivableMaximumSysExMessageSize,
    /// The Version 2 fields, or `None` for a Message Format Version 1 body,
    /// which ends before them.
    pub version_2: Option<ReplyVersion2>,
}

/// The Message Format Version 2 fields of a Reply to Discovery (Table 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ReplyVersion2 {
    /// The **Initiator's Output Path Instance ID** (from the Discovery message
    /// received), the Output Path ID of the Discovery being answered
    /// (§5.6.1 makes echoing it mandatory).
    pub output_path_id: U7,
    /// The **Function Block** this responder represents, or `None` (wire `0x7F`)
    /// if it represents none (§5.6.2). A number the spec does not give a
    /// Function Block (32 to 126) is malformed.
    pub function_block: Option<function_block::Number>,
}

impl ReplyData {
    /// A Version 2 Reply of a device with `identity`, supporting `categories`, that can
    /// receive SysEx messages of up to `receivable_maximum_sysex_message_size` bytes, to the
    /// Discovery of an initiator with a single output (Output Path ID 0, §5.5.4),
    /// representing no Function Block.
    #[must_use]
    pub fn new(
        identity: IdentityReply,
        categories: Categories,
        receivable_maximum_sysex_message_size: ReceivableMaximumSysExMessageSize,
    ) -> Self {
        Self {
            identity,
            categories,
            receivable_maximum_sysex_message_size,
            version_2: Some(ReplyVersion2 {
                output_path_id: U7::MIN,
                function_block: None,
            }),
        }
    }

    /// The Reply to `discovery` of the device whose fields are `own` (`own`'s Version 2 field
    /// is ignored): §5.6.1 returns its Output Path ID, which a Version 1 Discovery lacks and an
    /// initiator with a single output sets to 0 (§5.5.4). It represents no Function Block.
    #[must_use]
    pub fn reply_to(discovery: &DiscoveryData, own: &DiscoveryData) -> Self {
        Self {
            identity: own.identity,
            categories: own.categories,
            receivable_maximum_sysex_message_size: own.receivable_maximum_sysex_message_size,
            version_2: Some(ReplyVersion2 {
                output_path_id: discovery.output_path_id.unwrap_or(U7::MIN),
                function_block: None,
            }),
        }
    }

    /// The Function Block the responder represents, `None` for none (`0x7F`) or
    /// from a Version 1 body.
    #[must_use]
    pub fn function_block(&self) -> Option<function_block::Number> {
        self.version_2.and_then(|v2| v2.function_block)
    }

    pub(crate) fn encode_body(&self, out: &mut impl Extend<u8>) {
        encode_device(
            &self.identity,
            self.categories,
            self.receivable_maximum_sysex_message_size,
            out,
        );
        if let Some(v2) = self.version_2 {
            out.extend([
                v2.output_path_id.get(),
                v2.function_block
                    .map_or(NO_FUNCTION_BLOCK_WIRE, function_block::Number::get),
            ]);
        }
    }

    /// Decode a Reply body, or `None` when it is malformed: as
    /// [`DiscoveryData::decode_body`], or a Function Block that is neither 0 to
    /// 31 nor `0x7F` (§5.6.2). A body that ends after the Receivable Maximum
    /// SysEx Message Size is Version 1: no Output Path ID and no Function Block
    /// (not block 0, which would be a lie). The Version 2 trailer is both bytes or
    /// neither: a body of 17 bytes is malformed.
    pub(crate) fn decode_body(b: &[u8]) -> Option<Self> {
        super::read::reply_body(b)
    }
}

/// Appends the fields a Discovery and its Reply share, in wire order: the identity, the
/// Category Supported bitmap and the Receivable Maximum SysEx Message Size.
fn encode_device(
    id: &IdentityReply,
    categories: Categories,
    receivable_maximum_sysex_message_size: ReceivableMaximumSysExMessageSize,
    out: &mut impl Extend<u8>,
) {
    out.extend(
        id.manufacturer
            .to_bytes()
            .map(U7::get)
            .into_iter()
            .chain(id.family_code.to_le_bytes())
            .chain(id.family_member_code.to_le_bytes())
            .chain(id.software_revision_level.get().map(U7::get)),
    );
    out.extend(categories.bits().to_le_bytes());
    out.extend(receivable_maximum_sysex_message_size.to_le_bytes());
}

#[cfg(test)]
mod tests;
