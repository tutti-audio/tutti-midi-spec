//! Downloadable Sounds control: Universal Non-Real Time System Exclusive sub-ID#1 `0A`, the four
//! messages that switch a device's DLS engine and its DLS voice allocation (MIDI.org, MIDI 1.0
//! Universal System Exclusive Messages, Non-Real Time table: `0A 01` Turn DLS On, `02` Turn DLS
//! Off, `03` Turn DLS Voice Allocation Off, `04` Turn DLS Voice Allocation On).
//!
//! Each is `F0 7E <device ID> 0A <sub-ID#2> F7`: the table assigns the four sub-IDs and lists no
//! data bytes, so a message with bytes after its sub-ID#2 is
//! [`UniversalRead::Malformed`](crate::UniversalRead::Malformed). The DLS specifications that
//! define what a device does on receipt are not reachable in a public text, so the crate keeps
//! to what the table states.
//! [`read()`](fn@crate::read) turns one into [`Universal::Dls`](crate::Universal::Dls).

use tutti_midi_derive::WireEnum;

use crate::grammar::{Parsed, family};
use crate::read::Res;
use crate::universal::write::UniversalPayload;
use tutti_midi1::U7;
use winnow::Parser;

/// A DLS control message (Universal Non-Real Time `0A`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum DlsControl {
    /// `0A 01`: Turn DLS On.
    #[wire(0x01)]
    On,
    /// `0A 02`: Turn DLS Off.
    #[wire(0x02)]
    Off,
    /// `0A 03`: Turn DLS Voice Allocation Off.
    #[wire(0x03)]
    VoiceAllocationOff,
    /// `0A 04`: Turn DLS Voice Allocation On.
    #[wire(0x04)]
    VoiceAllocationOn,
}

/// `0A` and its sub-ID#2.
pub(crate) fn parse(input: &mut &[u8]) -> Res<Parsed<DlsControl>> {
    family(0x0A, |_, sub| {
        Ok(DlsControl::new(sub).map(Parsed::unchecked))
    })
    .parse_next(input)
}

impl UniversalPayload {
    /// `0A <sub-ID#2>`.
    pub(crate) fn put_dls(&mut self, message: DlsControl) {
        self.put_all([0x0A]);
        self.put_u7(U7::masked(message.get()));
    }
}
