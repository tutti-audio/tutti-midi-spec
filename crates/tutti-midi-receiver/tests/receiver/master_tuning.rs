//! The Master Tuning a receiver is given, as part of each channel's pitch.

use tutti_midi_set::Set;

use super::*;

fn every_channel() -> Set<MidiChannel> {
    MidiChannel::all().collect()
}

/// CA-025: the displacement of a channel is the sum of the Master Tuning and the Channel
/// Tuning (RPN 2, the MSB about 64), and Pitch Bend adds to it, so a channel's pitch and a
/// sounding note's carry all three.
#[test]
fn the_master_tuning_is_part_of_each_channels_pitch_and_each_notes() {
    let mut rig = Rig::new(POLY);
    rig.send(0, note_on(60));
    rig.send(0, registered(2, 67 << 25));
    let events = {
        rig.receiver
            .set_master_tuning(Semitones::new(2.0), every_channel());
        rig.receiver.events()
    };
    let moved = channel_pitches(&events);
    assert_eq!(moved.len(), 16);
    assert_eq!(moved[0], (0, 5.0));
    assert_eq!(moved[1], (1, 2.0));
    assert_eq!(rig.pitch(1), Some(65.0));
    // A later bend reports the sum.
    assert_eq!(channel_pitches(&rig.send(1, bend(u32::MAX))), [(1, 4.0)]);
    assert_eq!(rig.channel_pitch(1), 4.0);
}

/// CA-025: the message does not shift the notes of a key-based instrument, so a channel left
/// out keeps its pitch. One that leaves the tuned channels is told its pitch moved back.
#[test]
fn a_channel_the_master_tuning_leaves_out_keeps_its_pitch() {
    let mut rig = Rig::new(POLY);
    let melodic: Set<MidiChannel> = MidiChannel::all()
        .filter(|channel| channel.get() != 9)
        .collect();
    let events = {
        rig.receiver
            .set_master_tuning(Semitones::new(12.0), melodic);
        rig.receiver.events()
    };
    let moved = channel_pitches(&events);
    assert_eq!(moved.len(), 15);
    assert!(
        moved
            .iter()
            .all(|&(channel, pitch)| channel != 9 && pitch == 12.0)
    );
    assert_eq!(rig.channel_pitch(9), 0.0);
    assert_eq!(rig.receiver.master_tuning(channel(9)).get(), 0.0);
    assert_eq!(rig.receiver.master_tuning(channel(0)).get(), 12.0);

    let without_0: Set<MidiChannel> = melodic
        .iter()
        .filter(|channel| channel.get() != 0)
        .collect();
    let events = {
        rig.receiver
            .set_master_tuning(Semitones::new(12.0), without_0);
        rig.receiver.events()
    };
    assert_eq!(channel_pitches(&events)[0], (0, 0.0));
}

/// A reset returns the Master Tuning to A440.
#[test]
fn a_reset_returns_the_master_tuning_to_a440() {
    let mut rig = Rig::new(POLY);
    rig.receiver
        .set_master_tuning(Semitones::new(1.0), every_channel());
    let copy = rig.receiver.clone();
    assert_eq!(copy.channel_pitch(channel(0)).get(), 1.0, "a copy keeps it");
    rig.receiver.reset();
    assert_eq!(rig.channel_pitch(0), 0.0);
}
