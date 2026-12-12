# tutti-ump-derive

[![crates.io](https://img.shields.io/crates/v/tutti-ump-derive.svg)](https://crates.io/crates/tutti-ump-derive)
[![docs.rs](https://docs.rs/tutti-ump-derive/badge.svg)](https://docs.rs/tutti-ump-derive)
[![license](https://img.shields.io/crates/l/tutti-ump-derive.svg)](#license)

`#[derive(RawEnum)]`: writes `ALL` and two named const methods for a fieldless enum whose
variants each stand for one value of a range-checked type, such as the `U4` and `U7` of
[`tutti-ump`](https://crates.io/crates/tutti-ump).

This crate is a helper of `tutti-ump`; it is re-exported there as `tutti_ump::RawEnum`.
Use it through that crate.

```rust,ignore
use tutti_ump::{RawEnum, U4};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, RawEnum)]
#[raw_enum(raw = U4, to = code, from = from_code)]
enum Row {
    #[wire(0x0)]
    First,
    #[wire(0xF)]
    Last,
}

assert_eq!(Row::Last.code().get(), 0xF);
assert_eq!(Row::from_code(U4::new(0).unwrap()), Some(Row::First));
```

Part of [tutti-ump](https://github.com/tutti-audio/tutti-ump).

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
