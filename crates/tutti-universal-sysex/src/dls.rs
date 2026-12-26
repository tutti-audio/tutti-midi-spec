//! Downloadable Sounds control: four messages that switch a synthesizer's DLS engine on and off.
//!
//! DLS (Downloadable Sounds) is a format for instrument sounds that a device can load. These are
//! MIDI System Exclusive (SysEx, MIDI's container for longer data), Universal Non-Real Time with
//! sub-ID#1 `0A`, from MIDI.org's "MIDI 1.0 Universal System Exclusive Messages" table:
//! `0A 01` Turn DLS On, `02` Turn DLS Off, `03` Turn DLS Voice Allocation Off and `04` Turn DLS
//! Voice Allocation On (voice allocation shares out the notes the device can sound at once). No
//! section of this crate's other specifications covers them.
//!
//! Each is `F0 7E <device ID> 0A <sub-ID#2> F7`. The table lists no data bytes, so a message
//! with bytes after sub-ID#2 is [`Read::Malformed`](crate::universal::Read::Malformed).
//!
//! What a device does on receiving one is described in the Downloadable Sounds specifications,
//! which are not public. [`read()`](fn@crate::read) gives it as
//! [`Dls`](crate::universal::NonRealTime::Dls).

use crate::universal;
use tutti_midi_derive::WireEnum;

use crate::grammar::Parsed;
use crate::read::{ReadResult, u7};
use tutti_midi1::U7;

/// A DLS control message (Universal Non-Real Time `0A`).
///
/// Specification: MIDI.org, MIDI 1.0 Universal System Exclusive Messages, Non-Real Time sub-ID#1
/// `0A` (a table this specification set does not include).
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::dls;
/// use tutti_universal_sysex::universal::NonRealTime;
/// use tutti_universal_sysex::{Addressed, Recipient, Universal};
///
/// let message = dls::Message::On;
/// let addressed = Addressed {
///     device_id: Recipient::AllCall,
///     message: Universal::NonRealTime(NonRealTime::Dls(message)),
/// };
/// let bytes: Vec<u8> = addressed.payload().as_slice().iter().map(|b| b.get()).collect();
/// // Non-Real Time, all devices, `0A 01`.
/// assert_eq!(bytes, [0x7E, 0x7F, 0x0A, 0x01]);
/// ```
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

/// After `0A`: its sub-ID#2.
pub(crate) fn parse(input: &mut &[u8]) -> ReadResult<Option<Parsed<Message>>> {
    Ok(Message::new(u7(input)?.get()).map(Parsed::unchecked))
}

impl universal::Payload {
    /// `0A <sub-ID#2>`.
    pub(crate) fn put_dls(&mut self, message: Message) {
        self.put_all([0x0A]);
        self.put_u7(U7::masked(message.get()));
    }
}
