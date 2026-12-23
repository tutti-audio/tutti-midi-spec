# tutti-midi-file

[![crates.io](https://img.shields.io/crates/v/tutti-midi-file.svg)](https://crates.io/crates/tutti-midi-file)
[![docs.rs](https://docs.rs/tutti-midi-file/badge.svg)](https://docs.rs/tutti-midi-file)
[![license](https://img.shields.io/crates/l/tutti-midi-file.svg)](#license)

Reads and writes Standard MIDI Files (`.mid`) and MIDI 2.0 Clip Files (`.midi2`). `Smf` and `Clip` each hold a whole file in memory: read one with `from_bytes`, build one with `new`, write one with `to_bytes`. A file you read and write again holds the same events, System Exclusive and meta events included. The exception is a file that breaks the format's placement rules (a track name after the first event, a System Exclusive message that never ends): reading it corrects the problem so the file can be written, and lists each correction in `Smf::read_changes`.

`no_std` with `alloc`: it takes and returns bytes, so opening the file is the caller's.

## Example

Read a file, walk its notes, change nothing and write it back. The bytes
here are built in memory so the example runs anywhere; a program gets them
from `std::fs::read` and stores the result with `std::fs::write`.

```rust
use tutti_midi_file::{MidiFile, Tick};
use tutti_midi_file::Smf;
use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
use tutti_midi_file::smf::track::Track;
use tutti_midi1::{MidiChannel, U7};
use tutti_midi1::channel_voice::NoteNumber;

// A one-track file with a middle C that lasts three quarter notes.
let track = Track::new().note(
    Tick::new(0),
    Tick::new(1_440),
    MidiChannel::MIN,
    NoteNumber::new(60).unwrap(),
    U7::new(100).unwrap(),
);
let original = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(track)))?;
let bytes = original.to_bytes();

// Read it. `MidiFile` looks at the first bytes to tell the two kinds apart.
let MidiFile::Smf(file) = MidiFile::from_bytes(&bytes)? else {
    panic!("these bytes are a Standard MIDI File");
};

// Walk the notes of every track.
let mut count = 0;
for track in file.tracks() {
    for note in track.notes() {
        assert_eq!((note.start, note.end), (Tick::new(0), Tick::new(1_440)));
        count += 1;
    }
}
assert_eq!(count, 1);

// Write it back: the file read again is equal to the one written.
assert_eq!(Smf::from_bytes(&file.to_bytes())?, file);
# Ok::<(), Box<dyn std::error::Error>>(())
```

Part of [tutti-midi-spec](https://github.com/tutti-audio/tutti-midi-spec): the MIDI specification crates for Rust.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
