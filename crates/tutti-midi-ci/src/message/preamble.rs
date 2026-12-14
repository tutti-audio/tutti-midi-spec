//! The preamble every MIDI-CI message starts with (M2-101 §5.2.1): its sub-ID#1, its Message Format Version and the reading of its first bytes.

use tutti_midi1::U7;
use tutti_midi1::sysex::ManufacturerId;
use tutti_ump::function_block::MidiCiVersion;
use tutti_ump::sysex7;

use crate::header::{Destination, DeviceId};
use crate::{profile_configuration, property_exchange};

/// Sub-ID#1 identifying a MIDI-CI message (M2-101 §5.2.1).
pub const SUB_ID_1: U7 = U7::new(0x0D).unwrap();

/// Returns `true` if the SysEx7 `payload` (the bytes after `F0`, or the data of the
/// first packet of a message) begins a Property Exchange message: Universal
/// Non-Real Time, any Device ID, Sub-ID#1 `0D`, and a Sub-ID#2 in the Property
/// Exchange range `30` to `3F` (M2-101 Appendix E). It reads only that
/// preamble, so it answers for the first packet of a divided message and for
/// a message of a Version this codec does not decode.
#[must_use]
pub fn is_property_exchange(payload: sysex7::Payload<'_>) -> bool {
    matches!(
        payload.bytes(),
        [class, _, sub_id1, sub_id2, ..]
            if class_of(*class).is_some_and(is_universal_non_real_time) && U7::new(*sub_id1) == Some(SUB_ID_1) && U7::new(*sub_id2)
                .is_some_and(|id| (property_exchange::CapabilitiesInquiry::SUB_ID_2..=property_exchange::Notify::SUB_ID_2).contains(&id))
    )
}

/// The one-byte System Exclusive id a message's first byte is.
pub(crate) fn class_of(byte: u8) -> Option<ManufacturerId> {
    U7::new(byte).and_then(ManufacturerId::one_byte)
}

/// Whether `class` is the Universal Non-Real Time id (M1 p.34), the first byte of every MIDI-CI
/// message (M2-101 section 5.2.1).
pub(crate) fn is_universal_non_real_time(class: ManufacturerId) -> bool {
    class == ManufacturerId::UNIVERSAL_NON_REAL_TIME
}

/// Returns `true` if the SysEx7 `payload` begins a Set Profile On message: Universal
/// Non-Real Time, any Device ID, Sub-ID#1 `0D`, Sub-ID#2 `22` (M2-101 Appendix E).
/// Like [`is_property_exchange`] it reads only the preamble.
#[must_use]
pub fn is_set_profile_on(payload: sysex7::Payload<'_>) -> bool {
    matches!(
        payload.bytes(),
        [class, _, sub_id1, sub_id2, ..]
            if class_of(*class).is_some_and(is_universal_non_real_time)
                && U7::new(*sub_id1) == Some(SUB_ID_1)
                && U7::new(*sub_id2) == Some(profile_configuration::SetProfileOn::SUB_ID_2)
    )
}

/// The MIDI-CI Message Format Version this crate sends, `0x02` (MIDI-CI 1.2).
///
/// Messages from devices that use version 1 are still read: their version 2 fields are
/// `None` or take a default.
///
/// # Compatibility
///
/// M2-101 §5.3 gives version 1.2 the number `0x02` and requires a device to always use its
/// own Message Format Version. The messages here carry every version 2 field: Discovery's
/// Output Path ID (Table 6), the reply's Output Path Instance ID and Function Block
/// (Table 8), and a NAK's details, message length and text (Table 15). A receiver
/// processes only the fields, values and bits of the version it received when that is
/// lower than its own, so older peers still work.
///
/// A device that changes the version it sends must invalidate its MUID and start a new
/// Discovery transaction (§5.3).
pub const MESSAGE_FORMAT_VERSION: MidiCiVersion = MidiCiVersion::new(0x02).unwrap();

/// Appends the preamble (§5.2.1): `7E device_id 0D sub_id2 version`, the Source
/// MUID's four bytes and the Destination MUID.
pub(crate) fn encode_preamble(
    device_id: DeviceId,
    sub_id2: U7,
    version: MidiCiVersion,
    source: [u8; 4],
    destination: Destination,
    out: &mut impl Extend<u8>,
) {
    out.extend([
        ManufacturerId::UNIVERSAL_NON_REAL_TIME.to_bytes()[0].get(),
        device_id.get(),
        SUB_ID_1.get(),
        sub_id2.get(),
        version.get(),
    ]);
    out.extend(source);
    out.extend(destination.to_le_bytes());
}
