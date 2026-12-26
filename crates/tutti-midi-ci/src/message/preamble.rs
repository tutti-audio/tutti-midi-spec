//! The first bytes every MIDI-CI message has (M2-101 §5.2.1).

use tutti_midi1::U7;
use tutti_midi1::sysex::ManufacturerId;
use tutti_ump::function_block::MidiCiVersion;
use tutti_ump::sysex7;

use crate::header::{Destination, DeviceId};
use crate::{profile_configuration, property_exchange};

/// The byte that marks a System Exclusive message as MIDI-CI, `0x0D` (M2-101 §5.2.1).
pub const SUB_ID_1: U7 = U7::new(0x0D).unwrap();

/// Returns `true` if these bytes begin a Property Exchange message (M2-101 Appendix E).
///
/// Only the start is read, so the first packet of a long message is enough, and so is a version
/// this crate does not know.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::message::is_property_exchange;
/// use tutti_ump::sysex7::Payload;
///
/// // Sub-ID#2 0x34 is a Get Property Data question.
/// let payload = Payload::try_from(&[0x7E, 0x7F, 0x0D, 0x34][..]).unwrap();
/// assert!(is_property_exchange(payload));
/// ```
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

/// Returns `true` if these bytes begin a Set Profile On (M2-101 Appendix E).
///
/// Only the start is read, as with [`is_property_exchange`].
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::message::is_set_profile_on;
/// use tutti_ump::sysex7::Payload;
///
/// let payload = Payload::try_from(&[0x7E, 0x00, 0x0D, 0x22][..]).unwrap();
/// assert!(is_set_profile_on(payload));
/// ```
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

/// The version of the MIDI-CI messages this crate sends, `0x02` (MIDI-CI 1.2).
///
/// Messages from devices on version 1 are still read, with the version 2 fields `None` or a
/// default. A device that changes the version it sends must give up its MUID and start a new
/// Discovery (M2-101 §5.3).
///
/// A receiver on a newer version reads only the fields of the older version it got (§5.3).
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
