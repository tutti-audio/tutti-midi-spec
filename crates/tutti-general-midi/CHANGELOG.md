# Changelog

## Unreleased

- `receiver::Checkpoint::forget_instrument` and `mpe::Checkpoint::forget_instrument` forget all the target was sent, its zones and System messages among it: the next chase writes all the source was told.
- A chase no longer gives bank 121/0 to a Member Channel of a Mono Mode zone that was told a program and no bank.
- `receiver::Checkpoint::for_unknown_instrument` and `mpe::Checkpoint::for_unknown_instrument` make the record of an instrument that another song may have left anywhere. `new` in their place gives no error and no count. A chase to it writes all the source was told, the reverb and chorus parameters at their start values among it, and a zone the source was told of is turned off and set up as the source has it. A message that put values back (GM System On or Off, a System Reset to an MPE receiver, an MPE Configuration Message) and of which the record was sent fewer goes ahead of what followed it, once: a System Reset is never sent, and a GM message stands for it. Such a GM message silences all that sounds, and General MIDI gives an instrument 100 ms after a System On; the chase does not wait, so pace it with `chase_paced`. A record follows one source; `reset` starts that source over. A second chase to the same place sends nothing: a System Off that a chase sends asks no second return, a member of a zone is sent the program it was told, program 0 too, and a zone's channel is sent no per-note message. **Breaking:** `receiver::ChaseRecord` requires `walk_sent_off` and `end_walk`. `chase_put_backs_paced` writes only these messages. `chase_messages` grows.
- **Breaking:** a device with no General MIDI (`receiver::Modes::Own`) ignores a Controller Destination Setting: its controllers do their own jobs and no routing moves its notes.
- `receiver::Receiver::turn_voices_off` and `mpe::Receiver::turn_voices_off` return the pedals they lifted.
- After `mpe::Receiver::system_reset`, `mpe::Changes::reset` names every channel.
- `pan::stereo_position_from_msb` takes a 7-bit pan, and `mpe::Receiver::chase_in` chases to a given Group.
- `mpe::Receiver::receive_ump` and `mpe::Checkpoint::record_sent_ump` take a whole UMP packet of a `universal::Reader`'s Group: channel voice messages of both protocols, Universal messages and System Reset.
- **Breaking:** a note's id is `Hash`, as `tutti-midi-receiver` asks: it finds a note by its id without walking the notes.
- `receiver::Modes::GeneralMidiWithOwnStart`: General MIDI's rules act from power-up, and the device starts with settings of its own. GM System On gives General MIDI's start and GM System Off returns to the device's own, with the rules still acting. With Level 1 or Lite, Bank Select is ignored from power-up.
