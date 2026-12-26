# tutti-midi-file

![license](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue)
![rust](https://img.shields.io/badge/rust-1.100%2B-orange)

Read and write MIDI files: songs saved as timed notes and settings, not as sound.

- Standard MIDI Files (`.mid`) and MIDI 2.0 Clip Files (`.midi2`).
- A file read and written again keeps its events.
- Convert a `.mid` to a `.midi2`, with a list of what has no counterpart.
- `no_std` with `alloc`; you read and write the bytes on disk yourself.

## Example

```toml
[dependencies]
tutti-midi-file = { git = "https://github.com/tutti-audio/tutti-midi-spec" }
tutti-midi1 = { git = "https://github.com/tutti-audio/tutti-midi-spec" }
```

```rust
use tutti_midi_file::{Smf, Tick};
use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
use tutti_midi_file::smf::track::Track;
use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Middle C (60) for one quarter note, at 480 ticks to the quarter note.
    let middle_c = NoteNumber::new(60).unwrap();
    let loud = U7::new(100).unwrap();
    let track = Track::new().note(Tick::new(0), Tick::new(480), MidiChannel::MIN, middle_c, loud);

    let song = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(track)))?;
    let read = Smf::from_bytes(&song.to_bytes())?;

    let note = read.tracks()[0].notes().next().unwrap();
    assert_eq!((note.note, note.end), (middle_c, Tick::new(480)));
    Ok(())
}
```

More in the documentation: `cargo doc --open -p tutti-midi-file`.

Part of [tutti-midi-spec](https://github.com/tutti-audio/tutti-midi-spec), the MIDI specification crates for Rust.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
