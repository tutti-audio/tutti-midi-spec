# Changelog

## Unreleased

- `Recipient` is `Serialize` and `Deserialize` with the `serde` feature.
- `receiver::Receiver::set_routed_channels` names in `Changes::routes` only a channel that has a routing, and a chase writes a routing only to a channel the record routes.
- `universal::Reader::read_packet` says what one whole UMP packet is (`universal::Packet`): a channel voice message with its channel, a Universal message, or a System Reset, which resets the reader.
- `receiver::Receiver::turn_voices_off` returns the pedals it lifted.
- `tuning::may_use_program` says whether a packet may read or write a tuning program.
- `universal::Reader::group` says which Group a reader takes.
- `receiver::Receiver::acting_channel` gives a channel's settings as they act, with a routed controller and its LSB at their start value.
- `mtc::Follower::mark_lost` gives up a source known to be gone, without waiting for its silence.
