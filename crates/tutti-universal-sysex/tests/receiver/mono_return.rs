//! A key returned to on a Mono Channel is the same strike: its tail, still fading, and its new
//! attack share the note's id, and both follow a real-time tuning change.

use tutti_midi1::receiver::{BasicChannels, Overlap};

use super::*;

/// Key 60 struck as note 1 and key 62 as note 2 on a Mono Channel whose overlaps attack anew:
/// note 1 is left fading.
fn rig_with_fading_note() -> Rig {
    let notes = poly(16)
        .with_basic_channels(BasicChannels::Each { mono: true })
        .with_mono_overlap(Overlap::Retrigger);
    let mut rig = Rig::new(config(notes));
    rig.strike(0, 60);
    rig.strike(0, 62);
    rig
}

/// Lets key 62 up, which returns to key 60 with a new attack of note 1.
fn release_key_62(rig: &mut Rig) {
    let events = rig.send(0, ChannelVoice::note_off(key(62), Velocity::CENTER));
    assert!(
        events.iter().any(|event| matches!(
            event,
            Event::ChannelVoice(channel_voice::Event::Note(midi1::Event::Retrigger {
                to, ..
            })) if to.id == 1
        )),
        "{events:?}"
    );
}

fn retune_key_60(timing: Timing, note: u8) -> Universal {
    let change = key_change(60, frequency_data(note, 0));
    note_change(timing, Some(0), 0, &[change])
}

/// MTS p.2: a real-time change retunes a sounding note. The retune names note 1, which is the
/// tail and the new attack alike.
///
/// Spec: mts/rx/real-time-note-change
#[test]
fn a_change_after_a_return_retunes_the_note() {
    let mut rig = rig_with_fading_note();
    release_key_62(&mut rig);
    let events = rig.universal(retune_key_60(Timing::RealTime, 61));
    assert_eq!(retunes(&events), [(1, 1.0)]);
}

/// The tail keeps the tuning it sounded at through a non-real-time change, and the return
/// attacks at the new one (p.5). A real-time change to that same new tuning moves nothing of
/// the new attack and must still be told, for the tail.
///
/// Spec: mts/rx/real-time-note-change
#[test]
fn a_change_reaches_a_tail_tuned_apart_from_the_return() {
    let mut rig = rig_with_fading_note();
    rig.universal(retune_key_60(Timing::NonRealTime, 61));
    release_key_62(&mut rig);
    assert_eq!(rig.tuning_of(1), Some(1.0));
    let events = rig.universal(retune_key_60(Timing::RealTime, 61));
    assert_eq!(retunes(&events), [(1, 1.0)]);
    let again = rig.universal(retune_key_60(Timing::RealTime, 61));
    assert_eq!(retunes(&again), [], "both are there now");
}

/// The same after the returned note has itself been left fading, and returned to once more.
#[test]
fn a_tail_tuned_apart_is_remembered_through_a_second_return() {
    let mut rig = rig_with_fading_note();
    rig.universal(retune_key_60(Timing::NonRealTime, 61));
    release_key_62(&mut rig);
    rig.strike(0, 62);
    release_key_62(&mut rig);
    let events = rig.universal(retune_key_60(Timing::RealTime, 61));
    assert_eq!(retunes(&events), [(1, 1.0)]);
}
