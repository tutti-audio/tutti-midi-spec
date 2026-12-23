# tutti-midi-ci

[![crates.io](https://img.shields.io/crates/v/tutti-midi-ci.svg)](https://crates.io/crates/tutti-midi-ci)
[![docs.rs](https://docs.rs/tutti-midi-ci/badge.svg)](https://docs.rs/tutti-midi-ci)
[![license](https://img.shields.io/crates/l/tutti-midi-ci.svg)](#license)

This crate holds MIDI-CI, the MIDI 2.0 way for devices to discover each other, agree on profiles and exchange properties.

It is the message codec, the state machines for both ends of a conversation (Discovery, Profile Configuration, Process Inquiry and Property Exchange). The individual Profiles are [`tutti-midi-ci-profiles`](https://docs.rs/tutti-midi-ci-profiles)' and the standard Property Exchange Resources [`tutti-midi-ci-pe`](https://docs.rs/tutti-midi-ci-pe)'. It does no input or output: you hand it the bytes you received and the current time, and it says what to send and when it next needs to hear from you. It builds on [`tutti-ump`](https://docs.rs/tutti-ump) and [`tutti-units`](https://docs.rs/tutti-units), so you can use it on its own. `no_std` with `alloc`.

## Example

Two devices find each other with Discovery, then one asks the other which Profiles it
has. The program carries each message between them: here it is encoded to SysEx payload
bytes and decoded again, as a transport would.

```
use tutti_midi_ci::Action;
use tutti_midi_ci::device::{Device, Event};
use tutti_midi_ci::message::Message;
use tutti_midi_ci::profile_configuration::{self, initiator::{self, Initiator}};
use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::{U7, U14};
use tutti_ump::Instant;
use std::time::Duration;

fn u7(n: u8) -> U7 {
    U7::new(n).unwrap()
}
let identity = IdentityReply {
    manufacturer: ManufacturerId::try_from([u7(0), u7(0x21), u7(0x09)]).unwrap(),
    family_code: U14::from_le_bytes([1, 2]).unwrap(),
    family_member_code: U14::from_le_bytes([3, 4]).unwrap(),
    software_revision_level: SoftwareRevisionLevel::from([u7(5), u7(6), u7(7), u7(8)]),
};
let builder = Device::builder(identity, ReceivableMaximumSysExMessageSize::new(512).unwrap(), 8);
// Each device draws its MUID from the numbers its closure returns.
let random = |mut seed: u32| {
    move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        seed
    }
};

let now = Instant::from_micros(0);
let mut a_out = Vec::new();
let mut a = builder.clone().start(random(1), now, &mut a_out);
let mut b_out = Vec::new();
let mut b = builder.start(random(2), now, &mut b_out);

// Carries one message across: to bytes and back.
let across = |message: &Message| {
    let bytes = message.encode();
    Message::decode(bytes.payload())
};

// `a` sent a Discovery; `b` answers it.
let discovery = a_out.iter().find_map(Action::message).unwrap();
let mut reply = Vec::new();
b.on_message(&across(discovery), now, &mut reply);
assert_eq!(reply.len(), 1);

// The Reply tells `a` that `b` exists.
let mut found = Vec::new();
a.on_message(&across(reply[0].message().unwrap()), now, &mut found);
assert_eq!(found, [Action::Event(Event::Discovered(b.muid()))]);

// `a` asks `b` for its Profiles. `b` offered none, so it answers with empty lists.
let mut out = Vec::new();
let mut initiator = Initiator::new(a.muid(), b.muid(), Duration::from_secs(1), now, &mut out);
let mut answer = Vec::new();
b.on_message(&across(out[0].message().unwrap()), now, &mut answer);
for action in &answer {
    let mut events: Vec<Action<profile_configuration::initiator::Event>> = Vec::new();
    initiator.on_message(&across(action.message().unwrap()), now, &mut events);
}
assert!(initiator.has_reply_to_profile_inquiry());
assert!(initiator.table().is_empty());
```

Part of [tutti-midi-spec](https://github.com/tutti-audio/tutti-midi-spec): the MIDI specification crates for Rust.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
