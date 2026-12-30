# Changelog

## Unreleased

### Changes

- **Breaking:** a strike's note has a new field, `portamento_source`: the key a Portamento Control named.
- **Breaking:** a `Receiver` follows per-note messages for the notes of twice as many note numbers as `channel_notes` has notes, not of all 2 048, and takes much less memory. A note that starts past that drops the notes of one number whose notes have all been let go by key and pedal, the one whose last start or let-go is longest ago, as `NoteEvent::Dropped` with `released: true`.
- `Receiver::turn_voices_off` sets CC 64 and 66 to off where they were on, as it lifts the pedals, and names them in its changes. The layers above do the same.
- `Changes::channels` also names each channel whose setting a call changed (`turn_voices_off`, `reset_controllers`, `set_pitch_bend_sensitivity`), and the channel of a Control Change `translate` takes up.

### Additions

- `PerNoteState::with_notes` makes a per-note state with room for a number of notes, where `new` has room on every note number.
- `Receiver::turn_voices_off` returns the pedals it lifted, as `LiftedPedals`: the damper and the sostenuto, each with its channels.
- `Receiver::managed_by` gives the channels a Manager Channel manages.
- `ChannelSettings::copy_controller` takes a controller's value from other settings, with the other half of its pair.
- `ChannelSettings::pressure_value` and `pitch_bend_value` give channel pressure and the Pitch Bend as the values of their messages.
