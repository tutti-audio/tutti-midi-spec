# tutti-universal-sysex

[![crates.io](https://img.shields.io/crates/v/tutti-universal-sysex.svg)](https://crates.io/crates/tutti-universal-sysex)
[![docs.rs](https://docs.rs/tutti-universal-sysex/badge.svg)](https://docs.rs/tutti-universal-sysex)
[![license](https://img.shields.io/crates/l/tutti-universal-sysex.svg)](#license)

The MIDI 1.0 Universal System Exclusive family, read from and written to SysEx7 messages of `tutti-ump`: Device Inquiry (Identity), General MIDI and General MIDI 2 System On, Master Volume, Balance and Tuning, MIDI Time Code (Full Message, Cueing and User Bits, with the Quarter Frame pieces and frame rates), MIDI Machine Control (RP-013), the MIDI Tuning Standard, MIDI Show Control, the Sample Dump Standard and its extensions, File Dump and Notation Information.

Reading a Master Volume message and writing it back:

```
use tutti_universal_sysex::universal::RealTime;
use tutti_universal_sysex::{Addressed, Recipient, Universal, device_control, read};
use tutti_universal_sysex::Read;

// Master Volume to every device, 0x3FFF (least significant byte first).
let bytes = [0xF0, 0x7F, 0x7F, 0x04, 0x01, 0x7F, 0x7F, 0xF7];
let message = tutti_ump::sysex7::Message::try_from(&bytes[..]).unwrap();
let Read::Universal(addressed) = read(message) else { panic!() };
assert_eq!(addressed.device_id, Recipient::AllCall);
assert!(matches!(
    addressed.message,
    Universal::RealTime(RealTime::DeviceControl(device_control::Message::MasterVolume(v)))
        if v.get() == 0x3FFF
));
// The payload is the bytes between F0 and F7.
let payload: Vec<u8> = addressed.payload().as_slice().iter().map(|byte| byte.get()).collect();
assert_eq!(payload, &bytes[1..7]);
```

Specifications: the MIDI 1.0 Detailed Specification, MIDI Time Code, RP-013 (MMC), the MIDI Tuning Updated Specification (CA-020, CA-021, CA-025), MIDI Show Control 1.1.1, CA-019 (Sample Dump extensions) and General MIDI 2 (section 4.9).

It builds on [`tutti-ump`](https://docs.rs/tutti-ump), [`tutti-midi-set`](https://docs.rs/tutti-midi-set), [`tutti-units`](https://docs.rs/tutti-units) and [`tutti-music`](https://docs.rs/tutti-music). `no_std` with `alloc`; reading a message, writing one and feeding a `universal::Reader` allocate nothing (its constructor allocates the reassembly buffer once, and the `Vec` conversions of `KeyTable` and `KeyChanges`, their serde forms, allocate).

## Features

- `receiver`: `receiver::Receiver`, which applies the MIDI Tuning Standard and the Master Tuning to the sounding notes of a Group's channels, over `tutti_ump::receiver`. It allocates its tables in its constructor and nothing afterwards.
- `serde`: `Serialize` and `Deserialize` on the values a project saves (time codes, frame rates, tuning values and the capacity of a tuning store).

Part of [tutti-midi-spec](https://github.com/tutti-audio/tutti-midi-spec): the MIDI specification crates for Rust.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
