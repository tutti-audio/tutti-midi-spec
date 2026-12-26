# tutti-universal-sysex

[![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![rust 1.100+](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](https://github.com/tutti-audio/tutti-midi-spec/blob/main/Cargo.toml)

Read and write the MIDI messages every maker shares: timecode, tuning, tape transport control, sample dumps and more.

- Set master volume and tuning, or switch a synthesizer to General MIDI.
- Follow and send MIDI Time Code, and control a tape machine or recorder.
- Retune a synthesizer to any scale.
- Cue lights and stage effects, and send samples and files.
- Reading and writing never allocate, so it is safe in a real-time audio callback.

## Example

```toml
[dependencies]
tutti-universal-sysex = { git = "https://github.com/tutti-audio/tutti-midi-spec" }
tutti-midi1 = { git = "https://github.com/tutti-audio/tutti-midi-spec" }
tutti-ump = { git = "https://github.com/tutti-audio/tutti-midi-spec" }
```

Writing a "master volume" message, and reading it back:

```rust
use tutti_midi1::U14;
use tutti_universal_sysex::universal::RealTime;
use tutti_universal_sysex::{Addressed, Read, Recipient, Universal, device_control, read};

fn main() {
    // "Master volume to full", for every device that hears it.
    let message = Addressed {
        device_id: Recipient::AllCall,
        message: Universal::RealTime(RealTime::DeviceControl(
            device_control::Message::MasterVolume(U14::MAX),
        )),
    };

    // Writing gives the bytes that go between F0 and F7.
    let payload = message.payload();
    let bytes: Vec<u8> = payload.as_slice().iter().map(|byte| byte.get()).collect();
    assert_eq!(bytes, [0x7F, 0x7F, 0x04, 0x01, 0x7F, 0x7F]);

    // Reading the whole message gives the same value back.
    let wire = [0xF0, 0x7F, 0x7F, 0x04, 0x01, 0x7F, 0x7F, 0xF7];
    let sysex = tutti_ump::sysex7::Message::try_from(&wire[..]).unwrap();
    assert_eq!(read(sysex), Read::Universal(message));
}
```

The [documentation of the crate](https://github.com/tutti-audio/tutti-midi-spec/blob/main/crates/tutti-universal-sysex/src/lib.rs) says which module to use for what. Build it with `cargo doc --open -p tutti-universal-sysex --all-features`.

The crate is `no_std` (with `alloc`). The optional features are `receiver` and `serde`. It needs Rust 1.100 or later.

## License

Licensed under either of [Apache License, Version 2.0](https://github.com/tutti-audio/tutti-midi-spec/blob/main/LICENSE-APACHE) or [MIT license](https://github.com/tutti-audio/tutti-midi-spec/blob/main/LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
