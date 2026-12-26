# tutti-midi-derive

![license](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue)
![rust](https://img.shields.io/badge/rust-1.100%2B-orange)

Derive macros for the MIDI crates: enums and string types with a fixed set of valid values.

- `WireEnum`: each variant of an enum stands for a number.
- `TextEnum`: each variant stands for a text.
- `CheckedText`: a string type that checks its content.

These macros serve the other MIDI crates, so depend on those crates rather than on this one.

## Example

A sign stored as 0 or 1:

```rust
use tutti_midi_derive::WireEnum;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
enum Sign {
    #[wire(0x00)]
    Positive,
    #[wire(0x01)]
    Negative,
}

fn main() {
    assert_eq!(Sign::new(1), Some(Sign::Negative));
    assert_eq!(Sign::Positive.get(), 0);
    assert_eq!(Sign::new(2), None);
}
```

It needs Rust 1.100 or later; that minimum is raised only in a minor release.

More in the documentation: `cargo doc --open -p tutti-midi-derive`.

Part of [tutti-midi-spec](https://github.com/tutti-audio/tutti-midi-spec), the MIDI specifications for Rust.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
