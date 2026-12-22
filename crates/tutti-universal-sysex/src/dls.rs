//! Downloadable Sounds control (no section of this repository's specifications; see the table cited below): Universal Non-Real Time System Exclusive sub-ID#1 `0A`, the four
//! messages that switch a device's DLS engine and its DLS voice allocation (MIDI.org, MIDI 1.0
//! Universal System Exclusive Messages, Non-Real Time table: `0A 01` Turn DLS On, `02` Turn DLS
//! Off, `03` Turn DLS Voice Allocation Off, `04` Turn DLS Voice Allocation On).
//!
//! Each is `F0 7E <device ID> 0A <sub-ID#2> F7`: the table assigns the four sub-IDs and lists no
//! data bytes, so a message with bytes after its sub-ID#2 is
//! [`Read::Malformed`](crate::universal::Read::Malformed). This crate only defines the message
//! values; what a device does on receiving them is described in the Downloadable Sounds
//! specifications, which are not public.
//! [`read()`](fn@crate::read) turns one into [`Dls`](crate::universal::NonRealTime::Dls).

use crate::universal;
use tutti_midi_derive::WireEnum;

use crate::grammar::{Parsed, family};
use crate::read::ReadResult;
use tutti_midi1::U7;
use winnow::Parser;

/// A DLS control message (Universal Non-Real Time `0A`).
///
/// Specification: MIDI.org, MIDI 1.0 Universal System Exclusive Messages, Non-Real Time sub-ID#1 `0A` (a table this specification set does not include).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum Message {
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
pub(crate) fn parse(input: &mut &[u8]) -> ReadResult<Parsed<Message>> {
    family(0x0A, |_, sub| Ok(Message::new(sub).map(Parsed::unchecked))).parse_next(input)
}

impl universal::Payload {
    /// `0A <sub-ID#2>`.
    pub(crate) fn put_dls(&mut self, message: Message) {
        self.put_all([0x0A]);
        self.put_u7(U7::masked(message.get()));
    }
}
