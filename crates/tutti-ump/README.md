# tutti-ump

[![crates.io](https://img.shields.io/crates/v/tutti-ump.svg)](https://crates.io/crates/tutti-ump)
[![docs.rs](https://docs.rs/tutti-ump/badge.svg)](https://docs.rs/tutti-ump)
[![license](https://img.shields.io/crates/l/tutti-ump.svg)](#license)
[![CI](https://github.com/tutti-audio/tutti-midi-spec/actions/workflows/ci.yml/badge.svg)](https://github.com/tutti-audio/tutti-midi-spec/actions/workflows/ci.yml)

This crate stores and reads MIDI 2.0's Universal MIDI Packet, the 32-bit-word format that carries both MIDI 1.0 and MIDI 2.0 messages.

It has typed values for groups, channels and controller numbers, decodes and encodes messages, handles SysEx, and translates between MIDI 1.0 and MIDI 2.0 messages by M2-104 Appendix D's Default Translation (the stateless conversions, the stateful `translation::Translator` for RPN/NRPN, Bank Select and High Resolution Velocity sequences, and `Message::to_midi1` for the way back). It is `no_std` (it needs `alloc`) and does no I/O. The MIDI 1.0 values and messages it carries are [tutti-midi1](https://crates.io/crates/tutti-midi1)'s, which it re-exports at its root as `tutti_ump::midi1` (that crate also holds the byte-stream parser, and `Reader` puts its messages on a Group). Among the tutti crates it also depends on [tutti-units](https://github.com/tutti-audio/tutti-units) and `tutti-music` (from the same repository), and their types appear in its signatures (`flex::SetTempo::from_bpm(Bpm)`, `Note`, `Seconds`). It re-exports both at its root as `tutti_ump::tutti_units` and `tutti_ump::tutti_music`, so use those and the versions agree; a `tutti-units` of your own must match this crate's.

## Features

- `serde`: `Serialize` and `Deserialize` on the value types a stored `Message` can contain, and on `Ump` as its four words. A range-checked field reads back through its own check.
- `receiver`: `receiver::Receiver`, a receiver of the notes of one Group's channels: which notes sound (over `tutti-midi1`'s receiver, whose `receiver` feature it turns on), what each channel has been told, the per-note controllers, and the pitch of each note.

## Example

Decoding a MIDI 2.0 Note On:

```
use tutti_ump::{Message, Ump};

// MIDI 2.0 Note On: group 0, channel 0, note 60, 16-bit velocity 0x8000.
let packet = Ump::masked([0x4090_3C00, 0x8000_0000, 0, 0]);
let Ok(Message::Midi2ChannelVoice(address, tutti_ump::midi2::ChannelVoice::NoteOn { note, velocity, .. })) = packet.decode() else {
    unreachable!()
};
assert_eq!((address.channel.get(), note.get(), velocity.get()), (0, 60, 0x8000));
```

Building the same message and getting its words, then decoding them again:

```
use tutti_ump::midi1::{MidiChannel, channel_voice::NoteNumber};
use tutti_ump::midi2::ChannelVoice;
use tutti_ump::midi2::Velocity;
use tutti_ump::{Message, Ump};

let note_on = Message::midi2(
    MidiChannel::MIN,
    ChannelVoice::note_on(NoteNumber::new(60).unwrap(), Velocity::new(0x8000)),
);
let packet = Ump::from(note_on);
assert_eq!(packet.words(), [0x4090_3C00, 0x8000_0000]);
assert_eq!(packet.decode(), Ok(note_on));
```

## Fuzzing

`fuzz/` holds the `cargo fuzz` targets, in their own workspace; run one with
`rustup run nightly cargo fuzz run <target>` from `crates/tutti-ump`:

- `decode`: any 16 bytes decode without a panic, and what decodes survives an encode and a second decode.
- `sysex7_assembler`, `sysex8_assembler`, `mixed_data_assembler`, `flex_text_assembler`, `stream_text_assembler`: arbitrary packets through the assembler over a small buffer never panic, what it completes fits its bound, and `dropped` never decreases.
- `midi1_parser`: arbitrary bytes through `tutti_midi1::data_format::Parser` never panic, and every message it yields reads back from its packet unchanged.
- `packets`: arbitrary words are cut into the packets their message types give, in order, with no panic, and what is left is the words of a truncated packet.

## Minimum Rust version

Rust 1.100, the toolchain `rust-toolchain.toml` pins. Raising it is a minor release.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
