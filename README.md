# tutti-midi-spec

![license](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue)
![rust](https://img.shields.io/badge/rust-1.100%2B-orange)

MIDI for Rust: the messages instruments send, the files songs are saved in, and the ways two devices agree on what they can do.

- One crate for each part of MIDI, so you take only what you need.
- Nothing here opens a port or a socket: you pass bytes in and get bytes back.
- Every crate builds without `std`.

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

## Which crate

### Messages

| Looking for | Use |
|---|---|
| Notes, pedals, pitch bend and clock from a keyboard (MIDI 1.0) | [`tutti-midi1`](crates/tutti-midi1) |
| MIDI 2.0 packets, which carry MIDI 1.0 and 2.0 messages | [`tutti-ump`](crates/tutti-ump) |
| Which notes are sounding, and where the knobs and pedals are | [`tutti-midi-receiver`](crates/tutti-midi-receiver) |
| A pitch bend and pressure of its own for each note (MPE) | [`tutti-mpe`](crates/tutti-mpe) |
| How a General MIDI synthesizer starts up and answers its controllers | [`tutti-general-midi`](crates/tutti-general-midi) |
| Standard messages of no one maker: time code, tape control, tuning, sample transfer | [`tutti-universal-sysex`](crates/tutti-universal-sysex) |
| Letting a desk or a sequencer run your transport (MIDI Machine Control) | [`tutti-machine-control`](crates/tutti-machine-control) |
| Running your cues from a show controller (MIDI Show Control) | [`tutti-show-control`](crates/tutti-show-control) |

### Files

| Looking for | Use |
|---|---|
| Reading and writing `.mid` and `.midi2` files | [`tutti-midi-file`](crates/tutti-midi-file) |
| Playing a MIDI file to a synth or a sound module by the clock | [`tutti-smf-player`](crates/tutti-smf-player) |

### Two devices talking

| Looking for | Use |
|---|---|
| Finding out what the other device can do (MIDI-CI) | [`tutti-midi-ci`](crates/tutti-midi-ci) |
| Reading and changing a device's settings by name (MIDI-CI Property Exchange) | [`tutti-midi-ci-pe`](crates/tutti-midi-ci-pe) |
| Standard sets of controls, such as those of a drawbar organ (MIDI-CI Profiles) | [`tutti-midi-ci-profiles`](crates/tutti-midi-ci-profiles) |
| MIDI 2.0 over a network (Network MIDI 2.0) | [`tutti-network-midi`](crates/tutti-network-midi) |

### Building blocks

| Looking for | Use |
|---|---|
| A small set of channels, groups or notes | [`tutti-midi-set`](crates/tutti-midi-set) |
| Macros the other crates use; depend on those crates, not on this | [`tutti-midi-derive`](crates/tutti-midi-derive) |

To list the MIDI devices of a computer, play them and listen to them, see [tutti-midi](https://github.com/tutti-audio/tutti-midi). It carries these messages on Linux, macOS, Windows and the web, and over a network.

## More

Each crate has a page of its own: `cargo doc --open -p tutti-midi1`. To work on the crates, read [CONTRIBUTING.md](CONTRIBUTING.md).

It needs Rust 1.100 or later; that minimum is raised only in a minor release.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in
these crates by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
