# tutti-midi1

The MIDI 1.0 Detailed Specification as Rust values: the 7-, 14- and 21-bit data values, the
channel, Channel Voice, Channel Mode and System messages, SysEx framing, the Device Identity and
the byte-stream parser. It holds no UMP; [tutti-ump](https://crates.io/crates/tutti-ump) carries these values in packets.

It is `no_std`, allocates nothing and does no I/O.

## Features

- `serde`: `Serialize` and `Deserialize` on the value types.

## Minimum Rust version

Rust 1.100, the toolchain `rust-toolchain.toml` pins. Raising it is a minor release.

## License

MIT OR Apache-2.0.
