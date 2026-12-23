# tutti-mpe

[![crates.io](https://img.shields.io/crates/v/tutti-mpe.svg)](https://crates.io/crates/tutti-mpe)
[![docs.rs](https://docs.rs/tutti-mpe/badge.svg)](https://docs.rs/tutti-mpe)
[![license](https://img.shields.io/crates/l/tutti-mpe.svg)](#license)

MIDI Polyphonic Expression over `tutti-midi1`: the MPE 1.1 zone configuration (MIDI Association specification RP-053, also called M1-100), the MPE Configuration Message that declares a zone (RPN 6), and the Pitch Bend Sensitivities of a zone's manager and member channels (the type is `tutti-midi1`'s `PitchBendSensitivity`). The MIDI-CI MPE Profile (M2-120) has its own zones and channel counts, in `tutti-midi-ci-profiles`; the channels of such a zone are this crate's `profile::Zone`.

With the `receiver` feature, which brings in `tutti-ump`, `receiver::Receiver` is the sans-IO receiver of the notes in the zones: it reads MIDI 1.0 or MIDI 2.0 Channel Voice messages, applies the zone rules, and answers the pitch, pressure and third dimension of every note, known by the caller's id. The MIDI-CI MPE Profile's receive rules are implemented for it in `tutti-midi-ci-profiles`. It allocates when it is built and never after.

With the `sender` feature, which brings in `tutti-ump`, `sender::Sender` makes MPE of MIDI 2.0 input: it gives each note a Member Channel (`sender::LeastActive`, `sender::IdleLongest`, or a `sender::MemberChoice` of the caller's) and sends the note's pitch, pressure and third dimension on it, sends the MPE Configuration Message of the zones it is configured with, and follows the MIDI-CI MPE Profile's rules over that Profile's zones. It is for a control thread and allocates.

The receiver and the sender apply zones through one trait, `Layout`.

The MPE Configuration Message that activates the Lower Zone with 7 Member Channels:

```
use tutti_midi1::{MidiChannel, parameter_number::{DataEntry, Rpn}};
use tutti_mpe::{mcm::Message, zone::{Configuration, Kind, MemberCount}};

// Activate the Lower Zone with 7 Member Channels.
let message = Message::Configure(Configuration::new(Kind::Lower, MemberCount::new(7).unwrap()));
let (channel, rpn, data): (MidiChannel, Rpn, DataEntry) = message.into();
assert_eq!(channel, Kind::Lower.manager_channel());
assert_eq!(rpn, Rpn::MPE_CONFIGURATION_MESSAGE);
assert_eq!(Message::try_from((channel, rpn, data)), Ok(message));
```

It builds on [`tutti-midi1`](https://docs.rs/tutti-midi1), [`tutti-ump`](https://docs.rs/tutti-ump) and [`tutti-units`](https://docs.rs/tutti-units). `no_std` with `alloc`.

## Features

- `receiver`: the receiver of the notes in the zones.
- `sender`: the sender of MIDI 2.0 input as MPE.
- `serde`: `Serialize` and `Deserialize` on the values a project saves, each checked as it is read back.

Part of [tutti-midi-spec](https://github.com/tutti-audio/tutti-midi-spec): the MIDI specification crates for Rust.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
