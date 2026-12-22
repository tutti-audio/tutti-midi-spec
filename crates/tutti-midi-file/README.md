# tutti-midi-file

[![crates.io](https://img.shields.io/crates/v/tutti-midi-file.svg)](https://crates.io/crates/tutti-midi-file)
[![docs.rs](https://docs.rs/tutti-midi-file/badge.svg)](https://docs.rs/tutti-midi-file)
[![license](https://img.shields.io/crates/l/tutti-midi-file.svg)](#license)

Reads and writes Standard MIDI Files (`.mid`) and MIDI 2.0 Clip Files (`.midi2`). `Smf` and `Clip` each hold a whole file in memory: read one with `from_bytes`, build one with `new`, write one with `to_bytes`. A file you read and write again holds the same events, System Exclusive and meta events included. The exception is a file that breaks the format's placement rules (a track name after the first event, a System Exclusive message that never ends): reading it corrects the problem so the file can be written, and lists each correction in `Smf::read_changes`.

`no_std` with `alloc`: it takes and returns bytes, so opening the file is the caller's.

Part of [tutti-midi-spec](https://github.com/tutti-audio/tutti-midi-spec): the MIDI specification crates for Rust.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
