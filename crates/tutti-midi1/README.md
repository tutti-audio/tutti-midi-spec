# tutti-midi1

The MIDI 1.0 Detailed Specification as Rust values: the 7-, 14- and 21-bit data values, the
channel, Channel Voice, Channel Mode and System messages, System Exclusive framing, the Device Inquiry Identity Reply and
the byte-stream parser,
and, behind the `receiver` feature, a receiver of the channel notes. It holds no UMP; [tutti-ump](https://crates.io/crates/tutti-ump) carries these values in packets.

It is `no_std` and does no I/O. Without the `receiver` feature it allocates nothing and needs
no `alloc`.

`receiver::Receiver` says which notes of the sixteen channels sound and how each moves: keys
down, the damper and Sostenuto, the all-off messages, the Omni, Poly and Mono modes, legato
and Portamento Control. Voices are the caller's.

Reading a Note On from bytes, and writing it back:

```
use tutti_midi1::{Message, data_format::Parser};

let mut parser = Parser::new();
let mut messages = parser.push_all(&[0x91, 60, 100]);
let Some(Message::ChannelVoice(channel, voice)) = messages.next() else { panic!() };
assert_eq!(channel.get(), 1);
assert_eq!(voice.to_bytes(channel).as_slice(), [0x91, 60, 100]);
```

## Features

- `serde`: `Serialize` and `Deserialize` on the value types.
- `receiver`: the receiver of the channel notes. It needs `alloc`, and allocates only when a
  receiver is built or cloned.

## Minimum Rust version

Rust 1.100, the toolchain `rust-toolchain.toml` pins. Raising it is a minor release.

## License

MIT OR Apache-2.0.
