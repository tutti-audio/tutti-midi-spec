# Changelog

## Unreleased

- `modulation_depth_range::to_data_entry` writes every range the data carries: it clamped at 127 semitones, and a range of 127.99 came back as 127.00.
- **Breaking:** `SWITCH_CONTROLLERS` is `control_change::SWITCH_CONTROLLERS`, and no longer in `receiver`, so that it is there without the `receiver` feature.
- **Breaking:** `receiver::Note` has a new field, `portamento_source`: the key a Portamento Control named for the strike.
- `sysex::FRAMING_BYTES` is the two bytes around a System Exclusive message.
- `transport::Follower::mark_stopped` takes a source that was marked lost for one that stopped, and `is_lost` says whether one is. A Start that waits for its clock now starts at beat 0 also when a Continue or a Song Position Pointer then shows that the lost source had stopped; it started where the source was last heard.
- `receiver::Receiver`, behind the `receiver` feature: which notes of the sixteen channels sound and how each moves (keys down, damper and Sostenuto, the All Notes Off and All Sound Off messages, the Omni, Poly and Mono modes, the Legato Footswitch, Portamento On/Off and Portamento Control, Reset All Controllers). It needs `alloc`, and allocates in `new` and in a clone only; without the feature the crate still needs none.
- Breaking: the `gm2` module is now in the `tutti-general-midi` crate. `PitchBendSensitivity::range` is a `const fn`.
- `U7` from a `tutti_units::Velocity` and back, through `RoundFrom`.
- `MidiChannel::one_based`, `channel_mode::Mode::is_omni_on`, `sysex::eight_bit::{whole_groups, decoded_so_far}`, and `U7` from a `U4` or a `NoteNumber` (which is one from any `U7`).
- Breaking: `system::Message::TIMING_CLOCKS_PER_QUARTER_NOTE` is a `u8`, the size of the fields it fills, where it was a `u32`.
- `sysex::eight_bit` carries 8-bit data in 7-bit bytes (File Dump, Mcoded7). `IdentityReply` and `ManufacturerId` read and write their wire forms (`to_bytes`, `from_bytes`, `wire_bytes`, `split_first`), `SoftwareRevisionLevel` its bytes, and `U7::array` checks a fixed field.
- `U7::split_first` and `split_first_chunk`, `U14` and `U21` `split_first_le_bytes` and `split_first_be_bytes`, and `U28::split_first_le_bytes` read a value from the front of a byte slice.
- `data_format::first_non_seven_bit` (from `tutti_ump::sysex7`) and `data_format::cuts_system_exclusive`.
- Breaking: `IdentityReply::family_code` and `family_member_code` are `U14`, as the MIDI 1.0 Detailed Specification defines them (14 bits, LSB first), where they were `[U7; 2]`. The wire bytes are unchanged. With the `serde` feature each is one number, where it was an array of two: `"family_code":[1,0]` is now `"family_code":1`. Saved state written before this change does not read back; rewrite the two fields as the number `lsb + 128 * msb`.
