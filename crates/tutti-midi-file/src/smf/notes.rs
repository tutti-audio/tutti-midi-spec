use alloc::vec::Vec;
use tutti_midi1::MidiChannel;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_ump::midi2;
use tutti_ump::midi2::Velocity;
use tutti_ump::{Address, Group, Message, Ump};

use super::Tick;
#[cfg(doc)]
use crate::smf::track::Track;

/// What a channel voice packet does to a key.
pub(crate) enum NoteEdge {
    /// A note starts, at its MIDI 2.0 velocity (a MIDI 1.0 Note On is translated).
    On(NoteNumber, Velocity),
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
            tutti_midi1::channel_voice::Message::NoteOn { note, .. }
            | tutti_midi1::channel_voice::Message::NoteOff { note, .. },
        )
        | Message::Midi2ChannelVoice(address, midi2::ChannelVoice::NoteOff { note, .. })
            if off =>
        {
            Some((address, NoteEdge::Off(note)))
        }
        Message::Midi1ChannelVoice(
            address,
            voice @ tutti_midi1::channel_voice::Message::NoteOn { .. },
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
/// and [`crate::clip::SequenceData::notes`].
pub(crate) fn pair_notes(
    packets: impl Iterator<Item = (Tick, Ump)>,
) -> impl ExactSizeIterator<Item = Note> {
    use alloc::collections::BTreeMap;

    let mut kept: BTreeMap<(Group, MidiChannel, NoteNumber), Vec<(Tick, Velocity)>> =
        BTreeMap::new();
    let mut out: Vec<Note> = Vec::new();

    for (tick, ump) in packets {
        let Some((address, edge)) = note_edge(ump) else {
            continue;
        };
        let Address { group, channel } = address;
        match edge {
            NoteEdge::Off(note) => {
                if let Some((start, velocity)) =
                    kept.get_mut(&(group, channel, note)).and_then(Vec::pop)
                {
                    out.push(Note {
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
                kept.entry((group, channel, note))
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

/// A note: a Note On together with the Note Off that ends it, as returned by
/// [`Track::notes`] and
/// [`clip::SequenceData::notes`](crate::clip::SequenceData::notes).
///
/// SMF 1.0 section 2.2 pairs a Note On with its Note Off in the track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note {
    /// The UMP Group; always the first Group for an SMF. Notes on different
    /// Groups are different notes, because each Group has its own 16 channels.
    pub group: Group,
    /// The channel.
    pub channel: MidiChannel,
    /// The key.
    pub note: NoteNumber,
    /// The Note On velocity as a 16-bit MIDI 2.0 value. A MIDI 1.0 velocity is
    /// scaled up by the rule in the MIDI 2.0 specification, and scaling it back
    /// down gives the original.
    pub velocity: Velocity,
    /// The tick of the Note On.
    pub start: Tick,
    /// The tick of the Note Off; never before `start`.
    pub end: Tick,
}
