use tutti_midi1::MidiChannel;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_ump::channel_voice::NoteVelocity;
use tutti_ump::midi2;
use tutti_ump::{Address, Message, MidiGroup, Ump};

use super::Tick;
#[cfg(doc)]
use super::Track;

/// What a channel voice packet does to a key.
pub(crate) enum NoteEdge {
    /// A note starts, at its MIDI 2.0 velocity (a MIDI 1.0 Note On is translated).
    On(NoteNumber, NoteVelocity),
    /// A note ends.
    Off(NoteNumber),
}

/// The key a Note On or Note Off packet names, in either protocol. A MIDI 1.0 Note On at
/// velocity 0 is an off, a MIDI 2.0 one an on, as in [`Ump::is_note_off`].
pub(crate) fn note_edge(ump: Ump) -> Option<(Address, NoteEdge)> {
    let off = ump.is_note_off();
    match ump.decode().ok()? {
        Message::Midi1ChannelVoice(
            address,
            tutti_midi1::channel_voice::ChannelVoice::NoteOn { note, .. }
            | tutti_midi1::channel_voice::ChannelVoice::NoteOff { note, .. },
        )
        | Message::Midi2ChannelVoice(address, midi2::ChannelVoice::NoteOff { note, .. })
            if off =>
        {
            Some((address, NoteEdge::Off(note)))
        }
        Message::Midi1ChannelVoice(
            address,
            voice @ tutti_midi1::channel_voice::ChannelVoice::NoteOn { .. },
        ) => match midi2::ChannelVoice::try_from(voice) {
            Ok(midi2::ChannelVoice::NoteOn { note, velocity, .. }) => {
                Some((address, NoteEdge::On(note, velocity)))
            }
            _ => None,
        },
        Message::Midi2ChannelVoice(address, midi2::ChannelVoice::NoteOn { note, velocity, .. }) => {
            Some((address, NoteEdge::On(note, velocity)))
        }
        _ => None,
    }
}

/// The notes of `packets`, a Note On paired with its Note Off, in order of
/// onset and then `(group, channel, note)`: the pairing of [`Track::notes`]
/// and [`crate::clip::Sequence::notes`].
pub(crate) fn pair_notes(
    packets: impl Iterator<Item = (Tick, Ump)>,
) -> impl ExactSizeIterator<Item = PairedNote> {
    use std::collections::BTreeMap;

    let mut held: BTreeMap<(MidiGroup, MidiChannel, NoteNumber), Vec<(Tick, NoteVelocity)>> =
        BTreeMap::new();
    let mut out: Vec<PairedNote> = Vec::new();

    for (tick, ump) in packets {
        let Some((address, edge)) = note_edge(ump) else {
            continue;
        };
        let Address { group, channel } = address;
        match edge {
            NoteEdge::Off(note) => {
                if let Some((start, velocity)) =
                    held.get_mut(&(group, channel, note)).and_then(Vec::pop)
                {
                    out.push(PairedNote {
                        group,
                        channel,
                        note,
                        velocity,
                        start,
                        end: tick.max(start),
                    });
                }
            }
            // A MIDI 2.0 Note On at velocity 0 is neither a start nor an end.
            NoteEdge::On(note, velocity) if velocity.get() > 0 => {
                held.entry((group, channel, note))
                    .or_default()
                    .push((tick, velocity));
            }
            NoteEdge::On(..) => {}
        }
    }

    // Onset order, then key, so simultaneous notes have a stable order
    // rather than one that depends on when their Note Offs arrived.
    out.sort_by_key(|n| (n.start, n.group, n.channel, n.note));
    out.into_iter()
}

/// A note paired from its Note On and Note Off ([`Track::notes`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairedNote {
    /// The UMP group (0 for an SMF). Part of the pairing key: groups are
    /// independent 16-channel spaces.
    pub group: MidiGroup,
    /// The channel.
    pub channel: MidiChannel,
    /// The key.
    pub note: NoteNumber,
    /// The Note On velocity at MIDI 2.0 width: a MIDI 1.0 velocity is translated
    /// by the specification's scaling, so this is lossless in both directions.
    pub velocity: NoteVelocity,
    /// Where the note starts.
    pub start: Tick,
    /// Where it ends; not before `start`.
    pub end: Tick,
}
