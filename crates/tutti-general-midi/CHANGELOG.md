# Changelog

## Unreleased

- **Breaking:** a note's id is `Hash`, as `tutti-midi-receiver` asks: it finds a note by its id without walking the notes.
- `receiver::Modes::GeneralMidiWithOwnStart`: General MIDI's rules act from power-up, and the device starts with settings of its own. GM System On gives General MIDI's start and GM System Off returns to the device's own, with the rules still acting. With Level 1 or Lite, Bank Select is ignored from power-up.
