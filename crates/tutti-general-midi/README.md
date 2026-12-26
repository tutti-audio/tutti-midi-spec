# tutti-general-midi

[![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![rust 1.100+](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](https://github.com/tutti-audio/tutti-midi-spec/blob/main/Cargo.toml)

Follow General MIDI, the standard that makes a song file sound about right on any synthesizer.

General MIDI gives 128 instrument sounds fixed numbers, so number 0 is a piano on every device.
This crate has the rules such a device follows. It makes no sound and stores no sounds.

- What each channel is set to before any message arrives.
- How the common knobs, such as volume, pan and reverb, turn into sound levels.
- Which channels play drums, and which drum hits cut each other off.
- A receiver that reads a stream of messages and keeps track of all of it.
- A second receiver for expressive controllers that bend each note on its own.

## Example

```toml
[dependencies]
tutti-general-midi = { git = "https://github.com/tutti-audio/tutti-midi-spec" }
tutti-midi1 = { git = "https://github.com/tutti-audio/tutti-midi-spec" }
tutti-ump = { git = "https://github.com/tutti-audio/tutti-midi-spec" }
tutti-units = { git = "https://github.com/tutti-audio/tutti-units", rev = "3c1b1b05e59207b4966eac702d26c956ed9b8d39" }
```

The `rev` must be the one in this repository's [`Cargo.toml`](https://github.com/tutti-audio/tutti-midi-spec/blob/main/Cargo.toml), or the unit types do not match.

The starting point of a General MIDI 2 device:

```rust
use tutti_general_midi::{INITIAL_VALUES, channel, channel_volume};
use tutti_midi1::MidiChannel;
use tutti_ump::controller_state::ControllerState;
use tutti_units::Amplitude;

fn main() {
    // Channel 10 plays drums from the start. Code counts channels from 0.
    let tenth = MidiChannel::new(9).unwrap();
    assert_eq!(channel::default_role(tenth), channel::Role::Rhythm);

    // A channel that nothing has changed yet is a little below full volume.
    let state = ControllerState::new(INITIAL_VALUES);
    let level = channel_volume::gain(state.volume(), state.expression());
    assert!(level < Amplitude::UNITY);
}
```

The [documentation of the crate](https://github.com/tutti-audio/tutti-midi-spec/blob/main/crates/tutti-general-midi/src/lib.rs) says which part to use for what.
Build it with `cargo doc --open --all-features -p tutti-general-midi`.

The crate is `no_std` and does no input or output. It needs Rust 1.100 or later.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
