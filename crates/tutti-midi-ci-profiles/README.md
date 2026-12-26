# tutti-midi-ci-profiles

[![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![rust 1.100+](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](https://github.com/tutti-audio/tutti-midi-spec/blob/main/Cargo.toml)

Use the standard MIDI Profiles, such as organ, drum kit and per-note expression.

MIDI says which notes to play, but not what a knob or a key should do. A *Profile* is an agreed
answer for one kind of instrument, so that two devices need no setup by hand. This crate has the
standard ones, built on the MIDI-CI messages by which devices turn them on.

- An organ's sliders, a spinning organ speaker, a drum kit's sound for each note.
- Which knob does what on a general instrument.
- Playing each finger with its own pitch bend and pressure (MPE).
- How each note is played, such as plucked, short or muted.
- It changes no sound itself: your program connects the controls to its own.

## Example

```toml
[dependencies]
tutti-midi-ci-profiles = { git = "https://github.com/tutti-audio/tutti-midi-spec" }
```

A device offers the Rotary Speaker Profile on Channel 1, and another asks which Profiles it
has. The Profile type then says whether the answer shows it switched on for a Channel. The
messages between the two are passed as bytes, as a cable or network would carry them:

```rust
use std::time::Duration;
use tutti_midi_ci_profiles::common::Profile as _;
use tutti_midi_ci_profiles::rotary_speaker;
use tutti_midi_ci_profiles::tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
use tutti_midi_ci_profiles::tutti_midi1::sysex::ManufacturerId;
use tutti_midi_ci_profiles::tutti_midi1::{MidiChannel, U7, U14};
use tutti_midi_ci_profiles::tutti_midi_ci::Action;
use tutti_midi_ci_profiles::tutti_midi_ci::device::Device;
use tutti_midi_ci_profiles::tutti_midi_ci::discovery::Categories;
use tutti_midi_ci_profiles::tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
use tutti_midi_ci_profiles::tutti_midi_ci::header::DeviceId;
use tutti_midi_ci_profiles::tutti_midi_ci::message::Message;
use tutti_midi_ci_profiles::tutti_midi_ci::profile_configuration::NumberOfChannels;
use tutti_midi_ci_profiles::tutti_midi_ci::profile_configuration::initiator;
use tutti_midi_ci_profiles::tutti_midi_ci::profile_configuration::initiator::Initiator;
use tutti_midi_ci_profiles::tutti_midi_ci::profile_configuration::responder::SupportedProfile;
use tutti_midi_ci_profiles::tutti_midi_ci::profile_configuration::responder::SupportedProfiles;
use tutti_midi_ci_profiles::tutti_ump::Instant;

fn u7(n: u8) -> U7 {
    U7::new(n).unwrap()
}

fn main() {
    let identity = IdentityReply {
        manufacturer: ManufacturerId::try_from([u7(0), u7(0x21), u7(0x09)]).unwrap(),
        family_code: U14::from_le_bytes([1, 2]).unwrap(),
        family_member_code: U14::from_le_bytes([3, 4]).unwrap(),
        software_revision_level: SoftwareRevisionLevel::from([u7(5), u7(6), u7(7), u7(8)]),
    };
    let builder = Device::builder(identity, ReceivableMaximumSysExMessageSize::new(512).unwrap(), 8)
        .categories(Categories::PROFILE_CONFIGURATION).unwrap();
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
}
```

The [documentation of the crate](https://github.com/tutti-audio/tutti-midi-spec/blob/main/crates/tutti-midi-ci-profiles/src/lib.rs)
lists every Profile and its types. Build it with `cargo doc --open -p tutti-midi-ci-profiles`.

The crate is `no_std` (with `alloc`). The `serde` feature saves MPE zones and features. It needs
Rust 1.100 or later.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
