//! Builders for MIDI tests: one library call puts a `tutti_midi1::channel_voice::Message` or
//! `tutti_ump::midi2::ChannelVoice` constructor at an address with `Message::midi1` or
//! `Message::midi2` and returns the [`Ump`]. A builder takes a note as a bare `u8` where a test
//! writes a literal, and panics on a number the field type refuses.

use std::time::Duration;
use tutti_midi1::{device_inquiry::IdentityReply, device_inquiry::SoftwareRevisionLevel};
use tutti_ump::midi2;
use tutti_ump::sysex7;

use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::{U7, U14};
use tutti_ump::midi2::Velocity;
use tutti_ump::{Address, Message, Ump};

/// A Device Identity whose manufacturer is the one-byte id `0x41` (the example in the MIDI 1.0
/// specification's Identity Reply, page 40), with family `01 02`, model `03 04` and revision
/// `05 06 07 08`.
pub fn device_identity_one_byte_manufacturer() -> IdentityReply {
    const MANUFACTURER: ManufacturerId = match ManufacturerId::new([0x41, 0, 0]) {
        Some(id) => id,
        None => panic!("0x41 is a one-byte manufacturer id"),
    };
    IdentityReply {
        manufacturer: MANUFACTURER,
        family_code: U14::from_msb_lsb(U7::masked(2), U7::masked(1)),
        family_member_code: U14::from_msb_lsb(U7::masked(4), U7::masked(3)),
        software_revision_level: SoftwareRevisionLevel::from([5, 6, 7, 8].map(U7::masked)),
    }
}

/// Shorthand for `Duration::from_millis(n)`.
pub fn millis(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// A MIDI 2.0 Note On with no attribute.
///
/// # Panics
///
/// When `n` is above 127.
pub fn note_on(address: impl Into<Address>, n: u8, velocity: u16) -> Ump {
    Message::midi2(
        address,
        midi2::ChannelVoice::note_on(NoteNumber::new(n).unwrap(), Velocity::new(velocity)),
    )
    .into()
}

/// A MIDI 2.0 Note Off with no attribute.
///
/// # Panics
///
/// When `n` is above 127.
pub fn note_off(address: impl Into<Address>, n: u8, velocity: u16) -> Ump {
    Message::midi2(
        address,
        midi2::ChannelVoice::note_off(NoteNumber::new(n).unwrap(), Velocity::new(velocity)),
    )
    .into()
}

/// `bytes` as a SysEx7 payload, for a test that decodes a message it wrote by hand.
///
/// # Panics
///
/// When a byte is 128 or more.
pub fn payload(bytes: &[u8]) -> sysex7::Payload<'_> {
    sysex7::Payload::try_from(bytes).expect("a test payload is seven-bit")
}
