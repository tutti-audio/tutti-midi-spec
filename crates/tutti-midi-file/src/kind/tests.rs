use super::*;
use crate::{ClipFile, ClipHeader, ClipSequence, MidiFile, StandardMidiFile};
use tutti_ump::utility;

fn empty_clip() -> ClipFile {
    ClipFile::new(
        utility::TicksPerQuarterNote::new(96).unwrap(),
        ClipHeader::new(),
        ClipSequence::new(),
    )
    .unwrap()
}

#[test]
fn detect_tells_the_two_midi_formats_apart() {
    let clip = empty_clip().to_bytes();
    assert_eq!(
        MidiFileKind::from_bytes(&clip),
        Some(MidiFileKind::ClipFile)
    );

    let smf = StandardMidiFile::new(
        crate::SmfDivision::per_quarter(480),
        crate::Layout::Format0(crate::LeadTrack::new(crate::Track::default())),
    )
    .unwrap()
    .to_bytes();
    assert_eq!(
        MidiFileKind::from_bytes(&smf),
        Some(MidiFileKind::StandardMidiFile)
    );

    assert_eq!(MidiFileKind::from_bytes(b"not midi at all"), None);
    // Too short to carry either magic — not a format, not a panic.
    assert_eq!(MidiFileKind::from_bytes(b"SMF2"), None);
    assert_eq!(MidiFileKind::from_bytes(b""), None);
}

/// `from_bytes` answers from the file's magic, never from a name: a clip
/// file stored under an SMF extension is a clip file, and bytes of neither
/// kind answer `None`.
#[test]
fn from_bytes_reads_the_magic_not_the_extension() {
    let clip = empty_clip().to_bytes();
    assert_eq!(
        MidiFileKind::from_bytes(&clip),
        Some(MidiFileKind::ClipFile)
    );
    assert_eq!(
        MidiFile::from_bytes(&clip).unwrap(),
        MidiFile::Clip(empty_clip())
    );
    assert_eq!(MidiFileKind::from_bytes(b"just some bytes"), None);
    assert_eq!(
        MidiFile::from_bytes(&clip).unwrap().kind(),
        MidiFileKind::ClipFile
    );
}

/// M2-116 section 4.1: Clip Files use the file extension `.midi2`; the
/// Standard MIDI File's are `.mid` and `.midi`.
/// Spec: m2-116/4.1#1
#[test]
fn the_extensions_include_the_ones_the_specifications_name() {
    assert_eq!(MidiFile::EXTENSIONS, ["mid", "midi", "midi2"]);
}
