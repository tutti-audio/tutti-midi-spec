# tutti-midi-receiver

[![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![rust 1.100+](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](../../Cargo.toml)
[![CI](https://github.com/tutti-audio/tutti-midi-spec/actions/workflows/ci.yml/badge.svg)](https://github.com/tutti-audio/tutti-midi-spec/actions/workflows/ci.yml)

Keep track of what MIDI messages have said: the notes sounding, the knobs and the pedals.

A synthesizer must remember which keys are down and where every knob is. This crate does that
remembering and makes no sound.

- Say which notes start, change pitch and stop.
- Remember knobs, pedals, the pitch wheel and settings on each of 16 channels.
- Follow the pitch and pressure of each single note.
- Save that memory and put it back, to jump within a recording.

## Example

```toml
[dependencies]
tutti-midi-receiver = { git = "https://github.com/tutti-audio/tutti-midi-spec" }
```

Middle C is played on the first channel:

```rust
use core::num::NonZeroUsize;
use tutti_midi_receiver::midi1::channel_voice::NoteNumber;
use tutti_midi_receiver::midi1::{MidiChannel, U7, receiver as midi1};
use tutti_midi_receiver::tutti_ump::Group;
use tutti_midi_receiver::tutti_ump::midi2::{ChannelVoice, Velocity};
use tutti_midi_receiver::tutti_units::{Cents, Semitones};
use tutti_midi_receiver::{Config, InitialValues, Receiver};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let start = InitialValues {
        volume: U7::new(100).unwrap(),
        pan: U7::new(64).unwrap(),
        expression: U7::MAX,
        reverb_send: U7::new(40).unwrap(),
        chorus_send: U7::MIN,
        bend_range: Semitones::new(2.0),
        modulation_range: Cents::new(50.0),
    };
    let notes = midi1::Config::new(NonZeroUsize::new(16).ok_or("no notes")?);
    let config = Config::new(notes, start, Semitones::new(48.0));
    let mut receiver = Receiver::<u32>::new(Group::MIN, config);

    let key = NoteNumber::new(60).ok_or("no key")?;
    let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    // You choose the id, here 1, that the note is known by.
    let received = receiver.receive(MidiChannel::MIN, on, 1, |_| None);
    assert_eq!(received.note, Some(1));
    Ok(())
}
```

The crate is `no_std` (with `alloc`). It needs Rust 1.100 or later; that minimum is raised only
in a minor release.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.
