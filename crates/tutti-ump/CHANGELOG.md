# Changelog

## Unreleased

- `translation::Translator::selection` returns the halves of the RPN and of the NRPN a channel was given, and which kind came last, as a `ParameterSelection`.
- **Breaking:** `sender::Record::release`, `release_count` and `for_each_release` lift every pedal and switch left down, CC 64 to 69, where they lifted the three that may keep a note sounding. `Record::max_releases` is the capacity and 6 × 256. A `sender::Relay` still lifts three; `Message::can_release` and what `pending` counts for a refused message are about those three.
- **Breaking:** a `sender::Sender` follows the Legato Footswitch (CC 68) too: it puts it back at `release`, at a Stop and before a Reset All Controllers, and its `max_releases` is 256 more.
- `Message::can_release` says whether a message can end a note or lift a pedal: a Note Off, a lift of the damper, the sostenuto or Hold 2, a Channel Mode message that ends notes or Reset All Controllers, and System Reset.
- `sender::Record::release_pending` offers only what is pending, where `release` offers all, so one refused Note Off ends one note.
- `sender::Record::remaining_capacity` says how many Note Ons `send` takes before it refuses one, the places of silenced notes counted.
- `sender::Record::pending` says how many Note Offs and pedal lifts wait because the output refused them, or refused a message that would have ended the same: a Note Off, All Notes Off, All Sound Off, a mode message, a System Reset, a pedal lift or a Reset All Controllers.
- `byte_stream::Pushed::not_sent` counts the packets that will never be sent after a push.
- `translation::Translator::push` returns a `Pushed`: the packet, `Kept` for a part of a later message, or `Discarded` for one nothing comes of (a Data Entry with no parameter selected, an ignored MIDI 2.0 Control Change), which is no loss: `losses` counts what it did. `Pushed::packet` gives what `push` gave before.
- `sender::Record::release_count` says how many messages a release gives now, and `Record::release` offers them and forgets what the output takes, without making a new record.
- `sender::NoteSender`: a control put back that the output refuses now waits, as a Note Off does, and the next `send` and `flush` offer it again, after the Note Offs. This holds after a Stop, a Reset All Controllers, a System Reset that the output refuses, and `release`. A control the source moves again waits no longer.
- **Breaking:** `NoteSender::pending_offs` is `NoteSender::pending`, and counts the controls that wait with the Note Offs.
