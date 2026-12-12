//! What an operating system reports of a UMP Endpoint, read as the decoder reads
//! the wire.
//!
//! An OS keeps a Function Block or an Endpoint's protocol as plain numbers, and
//! a number the spec does not define is a reserved value, as it is on the wire:
//! the block's table fields stay numbers here because a typed value cannot hold
//! one outside its table.
//! The readers here build each field as the decoder builds it from a byte, so a
//! value outside a field's table is kept as [`Reserved`](crate::Reserved) as
//! read and a value in range is never reserved.

use crate::field::ci_version;
use crate::stream::{FunctionBlockInfo, UiHint};
use crate::sysex::Sysex8StreamCount;
use crate::{CiVersion, Field, Protocol};

/// The numbers an operating system holds of a Function Block: the fields of a
/// Function Block Info Notification (M2-104 §7.1.8), each as the OS keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OsFunctionBlock {
    /// Whether the block is active.
    pub active: bool,
    /// The block number.
    pub id: u8,
    /// The direction: `1` input, `2` output, `3` bidirectional.
    pub direction: u8,
    /// The UI hint, mapped by the OS edge from its own numbers: the spec has
    /// no reserved value for it.
    pub ui_hint: UiHint,
    /// The MIDI 1.0 port field: `0` not a port, `1` unrestricted, `2` restricted.
    pub midi1: u8,
    /// The first Group it spans.
    pub first_group: u8,
    /// How many Groups it spans.
    pub groups_spanned: u8,
    /// The MIDI-CI message version; `None` for none (`0`).
    pub midi_ci_version: Option<CiVersion>,
    /// The simultaneous SysEx 8 streams.
    pub max_sysex8_streams: Sysex8StreamCount,
}

/// The Function Block Info the numbers of `block` read as. A number outside its
/// field's table is the field's reserved raw, kept as the OS holds it: a
/// direction other than `1..=3`, a MIDI 1.0 port other than `0..=2`, a block
/// number above 31, a first Group above 15, a Group span outside `1..=16`, a
/// MIDI-CI version above `0x1F`. A number wider than its field on the wire (the
/// block number is 7 bits, the direction and the MIDI 1.0 port two) is still
/// the reserved raw of its field: block number 200 stays 200.
#[must_use]
pub fn read_function_block(block: OsFunctionBlock) -> FunctionBlockInfo {
    FunctionBlockInfo {
        active: block.active,
        id: Field::from_raw(block.id),
        direction: Field::from_raw(block.direction),
        ui_hint: block.ui_hint,
        midi1: Field::from_raw(block.midi1),
        first_group: Field::from_raw(block.first_group),
        groups_spanned: Field::from_raw(block.groups_spanned),
        midi_ci_version: ci_version::read(block.midi_ci_version.map_or(0, CiVersion::get)),
        max_sysex8_streams: block.max_sysex8_streams,
    }
}

/// The Protocol the number `raw` an operating system holds reads as: `1` MIDI
/// 1.0, `2` MIDI 2.0, any other value the reserved raw.
#[must_use]
pub fn read_protocol(raw: u8) -> Field<Protocol> {
    Field::from_raw(raw)
}
