//! The two System On messages, GM1's and GM2's, and GM System Off (GM2 section 4.9).

use tutti_general_midi::percussion::SFX_SET;
use tutti_general_midi::receiver::Changes;
use tutti_general_midi::slot_path;
use tutti_general_midi::system_message::{RESET_DEADLINE, Status};
use tutti_midi_receiver::{Reset, ResetList, ResetLists, ResetValues, Unlisted};
use tutti_ump::reserved::MaybeReserved;
use tutti_units::Seconds;
use tutti_universal_sysex::controller_destination_setting as setting;
use tutti_universal_sysex::dls;
use tutti_universal_sysex::key_based_instrument_control as key_based;
use tutti_universal_sysex::receiver as universal_receiver;
use tutti_universal_sysex::tuning::{
    FrequencyData, KeyChange, KeyChanges, NonRealTime, Offsets, ScaleOctave,
    SingleNoteTuningChangeBank,
};

use super::effects::global_parameters;
use super::*;
use tutti_midi_receiver::{ParameterCapacity, PerNoteCapacity};
use tutti_midi1::device_inquiry::IdentityReply;
use tutti_universal_sysex::general_information::Message as Information;
use tutti_universal_sysex::receiver::KeyValueCapacity;
use tutti_universal_sysex::scalable_polyphony::MipValue;

const ON: [(gm::Mode, Status); 2] = [
    (gm::Mode::SystemOn, Status::Level1),
    (gm::Mode::Level2SystemOn, Status::Level2),
];

/// Tells channel 1 things a System message is to undo.
fn change_settings(rig: &mut Rig) {
    for (controller, value) in [(7, 20), (11, 50), (1, 90), (10, 0), (64, 127)] {
        rig.send(0, control_change(controller, value));
    }
    rig.send(0, bend(u32::MAX));
    rig.send(0, registered(Rpn::PITCH_BEND_SENSITIVITY, 24 << 25));
    rig.drum_set(10, 0);
}

/// Every channel's sounds cut, then the reset said.
fn cut_then_reset(status: Status) -> Vec<Event> {
    let cuts = MidiChannel::all()
        .map(|channel| Event::ChannelVoice(tutti_midi_receiver::Event::SoundOff { channel }));
    cuts.chain([Event::Reset(status)]).collect()
}

/// GM2 sections 4.9.1 and 4.9.2 with 2.5 and 3: System On mutes every sound, which the one
/// [`Event::Reset`] says, and leaves the initial status: no note, the pedals up, every channel's
/// controllers at General MIDI's values whatever the device's own mode has, and Channel 10 the
/// Rhythm Channel.
///
/// Spec: gm2/rx/system-on
#[test]
fn general_midi_on_mutes_and_returns_every_channel_to_its_defaults() {
    for (message, status) in ON {
        let mut rig = Rig::new(own_mode(false));
        change_settings(&mut rig);
        rig.strike(0, 60);
        rig.strike(5, 62);
        assert_eq!(
            rig.universal(ALL, general_midi(message)),
            cut_then_reset(status)
        );
        assert_eq!(rig.channel_notes().sounding_notes().count(), 0);
        assert!(!rig.channel_notes().is_damper_down(channel(0)));
        for on in 0..16 {
            let role = if on == 9 { Role::Rhythm } else { Role::Melody };
            assert_eq!(rig.state(on), general_midi_start(role), "{on}");
            assert_eq!(rig.channel_pitch(on), 0.0);
            assert_eq!(rig.receiver.role(channel(on)), role, "{on}");
        }
        // The range is General MIDI's, not the 12 the device starts with nor the 24 a message
        // set.
        assert_eq!(pitches(&rig.send(0, bend(u32::MAX))), [(0, 2.0)]);
        // The pedal is up: a key down and up releases at once.
        let id = rig.strike(0, 64);
        assert_eq!(rig.lift(0, 64), [id]);
    }
}

/// GM2 sections 3.3.1 and 4.9: the initial status has the Standard Set on Channel 10, whose
/// keys take no Note Off (section 2.8.1).
///
/// Spec: gm2/rx/system-on
#[test]
fn general_midi_on_returns_channel_10_to_the_standard_set() {
    for (message, _) in ON {
        let mut rig = Rig::new(config());
        rig.drum_set(9, SFX_SET.get());
        rig.universal(ALL, general_midi(message));
        rig.strike(9, 60);
        assert_eq!(rig.lift(9, 60), []);
    }
}

/// GM2 section 4.9.1: the reset is complete within 100 ms. The receiver's is when the call
/// returns, and the caller's sounds are to be muted within it.
///
/// Spec: gm2/rx/system-on
#[test]
fn the_reset_deadline_is_100_ms() {
    assert_eq!(RESET_DEADLINE, Seconds::new(0.1));
}

/// GM2 sections 2.5 and 4.9: System On puts the device in its initial status, where every
/// channel is in Mode 3 (Omni Off, Poly), whatever mode the device starts in. System Off
/// returns it to that one (section 4.9.3).
///
/// Spec: gm2/rx/initial-mode, gm2/rx/system-on, gm2/rx/system-off
#[test]
fn general_midi_on_puts_a_monophonic_device_in_mode_3() {
    for overlap in [Overlap::Legato, Overlap::Retrigger] {
        for (message, _) in ON {
            let mut rig = Rig::new(own_mode(true).with_mono_overlap(overlap));
            assert!(rig.channel_notes().is_mono(channel(0)));
            rig.universal(ALL, general_midi(message));
            rig.strike(0, 60);
            let second = rig.send(0, note_on(62));
            assert!(
                matches!(notes(&second)[..], [midi1::Event::Start(_)]),
                "{overlap:?} after {message:?}: {second:?}"
            );
            rig.universal(ALL, general_midi(gm::Mode::SystemOff));
            rig.strike(0, 60);
            let second = rig.send(0, note_on(62));
            assert!(
                !matches!(notes(&second)[..], [midi1::Event::Start(_)]),
                "{overlap:?}: {second:?}"
            );
        }
    }
}

/// GM2 section 4.9.3: GM System Off returns a device to its initialized mode: its own bend
/// range and Rhythm Channels.
///
/// Spec: gm2/rx/system-off, m2-118/3.2.1#2
#[test]
fn general_midi_off_returns_to_the_devices_own_mode() {
    let mut rig = Rig::new(own_mode(false));
    rig.universal(ALL, general_midi(gm::Mode::Level2SystemOn));
    change_settings(&mut rig);
    rig.strike(0, 60);
    assert_eq!(
        rig.universal(ALL, general_midi(gm::Mode::SystemOff)),
        cut_then_reset(Status::Initialized)
    );
    assert_eq!(rig.channel_notes().sounding_notes().count(), 0);
    for on in 0..16 {
        assert_eq!(rig.receiver.role(channel(on)), Role::Melody, "{on}");
    }
    assert_eq!(pitches(&rig.send(0, bend(u32::MAX))), [(0, 12.0)]);
}

/// GM2 section 4.9.3: a device that is exclusively GM ignores GM System Off.
///
/// Spec: gm2/rx/system-off
#[test]
fn an_exclusively_general_midi_device_ignores_system_off() {
    let mut rig = Rig::new(config());
    change_settings(&mut rig);
    let id = rig.strike(0, 60);
    let before = rig.state(0);
    assert_eq!(rig.universal(ALL, general_midi(gm::Mode::SystemOff)), []);
    assert_eq!(rig.state(0), before);
    assert_eq!(rig.receiver.role(channel(10)), Role::Rhythm);
    assert!(rig.pitch(id).is_some());
}

/// General MIDI's initial status is what the All Call messages return to their defaults; a
/// device's own knob (the own-ID volume, M1 p.57) is not a message and stays.
///
/// Spec: gm2/rx/system-on, gm2/rx/master-volume
#[test]
fn general_midi_resets_the_master_but_not_the_own_knob() {
    for (message, _) in ON {
        let mut rig = Rig::new(config());
        rig.universal(ALL, coarse_tuning(0x4C));
        rig.universal(ALL, volume(0));
        rig.universal(OWN, volume(0x2000));
        rig.universal(ALL, general_midi(message));
        assert_eq!(rig.volumes(), [0x3FFF, 0x2000]);
        assert_eq!(rig.channel_pitch(0), 0.0, "A440 again");
    }
}

/// A reset that no message asks for is a fresh start: the Master settings of every ID return to
/// their defaults, and the channels to the initialized mode.
#[test]
fn reset_returns_to_the_devices_own_mode_and_every_master_level() {
    // A device that is only General MIDI too, whose GM System On keeps its own ID's.
    let mut rig = Rig::new(config());
    rig.universal(OWN, volume(0x2000));
    rig.universal(ALL, general_midi(gm::Mode::SystemOn));
    assert_eq!(rig.volumes(), [0x3FFF, 0x2000]);
    rig.receiver.reset();
    assert_eq!(rig.volumes(), [0x3FFF; 2]);

    let mut rig = Rig::new(own_mode(true));
    rig.universal(ALL, general_midi(gm::Mode::Level2SystemOn));
    rig.universal(ALL, volume(0x2000));
    rig.universal(OWN, volume(0x2000));
    rig.universal(ALL, coarse_tuning(0x4C));
    rig.receiver.reset();
    assert_eq!(rig.volumes(), [0x3FFF; 2]);
    assert_eq!(rig.channel_pitch(0), 0.0);
    assert_eq!(rig.receiver.role(channel(9)), Role::Melody);
    assert!(rig.channel_notes().is_mono(channel(0)));
}

/// MTS stores tuning programs, not channel controls: General MIDI On returns the channels to
/// their initial status, program 0 of bank 0 and no octave offset (RP-020's default), and what
/// the programs hold stays.
///
/// Spec: gm2/rx/system-on
#[test]
fn general_midi_on_returns_the_channels_to_program_zero_and_keeps_the_tables() {
    let mut rig = Rig::new(config());
    let frequency = |note| FrequencyData::equal_tempered(key(note));
    let mut changes = KeyChanges::new();
    let change = KeyChange {
        key: key(60),
        frequency: frequency(65),
    };
    changes.push_within_capacity(change).expect("room");
    let stored = NonRealTime::SingleNoteTuningChangeWithBank(SingleNoteTuningChangeBank {
        bank: U7::MIN,
        program: u7(3),
        changes,
    });
    let mut offsets = [u7(0x40); 12];
    offsets[0] = u7(0x45);
    let octave = NonRealTime::ScaleOctaveTuning1Byte(ScaleOctave {
        channels: Set::masked(1),
        offsets: Offsets(offsets),
    });
    let mts = |message| Universal::NonRealTime(universal::NonRealTime::MidiTuningStandard(message));
    rig.universal(ALL, mts(stored));
    rig.send(0, registered(Rpn::TUNING_PROGRAM_SELECT, 3 << 25));
    rig.universal(ALL, mts(octave));
    let id = rig.strike(0, 60);
    let off = rig.pitch(id).unwrap() - 65.05;
    assert!(off.abs() < 1e-6, "{off}");
    rig.universal(ALL, general_midi(gm::Mode::SystemOn));
    assert_eq!(rig.state(0).tuning_program(), U7::MIN);
    let id = rig.strike(0, 60);
    assert_eq!(rig.pitch(id), Some(60.0));
    let table = rig
        .receiver
        .universal_receiver()
        .tuning()
        .table(U7::MIN, u7(3));
    assert_eq!(table.unwrap().get(key(60)), frequency(65));
}

/// The ids `events` stop, in order.
fn stops(events: &[Event]) -> Vec<u32> {
    notes(events)
        .into_iter()
        .filter_map(|event| match event {
            midi1::Event::Stop(id) => Some(id),
            _ => None,
        })
        .collect()
}

/// All Sound Off stops every sound of its channel (M1 4.2.1 p. 25): a note that fades by the
/// caller's own rule too, whether its key was still down or not.
///
/// Spec: m1/rx/all-sound-off
#[test]
fn all_sound_off_stops_a_note_that_fades() {
    let mut rig = Rig::new(config());
    let released = rig.strike(0, 60);
    let down = rig.strike(0, 62);
    let elsewhere = rig.strike(1, 64);
    rig.receiver.release(released);
    rig.receiver.stop_fading(released);
    rig.receiver.stop_fading(down);
    rig.receiver.stop_fading(elsewhere);
    assert_eq!(
        stops(&rig.send(0, control_change(120, 0))),
        [released, down]
    );
    assert_eq!(stops(&rig.send(0, control_change(120, 0))), [] as [u32; 0]);
    rig.receiver.end(elsewhere);
    assert_eq!(stops(&rig.send(1, control_change(120, 0))), [] as [u32; 0]);
}

/// What a note sounded may still be fading once a Mono Channel's next note took its sound
/// over: All Sound Off stops it too, until the caller ends it.
///
/// Spec: m1/rx/all-sound-off
#[test]
fn all_sound_off_stops_what_a_mono_takeover_left() {
    let mut rig = Rig::new(own_mode(true));
    let first = rig.strike(0, 60);
    let second = rig.strike(0, 62);
    let mut stopped = stops(&rig.send(0, control_change(120, 0)));
    stopped.sort_unstable();
    assert_eq!(stopped, [first, second]);
}

/// General MIDI System On says every sound goes, tails too ([`Event::Reset`]), so an All
/// Sound Off after it has none of them to stop.
#[test]
fn general_midi_on_leaves_no_fading_note_to_stop() {
    let mut rig = Rig::new(config());
    let id = rig.strike(0, 60);
    rig.receiver.stop_fading(id);
    let events = rig.universal(ALL, general_midi(gm::Mode::Level2SystemOn));
    assert!(events.contains(&Event::Reset(Status::Level2)), "{events:?}");
    assert_eq!(stops(&rig.send(0, control_change(120, 0))), [] as [u32; 0]);
}

/// Everything the receiver can be asked about its channels, keys and device.
fn everything_read(receiver: &Receiver<u32>) -> String {
    let universal = receiver.universal_receiver();
    let voice = universal.channel_voice_receiver();
    let mut all = format!(
        "{:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?}",
        receiver.status(),
        receiver.reverb(),
        receiver.chorus(),
        universal.master(),
        universal.tuned_channels(),
        universal.routed_channels(),
        universal.keyed_channels(),
        universal.dls(),
    );
    for on in MidiChannel::all() {
        let notes = voice.channel_notes();
        all += &format!(
            "\n{:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?}",
            receiver.role(on),
            receiver.program(on),
            voice.items(on),
            universal.controller_destinations(on),
            (
                notes.mode(on),
                notes.is_damper_down(on),
                notes.is_sostenuto_down(on)
            ),
            voice.channel_pitch(on),
            universal.key_tuning(on, key(60)),
            (36..44)
                .map(|number| receiver.key_controls(on, key(number)))
                .collect::<Vec<_>>(),
            universal.selected_registered(on),
        );
    }
    all
}

/// Moves something of every kind a System message returns: controllers, parameters, modes,
/// a Rhythm Channel, a route, a key, the Master settings of two IDs, a tuning, the effects and
/// DLS mode.
fn change_everything(rig: &mut Rig) {
    rig.universal(ALL, dls_on());
    change_settings(rig);
    rig.send(2, control_change(126, 1));
    rig.send(3, registered(Rpn::CHANNEL_COARSE_TUNING, 66 << 25));
    rig.send(1, program_change(48, Some(SOUND_SET_BANK)));
    rig.universal(ALL, volume(0x2000));
    rig.universal(OWN, volume(0x1000));
    rig.universal(ALL, coarse_tuning(0x4C));
    rig.universal(ALL, pressure_to_pitch(4));
    rig.universal(ALL, key_volume(10, 38, 20));
    rig.universal(ALL, reverb_type(2));
    rig.universal(ALL, octave_offset(5, 0x60));
}

fn dls_on() -> Universal {
    Universal::NonRealTime(universal::NonRealTime::Dls(dls::Message::On))
}

fn pressure_to_pitch(on: u8) -> Universal {
    let message = setting::Message::new(setting::ControlSource::ChannelPressure, channel(on))
        .with_destination(setting::Destination {
            parameter: MaybeReserved::Value(setting::ControlledParameter::Pitch),
            range: u7(0x46),
        })
        .unwrap();
    Universal::RealTime(universal::RealTime::ControllerDestinationSetting(message))
}

fn key_volume(on: u8, number: u8, value: u8) -> Universal {
    let control = key_based::Control {
        controller: key_based::ControllerNumber::new(7).unwrap(),
        value: u7(value),
    };
    let message = key_based::Message::new(channel(on), key(number))
        .with_control(control)
        .unwrap();
    Universal::RealTime(universal::RealTime::KeyBasedInstrumentControl(message))
}

fn reverb_type(value: u8) -> Universal {
    global_parameters(slot_path::reverb(), &[(0, value)])
}

fn octave_offset(on: u8, value: u8) -> Universal {
    let mut offsets = Offsets::<U7>::ZERO;
    offsets.0[0] = u7(value);
    let tuning = NonRealTime::ScaleOctaveTuning1Byte(ScaleOctave {
        channels: core::iter::once(channel(on)).collect(),
        offsets,
    });
    Universal::NonRealTime(universal::NonRealTime::MidiTuningStandard(tuning))
}

/// GM2 section 4.9.3: a device with its own mode that is told System Off reads, and chases, as a
/// new one of its configuration. (Stored tuning tables stay, so its channels are
/// [`equal_tempered`](tutti_universal_sysex::receiver::Receiver::equal_tempered), which a new
/// receiver with no table has no need to be.)
///
/// Spec: gm2/rx/system-off
#[test]
fn general_midi_off_leaves_a_new_receiver_of_the_devices_own_mode() {
    let mut rig = Rig::new(own_mode(true));
    let new = Rig::new(own_mode(true));
    for (message, _) in ON {
        rig.universal(ALL, general_midi(message));
        change_everything(&mut rig);
        assert_ne!(
            everything_read(&rig.receiver),
            everything_read(&new.receiver)
        );
        rig.universal(ALL, general_midi(gm::Mode::SystemOff));
        assert_eq!(
            everything_read(&rig.receiver),
            everything_read(&new.receiver)
        );
        let mut chased = [Vec::new(), Vec::new()];
        rig.receiver.chase(|ump| chased[0].push(ump));
        new.receiver.chase(|ump| chased[1].push(ump));
        assert_eq!(chased[0], chased[1]);
    }
}

/// What a caller that keeps copies has of the receiver.
#[derive(Debug, PartialEq)]
struct Copies {
    status: Status,
    effects: (String, String),
    roles: Vec<Role>,
    master: String,
    tunings: String,
    channels: Vec<String>,
    routes: Vec<String>,
    keys: Vec<String>,
    device: String,
}

impl Copies {
    fn read_all(receiver: &Receiver<u32>) -> Self {
        let mut copies = Self {
            status: receiver.status(),
            effects: Default::default(),
            roles: vec![Role::Melody; 16],
            master: String::new(),
            tunings: String::new(),
            channels: vec![String::new(); 16],
            routes: vec![String::new(); 16],
            keys: vec![String::new(); 16],
            device: String::new(),
        };
        let all = MidiChannel::all().collect();
        copies.refresh(
            receiver,
            Changes {
                universal: universal_receiver::Changes {
                    base: tutti_midi_receiver::Changes {
                        channels: all,
                        ..Default::default()
                    },
                    master: true,
                    tuning: true,
                    routes: all,
                    keys: all,
                    dls: true,
                    mip: true,
                },
                roles: all,
                status: true,
                effects: true,
            },
        );
        copies
    }

    /// Reads again what `changes` names, and nothing else.
    fn refresh(&mut self, receiver: &Receiver<u32>, changes: Changes) {
        let universal = receiver.universal_receiver();
        let voice = universal.channel_voice_receiver();
        if changes.status {
            self.status = receiver.status();
        }
        if changes.effects {
            self.effects = (
                format!("{:?}", receiver.reverb()),
                format!("{:?}", receiver.chorus()),
            );
        }
        for on in changes.roles {
            self.roles[on.index()] = receiver.role(on);
        }
        if changes.universal.master {
            self.master = format!("{:?}", universal.master());
        }
        if changes.universal.tuning {
            self.tunings = format!(
                "{:?} {:?} {:?}",
                universal.equal_tempered(),
                universal.tuned_channels(),
                MidiChannel::all()
                    .map(|on| voice.channel_pitch(on))
                    .collect::<Vec<_>>(),
            );
        }
        for on in changes.universal.base.channels {
            let notes = voice.channel_notes();
            self.channels[on.index()] = format!(
                "{:?} {:?} {:?}",
                receiver.program(on),
                voice.items(on),
                (notes.mode(on), notes.is_damper_down(on)),
            );
        }
        for on in changes.universal.routes {
            self.routes[on.index()] = format!("{:?}", universal.controller_destinations(on));
        }
        for on in changes.universal.keys {
            let controls: Vec<_> = (36..44)
                .map(|number| receiver.key_controls(on, key(number)))
                .collect();
            self.keys[on.index()] = format!("{controls:?}");
        }
        if changes.universal.dls || changes.universal.mip {
            let muted: Vec<_> = MidiChannel::all()
                .map(|on| universal.is_muted(on))
                .collect();
            self.device = format!("{:?} {muted:?}", universal.dls());
        }
    }
}

/// A System On names all it returned: a caller that reads again only what
/// [`Receiver::take_changes`] names has what the receiver has.
#[test]
fn what_general_midi_on_returns_is_all_in_the_changes() {
    for (message, _) in ON {
        let mut rig = Rig::new(config());
        change_everything(&mut rig);
        rig.receiver.take_changes();
        let mut copies = Copies::read_all(&rig.receiver);
        let before = Copies::read_all(&rig.receiver);
        // Fed directly: the rig's calls take the changes themselves.
        rig.receiver.receive_universal(Addressed {
            device_id: ALL,
            message: general_midi(message),
        });
        let changes = rig.receiver.take_changes();
        copies.refresh(&rig.receiver, changes);
        let after = Copies::read_all(&rig.receiver);
        assert_ne!(before, after);
        assert_eq!(copies, after);
    }
}

/// General MIDI's receiver has no Reset All Controllers of its own: the lists it is given decide
/// (RP-015 where they say nothing).
#[test]
fn a_reset_list_given_to_the_receiver_decides_what_reset_all_controllers_leaves() {
    static KEEPS_MODULATION: ResetList = ResetList {
        controllers: &[(ControllerNumber::MODULATION_WHEEL, Reset::Keep)],
        parameters: &[],
        settings: &[],
        unlisted: Unlisted::Rp015,
        values: ResetValues::Any,
    };
    let modulation = |rig: &mut Rig| {
        rig.send(0, control_change(1, 90));
        rig.send(0, control_change(121, 0));
        rig.state(0)
            .controller(ControllerNumber::MODULATION_WHEEL)
            .to_u7()
            .get()
    };
    let mut rig = Rig::new(config());
    assert_eq!(modulation(&mut rig), 0);
    let mut lists = ResetLists::NONE;
    lists.push(&KEEPS_MODULATION).unwrap();
    rig.receiver.set_reset_lists(channel(0), lists).unwrap();
    assert_eq!(modulation(&mut rig), 90);
}

/// Spec: m1/rx/identity-request
#[test]
fn a_device_with_an_identity_answers_a_request_for_it() {
    let identity = IdentityReply::MIDI2_NON_COMMERCIAL;
    let request = Universal::NonRealTime(universal::NonRealTime::GeneralInformation(
        Information::IdentityRequest,
    ));
    let mut rig = Rig::new(config().with_identity(identity));
    let reply = rig.receiver.receive_universal(Addressed {
        device_id: ALL,
        message: request,
    });
    let answer = Information::IdentityReply(identity);
    assert_eq!(
        reply.map(|reply| reply.message),
        Some(Universal::NonRealTime(
            universal::NonRealTime::GeneralInformation(answer)
        ))
    );
}

/// The room the universal receiver inside is made with is the device's configuration's.
#[test]
fn the_universal_receiver_is_made_with_the_devices_room() {
    let mut config = config();
    config.parameters = ParameterCapacity::new(3).unwrap();
    config.per_note_values = PerNoteCapacity::new(5).unwrap();
    config.key_values = KeyValueCapacity::new(7).unwrap();
    config.polyphony = MipValue::new(9).unwrap();
    let under = Rig::new(config).receiver.universal_receiver().config();
    let lower = under.channel_voice;
    assert_eq!(
        (lower.parameters, lower.per_note_values),
        (config.parameters, config.per_note_values)
    );
    assert_eq!(
        (under.key_values, under.polyphony),
        (config.key_values, config.polyphony)
    );
}

/// A reset keeps a stored tuning program; clearing puts it back and moves the note on it.
#[test]
fn clearing_the_tunings_takes_back_what_a_reset_keeps() {
    let mut rig = Rig::new(config());
    let up = FrequencyData::nearest(Semitones::new(61.0));
    let table = tutti_universal_sysex::tuning::KeyTable::new([up; 128]);
    rig.receiver.set_table(U7::MIN, U7::MIN, table).unwrap();
    rig.receiver.reset();
    let note = rig.strike(0, 60);
    assert_eq!(rig.pitch(note), Some(60.0));

    let mut rig = Rig::new(config());
    rig.receiver.set_table(U7::MIN, U7::MIN, table).unwrap();
    let note = rig.strike(0, 60);
    assert_eq!(rig.pitch(note), Some(61.0));
    rig.receiver.clear_tunings();
    let events: Vec<_> = core::iter::from_fn(|| rig.receiver.next_event()).collect();
    let [tutti_midi_receiver::Event::Retune { id, .. }] = events[..] else {
        panic!("{events:?}");
    };
    assert_eq!(id, note);
    assert_eq!(rig.pitch(note), Some(60.0));
    assert!(rig.receiver.take_changes().universal.tuning);
}

/// A device with General MIDI's rules and a start of its own switches a role by bank before
/// any System message, on channels that start as its settings say and with program 0 of
/// their role's bank (GM2 section 3.3.1).
#[test]
fn a_start_of_its_own_has_general_midis_rules_from_power_up() {
    let mut rig = Rig::new(own_start());
    assert_eq!(rig.receiver.status(), Status::Initialized);
    assert_eq!(rig.receiver.program(channel(0)).number, U7::MIN);
    assert_eq!(rig.receiver.role(channel(9)), Role::Rhythm);
    let told = Event::Role {
        channel: channel(9),
        role: Role::Melody,
    };
    assert_eq!(rig.send(9, program_change(0, Some(SOUND_SET_BANK))), [told]);
    assert_eq!(rig.receiver.role(channel(9)), Role::Melody);
    assert_eq!(pitches(&rig.send(0, bend(u32::MAX))), [(0, 12.0)]);
}

/// GM System On gives General MIDI's start, and GM System Off returns to the device's own,
/// where the rules still act.
#[test]
fn general_midi_off_returns_to_a_start_of_its_own_with_the_rules() {
    for (message, status) in ON {
        let mut rig = Rig::new(own_start());
        rig.universal(ALL, general_midi(message));
        assert_eq!(rig.receiver.status(), status);
        assert_eq!(pitches(&rig.send(0, bend(u32::MAX))), [(0, 2.0)]);
        rig.universal(ALL, general_midi(gm::Mode::SystemOff));
        assert_eq!(rig.receiver.status(), Status::Initialized);
        assert_eq!(pitches(&rig.send(0, bend(u32::MAX))), [(0, 12.0)]);
        rig.send(10, program_change(0, Some(PERCUSSION_BANK)));
        assert_eq!(rig.receiver.role(channel(10)), Role::Rhythm);
    }
}
