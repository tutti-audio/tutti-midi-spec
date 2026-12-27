# tutti-mpe

[![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![rust 1.100+](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](https://github.com/tutti-audio/tutti-midi-spec/blob/main/Cargo.toml)

Let every finger on a controller bend its own note, using MIDI Polyphonic Expression (MPE).

- Turn ordinary MIDI 2.0 notes into MPE, to drive an MPE synthesizer.
- Set up MPE zones, the groups of MIDI channels that give notes a channel of their own.
- To read what an MPE controller plays, use `tutti-general-midi` with its `mpe` feature.

## Example

```toml
[dependencies]
tutti-mpe = { git = "https://github.com/tutti-audio/tutti-midi-spec" }
```

A zone, and the Manager Channel of one of its Member Channels:

```rust
use tutti_mpe::Zones;
use tutti_mpe::tutti_midi1::MidiChannel;
use tutti_mpe::zone::{Configuration, Kind, MemberCount};

fn main() {
    // One zone: Channel 1 manages, Channels 2 to 8 take the notes. Channels count from 0 here.
    let lower = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
    let zones = Zones::from_zone(lower.into());

    let zone = zones.zone_of(MidiChannel::new(1).unwrap()).unwrap();
    assert_eq!(zone.configuration().manager_channel(), MidiChannel::MIN);
}
```

The [documentation of the crate](https://github.com/tutti-audio/tutti-midi-spec/blob/main/crates/tutti-mpe/src/lib.rs) says which type to use for what. Build it with `cargo doc --open -p tutti-mpe --all-features`.

The crate follows MPE 1.1 (MIDI Association specification M1-100; MPE 1.0 is RP-053). It is `no_std` (with `alloc`). The optional features are `layout`, `sender` and `serde`. It needs Rust 1.100 or later.

## License

Licensed under either of [Apache License, Version 2.0](https://github.com/tutti-audio/tutti-midi-spec/blob/main/LICENSE-APACHE) or [MIT license](https://github.com/tutti-audio/tutti-midi-spec/blob/main/LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
