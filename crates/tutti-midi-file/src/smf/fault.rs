//! What a read of an SMF refused: [`SmfParseError`], the bytes that are not
//! well formed or end too soon.

/// Why Standard MIDI File bytes are not a well-formed file. A file that is cut
/// off is refused with one of the cut-off variants and never read as a
/// shorter file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum SmfParseError {
    /// A variable-length quantity of more than four bytes, or one that does not end.
    #[error("a variable-length quantity is longer than four bytes or never ends")]
    VariableLengthQuantity,
    /// The division is zero ticks per quarter note.
    #[error("the division declares zero ticks per quarter note")]
    ZeroTicksPerBeat,
    /// An SMPTE division whose frame rate is none of the four (-24, -25, -29
    /// and -30).
    #[error("the SMPTE division names a frame rate that is none of -24, -25, -29 and -30")]
    InvalidFrameRate,
    /// An SMPTE division of zero ticks per frame. The specification is silent
    /// on it; this crate refuses it because a tick of no frame has no time.
    #[error("the SMPTE division declares zero ticks per frame")]
    ZeroTicksPerFrame,
    /// The file does not begin with the header chunk.
    #[error("the file does not begin with a header chunk")]
    MissingHeader,
    /// The header chunk is shorter than its six bytes.
    #[error("the header chunk is shorter than six bytes")]
    ShortHeader,
    /// A second header chunk after the first.
    #[error("the file holds a second header chunk")]
    SecondHeader,
    /// A channel message whose data bytes are missing or have their top bit set.
    #[error("a channel message has a missing data byte or one with its top bit set")]
    ChannelData,
    /// A data byte where a running status is not active.
    #[error("a data byte comes where no running status is active")]
    NoRunningStatus,
    /// A system common or real-time status in a file.
    #[error("a system common or real-time status byte is in a file, which holds none")]
    SystemStatus,
    /// An End of Track that is not the last event of its track.
    #[error("an End of Track is not the last event of its track")]
    EndOfTrackNotLast,
    /// More track chunks than the header declares.
    #[error("the file holds more track chunks than the header declares")]
    ExtraTracks,
    /// A format 0 file with other than one track.
    #[error("a format 0 file does not have exactly one track")]
    FormatZeroTracks,
    /// A chunk's type and length are short of eight bytes, or its body runs
    /// past the end of the file.
    #[error("a chunk runs past the end of the file")]
    ChunkCutOff,
    /// The header declares more track chunks than the file holds.
    #[error("the file holds fewer track chunks than the header declares")]
    TracksCutOff,
    /// An event ends past the end of its track chunk.
    #[error("an event is cut off by the end of its chunk")]
    EventCutOff,
}
