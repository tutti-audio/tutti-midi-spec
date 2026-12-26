# tutti-midi-ci-pe

[![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![rust 1.100+](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](https://github.com/tutti-audio/tutti-midi-spec/blob/main/Cargo.toml)

Read and change another instrument's settings over a MIDI cable.

- Ask a device what it is, what sounds it has and what its knobs are set to.
- Change its settings, and be told when they change.
- Save its whole sound and send it back later, to the same model and version.
- Answer all of the above as a device of your own.

This is *Property Exchange*, part of *MIDI-CI* (MIDI Capability Inquiry). It sends nothing and reads no clock: you carry its messages and pass it the time.

## Example

```toml
[dependencies]
tutti-midi-ci-pe = { git = "https://github.com/tutti-audio/tutti-midi-spec" }
```

A keyboard reads one setting of a synth and turns it off. The two devices are in one program here, so `talk` stands in for the cable:

```rust
use tutti_midi_ci_pe::chunk::{BufferLimit, MessageLimit, ReassemblyLimits};
use tutti_midi_ci_pe::encoding::BodyLimit;
use tutti_midi_ci_pe::property::{Data, Text};
use tutti_midi_ci_pe::resource::device_info::Info;
use tutti_midi_ci_pe::tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
use tutti_midi_ci_pe::tutti_midi1::sysex::ManufacturerId;
use tutti_midi_ci_pe::tutti_midi1::{U7, U14};
use tutti_midi_ci_pe::resource::{Defined, resource_list};
use tutti_midi_ci_pe::tutti_midi_ci::Muid;
use tutti_midi_ci_pe::tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
use tutti_midi_ci_pe::tutti_midi_ci::message::{Decoded, Message};
use tutti_midi_ci_pe::tutti_midi_ci::property_exchange::{Capabilities, SimultaneousRequests};
use tutti_midi_ci_pe::tutti_ump::Instant;
use tutti_midi_ci_pe::{Initiator, Responder, Store, initiator, inquiry, responder, transaction};

// Carries messages between the two devices until neither has more to say.
// Returns what the keyboard learned on the way.
fn talk(
    keyboard: &mut Initiator,
    synth: &mut Responder,
    store: &mut Store,
    mut from_keyboard: Vec<initiator::Action>,
) -> Vec<initiator::Event> {
    let now = Instant::from_micros(0);
    let mut heard = Vec::new();
    while !from_keyboard.is_empty() {
        let mut from_synth: Vec<responder::Action> = Vec::new();
        for action in from_keyboard.drain(..) {
            match action {
                initiator::Action::Send(message) => {
                    synth.on_message(store, &Decoded::Message(message), now, &mut from_synth)
                }
                initiator::Action::Event(event) => heard.push(*event),
                _ => {}
            }
        }
        for action in from_synth {
            if let responder::Action::Send(message) = action {
                keyboard.on_message(&Decoded::Message(message), now, &mut from_keyboard);
            }
        }
    }
    heard
}

fn main() {
    // The synth has one setting: whether its own keys play its own sounds.
    let text = |t: &str| Text::try_from(t).unwrap();
    let identity = IdentityReply {
        manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), U7::MIN, U7::MIN]).unwrap(),
        family_code: U14::MIN,
        family_member_code: U14::MIN,
        software_revision_level: SoftwareRevisionLevel::from([U7::MIN; 4]),
    };
    // Every device says what it is, with the ids its MIDI-CI Discovery sends.
    let device_info = Info::new(identity, text("Acme"), text("Synths"), text("One"), text("1.0"));
    let mut store = Store::new(device_info);
    store.declare(resource_list::Entry::standard(Defined::LocalOn).build().unwrap()).unwrap();
    store.put(None, Data::LocalOn(true)).unwrap();

    // Each device picked a random address, its MUID.
    let (keyboard_muid, synth_muid) = (Muid::new(1).unwrap(), Muid::new(2).unwrap());
    let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    let capabilities = Capabilities::new(SimultaneousRequests::new(4).unwrap());
    let reassembly = ReassemblyLimits {
        streams: MessageLimit::new(8).unwrap(),
        bytes: BufferLimit::new(1 << 16).unwrap(),
    };
    let body_limit = BodyLimit::new(1 << 16).unwrap();

    let mut synth = Responder::new(
        synth_muid,
        responder::Settings { capabilities, reassembly, body_limit, max_subscriptions: 16 },
    );
    // MIDI-CI Discovery told the synth who the keyboard is.
    synth.add_peer(keyboard_muid, size);

    // The keyboard introduces itself and asks what the synth has.
    let now = Instant::from_micros(0);
    let mut out = Vec::new();
    let mut keyboard = Initiator::new(
        keyboard_muid,
        synth_muid,
        transaction::Settings {
            capabilities,
            receivable_maximum_sysex_message_size: size,
            reassembly,
            body_limit,
        },
        now,
        &mut out,
    );
    talk(&mut keyboard, &mut synth, &mut store, out);
    let list = keyboard.resource_list().expect("the synth sent its list");
    assert!(list.entry(&Defined::LocalOn).is_some());

    // "Is local control on?"
    let target = inquiry::Target::try_from(Defined::LocalOn).unwrap();
    let mut out = Vec::new();
    keyboard.get(&inquiry::Get::new(target.clone()), now, &mut out).unwrap();
    let heard = talk(&mut keyboard, &mut synth, &mut store, out);
    assert!(matches!(
        &heard[..],
        [initiator::Event::Get { result: Ok(Data::LocalOn(true)), .. }]
    ));

    // "Turn it off."
    let mut out = Vec::new();
    let off = inquiry::Set::full(target.clone(), Data::LocalOn(false)).unwrap();
    keyboard.set(&off, now, &mut out).unwrap();
    talk(&mut keyboard, &mut synth, &mut store, out);
    assert_eq!(store.get(&target), Some(&Data::LocalOn(false)));
}
```

The crate page says which type to use for what. Build it with `cargo doc --open -p tutti-midi-ci-pe`.

Part of [tutti-midi-spec](https://github.com/tutti-audio/tutti-midi-spec). The crate is `no_std` with `alloc` and needs Rust 1.100 or later. The optional `serde` feature saves and loads a saved sound.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
