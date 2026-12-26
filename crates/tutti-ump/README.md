# tutti-ump

[![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![rust 1.100+](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](../../Cargo.toml)
[![CI](https://github.com/tutti-audio/tutti-midi-spec/actions/workflows/ci.yml/badge.svg)](https://github.com/tutti-audio/tutti-midi-spec/actions/workflows/ci.yml)

Build and read MIDI messages, both MIDI 1.0 and MIDI 2.0, as Rust values.

MIDI is how a keyboard tells a computer that you pressed a note.

- Make and read notes, knob turns, pitch bend, tempo and lyrics.
- Read and write the bytes of an older MIDI 1.0 port.
- Convert between MIDI 1.0 and MIDI 2.0.
- Join long messages back together from their pieces.
- Ask a device what it can do, and answer when asked.
- Keep track of which notes are sounding.

## Example

```toml
[dependencies]
tutti-ump = { git = "https://github.com/tutti-audio/tutti-midi-spec" }
```

A note is pressed: note 60 (middle C) on the first channel. MIDI 2.0 sends it as two 32-bit words, called a packet:

```rust
use tutti_ump::midi1::{MidiChannel, channel_voice::NoteNumber};
use tutti_ump::midi2::{ChannelVoice, Velocity};
use tutti_ump::{Message, Ump};

fn main() {
    let middle_c = NoteNumber::new(60).unwrap();
    let pressed = Message::midi2(
        MidiChannel::MIN, // the first channel
        ChannelVoice::note_on(middle_c, Velocity::new(0x8000)), // half of the top velocity
    );

    // The sender turns the message into words.
    let packet = Ump::from(pressed);
    assert_eq!(packet.words(), [0x4090_3C00, 0x8000_0000]);

    // The receiver turns the words back into the message.
    assert_eq!(packet.decode(), Ok(pressed));
}
```

`cargo doc --open -p tutti-ump` builds the documentation, which says which type to use for what.

The crate is `no_std` (with `alloc`). The `serde` feature saves and loads messages, and the `receiver` feature tracks sounding notes. It needs Rust 1.100 or later; that minimum is raised only in a minor release.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
