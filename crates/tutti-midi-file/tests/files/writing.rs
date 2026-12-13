//! Writing a file: the bytes are the whole file, in one piece; an opened file
//! and a reader are the app's own.

use tutti_midi_file::MidiFile;
use tutti_midi_file::Smf;
use tutti_midi_file::smf::header::Division;

use crate::common::{encoded, read_bytes, track};

fn file(tpq: u16) -> Smf {
    crate::common::format0(Division::per_quarter_note(tpq), track(vec![])).unwrap()
}

/// The bytes of a file read to the file, whichever type reads them.
#[test]
fn the_bytes_of_a_file_read_back_as_the_file() {
    let f = file(480);
    let bytes = encoded(&f);
    assert_eq!(&bytes[..4], b"MThd");
    assert_eq!(read_bytes(bytes.clone()).unwrap(), f);
    assert_eq!(
        MidiFile::from_bytes(&bytes).unwrap(),
        MidiFile::Smf(f.clone())
    );
    assert_eq!(MidiFile::from(f.clone()).to_bytes(), bytes);
}
