# tutti-midi-spec

[![CI](https://github.com/tutti-audio/tutti-midi-spec/actions/workflows/ci.yml/badge.svg)](https://github.com/tutti-audio/tutti-midi-spec/actions/workflows/ci.yml)
[![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![rust 1.100+](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](Cargo.toml)

The MIDI specifications as Rust crates. Each crate holds one specification family and only what that specification defines: the packet, the messages, the codecs and the state machines the documents describe. Policy (what an application does with a message) and input and output (ports, sockets, devices) are in [tutti-midi](https://github.com/tutti-audio/tutti-midi), which is built on these crates. None of these crates opens a MIDI port, a socket or a clock: they take bytes and the time and say what to send.

This repository was `tutti-ump`; every crate keeps its crates.io name.

## Scope

This repository holds the MIDI specifications as pure types and state machines: the packet, the messages, the codecs and the machines the documents define. It does no input or output: no port, socket, device or thread, and no wait. A machine takes the bytes and the time it is given and says what to send.

What an application does with a message, and the transports that carry it, are in [tutti-midi](https://github.com/tutti-audio/tutti-midi). The bindings to each operating system's MIDI API are in [tutti-midi-platform](https://github.com/tutti-audio/tutti-midi-platform).

These crates depend only on [tutti-units](https://github.com/tutti-audio/tutti-units) (and its `tutti-music` and `tutti-tempo`); tutti-midi-platform and tutti-midi are built on them.

## Crates

A crate's level is one above the highest crate of this repository it depends on, and 0 if it depends on none. Every normal, build and optional dependency counts, whether or not the feature that turns it on is on; a dev-dependency does not. Dependencies go one way: a crate depends only on crates at a lower level, never on one beside it or above it. CI runs `ci/check-layers.sh`, which fails on a dependency that does not point to a lower level and on a row of the table that is not at its crate's level.

| Level | Crate | Specification | What it is |
|---|---|---|---|
| 0 | [`tutti-midi-set`](crates/tutti-midi-set) | none | `Set`, a bit set over the members of one small numbered MIDI range (channels, groups, notes, Function Blocks, Stream IDs), and the `Slot` trait. No MIDI specification defines it; it is the container the other crates share. |
| 0 | [`tutti-midi-derive`](crates/tutti-midi-derive) | none | Derive macros the other crates use; depend on them, not on this. |
| 1 | [`tutti-midi1`](crates/tutti-midi1) | MIDI 1.0 Detailed Specification | The MIDI 1.0 values: the 7-, 14- and 21-bit data values, the channel, Channel Voice, Channel Mode and System messages, System Exclusive framing, the Device Inquiry Identity Reply, the byte-stream parser and, behind the `receiver` feature, a receiver of the channel notes. No UMP. `no_std`. |
| 2 | [`tutti-ump`](crates/tutti-ump) | M2-104 (UMP and MIDI 2.0 Protocol, Stream and Function Block messages included), M2-115 (Bit Scaling and Resolution), MIDI 1.0 framing | The Universal MIDI Packet as Rust values: groups, channels, messages, SysEx and text assemblers, MIDI 1.0 byte parsing and Default Translation. `no_std`. |
| 3 | [`tutti-universal-sysex`](crates/tutti-universal-sysex) | MIDI 1.0 Universal System Exclusive: M1, RP-002 (Show Control), RP-004 (Time Code cueing), RP-013 (Machine Control), MIDI Tuning, and the other CA and RP documents its conformance list names | Identity, General MIDI System On, MIDI Time Code, Machine Control, Tuning, Show Control, Sample Dump, File Dump and Notation. |
| 3 | [`tutti-mpe`](crates/tutti-mpe) | M1-100 (MIDI Polyphonic Expression) | The Zones, the Configuration Message and the Pitch Bend Sensitivities. |
| 3 | [`tutti-midi-ci`](crates/tutti-midi-ci) | M2-101, M2-102, M2-103 (MIDI-CI) | The message codec and the state machines of both ends of Discovery, Profile Configuration, Process Inquiry and Property Exchange. `no_std`. |
| 3 | [`tutti-network-midi`](crates/tutti-network-midi) | M2-124 (Network MIDI 2.0) | The wire format and the Client and Host session machines, sans-IO. `no_std`. |
| 4 | [`tutti-general-midi`](crates/tutti-general-midi) | General MIDI: RP-003 (Level 1), RP-024 (General MIDI 2), RP-036, RP-037, RP-045 | A General MIDI receiver's initial status, the laws of its controllers and, behind `receiver`, a General MIDI 2 receiver. `no_std`. |
| 4 | [`tutti-midi-ci-pe`](crates/tutti-midi-ci-pe) | M2-105 to M2-109, M2-111, M2-112 and M2-117 (Property Exchange Resources) | The standard Property Exchange Resources, typed, with a checked initiator and a responder over `tutti-midi-ci`. `no_std`. |
| 4 | [`tutti-midi-file`](crates/tutti-midi-file) | Standard MIDI Files, M2-116 (MIDI Clip File) | Reads and writes Standard MIDI Files and MIDI 2.0 Clip Files. `no_std`. |
| 5 | [`tutti-midi-ci-profiles`](crates/tutti-midi-ci-profiles) | M2-113, M2-118 to M2-123 and M2-125 (Profile specifications) | The individual MIDI-CI Profiles: Default Control Change Mapping, GM2, Drawbar Organ, Rotary Speaker, Default Drum Note Map, Orchestral Articulation and MPE. `no_std`. |

`tutti-midi-testing` (in `testing/`) holds the test helpers the crates share and is not published.

Every crate builds for `thumbv7em-none-eabihf`, a target with no 64-bit atomics and no std, with its features and without them. CI checks it.

## Conformance

The specifications are the oracle. `conformance/<crate>.txt` lists the clauses each crate answers for, each one `covered` by a tagged test, `missing`, `unverified` (tested, with its citation not yet checked), `informative` (no requirement), `instrument` (only what the sound or the product does) or not applicable, the last three with a citation. A test claims a clause with a `/// Spec: id` line. `cargo xtask check-conformance` holds the lists and the tags to each other, prints the counts, and runs in CI; the `missing` rows are the work list.

## Dependencies

The crates are built on [tutti-units](https://github.com/tutti-audio/tutti-units) (`tutti-units`, `tutti-music` and `tutti-tempo`), a git dependency pinned by revision until it is on crates.io. crates.io refuses a crate with a git dependency, so these crates are published after it (release-plz publishes in dependency order).

## Minimum Rust version

Rust 1.100, the toolchain `rust-toolchain.toml` pins. Raising it is a minor release.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in
these crates by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
