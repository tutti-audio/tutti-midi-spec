# tutti-general-midi

[![crates.io](https://img.shields.io/crates/v/tutti-general-midi.svg)](https://crates.io/crates/tutti-general-midi)
[![docs.rs](https://docs.rs/tutti-general-midi/badge.svg)](https://docs.rs/tutti-general-midi)
[![license](https://img.shields.io/crates/l/tutti-general-midi.svg)](#license)

General MIDI System Level 1 (RP-003) and General MIDI 2 (RP-024, with RP-036, RP-037 and RP-045): what a receiver starts with, the laws the specifications give its controllers, what GM System On and Off ask of it, its Rhythm Channels, and, with the `receiver` feature, a General MIDI 2 receiver of a Group's channels. A message's bytes are in [`tutti-midi1`](https://docs.rs/tutti-midi1) and [`tutti-universal-sysex`](https://docs.rs/tutti-universal-sysex), and the channel's values are kept by [`tutti-ump`](https://docs.rs/tutti-ump)'s `controller_state::ControllerState`.

A channel as General MIDI 2 starts it, and how far its Pan and Modulation Wheel reach:

```
use tutti_general_midi::{INITIAL_VALUES, modulation_depth_range, pan};
use tutti_ump::controller_state::ControllerState;
use tutti_units::{Cents, Pan};

let channel = ControllerState::new(INITIAL_VALUES);
assert_eq!(pan::stereo_position_from_steps(channel.pan_steps()), Pan::NEUTRAL);
let depth = modulation_depth_range::modulation_depth(channel.modulation(), channel.modulation_range());
assert_eq!(depth, Cents::new(0.0));
```

It is `no_std` and does no I/O. Without its features it allocates nothing.

## Features

- `receiver`: `receiver::Receiver`, the General MIDI 2 receiver over `tutti-universal-sysex`'s. It needs `alloc`, and allocates only when it is built.
- `mpe`: `mpe::Receiver`, that receiver with MPE zones (M1-100, or the MPE Profile of M2-120): [`tutti-mpe`](https://docs.rs/tutti-mpe)'s receiver gives a zone's notes their pitch, pressure and third dimension, and every note keeps the General MIDI 2 receiver's note gate, pedals and tuning. It turns on `receiver`.
- `serde`: `Serialize` and `Deserialize` on `channel::Role` and the reverb and chorus types and parameters, and the `serde` features of the crates under it.

Part of [tutti-midi-spec](https://github.com/tutti-audio/tutti-midi-spec): the MIDI specification crates for Rust.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
