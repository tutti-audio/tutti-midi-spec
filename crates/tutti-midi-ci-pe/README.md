# tutti-midi-ci-pe

[![crates.io](https://img.shields.io/crates/v/tutti-midi-ci-pe.svg)](https://crates.io/crates/tutti-midi-ci-pe)
[![docs.rs](https://docs.rs/tutti-midi-ci-pe/badge.svg)](https://docs.rs/tutti-midi-ci-pe)
[![license](https://img.shields.io/crates/l/tutti-midi-ci-pe.svg)](#license)

Read and write the standard MIDI-CI Property Exchange Resources, such as ResourceList, DeviceInfo, ChannelList, JSONSchema, the mode, program and controller lists, and State, as Rust types. (The Resources are specified in M2-103 sections 8 to 14 and in M2-105 to M2-109, M2-111, M2-112 and M2-117.)

To read and write a device's Resources, use a `initiator::Initiator`: it makes checked Get, Set and Subscribe calls, walks paginated lists and keeps the data of a Subscription. To publish your own, put them in a `store::Store` and serve them with a `responder::Responder`, which also tells subscribers what changes. A device's states are saved with `initiator::Initiator::get_state` as a `SavedState`, which `initiator::Initiator::restore_state` sends back to the device it came from only.

Neither type sends or receives anything, and neither reads the system clock. You pass in each incoming message and the current time, and send the messages they return.

It builds on [`tutti-midi-ci`](https://docs.rs/tutti-midi-ci), whose messages carry one chunk of an Inquiry or Reply each. This crate owns the transaction: the header, the reassembly of the chunks and the `transaction::Initiator`.

## Features

- `serde`: `Serialize` and `Deserialize` on `SavedState`, read back through its check.

## Example

Starting a `Initiator`: the first action it returns is the Capabilities Inquiry
to send to the peer.

```
use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
use tutti_midi_ci::Muid;
use tutti_midi_ci::property_exchange::SimultaneousRequests;
use tutti_midi_ci::property_exchange::Capabilities;
use tutti_midi_ci_pe::chunk::{BufferLimit, ReassemblyLimits, MessageLimit};
use tutti_midi_ci_pe::encoding::BodyLimit;
use tutti_midi_ci_pe::transaction::Settings;
use tutti_midi_ci_pe::{Initiator, initiator};
use tutti_ump::Instant;

let settings = Settings {
    capabilities: Capabilities::new(SimultaneousRequests::new(4).unwrap()),
    receivable_maximum_sysex_message_size: ReceivableMaximumSysExMessageSize::new(512).unwrap(),
    reassembly: ReassemblyLimits {
        streams: MessageLimit::new(8).unwrap(),
        bytes: BufferLimit::new(1 << 16).unwrap(),
    },
    body_limit: BodyLimit::new(1 << 16).unwrap(),
};
// Instants are measured from an origin you choose, here the moment the program starts.
let origin = std::time::Instant::now();
let now = Instant::from_micros(origin.elapsed().as_micros() as u64);
let mut out: Vec<initiator::Action> = Vec::new();
let initiator = Initiator::new(
    Muid::new(1).unwrap(),
    Muid::new(2).unwrap(),
    settings,
    now,
    &mut out,
);
assert!(matches!(out.as_slice(), [initiator::Action::Send(_)]));
// Nothing is waiting on time yet beyond the Inquiry's reply.
assert!(initiator.deadline().is_some());
```

Part of [tutti-midi-spec](https://github.com/tutti-audio/tutti-midi-spec): the MIDI specification crates for Rust.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
