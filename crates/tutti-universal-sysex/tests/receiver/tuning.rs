//! The MIDI Tuning Standard on the notes: the tuning programs, Tuning Program and Bank Select
//! (RPN 3 and 4), Single Note Tuning Change and Scale/Octave Tuning, and what each says to a
//! note that sounds and one that starts.

use tutti_midi1::channel_voice::Message as Midi1;
use tutti_ump::Message;
use tutti_units::Losses;
use tutti_universal_sysex::tuning::{KeyTable, Name};

use super::*;

/// MTS, Single Note Tuning Change (real time, `08 02`, no bank; page 2): bank 0 is the one
/// without a bank byte. `3D 00 00` for key 60 is note 61's pitch: a semitone up. "No change"
/// for another key leaves it where it was. A note struck afterwards on a channel that plays
/// program 0 of bank 0 has it.
#[test]
fn a_single_note_change_retunes_the_next_note_on_the_programs_channels() {
    let mut rig = Rig::new(config(poly(16)));
    let out = rig.universal(note_change(
        Timing::RealTime,
        None,
        0,
        &[
            key_change(60, frequency_data(61, 0)),
            key_change(62, FrequencyData::NO_CHANGE),
        ],
    ));
    assert!(out.is_empty(), "nothing sounds");
    assert_eq!(rig.strike_tuning(0, 60), 1.0);
    assert_eq!(rig.strike_tuning(3, 62), 0.0, "no change");
    assert_eq!(rig.strike_tuning(0, 61), 0.0, "another key");
}

/// MTS page 2: a sounding note a real-time change names is re-tuned instantly while it
/// continues to sound, with no new attack and no release, once, and only the notes of the key
/// on the channels that play the program.
///
/// Spec: mts/rx/real-time-note-change
#[test]
fn a_real_time_change_retunes_the_sounding_note_and_only_it() {
    let mut rig = Rig::new(config(poly(16)));
    rig.strike(0, 60);
    rig.strike(0, 64);
    rig.strike(1, 60);
    // Channel 1 plays program 1.
    rig.select(1, Rpn::TUNING_PROGRAM_SELECT, 1);
    let change = note_change(
        Timing::RealTime,
        Some(0),
        0,
        &[key_change(60, frequency_data(60, 0x1000))],
    );
    let out = rig.universal(change);
    assert_eq!(
        out,
        [Event::Retune {
            id: 1,
            key: Semitones::new(60.25)
        }]
    );
    assert_eq!(rig.pitch(1), Some(60.25));
    // Said again, nothing moves.
    assert!(rig.universal(change).is_empty());
}

/// A real-time message moves the notes it reaches and no other: a change of one program, a
/// Scale/Octave Tuning of one channel and a selection on one channel each leave another
/// channel's sounding note where it was, though a non-real-time message has since stored
/// something else for it.
///
/// Spec: mts/rx/non-real-time-change, mts/rx/scale-octave-real-time
#[test]
fn a_real_time_message_brings_nothing_to_a_note_it_does_not_reach() {
    // Channel 1 plays program 1, which a non-real-time change then moves, and takes a
    // non-real-time offset too.
    let pending = || {
        let mut rig = Rig::new(config(poly(16)));
        rig.select(1, Rpn::TUNING_PROGRAM_SELECT, 1);
        rig.strike(0, 60);
        rig.strike(1, 60);
        rig.universal(note_change(
            Timing::NonRealTime,
            Some(0),
            1,
            &[key_change(60, frequency_data(62, 0))],
        ));
        rig.universal(scale_octave(Timing::NonRealTime, 2, cents(&[(0, 50)])));
        rig
    };
    let out = pending().universal(note_change(
        Timing::RealTime,
        None,
        0,
        &[key_change(60, frequency_data(61, 0))],
    ));
    assert_eq!(retunes(&out), [(1, 61.0)], "program 0's note alone");
    let out = pending().universal(scale_octave(Timing::RealTime, 1, cents(&[(0, -50)])));
    assert_eq!(retunes(&out), [(1, 59.5)], "channel 0's note alone");
    let out = pending().select(0, Rpn::TUNING_PROGRAM_SELECT, 1);
    assert_eq!(retunes(&out), [(1, 62.0)], "the selecting channel's alone");
}

/// The tail of a note a Mono Channel retriggered over still sounds, so it follows a real-time
/// change until it is ended.
///
/// Spec: mts/rx/real-time-note-change
#[test]
fn a_retriggered_notes_tail_follows_the_tuning_until_it_is_ended() {
    let mono = poly(16)
        .with_basic_channels(midi1::BasicChannels::Each { mono: true })
        .with_mono_overlap(midi1::Overlap::Retrigger);
    let mut rig = Rig::new(config(mono));
    rig.strike(0, 60);
    rig.strike(0, 64);
    let change = |up| {
        note_change(
            Timing::RealTime,
            None,
            0,
            &[key_change(60, frequency_data(up, 0))],
        )
    };
    assert_eq!(retunes(&rig.universal(change(61))), [(1, 61.0)]);
    rig.receiver.end(1);
    assert!(rig.universal(change(62)).is_empty());
}

/// A releasing note sounds too, and a real-time change moves it; one that was ended does not
/// answer.
///
/// Spec: mts/rx/real-time-note-change
#[test]
fn a_real_time_change_retunes_a_releasing_note_and_no_ended_one() {
    let mut rig = Rig::new(config(poly(16)));
    rig.strike(0, 60);
    rig.strike(0, 60);
    rig.send(0, ChannelVoice::note_off(key(60), Velocity::CENTER));
    rig.send(0, ChannelVoice::note_off(key(60), Velocity::CENTER));
    rig.receiver.end(2);
    let change = note_change(
        Timing::RealTime,
        None,
        0,
        &[key_change(60, frequency_data(61, 0))],
    );
    assert_eq!(retunes(&rig.universal(change)), [(1, 61.0)]);
    assert_eq!(rig.tuning_of(2), None);
}

/// A retune says where the key is now; the note's bend, which it does not change, stays on it.
#[test]
fn a_retune_of_a_note_with_a_per_note_bend_keeps_its_bend() {
    let mut rig = Rig::new(config(poly(16)));
    rig.strike(0, 60);
    let bend = ChannelVoice::PerNotePitchBend {
        note: key(60),
        value: tutti_ump::midi2::BendValue::MAX,
    };
    rig.send(0, bend);
    let out = rig.universal(note_change(
        Timing::RealTime,
        None,
        0,
        &[key_change(60, frequency_data(61, 0))],
    ));
    assert_eq!(retunes(&out), [(1, 61.0)]);
    assert_eq!(out.len(), 1, "{out:?}");
    // Key 60 a semitone up, and a full Per-Note Pitch Bend of 48 semitones.
    let pitch = rig.pitch(1).unwrap();
    assert!((pitch - 109.0).abs() < 1e-4, "{pitch}");
}

/// A "no change" word names no key: it brings a sounding note nothing, not even what a
/// non-real-time change stored for its key before (MTS page 1: the instrument makes no change
/// for that key).
///
/// Spec: mts/rx/non-real-time-change, mts/rx/no-change
#[test]
fn a_no_change_word_brings_no_stored_change_to_a_sounding_note() {
    let mut rig = Rig::new(config(poly(16)));
    rig.strike(0, 60);
    rig.universal(note_change(
        Timing::NonRealTime,
        Some(0),
        0,
        &[key_change(60, frequency_data(62, 0))],
    ));
    let out = rig.universal(note_change(
        Timing::RealTime,
        None,
        0,
        &[key_change(60, FrequencyData::NO_CHANGE)],
    ));
    assert!(out.is_empty(), "{out:?}");
    assert_eq!(rig.tuning_of(1), Some(0.0));
}

/// CA-020 (MTS page 5): a non-real-time message retunes no note that already sounds. The next
/// Note On takes the new tuning.
///
/// Spec: mts/rx/non-real-time-change
#[test]
fn a_non_real_time_change_leaves_the_sounding_note() {
    let mut rig = Rig::new(config(poly(16)));
    rig.strike(0, 60);
    let out = rig.universal(note_change(
        Timing::NonRealTime,
        Some(0),
        0,
        &[key_change(60, frequency_data(62, 0))],
    ));
    assert!(out.is_empty(), "{out:?}");
    assert_eq!(rig.tuning_of(1), Some(0.0));
    assert_eq!(rig.strike_tuning(0, 60), 2.0);
}

/// A tuning dump is a setup message too (MTS pages 3 to 6): the Bulk Tuning Dump, the
/// Key-Based one and the Scale/Octave one are stored and move no sounding note.
///
/// Spec: mts/rx/non-real-time-change
#[test]
fn a_dump_leaves_the_sounding_note() {
    let mut table = KeyTable::equal_temperament();
    table.set(key(60), frequency_data(61, 0));
    let name = Name::new([U7::MIN; 16]);
    let program = U7::MIN;
    let mut offsets = [U7::new(0x40).unwrap(); 12];
    offsets[0] = U7::new(0x40 + 50).unwrap();
    for (dump, tuning) in [
        (
            NonRealTime::BulkDumpReply {
                program,
                name,
                table,
            },
            1.0,
        ),
        (
            NonRealTime::KeyBasedTuningDump {
                bank: U7::MIN,
                program,
                name,
                table,
            },
            1.0,
        ),
        (
            NonRealTime::ScaleOctaveTuningDump1Byte {
                bank: U7::MIN,
                program,
                name,
                offsets: Offsets(offsets),
            },
            0.5,
        ),
    ] {
        let mut rig = Rig::new(config(poly(16)));
        rig.strike(0, 60);
        assert!(rig.universal(non_real_time(dump)).is_empty());
        assert_eq!(rig.tuning_of(1), Some(0.0));
        assert!((rig.strike_tuning(0, 60) - tuning).abs() < 1e-3);
    }
}

/// MTS page 3, Changing Tuning Programs: RPN 3 and 4 select the channel's current tuning at
/// once. A sounding note of the channel follows, a note of another channel does not, and a
/// note struck after is by the new program.
///
/// Spec: mts/rx/program-select, m2-104/rx/tuning-program-and-bank, m1/tuning/selection-per-channel
#[test]
fn rpn_3_and_4_select_the_channels_tuning_and_retune_its_sounding_notes() {
    let mut rig = Rig::new(with_room(2, 4));
    // Program 2 of bank 1 raises key 60 by a semitone; program 2 of bank 0 by two.
    for (bank, up) in [(0, 62), (1, 61)] {
        rig.universal(note_change(
            Timing::NonRealTime,
            Some(bank),
            2,
            &[key_change(60, frequency_data(up, 0))],
        ));
    }
    rig.strike(0, 60);
    rig.strike(1, 60);
    let out = rig.select(0, Rpn::TUNING_PROGRAM_SELECT, 2);
    assert_eq!(retunes(&out), [(1, 62.0)]);
    let out = rig.select(0, Rpn::TUNING_BANK_SELECT, 1);
    assert_eq!(retunes(&out), [(1, 61.0)], "bank 1 now");
    assert_eq!(rig.strike_tuning(0, 60), 1.0);
    assert_eq!(rig.strike_tuning(2, 60), 0.0, "channel 2 is on program 0");
    assert_eq!(rig.selection(0), (2, 1));
}

/// MTS page 3: the Tuning Program Select of a MIDI 1.0 sender is RPN 00/03 and a Data Entry,
/// which selects and retunes as the MIDI 2.0 Registered Controller does.
///
/// Spec: mts/rx/program-select
#[test]
fn a_midi_1_program_select_retunes_the_sounding_note() {
    let mut rig = Rig::new(config(poly(16)));
    rig.universal(note_change(
        Timing::NonRealTime,
        Some(0),
        2,
        &[key_change(60, frequency_data(61, 0))],
    ));
    rig.strike(0, 60);
    let mut out = Vec::new();
    for (controller, value) in [
        (ControllerNumber::RPN_MSB, 0),
        (ControllerNumber::RPN_LSB, 3),
        (ControllerNumber::DATA_ENTRY_MSB, 2),
    ] {
        let message = Midi1::ControlChange {
            controller,
            value: U7::new(value).unwrap(),
        };
        if let Some(voice) = rig.receiver.translate(channel(0), message) {
            out.extend(rig.send(0, voice));
        }
    }
    assert_eq!(retunes(&out), [(1, 61.0)]);
    assert_eq!(rig.selection(0), (2, 0));
}

/// MTS page 3: an instrument ignores a Tuning Program or Bank number it has no Program or
/// Bank for, a relative change to one too. A store of one bank of 4 programs ignores program 4
/// and bank 1, and counts each.
///
/// Spec: mts/rx/program-count
#[test]
fn a_program_or_bank_there_is_no_room_for_is_ignored_and_counted() {
    let mut rig = Rig::new(with_room(1, 4));
    rig.strike(0, 60);
    assert!(rig.select(0, Rpn::TUNING_PROGRAM_SELECT, 4).is_empty());
    assert!(rig.select(0, Rpn::TUNING_BANK_SELECT, 1).is_empty());
    assert_eq!(rig.receiver.losses(), Losses::refused(2));
    assert_eq!(rig.selection(0), (0, 0));
    // The last program there is is taken.
    rig.select(0, Rpn::TUNING_PROGRAM_SELECT, 3);
    assert_eq!(rig.selection(0), (3, 0));
    assert_eq!(rig.receiver.losses(), Losses::refused(2));
    let up = ChannelVoice::RelativeRegisteredController {
        controller: Rpn::TUNING_PROGRAM_SELECT,
        data: 1 << 25,
    };
    assert!(rig.send(0, up).is_empty());
    assert_eq!(rig.selection(0), (3, 0));
    assert_eq!(rig.receiver.losses(), Losses::refused(3));
}

/// A receiver with one Basic Channel and Omni off reads nothing on the others (M1 p.20), so a
/// selection there is no refusal of a tuning.
#[test]
fn a_selection_on_a_channel_that_is_not_read_is_not_counted() {
    let notes = poly(16).with_basic_channels(midi1::BasicChannels::One(
        midi1::Instrument::new(channel(0)).with_mode(tutti_midi1::channel_mode::Mode::OmniOffPoly),
    ));
    let mut rig = Rig::new(Config {
        tuning: with_room(1, 4).tuning,
        ..config(notes)
    });
    rig.select(5, Rpn::TUNING_PROGRAM_SELECT, 100);
    assert_eq!(rig.receiver.losses(), Losses::ZERO);
}

/// CA-021 (MTS page 6): a message can update several MIDI channels at once, one bit a channel;
/// the others keep theirs. Real time: notes already sounding are updated, on the named
/// channels only.
///
/// Spec: mts/rx/scale-octave-real-time
#[test]
fn the_channel_mask_picks_the_channels_and_real_time_moves_their_sounding_notes() {
    let mut rig = Rig::new(config(poly(16)));
    rig.strike(0, 60);
    rig.strike(1, 60);
    rig.strike(15, 60);
    // Channels 1 and 16 (bits 0 and 15), 50 cents on C: the 2-byte `60 00`.
    let mut words = [U14::new(0x2000).unwrap(); 12];
    words[0] = U14::new(0x3000).unwrap();
    let out = rig.universal(scale_octave(
        Timing::RealTime,
        0x8001,
        Octave::TwoByte(words),
    ));
    assert_eq!(retunes(&out), [(1, 60.5), (3, 60.5)]);
    assert_eq!(rig.strike_tuning(1, 60), 0.0, "channel 2 is not named");
    assert_eq!(rig.strike_tuning(15, 60), 0.5);
}

/// CA-021 and RP-020: the offsets add to the selected tuning program, and a real-time 1-byte
/// message moves the sounding note by its offset alone.
///
/// Spec: mts/rx/scale-octave-real-time, mts/rx/offsets-over-program
#[test]
fn real_time_offsets_add_to_the_sounding_notes_program() {
    let mut rig = Rig::new(config(poly(16)));
    rig.universal(note_change(
        Timing::RealTime,
        None,
        0,
        &[key_change(60, frequency_data(61, 0))],
    ));
    rig.strike(0, 60);
    let out = rig.universal(scale_octave(Timing::RealTime, 1, cents(&[(0, -25)])));
    assert_eq!(retunes(&out), [(1, 60.75)]);
}

/// CA-021: the non-real-time form is a setup message: it does not move a sounding note.
///
/// Spec: mts/rx/non-real-time-change
#[test]
fn non_real_time_scale_octave_leaves_the_sounding_notes() {
    let mut rig = Rig::new(config(poly(16)));
    rig.strike(0, 60);
    let out = rig.universal(scale_octave(Timing::NonRealTime, 0xFFFF, cents(&[(0, 10)])));
    assert!(out.is_empty());
    assert_eq!(rig.tuning_of(1), Some(0.0));
    assert!((rig.strike_tuning(0, 60) - 0.10).abs() < 1e-6);
}

/// CA-020 (MTS page 5): a note keeps its pitch through a non-real-time change. A real-time
/// message that follows retunes only what it names, so one about another key of the program or
/// about the channel's Scale/Octave offset still leaves that note alone.
///
/// Spec: mts/rx/non-real-time-change
#[test]
fn a_later_real_time_message_does_not_bring_a_non_real_time_change_to_a_sounding_note() {
    let non_real_time_key_60 = || {
        note_change(
            Timing::NonRealTime,
            Some(0),
            0,
            &[key_change(60, frequency_data(62, 0))],
        )
    };
    let real_time_key_64 = note_change(
        Timing::RealTime,
        Some(0),
        0,
        &[key_change(64, frequency_data(65, 0))],
    );

    let mut rig = Rig::new(config(poly(16)));
    rig.strike(0, 60);
    rig.strike(0, 64);
    rig.universal(non_real_time_key_60());
    let out = rig.universal(real_time_key_64);
    assert_eq!(retunes(&out), [(2, 65.0)], "key 64 alone");

    // A real-time Scale/Octave moves the sounding note by its offset alone.
    let mut rig = Rig::new(config(poly(16)));
    rig.strike(0, 60);
    rig.universal(non_real_time_key_60());
    let out = rig.universal(scale_octave(Timing::RealTime, 0xFFFF, cents(&[(0, 50)])));
    assert_eq!(retunes(&out).len(), 1);
    assert!((retunes(&out)[0].1 - 60.5).abs() < 1e-6, "{out:?}");
}

/// CA-021: a non-real-time Scale/Octave is a setup message too: a real-time change of a
/// sounding key moves it to the key's new tuning without the offset, which the next Note On
/// has.
///
/// Spec: mts/rx/non-real-time-change
#[test]
fn a_real_time_key_change_does_not_bring_a_non_real_time_offset_to_a_sounding_note() {
    let mut rig = Rig::new(config(poly(16)));
    rig.strike(0, 60);
    rig.universal(scale_octave(Timing::NonRealTime, 0xFFFF, cents(&[(0, 50)])));
    let out = rig.universal(note_change(
        Timing::RealTime,
        None,
        0,
        &[key_change(60, frequency_data(62, 0))],
    ));
    assert_eq!(retunes(&out), [(1, 62.0)]);
    let next = rig.strike_tuning(0, 60);
    assert!((next - 2.5).abs() < 1e-6, "{next}");
}

/// A key-based instrument's keys are sounds, not pitches, so no tuning of a key reaches a
/// channel left out of the tuned ones: neither a note that starts nor one that sounds.
#[test]
fn a_channel_that_takes_no_tuning_takes_no_key_tuning() {
    let mut rig = Rig::new(config(poly(16)));
    let melodic = MidiChannel::all().filter(|c| c.get() != 9).collect();
    assert!({
        rig.receiver.set_tuned_channels(melodic);
        rig.receiver.events().is_empty()
    });
    assert_eq!(rig.receiver.tuned_channels(), melodic);
    rig.universal(note_change(
        Timing::NonRealTime,
        Some(0),
        0,
        &[key_change(40, frequency_data(45, 0))],
    ));
    rig.universal(scale_octave(Timing::NonRealTime, 0xFFFF, cents(&[(4, 33)])));
    assert_eq!(rig.strike_tuning(9, 40), 0.0);
    assert_ne!(rig.strike_tuning(0, 40), 0.0);
    let out = rig.universal(note_change(
        Timing::RealTime,
        None,
        0,
        &[key_change(40, frequency_data(46, 0))],
    ));
    assert!(retunes(&out).iter().all(|&(id, _)| id == 2), "{out:?}");
}

/// The Master Tuning and a key's tuning are two terms: the master moves the channel's pitch,
/// the key's tuning is the note's, and neither contains the other.
#[test]
fn a_keys_tuning_is_apart_from_the_channels_pitch() {
    let mut rig = Rig::new(config(poly(16)));
    rig.universal(note_change(
        Timing::NonRealTime,
        Some(0),
        0,
        &[key_change(60, frequency_data(61, 0))],
    ));
    let out = rig.universal(coarse_tuning(0x42));
    assert_eq!(channel_pitches(&out).len(), 16);
    assert!(channel_pitches(&out).iter().all(|&(_, pitch)| pitch == 2.0));
    assert!(retunes(&out).is_empty());
    assert_eq!(rig.strike_tuning(0, 60), 1.0);
    assert_eq!(rig.pitch(1), Some(63.0));
}

/// A legato move to another key takes that key's tuning, and the glide leaves its source key
/// at that key's tuning.
#[test]
fn a_retarget_and_a_glide_carry_the_tuning_of_their_keys() {
    let legato = poly(16)
        .with_basic_channels(midi1::BasicChannels::Each { mono: true })
        .with_mono_overlap(midi1::Overlap::Legato);
    let mut rig = Rig::new(config(legato));
    rig.universal(note_change(
        Timing::NonRealTime,
        Some(0),
        0,
        &[
            key_change(60, frequency_data(60, 0x1000)),
            key_change(64, frequency_data(63, 0)),
        ],
    ));
    // Portamento on: the glide leaves the key last struck.
    rig.send(0, control_change(ControllerNumber::PORTAMENTO_ON_OFF, 127));
    assert_eq!(rig.strike_tuning(0, 60), 0.25);
    let out = rig.send(0, note_on(64));
    let Some(Event::Note(midi1::Event::Retarget { from, to })) = out.first().copied() else {
        panic!("{out:?}");
    };
    assert_eq!((from, to.id), (1, 2));
    assert_eq!(rig.tuning_of(2), Some(-1.0), "key 64 sounds as 63");
    assert_eq!(to.glide_from, Some(key(60)));
    assert_eq!(rig.receiver.key_tuning(channel(0), key(60)).get(), 0.25);
}

/// A note whose sound moved away or is fading still sounds, so it follows a real-time change
/// until it is ended, and All Sound Off ends it (M1 p.25).
#[test]
fn a_fading_note_follows_the_tuning_until_it_is_ended() {
    let change = |up| {
        note_change(
            Timing::RealTime,
            None,
            0,
            &[key_change(60, frequency_data(up, 0))],
        )
    };
    let mut rig = Rig::new(config(poly(16)));
    rig.strike(0, 60);
    rig.receiver.stop_fading(1);
    rig.strike(0, 60);
    assert_eq!(retunes(&rig.universal(change(61))), [(1, 61.0), (2, 61.0)]);
    rig.send(0, control_change(ControllerNumber::ALL_SOUND_OFF, 0));
    assert!(rig.universal(change(62)).is_empty());
    assert_eq!((rig.tuning_of(1), rig.tuning_of(2)), (None, None));
}

/// The tuning of twice the channel notes' room is kept: past it the oldest note whose sound
/// moved away gives way, and every note the note receiver keeps still follows.
#[test]
fn a_full_receiver_forgets_the_tuning_of_the_oldest_fading_note_first() {
    let mut rig = Rig::new(config(poly(2)));
    rig.strike(0, 60);
    for _ in 0..4 {
        let id = rig.strike(0, 62);
        // With its key up, a fading note takes no place in the note receiver.
        rig.send(0, ChannelVoice::note_off(key(62), Velocity::CENTER));
        rig.receiver.stop_fading(id);
    }
    // Room for 4: the first note sounds still, and of the faded notes 2 to 5 the oldest went.
    assert_eq!(rig.tuning_of(1), Some(0.0));
    assert_eq!(rig.tuning_of(2), None);
    assert_eq!(rig.tuning_of(3), Some(0.0));
    assert_eq!(rig.tuning_of(5), Some(0.0));
}

/// Forgetting the notes forgets their tuning, and keeps the programs and offsets.
#[test]
fn forgetting_the_notes_keeps_the_tuning_programs() {
    let mut rig = Rig::new(config(poly(16)));
    let change = |up| {
        note_change(
            Timing::RealTime,
            None,
            0,
            &[key_change(60, frequency_data(up, 0))],
        )
    };
    rig.universal(change(61));
    rig.strike(0, 60);
    rig.receiver.forget_notes();
    assert_eq!(rig.tuning_of(1), None);
    assert!(rig.universal(change(62)).is_empty());
    assert_eq!(rig.strike_tuning(0, 60), 2.0);
}

/// MTS stores tuning programs, not channel controls: a reset returns the channels to program 0
/// of bank 0 and no Scale/Octave offset (RP-020's default), and what the programs hold stays.
/// Spec: m1/tuning/inactive-programs
#[test]
fn a_reset_returns_the_channels_to_program_zero_and_keeps_the_tables() {
    let mut rig = Rig::new(config(poly(16)));
    rig.universal(note_change(
        Timing::NonRealTime,
        Some(0),
        3,
        &[key_change(60, frequency_data(65, 0))],
    ));
    rig.select(0, Rpn::TUNING_PROGRAM_SELECT, 3);
    rig.universal(scale_octave(Timing::NonRealTime, 1, cents(&[(0, 5)])));
    assert_eq!(rig.strike_tuning(0, 60), 5.05);
    rig.receiver.reset();
    assert_eq!(rig.selection(0), (0, 0));
    assert_eq!(rig.tuning_of(1), None);
    assert_eq!(rig.strike_tuning(0, 60), 0.0);
    let kept = rig
        .receiver
        .tuning()
        .table(U7::MIN, U7::new(3).unwrap())
        .unwrap();
    assert_eq!(kept.get(key(60)), frequency_data(65, 0));
}

/// A Relative Registered Controller (M2-104 section 7.4.8) nudges the selection: +1 of the MSB
/// selects program 1.
///
/// Spec: m2-104/rx/tuning-program-and-bank
#[test]
fn a_relative_registered_controller_steps_the_program() {
    let mut rig = Rig::new(config(poly(16)));
    rig.universal(note_change(
        Timing::NonRealTime,
        Some(0),
        1,
        &[key_change(60, frequency_data(61, 0))],
    ));
    rig.send(
        0,
        ChannelVoice::RelativeRegisteredController {
            controller: Rpn::TUNING_PROGRAM_SELECT,
            data: 1 << 25,
        },
    );
    assert_eq!(rig.selection(0), (1, 0));
    assert_eq!(rig.strike_tuning(0, 60), 1.0);
}

/// The selection is controller state a successor takes over by chase (RPN 3 and 4 as
/// Registered Controllers on the channel), the tables are not.
#[test]
fn the_chase_carries_the_selected_program_and_bank() {
    let mut rig = Rig::new(with_room(3, 8));
    rig.select(5, Rpn::TUNING_PROGRAM_SELECT, 6);
    rig.select(5, Rpn::TUNING_BANK_SELECT, 2);
    let mut sent = Vec::new();
    rig.receiver
        .channel_voice_receiver()
        .chase(|ump| sent.push(ump));
    let mut heir = Rig::new(with_room(3, 8));
    for ump in sent {
        let Message::Midi2ChannelVoice(address, message) = ump.decode().unwrap() else {
            continue;
        };
        heir.send(address.channel.get(), message);
    }
    assert_eq!(heir.selection(5), (6, 2));
}

/// Tuning Program Change and Tuning Bank Select carry their number in the top 7 bits of the
/// data; the 25 bits below are undefined and ignored (M2-104 section 7.4.7.1).
///
/// Spec: m2-104/7.4.7.1#3, m2-104/7.4.7.1#4, m2-104/rx/tuning-program-and-bank
#[test]
fn rpn_3_and_4_read_only_the_top_seven_bits() {
    let mut rig = Rig::new(with_room(3, 4));
    for below in [0, 1, 0x00FF_FFFF, 0x01FF_FFFF] {
        rig.send(0, registered(Rpn::TUNING_PROGRAM_SELECT, 2 << 25 | below));
        rig.send(0, registered(Rpn::TUNING_BANK_SELECT, 2 << 25 | below));
        assert_eq!(rig.selection(0), (2, 2));
        rig.select(0, Rpn::TUNING_PROGRAM_SELECT, 0);
        rig.select(0, Rpn::TUNING_BANK_SELECT, 0);
    }
    assert_eq!(rig.receiver.losses(), Losses::ZERO);
}

/// A table the instrument stores itself is the program the next note takes, and moves no
/// sounding one; a bank there is no room for is returned to the caller.
#[test]
fn a_table_the_caller_stores_is_the_next_notes() {
    let mut table = KeyTable::equal_temperament();
    table.set(key(60), frequency_data(61, 0));
    let mut rig = Rig::new(config(poly(16)));
    rig.strike(0, 60);
    rig.receiver.set_table(U7::MIN, U7::MIN, table).unwrap();
    assert_eq!(rig.tuning_of(1), Some(0.0));
    assert_eq!(rig.strike_tuning(0, 60), 1.0);
    assert!(
        rig.receiver
            .set_table(U7::new(1).unwrap(), U7::MIN, table)
            .is_err()
    );
}

/// M1 p.50: the Tuning Bank has its own number, which Bank Select (CC 0 and 32) does not
/// change, nor a Program Change that takes the bank it selected.
///
/// Spec: m1/tuning/bank-apart-from-bank-select
#[test]
fn bank_select_leaves_the_tuning_bank() {
    let mut rig = Rig::new(with_room(2, 128));
    rig.select(0, Rpn::TUNING_BANK_SELECT, 1);
    let select = |number: u8, value: u8| {
        let number = ControllerNumber::new(number).unwrap();
        Midi1::control_change(number, U7::new(value).unwrap())
    };
    for message in [
        select(0, 5),
        select(32, 6),
        Midi1::ProgramChange(U7::new(7).unwrap()),
    ] {
        if let Some(message) = rig.receiver.translate(channel(0), message) {
            rig.receiver.receive(channel(0), message, 0, |_| None);
        }
    }
    let settings = rig.channel_state(0);
    let bank = settings.program().and_then(|program| program.bank).unwrap();
    assert_eq!((bank.msb.get(), bank.lsb.get()), (5, 6));
    assert_eq!(settings.tuning_bank().get(), 1);
}

/// M1 p.47: every key can be tuned to any frequency of the range, from the lowest to the
/// highest, whatever its own pitch.
///
/// Spec: m1/tuning/every-key-tunable
#[test]
fn every_key_takes_any_frequency_of_the_range() {
    let mut rig = Rig::new(config(poly(16)));
    for number in 0..128 {
        for (semitone, steps) in [(0, 0), (127, 16_382), (127 - number, 8_192)] {
            let change = key_change(number, frequency_data(semitone, steps));
            rig.universal(note_change(Timing::RealTime, None, 0, &[change]));
            let pitch = rig
                .receiver
                .pitch_of_key(channel(0), key(number))
                .sum()
                .get();
            let wanted = f64::from(semitone) + f64::from(steps) / 16_384.0;
            assert_eq!(pitch, wanted, "key {number}");
        }
    }
}

#[test]
fn a_tuning_message_names_the_program_it_stores_into() {
    let non_real = |m| Universal::NonRealTime(universal::NonRealTime::MidiTuningStandard(m));
    let real = |m| Universal::RealTime(universal::RealTime::MidiTuningStandard(m));
    // `08 01` has no bank byte: bank 0.
    let dump = NonRealTime::BulkDumpReply {
        program: u7(2),
        name: Name::BLANK,
        table: KeyTable::equal_temperament(),
    };
    assert_eq!(non_real(dump).stored_tuning(), Some((u7(0), u7(2))));
    // `08 07` names both.
    let change = note_change(Timing::RealTime, Some(1), 2, &[]);
    assert_eq!(change.stored_tuning(), Some((u7(1), u7(2))));
    // `08 02` has no bank byte.
    let change = RealTime::NoteChange {
        program: u7(2),
        changes: KeyChanges::new(),
    };
    assert_eq!(real(change).stored_tuning(), Some((u7(0), u7(2))));
    // A request and a Scale/Octave Tuning of channels store into no program.
    let request = NonRealTime::BulkTuningDumpRequest { program: u7(2) };
    assert_eq!(non_real(request).stored_tuning(), None);
    let octave = scale_octave(Timing::RealTime, 1, cents(&[(0, 5)]));
    assert_eq!(octave.stored_tuning(), None);
}
