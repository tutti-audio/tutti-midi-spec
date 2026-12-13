//! The preamble every MIDI-CI message starts with (M2-101 §5.2.1): its sub-ID#1, its Message Format Version and the reading of its first bytes.

use tutti_ump::sysex::{Sysex7Error, Sysex7Packets, Sysex7Payload};
use tutti_ump::{CiVersion, ManufacturerId, MidiGroup, U7, Ump};

use crate::{
    CiDeviceId, Destination, SUB_ID2_PE_CAPABILITIES_INQUIRY, SUB_ID2_PE_NOTIFY,
    SUB_ID2_SET_PROFILE_ON,
};

/// Sub-ID#1 identifying a MIDI-CI message (M2-101 §5.2.1).
pub const CI_SUB_ID_1: U7 = U7::new(0x0D).unwrap();

/// Whether the SysEx7 `payload` (the bytes after `F0`, or the data of the
/// first packet of a message) begins a Property Exchange message: Universal
/// Non-Real Time, any Device ID, Sub-ID#1 `0D`, and a Sub-ID#2 in the Property
/// Exchange range `30` to `3F` (M2-101 Appendix E). It reads only that
/// preamble, so it answers for the first packet of a divided message and for
/// a message of a Version this codec does not decode.
#[must_use]
pub fn is_property_exchange(payload: Sysex7Payload<'_>) -> bool {
    matches!(
        payload.bytes(),
        [class, _, sub_id1, sub_id2, ..]
            if class_of(*class).is_some_and(is_universal_non_real_time) && U7::new(*sub_id1) == Some(CI_SUB_ID_1) && U7::new(*sub_id2)
                .is_some_and(|id| (SUB_ID2_PE_CAPABILITIES_INQUIRY..=SUB_ID2_PE_NOTIFY).contains(&id))
    )
}

/// The one-byte System Exclusive id a message's first byte is.
pub(crate) fn class_of(byte: u8) -> Option<ManufacturerId> {
    ManufacturerId::new(u16::from(byte))
}

/// Whether `class` is the Universal Non-Real Time id (M1 p.34), the first byte of every MIDI-CI
/// message (M2-101 section 5.2.1).
pub(crate) fn is_universal_non_real_time(class: ManufacturerId) -> bool {
    class == ManufacturerId::UNIVERSAL_NON_REAL_TIME
}

/// Whether the SysEx7 `payload` begins a Set Profile On message: Universal
/// Non-Real Time, any Device ID, Sub-ID#1 `0D`, Sub-ID#2 `22` (M2-101 Appendix E).
/// Like [`is_property_exchange`] it reads only the preamble.
#[must_use]
pub fn is_set_profile_on(payload: Sysex7Payload<'_>) -> bool {
    matches!(
        payload.bytes(),
        [class, _, sub_id1, sub_id2, ..]
            if class_of(*class).is_some_and(is_universal_non_real_time)
                && U7::new(*sub_id1) == Some(CI_SUB_ID_1)
                && U7::new(*sub_id2) == Some(SUB_ID2_SET_PROFILE_ON)
    )
}

/// The MIDI-CI Message Format Version this codec speaks: **0x02** (MIDI-CI v1.2).
///
/// M2-101 §5.3 gives version 1.2 the number 0x02, and requires a device to
/// always use its own Message Format Version, so this may only be raised alongside the message
/// bodies, which carry every Version-2 field of the messages here: Discovery's
/// Output Path ID (Table 6), the reply's Output Path Instance ID and Function
/// Block (Table 8) and NAK's details, message length and text (Table 15).
///
/// Older peers still interoperate: §5.3 requires a receiver to process only the
/// fields, values and bits of the received version when it is lower
/// than its own, and the decoders default each absent Version-2 field rather
/// than rejecting the message.
///
/// Changing the version a device sends is not a free edit (§5.3): the device
/// must invalidate its MUID and start a new Discovery Transaction.
pub const CI_VERSION: CiVersion = CiVersion::new(0x02).unwrap();

/// `payload` as SysEx7 packets on `group`, or the first byte that is not 7-bit.
/// Every byte a CI message encodes is 7-bit (the fields are `U7`, the MUIDs
/// and sizes are cut to 7-bit bytes and a text is ASCII), so a refusal is a
/// codec fault, and it is returned rather than sent short.
pub(crate) fn sysex7_packets(
    group: MidiGroup,
    payload: &[u8],
) -> Result<std::vec::IntoIter<Ump>, Sysex7Error> {
    Ok(
        Sysex7Packets::from_payload(group, Sysex7Payload::try_from(payload)?)
            .collect::<Vec<_>>()
            .into_iter(),
    )
}

/// Appends the preamble (§5.2.1): `7E device_id 0D sub_id2 version`, the Source
/// MUID's four bytes and the Destination MUID.
pub(crate) fn encode_preamble(
    device_id: CiDeviceId,
    sub_id2: U7,
    version: CiVersion,
    source: [u8; 4],
    destination: Destination,
    out: &mut impl Extend<u8>,
) {
    out.extend([
        ManufacturerId::UNIVERSAL_NON_REAL_TIME.sysex_bytes()[0].get(),
        device_id.get(),
        CI_SUB_ID_1.get(),
        sub_id2.get(),
        version.get(),
    ]);
    out.extend(source);
    out.extend(destination.to_le7());
}
