# tutti-mpe

[![crates.io](https://img.shields.io/crates/v/tutti-mpe.svg)](https://crates.io/crates/tutti-mpe)
[![docs.rs](https://docs.rs/tutti-mpe/badge.svg)](https://docs.rs/tutti-mpe)
[![license](https://img.shields.io/crates/l/tutti-mpe.svg)](#license)

MIDI Polyphonic Expression over `tutti-midi1`: the MPE 1.1 zone layout (RP-053, MIDI Manufacturers Association M1-100), the MPE Configuration Message that declares a zone (RPN 6), and the Pitch Bend Sensitivities of a zone's manager and member channels (the type is `tutti-midi1`'s `PitchBendSensitivity`). The MIDI-CI MPE Profile (M2-120), its zones and its channel counts, is `tutti-midi-ci-profiles`'.

It builds on [`tutti-midi1`](https://docs.rs/tutti-midi1) and [`tutti-units`](https://docs.rs/tutti-units). `no_std` with `alloc`.

## Features

- `serde`: `Serialize` and `Deserialize` on the values a project saves, each checked as it is read back.

Part of [tutti-midi-spec](https://github.com/tutti-audio/tutti-midi-spec): the MIDI specification crates for Rust.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
