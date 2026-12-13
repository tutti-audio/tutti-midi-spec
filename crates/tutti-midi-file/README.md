# tutti-midi-file

[![crates.io](https://img.shields.io/crates/v/tutti-midi-file.svg)](https://crates.io/crates/tutti-midi-file)
[![docs.rs](https://docs.rs/tutti-midi-file/badge.svg)](https://docs.rs/tutti-midi-file)
[![license](https://img.shields.io/crates/l/tutti-midi-file.svg)](#license)

This crate reads and writes MIDI files: Standard MIDI Files (.mid) and MIDI 2.0 Clip Files (.midi2).

Each kind of file is its own type, read from bytes (`from_bytes`) and written as bytes (`to_bytes`), and written back without losing data, including SysEx and meta events, but for the repairs a read makes to a misplaced opening meta or an open SysEx message (each is counted and named in `StandardMidiFile::repairs`).

Part of [tutti-midi-spec](https://github.com/tutti-audio/tutti-midi-spec): the MIDI specification crates for Rust.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
