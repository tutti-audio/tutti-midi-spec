# Changelog

## Unreleased

- `receiver::Receiver::turn_voices_off` returns the pedals it lifted.
- `tuning::may_use_program` says whether a packet may read or write a tuning program.
- `universal::Reader::group` says which Group a reader takes.
- `receiver::Receiver::acting_channel` gives a channel's settings as they act, with a routed controller and its LSB at their start value.
- `mtc::Follower::mark_lost` gives up a source known to be gone, without waiting for its silence.
