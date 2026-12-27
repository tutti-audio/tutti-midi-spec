//! A device of General MIDI Level 1 or Lite (GM1 Developer Guidelines, RP-003 and RP-033).

use tutti_general_midi::receiver::Checkpoint;
use tutti_midi1::channel_voice::Message;
use tutti_midi1::receiver::PedalsAndModes;
use tutti_ump::Ump;
use tutti_ump::midi2::ChannelVoice;
use tutti_ump::stream::Protocol;
use tutti_universal_sysex::tuning::{
    FrequencyData, KeyChange, KeyChanges, NonRealTime, SingleNoteTuningChangeBank,
};

use super::protocol::feed;
use super::*;

const LEVELS: [GeneralMidi; 2] = [GeneralMidi::Level1, GeneralMidi::Lite];

/// A device of `level` that has read GM1 System On.
fn device(level: GeneralMidi) -> Rig {
    let mut rig = Rig::new(only(level));
    rig.universal(ALL, general_midi(gm::Mode::SystemOn));
    rig
}

fn midi1(rig: &mut Rig, on: u8, message: Message) {
    let packet: Ump = tutti_ump::Message::midi1(channel(on), message).into();
    feed(&mut rig.receiver, &[packet], true);
}

/// Spec: rp-003/p.2#2
#[test]
fn channel_10_is_the_one_rhythm_channel() {
    for level in LEVELS {
        let mut rig = device(level);
        rig.send(10, program_change(0, Some(PERCUSSION_BANK)));
        rig.send(9, program_change(0, Some(SOUND_SET_BANK)));
        for on in 0..16 {
            let role = if on == 9 { Role::Rhythm } else { Role::Melody };
            assert_eq!(rig.receiver.role(channel(on)), role, "{level:?} {on}");
        }
    }
}

/// Bank Select picks nothing, in either Protocol, so no variation can be selected.
///
/// Spec: rp-003/dg/p.11#1, rp-003/dg/p.14#3
#[test]
fn bank_select_is_ignored() {
    for level in LEVELS {
        let mut rig = device(level);
        for number in [0, 32] {
            assert_eq!(rig.send(0, control_change(number, 5)), []);
            let select = ControllerNumber::new(number).unwrap();
            midi1(&mut rig, 1, Message::control_change(select, u7(5)));
        }
        rig.send(0, program_change(40, Some(u7(5))));
        midi1(&mut rig, 1, Message::ProgramChange(u7(40)));
        for on in [0, 1] {
            let program = rig.receiver.program(channel(on));
            let bank = Bank {
                msb: SOUND_SET_BANK,
                lsb: U7::MIN,
            };
            assert_eq!((program.bank, program.number), (bank, u7(40)), "{level:?}");
        }
    }
}

/// Spec: rp-003/dg/p.15#1, rp-033/3.2.2#1
#[test]
fn a_program_change_on_channel_10_changes_nothing() {
    for level in LEVELS {
        let mut rig = device(level);
        let before = rig.receiver.program(channel(9));
        for bank in [None, Some(PERCUSSION_BANK), Some(SOUND_SET_BANK)] {
            assert_eq!(rig.send(9, program_change(25, bank)), [], "{level:?}");
            assert_eq!(rig.receiver.program(channel(9)), before, "{level:?}");
        }
    }
}

/// The keys of Channel 10 that a Note Off releases.
fn released_by_note_off(rig: &mut Rig) -> Vec<u8> {
    (35..=81)
        .filter(|&number| {
            rig.strike(9, number);
            !rig.lift(9, number).is_empty()
        })
        .collect()
}

/// Spec: rp-003/dg/p.15#3
#[test]
fn only_the_long_whistle_and_the_long_guiro_take_note_off_at_level_1() {
    let mut rig = device(GeneralMidi::Level1);
    assert_eq!(released_by_note_off(&mut rig), [72, 74]);
}

/// RP-033 section 3.1.8.1: no drum of GM Lite takes Note Off.
#[test]
fn no_drum_takes_note_off_on_a_lite_device() {
    let mut rig = device(GeneralMidi::Lite);
    assert_eq!(released_by_note_off(&mut rig), []);
}

#[test]
fn general_midi_2_on_is_ignored() {
    for level in LEVELS {
        let plain = only(level);
        for config in [plain, own_and(level)] {
            let mut rig = Rig::new(config);
            rig.send(0, control_change(7, 3));
            let on = general_midi(gm::Mode::Level2SystemOn);
            assert_eq!(rig.universal(ALL, on), [], "{level:?}");
            assert_eq!(rig.receiver.status(), Status::Initialized);
            let volume = rig.state(0).controller(ControllerNumber::CHANNEL_VOLUME);
            assert_eq!(volume.to_u7(), u7(3));
        }
    }
}

/// A device with a mode of its own takes a bank until it is put into General MIDI.
#[test]
fn a_mode_of_its_own_is_not_narrowed() {
    let mut rig = Rig::new(own_and(GeneralMidi::Level1));
    rig.send(9, program_change(25, Some(u7(5))));
    assert_eq!(rig.receiver.program(channel(9)).number, u7(25));
}

/// With General MIDI's rules from power-up it takes none, before any System message.
#[test]
fn a_start_of_its_own_ignores_bank_select_from_power_up() {
    for level in LEVELS {
        let modes = Modes::GeneralMidiWithOwnStart(InitializedMode::general_midi_2(), level);
        let mut rig = Rig::new(config().with_modes(modes));
        rig.send(0, program_change(25, Some(u7(5))));
        let program = rig.receiver.program(channel(0));
        assert_eq!(
            (program.bank.msb, program.number),
            (SOUND_SET_BANK, u7(25)),
            "{level:?}"
        );
        assert_eq!(rig.receiver.status(), Status::Initialized);
    }
}

/// Spec: rp-003/dg/p.4#1
#[test]
fn a_message_outside_general_midi_leaves_it_in_general_midi() {
    let mut rig = Rig::new(own_and(GeneralMidi::Level1));
    rig.universal(ALL, general_midi(gm::Mode::SystemOn));
    rig.send(0, control_change(0, 5));
    rig.send(0, program_change(3, Some(u7(5))));
    rig.universal(ALL, general_midi(gm::Mode::Level2SystemOn));
    assert_eq!(rig.receiver.status(), Status::Level1);
}

/// Controllers that General MIDI Level 1 gives no work ask nothing of the instrument and move
/// no note.
///
/// Spec: rp-003/dg/p.13#1
#[test]
fn a_controller_with_no_work_changes_nothing() {
    let mut rig = device(GeneralMidi::Level1);
    let note = rig.strike(0, 60);
    let pitch = rig.pitch(note);
    for number in [3, 9, 14, 15, 20, 31, 85, 90, 102, 119] {
        assert_eq!(rig.send(0, control_change(number, 100)), [], "{number}");
        assert_eq!(rig.pitch(note), pitch, "{number}");
    }
}

/// The Program Changes of `packets`, as channel and program.
fn programs(packets: &[Ump]) -> Vec<(u8, u8)> {
    let read = |ump: &Ump| match ump.decode() {
        Ok(tutti_ump::Message::Midi2ChannelVoice(
            address,
            ChannelVoice::ProgramChange { program, .. },
        )) => Some((address.channel.get(), program.get())),
        _ => None,
    };
    packets.iter().filter_map(read).collect()
}

/// A role your instrument changes leaves a channel a program that no Program Change of a chase
/// can bring: a Rhythm Channel of Level 1 takes none.
#[test]
fn a_chase_of_level_1_writes_no_program_change_the_target_ignores() {
    let level = GeneralMidi::Level1;
    let mut rig = device(level);
    let mut told = Checkpoint::new(only(level));
    let mut chased = |rig: &Rig| {
        let packets = returns::paced(&rig.receiver, &mut told, Protocol::Midi2, false);
        programs(&packets)
    };
    rig.send(0, program_change(40, None));
    assert_eq!(chased(&rig), [(0, 40)]);
    rig.receiver.set_role(channel(0), Role::Rhythm);
    rig.receiver.set_role(channel(9), Role::Melody);
    assert_eq!(chased(&rig), []);
}

/// Where only a System message can give the target a tuning back, the chase of a device that
/// has been told none sends the one its level knows. A device without General MIDI takes none,
/// and is sent none.
#[test]
fn a_chase_sends_the_system_message_the_device_knows() {
    let own = Modes::Own(InitializedMode::PLAIN, PedalsAndModes::Apply);
    for modes in LEVELS.map(Modes::GeneralMidi).into_iter().chain([own]) {
        let config = config().with_modes(modes);
        // Tuning program 0 is retuned, and then every channel is put back to equal
        // temperament, which leaves the program retuned.
        let retuned = |reset: bool| {
            let mut rig = Rig::new(config);
            let mut changes = KeyChanges::new();
            let change = KeyChange {
                key: key(60),
                frequency: FrequencyData::nearest(Semitones::new(61.0)),
            };
            changes.push_within_capacity(change).unwrap();
            let change = SingleNoteTuningChangeBank {
                bank: U7::MIN,
                program: U7::MIN,
                changes,
            };
            let change = NonRealTime::SingleNoteTuningChangeWithBank(change);
            let change = universal::NonRealTime::MidiTuningStandard(change);
            rig.universal(ALL, Universal::NonRealTime(change));
            if reset {
                rig.receiver.reset();
            }
            rig
        };
        let mut told = Checkpoint::new(config);
        let mut target = retuned(false);
        let chased = |position: &Rig, told: &mut Checkpoint| {
            returns::paced(&position.receiver, told, Protocol::Midi2, false)
        };
        chased(&target, &mut told);
        let packets = chased(&retuned(true), &mut told);
        // A System Exclusive 7 whose payload has General MIDI's sub-ID.
        let system = packets
            .iter()
            .any(|ump| ump.words()[0] >> 28 == 3 && ump.words()[1] >> 24 == 0x09);
        assert_eq!(system, modes != own, "{modes:?}");
        feed(&mut target.receiver, &packets, false);
        let note = target.strike(0, 60);
        let pitch = if modes == own { 61.0 } else { 60.0 };
        assert_eq!(target.pitch(note), Some(pitch), "{modes:?}");
    }
}

/// A device without General MIDI is given no Rhythm Channel by any GM System message.
#[test]
fn a_device_without_general_midi_ignores_the_system_messages() {
    let mut rig =
        Rig::new(config().with_modes(Modes::Own(InitializedMode::PLAIN, PedalsAndModes::Apply)));
    rig.send(0, control_change(7, 3));
    for mode in [
        gm::Mode::SystemOn,
        gm::Mode::Level2SystemOn,
        gm::Mode::SystemOff,
    ] {
        assert_eq!(rig.universal(ALL, general_midi(mode)), [], "{mode:?}");
        assert_eq!(rig.receiver.status(), Status::Initialized, "{mode:?}");
        assert_eq!(rig.receiver.role(channel(9)), Role::Melody, "{mode:?}");
        let volume = rig.state(0).controller(ControllerNumber::CHANNEL_VOLUME);
        assert_eq!(volume.to_u7(), u7(3), "{mode:?}");
    }
}

/// A device of `level` with a plain mode of its own.
fn own_and(level: GeneralMidi) -> Config {
    config().with_modes(Modes::OwnAndGeneralMidi(InitializedMode::PLAIN, level))
}

/// An instrument with rules of its own has the pedals and mode messages kept: the pedal holds
/// no note, All Notes Off and Mono Mode On move none, and the pedal's value is there to read.
#[test]
fn a_device_of_its_own_can_keep_the_pedals_and_mode_messages() {
    for pedals_and_modes in [PedalsAndModes::Apply, PedalsAndModes::Keep] {
        let applies = pedals_and_modes == PedalsAndModes::Apply;
        let own = Modes::Own(InitializedMode::PLAIN, pedals_and_modes);
        let mut rig = Rig::new(config().with_modes(own));
        rig.send(0, control_change(64, 127));
        let struck = rig.strike(0, 60);
        assert_eq!(rig.lift(0, 60), if applies { vec![] } else { vec![struck] });
        assert_eq!(
            rig.state(0)
                .controller(ControllerNumber::DAMPER_PEDAL)
                .to_u7(),
            u7(127)
        );

        rig.send(0, control_change(64, 0));
        let sounding = rig.strike(0, 62);
        let stopped = released(&rig.send(0, control_change(123, 0)));
        assert_eq!(stopped, if applies { vec![sounding] } else { vec![] });
        rig.send(0, control_change(126, 1));
        assert_eq!(rig.channel_notes().is_mono(channel(0)), applies);
    }
}
