//! The type byte of a meta event (SMF 1.0 section 3.3), named once.

use tutti_midi_derive::WireEnum;

/// The `FF` that opens a meta event.
pub(crate) const META_STATUS: u8 = 0xFF;

/// The type byte of a meta event the model types, bar the text events
/// ([`TextKind`](crate::TextKind)): the discriminants are the bytes.
///
/// The reader dispatches on it, the writer and [`Lead`](crate::Lead) write it
/// back, and [`OtherMetaKind`](crate::OtherMetaKind) refuses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub(crate) enum MetaType {
    /// `00`: Sequence Number.
    #[wire(0x00)]
    SequenceNumber,
    /// `02`: copyright notice.
    #[wire(0x02)]
    Copyright,
    /// `03`: sequence or track name.
    #[wire(0x03)]
    TrackName,
    /// `20`: MIDI Channel Prefix.
    #[wire(0x20)]
    ChannelPrefix,
    /// `2F`: End of Track.
    #[wire(0x2F)]
    EndOfTrack,
    /// `51`: Set Tempo.
    #[wire(0x51)]
    SetTempo,
    /// `54`: SMPTE Offset.
    #[wire(0x54)]
    SmpteOffset,
    /// `58`: Time Signature.
    #[wire(0x58)]
    TimeSignature,
    /// `59`: Key Signature.
    #[wire(0x59)]
    KeySignature,
    /// `7F`: Sequencer Specific.
    #[wire(0x7F)]
    SequencerSpecific,
}

#[cfg(test)]
mod tests;
