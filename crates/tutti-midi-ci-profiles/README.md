# tutti-midi-ci-profiles

[![crates.io](https://img.shields.io/crates/v/tutti-midi-ci-profiles.svg)](https://crates.io/crates/tutti-midi-ci-profiles)
[![docs.rs](https://docs.rs/tutti-midi-ci-profiles/badge.svg)](https://docs.rs/tutti-midi-ci-profiles)
[![license](https://img.shields.io/crates/l/tutti-midi-ci-profiles.svg)](#license)

The individual MIDI-CI Profile specifications, over the Profile Configuration mechanism of [`tutti-midi-ci`](https://docs.rs/tutti-midi-ci): the Default Control Change Mapping Profile (M2-113), the General MIDI 2 Function Block and Single Channel Profiles (M2-118, M2-119), the MPE Profile (M2-120), the Drawbar Organ and Rotary Speaker Profiles (M2-121, M2-122), the Note On Orchestral Articulation Profile (M2-123) and the Default Drum Note Map Profile (M2-125), with the Profile Details Reply each defines and the gain curves of the drum and organ Profiles. The MPE Profile's rule that enabled zones share no Channel (M2-120 section 3.4) is a [`tutti_midi_ci::profile_configuration::rule::Rule`](https://docs.rs/tutti-midi-ci/latest/tutti_midi_ci/profile_configuration/rule/trait.Rule.html) that `tutti-midi-ci`'s device asks. The MPE Profile's rules make its zones a `Layout` of [`tutti-mpe`](https://docs.rs/tutti-mpe): its `receiver::Receiver` answers each note's pitch, pressure and third dimension, and its `sender::Sender` makes MPE of MIDI 2.0 input.

It builds on [`tutti-midi-ci`](https://docs.rs/tutti-midi-ci), [`tutti-general-midi`](https://docs.rs/tutti-general-midi), [`tutti-midi-set`](https://docs.rs/tutti-midi-set), [`tutti-ump`](https://docs.rs/tutti-ump) and [`tutti-units`](https://docs.rs/tutti-units). `no_std` with `alloc`.

## Features

- `serde`: `Serialize` and `Deserialize` on the MPE Profile's zones and features, each checked as it is read back.

## Example

A device offers the Rotary Speaker Profile on Channel 1, and a peer asks which Profiles it
has. The Profile type then says whether the peer's answer enabled it on a Channel. The
messages between the two are carried as bytes, as a transport would.

```
use std::time::Duration;
use tutti_midi_ci::Action;
use tutti_midi_ci::device::Device;
use tutti_midi_ci::header::DeviceId;
use tutti_midi_ci::message::Message;
use tutti_midi_ci::profile_configuration::NumberOfChannels;
use tutti_midi_ci::profile_configuration::initiator;
use tutti_midi_ci::profile_configuration::initiator::Initiator;
use tutti_midi_ci::profile_configuration::responder::SupportedProfiles;
use tutti_midi_ci::profile_configuration::responder::SupportedProfile;
use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
use tutti_midi_ci::discovery::Categories;
use tutti_midi_ci_profiles::common::Profile as _;
use tutti_midi_ci_profiles::rotary_speaker;
use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_ump::Instant;

fn u7(n: u8) -> U7 {
    U7::new(n).unwrap()
}
let identity = IdentityReply {
    manufacturer: ManufacturerId::try_from([u7(0), u7(0x21), u7(0x09)]).unwrap(),
    family_code: U14::from_le_bytes([1, 2]).unwrap(),
    family_member_code: U14::from_le_bytes([3, 4]).unwrap(),
    software_revision_level: SoftwareRevisionLevel::from([u7(5), u7(6), u7(7), u7(8)]),
};
let builder = Device::builder(identity, ReceivableMaximumSysExMessageSize::new(512).unwrap(), 8)
    .categories(Categories::PROFILE_CONFIGURATION);
let random = |mut seed: u32| {
    move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        seed
    }
};
let across = |message: &Message| Message::decode(message.encode().payload());
let now = Instant::from_micros(0);

// The responding device offers the Profile, enabled, on Channel 1.
let channel = MidiChannel::new(0).unwrap();
let one = NumberOfChannels::new(1).unwrap();
let offer = SupportedProfiles::try_from(vec![(
    DeviceId::Channel(channel),
    rotary_speaker::Profile::PROFILE_ID,
    SupportedProfile::new(one).enabled(one),
)])
.unwrap();
let mut sink = Vec::new();
let mut responder = builder.clone().start(random(2), now, &mut sink);
responder.set_supported_profiles(&offer, &mut sink);

// The asking device is any other MUID; it asks which Profiles the responder has.
let mut out = Vec::new();
let mut initiator = Initiator::new(
    builder.start(random(1), now, &mut sink).muid(),
    responder.muid(),
    Duration::from_secs(1),
    now,
    &mut out,
);
let mut answers = Vec::new();
responder.on_message(&across(out[0].message().unwrap()), now, &mut answers);
for answer in answers.iter().filter_map(Action::message) {
    let mut events: Vec<Action<initiator::Event>> = Vec::new();
    initiator.on_message(&across(answer), now, &mut events);
}

let table = initiator.table();
assert!(rotary_speaker::Profile::is_enabled_on(table, channel));
assert!(!rotary_speaker::Profile::is_enabled_on(table, MidiChannel::new(1).unwrap()));
```

Part of [tutti-midi-spec](https://github.com/tutti-audio/tutti-midi-spec): the MIDI specification crates for Rust.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
