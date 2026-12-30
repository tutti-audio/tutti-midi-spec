# Changelog

## Unreleased

- `receiver::Checkpoint::for_unknown_instrument` and `mpe::Checkpoint::for_unknown_instrument` make the record of an instrument that another song may have left anywhere. `new` in their place gives no error and no count. The reverb and chorus parameters are compared by value alone.
- **Breaking:** a device with no General MIDI (`receiver::Modes::Own`) ignores a Controller Destination Setting: its controllers do their own jobs and no routing moves its notes.
- `receiver::Receiver::turn_voices_off` and `mpe::Receiver::turn_voices_off` return the pedals they lifted.
- After `mpe::Receiver::system_reset`, `mpe::Changes::reset` names every channel.
- `pan::stereo_position_from_msb` takes a 7-bit pan, and `mpe::Receiver::chase_in` chases to a given Group.
- `mpe::Receiver::receive_ump` and `mpe::Checkpoint::record_sent_ump` take a whole UMP packet of a `universal::Reader`'s Group: channel voice messages of both protocols, Universal messages and System Reset.
- **Breaking:** a note's id is `Hash`, as `tutti-midi-receiver` asks: it finds a note by its id without walking the notes.
- `receiver::Modes::GeneralMidiWithOwnStart`: General MIDI's rules act from power-up, and the device starts with settings of its own. GM System On gives General MIDI's start and GM System Off returns to the device's own, with the rules still acting. With Level 1 or Lite, Bank Select is ignored from power-up.
