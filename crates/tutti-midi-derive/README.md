# tutti-midi-derive

[![crates.io](https://img.shields.io/crates/v/tutti-midi-derive.svg)](https://crates.io/crates/tutti-midi-derive)
[![docs.rs](https://docs.rs/tutti-midi-derive/badge.svg)](https://docs.rs/tutti-midi-derive)
[![license](https://img.shields.io/crates/l/tutti-midi-derive.svg)](#license)

Derive macros for the MIDI crates: wire-byte and text enums, and checked text.

It is an implementation detail of the spec crates that use it (`tutti-universal-sysex`, `-ci`, `-profiles`, `-pe-resources`, `-network` and `-file`): the code it writes names `tutti-units`, so depend on the crates and not on this one.

Part of [tutti-midi-spec](https://github.com/tutti-audio/tutti-midi-spec): the MIDI specification crates for Rust.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
