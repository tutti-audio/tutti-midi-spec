//! The fields of Discovery and its Reply (M2-101 §5.5 and §5.6).
//!
//! *Discovery* is how two connected devices introduce themselves. One sends a Discovery to
//! everybody, saying who it is and what it supports. Each device that hears it replies with the
//! same facts about itself. The messages are [`crate::management::Discovery`] and
//! [`crate::management::ReplyToDiscovery`].
//!
//! A [`Device`](crate::device::Device) does all of this for you.

use core::time::Duration;

use bitflags::bitflags;
use tutti_midi1::U7;
use tutti_midi1::data_types::U28;
use tutti_midi1::device_inquiry::IdentityReply;
use tutti_ump::function_block;
use tutti_units::Unit;

use crate::read::NO_FUNCTION_BLOCK_WIRE;

/// How long a Discovery waits for replies: 3 seconds (M2-101 §5.5.5, "Timeout for Discovery").
pub const TIMEOUT: Duration = Duration::from_secs(3);

bitflags! {
    /// What a device supports, told to others in Discovery (M2-101 §5.5.2).
    ///
    /// Bit D1, Protocol Negotiation, is deprecated (Table 7) and has no flag. A device cannot
    /// advertise it, and a peer's bit is dropped when read.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::discovery::Categories;
    ///
    /// let both = Categories::PROFILE_CONFIGURATION | Categories::PROPERTY_EXCHANGE;
    /// assert!(both.contains(Categories::PROFILE_CONFIGURATION));
    /// assert!(!both.contains(Categories::PROCESS_INQUIRY));
    /// ```
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
    pub struct Categories: u8 {
        /// Profiles: agreed ways of behaving.
        const PROFILE_CONFIGURATION = 1 << 2;
        /// Reading and changing settings.
        const PROPERTY_EXCHANGE = 1 << 3;
        /// Reporting its current state.
        const PROCESS_INQUIRY = 1 << 4;
    }
}

/// The longest message a device can take in, in bytes: 128 to 2^28 - 1 (M2-101 §5.5.3).
///
/// A device that starts Profile or Property Exchange conversations must take at least
/// [`INITIATOR_MIN`](Self::INITIATOR_MIN) (512) bytes. This type cannot tell whether yours does.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize as Size;
///
/// assert!(Size::new(127).is_none()); // every device takes 128
/// assert_eq!(Size::new(512).unwrap().get(), Size::INITIATOR_MIN);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[unit(range(
    what = "a receivable SysEx size (128 to 2^28 - 1)",
    valid = |raw| raw >= 128 && raw <= U28::MAX.get()
))]
pub struct ReceivableMaximumSysExMessageSize(u32);

impl ReceivableMaximumSysExMessageSize {
    /// The smallest size, 128 bytes (M2-101 §5.5.3).
    pub const MIN: u32 = 128;
    /// The smallest for a device that starts Profile or Property Exchange conversations, 512
    /// (§5.5.3).
    pub const INITIATOR_MIN: u32 = 512;
    /// The largest, 28 bits.
    pub const MAX: u32 = U28::MAX.get();

    /// The four 7-bit data bytes, least significant first (§5.5.3). The size
    /// is at most 28 bits, so each byte is the 7 bits its place holds.
    #[must_use]
    pub(crate) const fn to_le_bytes(self) -> [u8; 4] {
        // The size is at most 28 bits, so it is a U28.
        U28::masked(self.get()).to_le_bytes()
    }
}

/// What a device says about itself in a Discovery (M2-101 Table 6).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::discovery::{Categories, DiscoveryData, ReceivableMaximumSysExMessageSize};
/// use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
/// use tutti_midi1::sysex::ManufacturerId;
/// use tutti_midi1::{U7, U14};
///
/// let zero = U7::MIN;
/// let identity = IdentityReply {
///     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
///     family_code: U14::MIN,
///     family_member_code: U14::MIN,
///     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
/// };
/// let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
/// let data = DiscoveryData::new(identity, Categories::PROPERTY_EXCHANGE, size);
/// assert_eq!(data.output_path_id, Some(zero));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DiscoveryData {
    /// Who the device is: the manufacturer, family, model and software revision, the same as in a
    /// MIDI 1.0 identity reply (M2-101 §5.5.1).
    pub identity: IdentityReply,
    /// What it supports (§5.5.2).
    pub categories: Categories,
    /// The longest message it can take in (§5.5.3).
    pub receivable_maximum_sysex_message_size: ReceivableMaximumSysExMessageSize,
    /// Which of the sender's outputs this went out of. A device with several uses a different
    /// number for each (M2-101 §5.5.4).
    ///
    /// `None` is a Message Format Version 1 message, which has no such field. It is not path 0.
    pub output_path_id: Option<U7>,
}

impl DiscoveryData {
    /// Creates the fields for a device with one output, which uses Output Path ID 0 (§5.5.4), in
    /// Message Format Version 2. See the [type page](DiscoveryData).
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

/// What a device says about itself when it replies to a Discovery (M2-101 Table 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ReplyData {
    /// Who the device is (§5.5.1).
    pub identity: IdentityReply,
    /// What it supports (§5.5.2).
    pub categories: Categories,
    /// The longest message it can take in (§5.5.3).
    pub receivable_maximum_sysex_message_size: ReceivableMaximumSysExMessageSize,
    /// The Version 2 fields, or `None` from a Message Format Version 1 device, whose message ends
    /// first.
    pub version_2: Option<ReplyVersion2>,
}

/// The fields a Version 2 reply adds (M2-101 Table 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ReplyVersion2 {
    /// The Output Path ID of the Discovery being answered, sent back (§5.6.1 requires it). The spec
    /// calls it the Initiator's Output Path Instance ID.
    pub output_path_id: U7,
    /// The part of the device replying (its Function Block), or `None` (`0x7F`) if none (§5.6.2).
    /// Numbers 32 to 126 are malformed.
    pub function_block: Option<function_block::Number>,
}

impl ReplyData {
    /// Creates a reply for a device with one output (Output Path ID 0, §5.5.4) and no Function
    /// Block.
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

    /// Creates the reply to `discovery` from the device whose facts are `own`.
    ///
    /// It sends back the Discovery's Output Path ID (§5.6.1), or 0 if it had none (§5.5.4). It
    /// names no Function Block. `own`'s path ID is ignored.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::discovery::{Categories, DiscoveryData, ReplyData};
    /// use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// use tutti_midi1::sysex::ManufacturerId;
    /// use tutti_midi1::{U7, U14};
    ///
    /// let zero = U7::MIN;
    /// # let identity = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::MIN,
    /// #     family_member_code: U14::MIN,
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    /// let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// let own = DiscoveryData::new(identity, Categories::empty(), size);
    /// let mut asked = own;
    /// asked.output_path_id = Some(U7::new(2).unwrap());
    ///
    /// let reply = ReplyData::reply_to(&asked, &own);
    /// assert_eq!(reply.version_2.unwrap().output_path_id.get(), 2);
    /// assert_eq!(reply.function_block(), None);
    /// ```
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

    /// Returns the Function Block replying, or `None` for none or a Version 1 message.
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
    out.extend(id.to_bytes());
    out.extend(categories.bits().to_le_bytes());
    out.extend(receivable_maximum_sysex_message_size.to_le_bytes());
}

#[cfg(test)]
mod tests;
