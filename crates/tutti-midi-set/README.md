# tutti-midi-set

![license](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue)
![rust](https://img.shields.io/badge/rust-1.100%2B-orange)

A small set of numbered things, such as the MIDI channels or notes that are in use.

- One bit for each member, so a set is as cheap to copy as an integer.
- Members come out lowest first.
- Union, intersection and difference.
- No allocation, and no `std`.

## Example

```toml
[dependencies]
tutti-midi-set = { git = "https://github.com/tutti-audio/tutti-midi-spec" }
```

Which of eight drum pads were hit:

```rust
use tutti_midi_set::{Set, Slot};

/// A drum pad, numbered 0 to 7.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pad(u8);

impl Slot for Pad {
    type Bits = u16;
    const SLOTS: u16 = 0x00FF;
    fn position(self) -> u8 {
        self.0
    }
    fn from_position(slot: u8) -> Option<Self> {
        (slot < 8).then_some(Pad(slot))
    }
}

fn main() {
    let mut hit = Set::<Pad>::EMPTY;
    hit.insert(Pad(3));
    hit.insert(Pad(1));
    assert_eq!(hit.iter().collect::<Vec<_>>(), [Pad(1), Pad(3)]);
}
```

The optional `serde` feature saves and loads a set. It needs Rust 1.100 or later; that minimum is raised only in a minor release.

More in the documentation: `cargo doc --open -p tutti-midi-set`.

Part of [tutti-midi-spec](https://github.com/tutti-audio/tutti-midi-spec), the MIDI specifications for Rust.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
