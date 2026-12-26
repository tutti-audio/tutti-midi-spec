# tutti-midi-ci

[![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![rust 1.100+](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](https://github.com/tutti-audio/tutti-midi-spec/blob/main/Cargo.toml)

Lets two connected MIDI instruments introduce themselves and ask what the other can do.

- Find the other devices on a connection, and tell them who you are.
- List the Profiles (agreed ways of behaving) a device supports, and switch them on or off.
- Ask a device for its current controller and note state.
- Build and read the messages of Property Exchange, which reads and changes settings.

This is MIDI-CI, part of MIDI 2.0. The crate sends nothing and reads no clock: you carry
each message to the other device, and you pass in the time.

## Example

```toml
[dependencies]
tutti-midi-ci = { git = "https://github.com/tutti-audio/tutti-midi-spec" }
tutti-midi1 = { git = "https://github.com/tutti-audio/tutti-midi-spec" }
tutti-ump = { git = "https://github.com/tutti-audio/tutti-midi-spec" }
```

A keyboard announces itself (MIDI-CI calls this *Discovery*), and a synthesizer answers:

```rust
use tutti_midi_ci::Action;
use tutti_midi_ci::device::{Device, Event};
use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
use tutti_midi_ci::message::Message;
use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::{U7, U14};
use tutti_ump::Instant;

fn main() {
    // Who each device is. `7D` is the manufacturer id set aside for tests.
    let zero = U7::MIN;
    let identity = IdentityReply {
        manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
        family_code: U14::MIN,
        family_member_code: U14::MIN,
        software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    };
    let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    let builder = Device::builder(identity, size, 8);

    // Each device picks a random address, its MUID. Use a real random source;
    // counting is only good enough for an example.
    let numbers = |mut n: u32| move || { n += 1; n };
    let now = Instant::from_micros(0);

    let mut from_keyboard = Vec::new();
    let mut keyboard = builder.clone().start(numbers(100), now, &mut from_keyboard);
    let mut synth = builder.start(numbers(200), now, &mut Vec::new());

    // Carry a message across: to bytes, as a cable would, and back.
    let carry = |message: &Message| Message::decode(message.encode().payload());

    let hello = from_keyboard.iter().find_map(Action::message).unwrap();
    let mut from_synth = Vec::new();
    synth.on_message(&carry(hello), now, &mut from_synth);

    let reply = from_synth.iter().find_map(Action::message).unwrap();
    let mut events = Vec::new();
    keyboard.on_message(&carry(reply), now, &mut events);
    assert_eq!(events, [Action::Event(Event::Discovered(synth.muid()))]);
}
```

The crate page says which type to use for what. Build it with `cargo doc --open -p tutti-midi-ci`.

The crate is `no_std` with `alloc`. It needs Rust 1.100 or later. It is part of
[tutti-midi-spec](https://github.com/tutti-audio/tutti-midi-spec): the MIDI specification
crates for Rust.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
