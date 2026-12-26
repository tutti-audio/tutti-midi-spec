# tutti-mpe

[![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![rust 1.100+](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](https://github.com/tutti-audio/tutti-midi-spec/blob/main/Cargo.toml)

Let every finger on a controller bend its own note, using MIDI Polyphonic Expression (MPE).

- Read what an MPE controller plays: the pitch, pressure and timbre of every note.
- Turn ordinary MIDI 2.0 notes into MPE, to drive an MPE synthesizer.
- Set up MPE zones, the groups of MIDI channels that give notes a channel of their own.
- Reading a controller never allocates after setup, so it is safe in a real-time audio callback.

## Example

```toml
[dependencies]
tutti-mpe = { git = "https://github.com/tutti-audio/tutti-midi-spec", features = ["receiver"] }
tutti-midi1 = { git = "https://github.com/tutti-audio/tutti-midi-spec" }
tutti-ump = { git = "https://github.com/tutti-audio/tutti-midi-spec" }
```

A controller bends one note and leaves the other alone:

```rust
use core::num::NonZeroUsize;
use tutti_midi1::MidiChannel;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_mpe::Zones;
use tutti_mpe::receiver::Receiver;
use tutti_mpe::zone::{Configuration, Kind, MemberCount};
use tutti_ump::Group;
use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice};

fn main() {
    // One zone: Channel 1 manages, Channels 2 to 8 take the notes.
    let mut receiver = Receiver::<u32, Zones>::new(Group::MIN, NonZeroUsize::new(16).unwrap());
    let lower = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
    receiver.set_layout(Some(Zones::from_zone(lower.into())));

    // Two notes, each on its own channel. Channels count from 0 here.
    let (first, second) = (MidiChannel::new(1).unwrap(), MidiChannel::new(2).unwrap());
    receiver.start(first, NoteNumber::new(60).unwrap(), Attribute::NoAttributeData, 1);
    receiver.start(second, NoteNumber::new(64).unwrap(), Attribute::NoAttributeData, 2);

    // Bend the first note's channel all the way up: 48 semitones by default.
    receiver.receive(first, ChannelVoice::PitchBend(BendValue::MAX));

    let pitch = |id| receiver.expression(id).unwrap().pitch.to_semitones().get();
    assert_eq!(pitch(1), 108.0);
    assert_eq!(pitch(2), 64.0);
}
```

The [documentation of the crate](https://github.com/tutti-audio/tutti-midi-spec/blob/main/crates/tutti-mpe/src/lib.rs) says which type to use for what. Build it with `cargo doc --open -p tutti-mpe --all-features`.

The crate follows MPE 1.1 (MIDI Association specification RP-053, also called M1-100). It is `no_std` (with `alloc`). The optional features are `receiver`, `sender` and `serde`. It needs Rust 1.100 or later.

## License

Licensed under either of [Apache License, Version 2.0](https://github.com/tutti-audio/tutti-midi-spec/blob/main/LICENSE-APACHE) or [MIT license](https://github.com/tutti-audio/tutti-midi-spec/blob/main/LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
