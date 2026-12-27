//! Melody Channels and Rhythm Channels (GM2 section 2.4), and what a Rhythm Channel does not
//! respond to.

use tutti_general_midi::percussion::{ORCHESTRA_SET, SFX_SET};

use tutti_midi_receiver::{ChannelItem, ChannelValue};
use tutti_midi1::receiver::PedalsAndModes;

use super::*;

/// GM2 sections 2.4 and 3.3.1: Channel 10 starts as a Rhythm Channel and 11 as a Melody
/// Channel, and on both Bank Select 78H or 79H takes effect at the next Program Change.
///
/// Spec: gm2/rx/rhythm-channels, gm2/rx/bank-select, m2-119/3.1.1#1
#[test]
fn bank_select_and_a_program_change_switch_channels_10_and_11() {
    let mut rig = Rig::new(config());
    assert_eq!(rig.receiver.role(channel(9)), Role::Rhythm);
    assert_eq!(rig.receiver.role(channel(10)), Role::Melody);
    for on in [9, 10] {
        for (bank, role) in [
            (PERCUSSION_BANK, Role::Rhythm),
            (SOUND_SET_BANK, Role::Melody),
            (PERCUSSION_BANK, Role::Rhythm),
        ] {
            let was = rig.receiver.role(channel(on));
            let events = rig.send(on, program_change(0, Some(bank)));
            let told = Event::Role {
                channel: channel(on),
                role,
            };
            assert_eq!(events.contains(&told), was != role, "channel {on}");
            assert_eq!(rig.receiver.role(channel(on)), role, "channel {on}");
        }
    }
    // A bank that is neither, and no bank at all, leave the role.
    for bank in [None, Some(U7::MIN)] {
        rig.send(10, program_change(5, bank));
        assert_eq!(rig.receiver.role(channel(10)), Role::Rhythm);
    }
}

/// GM2 section 3.3.1: the Bank Select message changes nothing until a Program Change comes, as
/// a MIDI 1.0 sender's CC 0 and CC 32 do.
///
/// Spec: gm2/rx/bank-select
#[test]
fn a_midi1_bank_select_takes_effect_at_the_program_change() {
    use tutti_midi1::channel_voice::Message;
    let mut rig = Rig::new(config());
    let select = |controller, value| Message::ControlChange {
        controller: ControllerNumber::new(controller).unwrap(),
        value: u7(value),
    };
    for message in [select(0, 0x78), select(32, 0)] {
        let voice = rig.receiver.translate(channel(10), message);
        assert_eq!(voice, None);
    }
    assert_eq!(rig.receiver.role(channel(10)), Role::Melody);
    let program = Message::ProgramChange(U7::MIN);
    let voice = rig.receiver.translate(channel(10), program).unwrap();
    rig.send(10, voice);
    assert_eq!(rig.receiver.role(channel(10)), Role::Rhythm);
}

/// GM2 section 2.4: any other channel becomes a Rhythm Channel by Bank Select only as an
/// option, which the configuration names.
///
/// Spec: gm2/rx/rhythm-channels
#[test]
fn another_channel_switches_only_when_the_configuration_names_it() {
    let mut rig = Rig::new(config());
    rig.drum_set(0, 0);
    assert_eq!(rig.receiver.role(channel(0)), Role::Melody);
    let every = MidiChannel::all().collect();
    let mut rig = Rig::new(only(GeneralMidi::Level2(
        Level2::new().with_switchable_channels(every),
    )));
    rig.drum_set(0, 0);
    assert_eq!(rig.receiver.role(channel(0)), Role::Rhythm);
}

/// GM2 sections 3.2 and 3.3.1: a Program Change, with its bank or without, releases and mutes
/// no note and resets no controller, also when it switches the channel's role.
///
/// Spec: gm2/rx/program-change, m1/p.13#11
#[test]
fn a_program_change_releases_no_note_and_resets_nothing() {
    let mut rig = Rig::new(config());
    let id = rig.strike(10, 60);
    rig.send(10, control_change(7, 20));
    rig.send(10, bend(u32::MAX));
    rig.send(10, registered(Rpn::CHANNEL_COARSE_TUNING, 0x42 << 25));
    let before = rig.items(10);
    for message in [
        program_change(3, None),
        program_change(0, Some(PERCUSSION_BANK)),
        program_change(1, Some(SOUND_SET_BANK)),
    ] {
        assert_eq!(notes(&rig.send(10, message)), [], "{message:?}");
    }
    let changed: Vec<_> = rig.items(10).differences(&before).iter().collect();
    assert_eq!(changed, [ChannelItem::Value(ChannelValue::Program)]);
    assert_eq!(rig.lift(10, 60), [id], "it still takes its Note Off");
}

/// GM2 section 2.8.1: a Rhythm Channel takes no Note Off, but for note 88 of the Orchestra Set and
/// notes 47 to 84 of the SFX Set. All Notes Off still turns them off (section 3.5.3).
///
/// Spec: gm2/rx/rhythm-note-off
#[test]
fn a_rhythm_channel_ignores_note_off_but_for_the_drum_sets_keys() {
    for on in [9, 10] {
        let mut rig = Rig::new(two_rhythm_channels(false));
        rig.drum_set(on, ORCHESTRA_SET.get());
        let snare = rig.strike(on, 38);
        let applause = rig.strike(on, 88);
        assert_eq!(rig.lift(on, 38), []);
        assert_eq!(rig.lift(on, 88), [applause]);
        assert_eq!(released(&rig.send(on, control_change(123, 0))), [snare]);
    }
    // The SFX Set's go from 47 to 84, and the Standard Set has none.
    let mut rig = Rig::new(config());
    rig.drum_set(9, SFX_SET.get());
    let [below, low, high, above] = [46, 47, 84, 85].map(|number| rig.strike(9, number));
    assert_eq!(rig.lift(9, 46), []);
    assert_eq!(rig.lift(9, 47), [low]);
    assert_eq!(rig.lift(9, 84), [high]);
    assert_eq!(rig.lift(9, 85), []);
    assert_ne!(below, above);
    rig.drum_set(9, 0);
    let standard = rig.strike(9, 60);
    assert_eq!(rig.lift(9, 60), [], "{standard}");
    // Any other channel is a Melody Channel.
    let melody = rig.strike(0, 38);
    assert_eq!(rig.lift(0, 38), [melody]);
}

/// GM2 section 3.3.1 (recommended): a note struck before the Drum Set changed sounds as it
/// did until its Note Off, so whether it takes one is the set's it was struck with, and a Note
/// Off passes over a note that takes none.
///
/// Spec: gm2/rx/rhythm-note-off
#[test]
fn a_note_keeps_the_drum_sets_rule_it_was_struck_with() {
    let mut rig = Rig::new(config());
    let standard = rig.strike(9, 60);
    rig.drum_set(9, SFX_SET.get());
    let effect = rig.strike(9, 60);
    rig.drum_set(9, 0);
    assert_eq!(rig.lift(9, 60), [effect]);
    assert_eq!(rig.lift(9, 60), []);
    assert_eq!(released(&rig.send(9, control_change(123, 0))), [standard]);
}

/// A note that takes no Note Off is forgotten once the caller ends its sound.
#[test]
fn a_rhythm_note_that_ended_leaves_nothing() {
    let mut rig = Rig::new(config());
    let id = rig.strike(9, 38);
    rig.lift(9, 38);
    assert_eq!(rig.channel_notes().keys_down(channel(9)).count(), 1);
    rig.receiver.end(id);
    assert_eq!(rig.channel_notes().keys_down(channel(9)).count(), 0);
    assert_eq!(rig.channel_notes().sounding_notes().count(), 0);
}

/// A Rhythm Channel ignores a Note Off, which has come all the same: a hit that goes on
/// sounding, or has ended by itself, is no loss when later hits of its number take its room
/// (M2-104 section 7.4.5, p. 51).
#[test]
fn a_rhythm_hit_past_its_ignored_note_off_is_no_loss() {
    for ends in [false, true] {
        let mut rig = Rig::new(config());
        for _ in 0..=tutti_midi_receiver::LIVE_NOTES {
            let id = rig.strike(9, 38);
            assert_eq!(rig.lift(9, 38), []);
            if ends {
                rig.receiver.end(id);
            }
        }
        assert_eq!(rig.receiver.losses(), Losses::ZERO, "ends: {ends}");
    }
}

/// GM2 sections 3.3.7 and 3.3.9: a Rhythm Channel does not act on the damper or on Sostenuto, which
/// is a recommendation the configuration can turn down.
///
/// Spec: gm2/rx/rhythm-damper, gm2/rx/sostenuto
#[test]
fn a_rhythm_channel_ignores_the_damper_and_sostenuto() {
    for (ignores, config) in [(true, config()), (false, taking_all())] {
        let mut rig = Rig::new(config);
        rig.drum_set(9, SFX_SET.get());
        rig.send(9, control_change(64, 127));
        assert_eq!(rig.channel_notes().is_damper_down(channel(9)), !ignores);
        let id = rig.strike(9, 60);
        assert_eq!(rig.lift(9, 60) == [id], ignores, "damper");
        rig.send(9, control_change(64, 0));

        let id = rig.strike(9, 62);
        rig.send(9, control_change(66, 127));
        assert_eq!(rig.channel_notes().is_sostenuto_down(channel(9)), !ignores);
        assert_eq!(rig.lift(9, 62) == [id], ignores, "sostenuto");
    }
}

/// GM2 section 3.3.7: a Rhythm Channel does not respond to the damper, so with re-damper a
/// press after the Note Off leaves its note to its release.
///
/// Spec: gm2/rx/rhythm-damper
#[test]
fn redamper_never_takes_a_rhythm_channels_note_again() {
    let mut rig = Rig::new(config());
    rig.drum_set(9, SFX_SET.get());
    let id = rig.strike(9, 60);
    assert_eq!(rig.lift(9, 60), [id]);
    assert_eq!(notes(&rig.send(9, control_change(64, 127))), []);
    // A Melody Channel's is taken again.
    let melody = rig.strike(0, 60);
    assert_eq!(rig.lift(0, 60), [melody]);
    assert_eq!(
        notes(&rig.send(0, control_change(64, 127))),
        [midi1::Event::Recapture(melody)]
    );
}

/// A Channel that becomes a Rhythm Channel keeps what was down, for a Program Change resets no
/// controller (GM2 section 3.2), and takes the value that lifts it: nothing stays down for
/// good.
///
/// Spec: gm2/rx/program-change
#[test]
fn a_pedal_put_down_on_a_melody_channel_is_lifted_after_the_switch() {
    let mut rig = Rig::new(config());
    let id = rig.strike(10, 60);
    rig.send(10, control_change(64, 127));
    assert_eq!(rig.lift(10, 60), []);
    for controller in [65, 68] {
        rig.send(10, control_change(controller, 127));
    }
    rig.drum_set(10, 0);
    assert!(rig.channel_notes().is_damper_down(channel(10)));
    assert_eq!(released(&rig.send(10, control_change(64, 0))), [id]);
    for controller in [65, 68] {
        rig.send(10, control_change(controller, 0));
    }
    assert!(!rig.channel_notes().is_portamento_on(channel(10)));
    assert!(!rig.channel_notes().is_legato_on(channel(10)));
}

/// GM2 sections 3.3.2, 3.3.8, 3.4 and 3.6 to 3.7: a Rhythm Channel does not act on Modulation
/// Depth, Portamento On/Off, Pitch Bend Sensitivity, Channel Fine and Coarse Tuning, Modulation
/// Depth Range, Pitch Bend or Channel Pressure.
///
/// Spec: gm2/rx/rhythm-modulation, gm2/rx/rhythm-bend-sensitivity, gm2/rx/rhythm-channel-tuning,
/// gm2/rx/portamento-switch
#[test]
fn a_rhythm_channel_takes_no_bend_pressure_modulation_or_tuning() {
    let mut rig = Rig::new(config());
    let fresh = rig.state(9);
    assert_eq!(rig.send(9, bend(u32::MAX)), []);
    let pressure = ChannelVoice::ChannelPressure(ControlValue::MAX);
    assert_eq!(rig.send(9, pressure), []);
    for controller in [1, 33, 65] {
        rig.send(9, control_change(controller, 127));
    }
    for rpn in [
        Rpn::PITCH_BEND_SENSITIVITY,
        Rpn::CHANNEL_FINE_TUNING,
        Rpn::CHANNEL_COARSE_TUNING,
        Rpn::MODULATION_DEPTH_RANGE,
    ] {
        assert_eq!(rig.send(9, registered(rpn, 90 << 25)), [], "{rpn:?}");
        let data = ChannelVoice::RelativeRegisteredController {
            controller: rpn,
            data: 1 << 25,
        };
        assert_eq!(rig.send(9, data), [], "relative {rpn:?}");
    }
    assert_eq!(rig.state(9), fresh);
    rig.strike(9, 38);
    let second = rig.send(9, note_on(40));
    assert!(
        matches!(notes(&second)[..], [midi1::Event::Start(note)] if note.glide_from.is_none()),
        "{second:?}"
    );

    // Turned down, the channel reads them; the device's Master Tuning still does not move it.
    let mut rig = Rig::new(taking_all());
    assert_eq!(pitches(&rig.send(9, bend(u32::MAX))), [(9, 2.0)]);
    rig.send(9, control_change(1, 127));
    assert_ne!(rig.state(9).modulation(), fresh.modulation());
}

/// GM2 sections 3.3.10 to 3.3.18: a Rhythm Channel does not act on the Soft pedal or the Sound
/// Controllers, CC 71 to 78, which the instrument applies and so asks about.
///
/// Spec: gm2/rx/rhythm-channels
#[test]
fn a_rhythm_channel_says_it_ignores_soft_and_the_sound_controllers() {
    let rig = Rig::new(config());
    let turned_down = Rig::new(taking_all());
    let ignores = |rig: &Rig, on, controller, value| {
        let message = control_change(controller, value);
        rig.receiver.ignores(channel(on), &message)
    };
    for controller in [67, 71, 72, 73, 74, 75, 76, 77, 78] {
        assert!(ignores(&rig, 9, controller, 100), "CC {controller}");
        assert!(!ignores(&rig, 0, controller, 100), "melody CC {controller}");
        assert!(
            !ignores(&turned_down, 9, controller, 100),
            "CC {controller}"
        );
    }
    // The pedal's lift, and the kit's own controllers.
    for (controller, value) in [(67, 0), (7, 100), (10, 0), (91, 40), (93, 40)] {
        assert!(!ignores(&rig, 9, controller, value), "CC {controller}");
    }
}

/// GM2 sections 3.3.4 to 3.3.6: a Rhythm Channel takes Channel Volume, Expression and Pan,
/// which are the whole kit's.
///
/// Spec: gm2/rx/rhythm-channels
#[test]
fn a_rhythm_channel_takes_volume_expression_and_pan() {
    let mut rig = Rig::new(config());
    let fresh = rig.state(9);
    for (controller, value) in [(7, 20), (11, 30), (10, 0)] {
        rig.send(9, control_change(controller, value));
    }
    assert_ne!(rig.state(9).volume(), fresh.volume());
    assert_ne!(rig.state(9).expression(), fresh.expression());
    assert_ne!(rig.state(9).pan_steps(), fresh.pan_steps());
}

/// GM2 section 3.6: a Rhythm Channel's own wheel moves it only where the configuration turns
/// down the recommendation; the Master Tuning moves it in neither case (CA-025, GM2 sections
/// 4.2 and 4.3).
///
/// Spec: gm2/rx/master-tuning
#[test]
fn a_rhythm_channel_is_not_retuned() {
    let mut rig = Rig::new(config());
    assert_eq!(rig.send(9, bend(u32::MAX)), []);
    let told = pitches(&rig.universal(ALL, coarse_tuning(0x4C)));
    assert_eq!(told.len(), 15);
    assert!(told.iter().all(|&(on, pitch)| on != 9 && pitch == 12.0));
    let mut rig = Rig::new(taking_all());
    rig.universal(ALL, coarse_tuning(0x4C));
    let told = pitches(&rig.send(9, bend(u32::MAX)));
    assert_eq!(told, [(9, 2.0)], "the wheel alone");
}

/// GM2 sections 4.2 and 4.3: the Master Tuning moves the channels that are Melody Channels,
/// which a Program Change changes.
///
/// Spec: gm2/rx/master-tuning
#[test]
fn the_master_tuning_follows_a_channels_role() {
    let mut rig = Rig::new(config());
    rig.universal(ALL, coarse_tuning(0x42));
    let told = pitches(&rig.drum_set(10, 0));
    assert!(told.contains(&(10, 0.0)), "{told:?}");
    assert_eq!(rig.channel_pitch(10), 0.0);
    let told = pitches(&rig.send(10, program_change(0, Some(SOUND_SET_BANK))));
    assert!(told.contains(&(10, 2.0)), "{told:?}");
}

/// GM2 sections 4.7 and CA-025: no key tuning moves a Rhythm Channel's keys.
///
/// Spec: gm2/rx/scale-octave
#[test]
fn a_rhythm_channel_takes_no_scale_octave_tuning() {
    use tutti_universal_sysex::tuning::{NonRealTime, Offsets, ScaleOctave};
    let mut rig = Rig::new(config());
    let mut offsets = [u7(0x40); 12];
    offsets[0] = u7(0x45);
    let tuning = NonRealTime::ScaleOctaveTuning1Byte(ScaleOctave {
        channels: Set::masked(0xFFFF),
        offsets: Offsets(offsets),
    });
    let message = universal::NonRealTime::MidiTuningStandard(tuning);
    rig.universal(ALL, Universal::NonRealTime(message));
    let melody = rig.strike(0, 60);
    let rhythm = rig.strike(9, 60);
    let sharp = rig.pitch(melody).unwrap() - 60.05;
    assert!(sharp.abs() < 1e-6, "{sharp}");
    assert_eq!(rig.pitch(rhythm), Some(60.0));
}

/// GM2 section 2.5 has Mode 4 on Melody Channels, and section 3.5.6 leaves a Rhythm Channel's
/// mode to the receiver. It stays polyphonic: a Mono channel returns to a key at a Note Off,
/// which a Rhythm Channel ignores. The Mono Mode On still turns its notes off.
///
/// Spec: gm2/rx/mono-poly-messages
#[test]
fn a_rhythm_channel_stays_polyphonic() {
    for config in [
        two_rhythm_channels(true),
        two_rhythm_channels(true).with_mono_overlap(Overlap::Retrigger),
        two_rhythm_channels(false),
    ] {
        let mut rig = Rig::new(config);
        let first = rig.strike(9, 36);
        assert_eq!(released(&rig.send(9, control_change(126, 1))), [first]);
        rig.send(9, control_change(68, 127));
        rig.strike(9, 36);
        let second = rig.send(9, note_on(38));
        assert!(
            matches!(notes(&second)[..], [midi1::Event::Start(_)]),
            "{second:?}"
        );
        assert!(!rig.channel_notes().is_mono(channel(9)));
    }
}

/// The instrument marks a Channel: as a Melody Channel, Channel 10 takes a Note Off and a
/// bend, and it says its role once.
#[test]
fn a_channel_the_instrument_marks_as_melody_responds_as_one() {
    let mut rig = Rig::new(config());
    let events = rig.call(|receiver| receiver.set_role(channel(9), Role::Melody));
    assert_eq!(
        events,
        [Event::Role {
            channel: channel(9),
            role: Role::Melody
        }]
    );
    assert_eq!(
        rig.call(|receiver| receiver.set_role(channel(9), Role::Melody)),
        []
    );
    let id = rig.strike(9, 60);
    rig.send(9, bend(u32::MAX));
    assert_eq!(rig.channel_pitch(9), 2.0);
    assert_eq!(rig.lift(9, 60), [id]);
}

/// Clearing a Channel returns it to what the device's status gives: after GM2 System On on a
/// device of its own mode, Channel 10 made a Melody Channel is a Rhythm Channel again, its
/// bend reaches General MIDI's 2 semitones and not the device's 12, and its note and damper
/// are gone.
#[test]
fn a_cleared_channel_is_as_the_status_gives_it() {
    let mut rig = Rig::new(own_mode(false));
    rig.universal(ALL, general_midi(gm::Mode::Level2SystemOn));
    rig.receiver.set_role(channel(9), Role::Melody);
    rig.send(9, control_change(64, 127));
    let id = rig.strike(9, 60);
    let events = rig.call(|receiver| receiver.clear_channel(channel(9)));
    assert_eq!(notes(&events), [midi1::Event::Stop(id)]);
    assert_eq!(rig.receiver.role(channel(9)), Role::Rhythm);
    assert!(!rig.channel_notes().is_damper_down(channel(9)));
    rig.receiver.set_role(channel(9), Role::Melody);
    rig.send(9, bend(u32::MAX));
    assert_eq!(rig.channel_pitch(9), 2.0);
}

/// Returning a Channel's controllers leaves its damper down, so its released key sounds on,
/// while the bend goes.
#[test]
fn resetting_a_channels_controllers_alone_leaves_its_damper() {
    let mut rig = Rig::new(config());
    rig.send(0, control_change(64, 127));
    rig.send(0, bend(u32::MAX));
    let id = rig.strike(0, 60);
    assert_eq!(rig.lift(0, 60), []);
    let events = rig.call(|receiver| receiver.reset_controllers(channel(0)));
    assert_eq!(released(&events), []);
    assert_eq!(rig.channel_pitch(0), 0.0);
    assert!(rig.channel_notes().is_damper_down(channel(0)));
    assert!(
        rig.channel_notes()
            .sounding_notes()
            .any(|note| note.0 == id)
    );
}

/// General MIDI 2 with its drum channels ignoring nothing it only recommends.
fn taking_all() -> Config {
    let level = Level2::new().with_recommended_ignores(false);
    only(GeneralMidi::Level2(level))
}

/// The real time one byte form retunes a Melody Channel, and a Rhythm Channel takes neither
/// form.
///
/// Spec: gm2/rx/scale-octave-real-time
#[test]
fn the_real_time_scale_octave_tuning_is_answered_by_melody_channels_alone() {
    use tutti_universal_sysex::tuning::{Offsets, RealTime, ScaleOctave};
    let mut rig = Rig::new(config());
    let mut offsets = [u7(0x40); 12];
    offsets[0] = u7(0x45);
    let tuning = RealTime::ScaleOctaveTuning1Byte(ScaleOctave {
        channels: Set::masked(0xFFFF),
        offsets: Offsets(offsets),
    });
    let message = universal::RealTime::MidiTuningStandard(tuning);
    rig.universal(ALL, Universal::RealTime(message));
    let melody = rig.strike(0, 60);
    let rhythm = rig.strike(9, 60);
    let sharp = rig.pitch(melody).unwrap() - 60.05;
    assert!(sharp.abs() < 1e-6, "{sharp}");
    assert_eq!(rig.pitch(rhythm), Some(60.0));
}

/// A device with all 16 channels switchable, as a DLS 2.2 device has them: the bank of a
/// Program Change makes any channel a drum channel or a melody channel.
///
/// Spec: dls-2.2/1.4.6#3, dls-2.2/1.4.6#4
#[test]
fn every_channel_takes_the_drum_and_the_melody_bank_where_all_switch() {
    let every = Level2::new().with_switchable_channels(MidiChannel::all().collect());
    let mut rig = Rig::new(only(GeneralMidi::Level2(every)));
    for on in 0..16 {
        rig.send(on, program_change(0, Some(PERCUSSION_BANK)));
        assert_eq!(rig.receiver.role(channel(on)), Role::Rhythm, "{on}");
        rig.send(on, program_change(0, Some(SOUND_SET_BANK)));
        assert_eq!(rig.receiver.role(channel(on)), Role::Melody, "{on}");
    }
}

/// A channel left out of the coarse tuning channels takes none, whatever its role.
#[test]
fn a_channel_left_out_of_coarse_tuning_takes_none() {
    let others = MidiChannel::all().filter(|&on| on != channel(9));
    let config = config().with_coarse_tuning_channels(others.collect());
    let level = Level2::new().with_recommended_ignores(false);
    let mut rig = Rig::new(config.with_modes(Modes::GeneralMidi(GeneralMidi::Level2(level))));
    for on in [0, 9] {
        rig.send(on, registered(Rpn::CHANNEL_COARSE_TUNING, 67 << 25));
    }
    assert_eq!([0, 9].map(|on| rig.channel_pitch(on)), [3.0, 0.0]);
}

/// A device in a mode of its own, where an M of 0 is read, keeps a drum channel polyphonic: the
/// Mono Mode On stops its notes and no more.
#[test]
fn a_drum_channel_stays_polyphonic_where_an_m_of_0_is_read() {
    for m in [0, 1] {
        let mode = InitializedMode::general_midi_2();
        let mut rig = Rig::new(config().with_modes(Modes::Own(mode, PedalsAndModes::Apply)));
        let sounding = rig.strike(9, 36);
        let events = rig.send(9, control_change(126, m));
        assert_eq!(released(&events), [sounding], "M of {m}");
        assert!(!rig.channel_notes().is_mono(channel(9)), "M of {m}");
    }
}
