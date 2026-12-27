# Working on tutti-midi-spec

## Scope

This repository holds the MIDI specifications as types and state machines: the packet, the messages, the codecs and the machines the documents define, and only what they define.

It does no input or output: no port, socket, device or thread, and no wait. A machine takes the bytes and the time it is given and says what to send.

What an application does with a message, and the transports that carry it, are in [tutti-midi](https://github.com/tutti-audio/tutti-midi). The bindings to each operating system's MIDI API are in [tutti-midi-platform](https://github.com/tutti-audio/tutti-midi-platform). Both are built on these crates.

This repository was `tutti-ump`; every crate keeps its crates.io name.

## Levels

A crate's level is one above the highest crate of this repository it depends on, and 0 if it depends on none. Every normal, build and optional dependency counts, whether or not the feature that turns it on is on; a dev-dependency does not.

Dependencies go one way: a crate depends only on crates at a lower level, never on one beside it or above it. CI runs `ci/check-layers.sh`, which fails on a dependency that does not point to a lower level and on a row of the table that is not at its crate's level. `ci/check-layers-test.sh` is its test.

| Level | Crate | Specification | What it is |
|---|---|---|---|
| 0 | [`tutti-midi-set`](crates/tutti-midi-set) | none | `Set`, a bit set over the members of one small numbered MIDI range (channels, groups, notes, Function Blocks, Stream IDs), and the `Slot` trait. No MIDI specification defines it; it is the container the other crates share. |
| 0 | [`tutti-midi-derive`](crates/tutti-midi-derive) | none | Derive macros the other crates use; depend on them, not on this. |
| 1 | [`tutti-midi1`](crates/tutti-midi1) | MIDI 1.0 Detailed Specification | The MIDI 1.0 values: the 7-, 14- and 21-bit data values, the channel, Channel Voice, Channel Mode and System messages, System Exclusive framing, the Device Inquiry Identity Reply, the byte-stream parser and, behind the `receiver` feature, a receiver of the channel notes. No UMP. `no_std`. |
| 2 | [`tutti-ump`](crates/tutti-ump) | M2-104 (UMP and MIDI 2.0 Protocol, Stream and Function Block messages included), M2-115 (Bit Scaling and Resolution), MIDI 1.0 framing | The Universal MIDI Packet as Rust values: groups, channels, messages, SysEx and text assemblers, MIDI 1.0 byte parsing and Default Translation. `no_std`. |
| 3 | [`tutti-midi-receiver`](crates/tutti-midi-receiver) | M2-104 section 7.4, the MIDI 1.0 rules for notes, pedals and modes, RP-015, RP-018 | What a receiver of Channel Voice messages keeps: the notes, each channel's controllers and settings, and the per-note controllers. `no_std`. |
| 4 | [`tutti-universal-sysex`](crates/tutti-universal-sysex) | MIDI 1.0 Universal System Exclusive: M1, RP-002 (Show Control), RP-004 (Time Code cueing), RP-013 (Machine Control), MIDI Tuning, and the other CA and RP documents its conformance list names | Identity, General MIDI System On, MIDI Time Code, Machine Control, Tuning, Show Control, Sample Dump, File Dump and Notation. |
| 4 | [`tutti-mpe`](crates/tutti-mpe) | M1-100 (MIDI Polyphonic Expression) | The Zones, the Configuration Message and the Pitch Bend Sensitivities. |
| 3 | [`tutti-network-midi`](crates/tutti-network-midi) | M2-124 (Network MIDI 2.0) | The wire format and the Client and Host session machines. `no_std`. |
| 4 | [`tutti-midi-ci`](crates/tutti-midi-ci) | M2-101, M2-102, M2-103 (MIDI-CI) | The message codec and the state machines of both ends of Discovery, Profile Configuration, Process Inquiry and Property Exchange and, behind the `receiver` feature, the answer to a MIDI Message Report. `no_std`. |
| 5 | [`tutti-midi-ci-pe`](crates/tutti-midi-ci-pe) | M2-105 to M2-109, M2-111, M2-112 and M2-117 (Property Exchange Resources) | The standard Property Exchange Resources, typed, with a checked initiator and a responder over `tutti-midi-ci`. `no_std`. |
| 5 | [`tutti-general-midi`](crates/tutti-general-midi) | General MIDI: RP-003 (Level 1), RP-024 (General MIDI 2), RP-036, RP-037, RP-045 | A General MIDI receiver's initial status, how its controllers act and, behind `receiver`, a General MIDI 2 receiver. `no_std`. |
| 5 | [`tutti-machine-control`](crates/tutti-machine-control) | RP-013 (MIDI Machine Control) | The Controlled Device: it takes the commands, keeps the information fields and answers. `no_std`. |
| 5 | [`tutti-show-control`](crates/tutti-show-control) | RP-002 (MIDI Show Control) | The controlled device: it keeps cue lists and works out what each command asks. `no_std`. |
| 5 | [`tutti-midi-file`](crates/tutti-midi-file) | Standard MIDI Files, M2-116 (MIDI Clip File) | Reads and writes Standard MIDI Files and MIDI 2.0 Clip Files. `no_std`. |
| 6 | [`tutti-midi-ci-profiles`](crates/tutti-midi-ci-profiles) | M2-113, M2-118 to M2-123 and M2-125 (Profile specifications) | The individual MIDI-CI Profiles: Default Control Change Mapping, GM2, Drawbar Organ, Rotary Speaker, Default Drum Note Map, Orchestral Articulation and MPE. `no_std`. |
| 6 | [`tutti-smf-player`](crates/tutti-smf-player) | Standard MIDI Files, RP-033 (General MIDI Lite), SP-MIDI (RP-034, RP-035) | Plays a Standard MIDI File to a MIDI output by the clock, without I/O. `no_std`. |

`tutti-midi-testing` (in `testing/`) holds the test helpers the crates share and is not published.

## Targets

Every crate builds for `thumbv7em-none-eabihf`, a target with no 64-bit atomics and no std, with its features and without them. CI checks it.

## Conformance

The specifications are the oracle. `conformance/<crate>.txt` lists the clauses each crate answers for, each one `covered` by a tagged test, `missing`, `unverified` (tested, with its citation not yet checked), `informative` (no requirement), `instrument` (only what the sound or the product does) or not applicable, the last three with a citation. Not applicable is `na-deprecated`, `na-forbidden-for-side` or `na-other-side` where the specification rules a clause out, `na-app` where only the application can meet it, and `na-adapter` where only the transport adapter, outside this repository, can. A clause that code here could meet is `missing`, whether or not anything uses it yet. A test claims a clause with a `/// Spec: id` line. `cargo xtask check-conformance` holds the lists and the tags to each other, prints the counts, and runs in CI. It fails while a row is `missing`: a clause gets its code and its test in the same change that lists it.

## Fuzzing

`fuzz/` holds the `cargo fuzz` targets, in their own workspace; run one from the repository root with `rustup run nightly cargo fuzz run <target>`:

- `decode`: any 16 bytes decode without a panic, and what decodes survives an encode and a second decode.
- `sysex7_assembler`, `sysex8_assembler`, `mixed_data_assembler`, `flex_text_assembler`, `stream_text_assembler`: arbitrary packets through the assembler over a small buffer never panic, what it completes fits its bound, and `losses` never decreases.
- `midi1_parser`: arbitrary bytes through `tutti_midi1::data_format::Parser` never panic, and every message it yields reads back from its packet unchanged.
- `packets`: arbitrary words are cut into the packets their message types give, in order, with no panic, and what is left is the words of a truncated packet.
- `smf_from_bytes`, `gm_lite_file_from_bytes`, `clip_file_from_bytes`, `midi_file_from_bytes`: any bytes read without a panic, and a file that reads writes bytes that read back as the same file.
- `midi_ci_message_decode`, `universal_sysex_read`: any 7-bit payload reads without a panic, and a message that reads writes a payload that reads back as it.
- `pe_header_data`, `pe_mcoded7_decode`, `pe_property_data_decode`: the Property Exchange codecs do not panic, and what they decode encodes back to the same. A decoded body stays within its limit.
- `pe_chunk_reassembly`: chunks from any bytes never panic the reassembler or grow its buffer past its limits.
- `network_midi_client_on_udp_packet`, `network_midi_host_on_udp_packet`: any UDP packets given to a session never panic it.

## READMEs

Each crate's README example is tested by a `ReadmeDoctests` item in its `lib.rs`. This README's example is the one of [`tutti-midi1`](crates/tutti-midi1), so change the two together.

A `git` dependency in a README carries the `rev` the crate is built with where its types cross into another repository. `cargo xtask check-revisions` compares every `rev` in a tracked `*.md` file with `Cargo.lock`.

## Dependencies

The crates are built on [tutti-units](https://github.com/tutti-audio/tutti-units) (`tutti-units`, `tutti-music` and `tutti-tempo`), a git dependency pinned by revision until it is on crates.io. crates.io refuses a crate with a git dependency, so these crates are published after it (release-plz publishes in dependency order).

## Minimum Rust version

Rust 1.100, the toolchain `rust-toolchain.toml` pins. Raising it is a minor release.
