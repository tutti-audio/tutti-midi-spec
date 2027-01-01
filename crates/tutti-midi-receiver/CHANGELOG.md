# Changelog

## Unreleased

### Changes

- **Breaking:** `ChaseRecord` has a new required method, `record_put_backs`, so a record of your own, also of a layer above, must keep what it is given with the record it wraps.
- **Breaking:** a strike's note has a new field, `portamento_source`: the key a Portamento Control named.
- **Breaking:** a `Receiver` follows per-note messages for the notes of twice as many note numbers as `channel_notes` has notes, not of all 2 048, and takes much less memory. A note that starts past that drops the notes of one number whose notes have all been let go by key and pedal, the one whose last start or let-go is longest ago, as `NoteEvent::Dropped` with `released: true`.
- `Receiver::turn_voices_off` sets CC 64 and 66 to off where they were on, as it lifts the pedals, and names them in its changes. The layers above do the same.
- `Changes::channels` also names each channel whose setting a call changed (`turn_voices_off`, `reset_controllers`, `set_pitch_bend_sensitivity`), and the channel of a Control Change `translate` takes up.

### Additions

- `Receiver::forget_instrument` and `Checkpoint::forget_instrument` forget all the target was sent, as something else may have sent to it since: the record is then that of `for_unknown_instrument`. The next chase also sends again the messages that reset values, such as Reset All Controllers, which `reset` would take the target to have had.
- `Checkpoint::for_unknown_instrument` makes the record of an instrument that another song may have left anywhere: a chase to it writes all the source was told, also at the value a receiver starts with. `Checkpoint::new` records an instrument at its start, so a player that is connected to one and takes `new` can leave those out (the Pitch Bend at its centre, no channel pressure, the mode the channel is in, what a Reset All Controllers put back), with no error and no count. What put several values back, a Reset All Controllers or a Per-Note Management reset, is sent again ahead of the values where the record was sent fewer of them than the source was told, and so is a Bank Select that waits for its Program Change. What the source never was told stays as the instrument has it, except where the chase writes there for another reason. A record follows one source. `chase_messages` grows, here and in the layers above, which are built on it.
- `Receiver::was_told_program` says whether a message gave a channel its program.
- `PutBack` and `PutBacks` count the messages that put values back, by kind and in order. `Receiver::put_backs`, `count_put_back`, `set_put_backs` and `chase_put_backs_paced` give them to the layers above. `Receiver::has_unknown_start` says which of the two a record is.
- A chase writes both halves of an RPN and of an NRPN, the kind that came last after the other, where it wrote the number selected. A half the target has and the source lacks is written as 127.
- `PerNoteState::with_notes` makes a per-note state with room for a number of notes, where `new` has room on every note number.
- `Receiver::turn_voices_off` returns the pedals it lifted, as `LiftedPedals`: the damper and the sostenuto, each with its channels.
- `Receiver::managed_by` gives the channels a Manager Channel manages.
- `ChannelSettings::copy_controller` takes a controller's value from other settings, with the other half of its pair.
- `ChannelSettings::pressure_value` and `pitch_bend_value` give channel pressure and the Pitch Bend as the values of their messages.
