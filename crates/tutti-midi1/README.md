# tutti-midi1

![license](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue)
![rust](https://img.shields.io/badge/rust-1.100%2B-orange)

Read and write MIDI 1.0 messages, the bytes that keyboards and other instruments send.

- Turn the bytes of a port or a file into notes, pedals, pitch bend and clock messages, and back.
- Read System Exclusive messages of any length without a buffer.
- Keep track of which notes should sound, with the sustain pedal and legato (the `receiver` feature).
- Runs without `std`, and does no I/O of its own.

## Example

```toml
[dependencies]
tutti-midi1 = { git = "https://github.com/tutti-audio/tutti-midi-spec" }
```

A key press on the second channel, middle C (60) at velocity 100:

```rust
use tutti_midi1::{Message, data_format::Parser};

fn main() {
    let mut parser = Parser::new();
    let mut messages = parser.push_all(&[0x91, 60, 100]);
    let Some(Message::ChannelVoice(channel, voice)) = messages.next() else { panic!() };
    assert_eq!(channel.one_based(), 2);
    assert_eq!(voice.to_bytes(channel).as_slice(), [0x91, 60, 100]);
}
```

## Features

- `serde`: saves and loads the value types.
- `receiver`: keeps track of which notes sound. It needs `alloc`, and allocates only when a receiver is made or cloned.

It needs Rust 1.100 or later; that minimum is raised only in a minor release. For MIDI 2.0 packets use `tutti-ump`, from the same repository.

More in the documentation: `cargo doc --open -p tutti-midi1`.

Part of [tutti-midi-spec](https://github.com/tutti-audio/tutti-midi-spec), the MIDI specifications for Rust.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
