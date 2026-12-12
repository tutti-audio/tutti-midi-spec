# tutti-ump

[![CI](https://github.com/tutti-audio/tutti-ump/actions/workflows/ci.yml/badge.svg)](https://github.com/tutti-audio/tutti-ump/actions/workflows/ci.yml)
[![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![rust 1.100+](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](rust-toolchain.toml)

MIDI 2.0's Universal MIDI Packet as Rust values.

## Crates

| Crate | What it is |
|---|---|
| [`tutti-ump`](crates/tutti-ump) | The Universal MIDI Packet: `Ump`, `Message` and the typed fields (groups, channels, controllers), the codec for MIDI 1.0 and MIDI 2.0 messages, a MIDI 1.0 byte-stream parser, and SysEx, Flex Data and Mixed Data Set assemblers. `no_std`. |
| [`tutti-ump-derive`](crates/tutti-ump-derive) | `#[derive(RawEnum)]`, re-exported by `tutti-ump`: a fieldless enum whose variants are values of a range-checked type. |

## Fuzzing

`crates/tutti-ump/fuzz` holds a `cargo fuzz` target for the decoder. It is outside the workspace:
run `rustup run nightly cargo fuzz run decode` from `crates/tutti-ump`.

## Minimum Rust version

Rust 1.100, the toolchain `rust-toolchain.toml` pins. Raising it is a minor release.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in
these crates by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
