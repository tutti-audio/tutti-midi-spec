# Changelog

## Unreleased

- `receiver::Checkpoint::forget_instrument` forgets all the target was sent, its Master settings among it: the next chase writes all the source was told.
- A chase writes what a routed controller had on its own job ahead of its Controller Destination Setting, where the target does not route it yet; before, the target kept its own value.
- `receiver::Checkpoint::for_unknown_instrument` makes the record of an instrument that another song may have left anywhere. A chase to it also writes the Master settings the source was told at the value they start with: volume and balance for each of the two device IDs, fine and coarse tuning. `new` in its place gives no error and no count. It writes the tunings, Scale/Octave Tunings, pressure routings and DLS messages the source was told, and sends a DLS On, which puts the channels back, again where the record was sent fewer of them (`chase_put_backs_paced` writes only that and the channels' own). `Receiver::count_put_back` and `set_put_backs` are for a layer over this one. `chase_messages` grows.
- `Recipient` is `Serialize` and `Deserialize` with the `serde` feature.
- `receiver::Receiver::set_routed_channels` names in `Changes::routes` only a channel that has a routing, and a chase writes a routing only to a channel the record routes.
- `universal::Reader::read_packet` says what one whole UMP packet is (`universal::Packet`): a channel voice message with its channel, a Universal message, or a System Reset, which resets the reader.
- `receiver::Receiver::turn_voices_off` returns the pedals it lifted.
- `tuning::may_use_program` says whether a packet may read or write a tuning program.
- `universal::Reader::group` says which Group a reader takes.
- `receiver::Receiver::acting_channel` gives a channel's settings as they act, with a routed controller and its LSB at their start value.
- `mtc::Follower::mark_lost` gives up a source known to be gone, without waiting for its silence.
