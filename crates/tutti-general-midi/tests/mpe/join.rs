//! A Member Channel that enters its zone after the Manager Channel was told something.

use tutti_midi_receiver::ItemSet;
use tutti_midi_receiver::{ChannelItem, ChannelValue};
use tutti_midi1::parameter_number::Rpn;
use tutti_ump::Message;
use tutti_ump::midi2::{ChannelVoice, ControlValue};
use tutti_ump::reserved::MaybeReserved;
use tutti_universal_sysex::controller_destination_setting::{
    self as setting, ControlSource, ControlledParameter, Destination,
};
use tutti_universal_sysex::tuning::{FrequencyData, KeyTable, Name, NonRealTime};
use tutti_universal_sysex::{Universal, universal};

use crate::support::*;

/// What the Manager Channel was told of its pedals, controllers, parameters and program is
/// given to the Channels a growing zone takes: their notes are sustained by its damper and
/// sound at its Channel Tuning. A Channel outside the zone is given none of it.
///
/// Spec: m1-100/rx/joining-channel-manager-state, m1-100/rx/zone-messages-on-members
#[test]
fn a_channel_that_joins_is_given_what_the_manager_was_told() {
    let program = tutti_midi1::channel_voice::Message::ProgramChange(u7(48));
    let mut rig = Rig::lower_zone(3);
    for controller in [(7, 30), (11, 90), (1, 40), (65, 127), (66, 127), (67, 127)] {
        rig.send(0, control_change(controller.0, controller.1));
    }
    rig.send(0, control_change(69, 127));
    rig.send(0, control_change(64, 127));
    rig.send(0, control_change(0, 0x79));
    rig.send(0, control_change(32, 3));
    rig.send(0, program);
    // Channel Coarse Tuning, a semitone up (RPN 00/02).
    rig.registered(0, 2, 65);
    rig.configure(0, 7);
    for on in 4..=7 {
        assert_eq!(rig.differs(on, &rig, 1), ItemSet::EMPTY, "{on}");
        let now = rig.receiver.general_midi().program(channel(on));
        assert_eq!((now.number, now.bank.lsb), (u7(48), u7(3)), "{on}");
        let notes = rig.channel_notes();
        assert!(notes.is_damper_down(channel(on)), "{on}");
        assert!(notes.is_sostenuto_down(channel(on)), "{on}");
        assert!(notes.is_soft_down(channel(on)), "{on}");
        assert!(notes.is_portamento_on(channel(on)), "{on}");
        assert!(notes.is_hold_2_down(channel(on)), "{on}");
    }
    assert_ne!(rig.state(8).volume(), rig.state(0).volume());
    assert!(!rig.channel_notes().is_damper_down(channel(8)));
    rig.send(0, control_change(69, 0));
    let id = rig.strike(5, 60);
    assert_eq!(rig.pitch(id), Some(61.0));
    assert_eq!(rig.lift(5, 60), [] as [u32; 0]);
    assert_eq!(released(&rig.send(0, control_change(64, 0))), [id]);
}

/// The Manager Channel's Pitch Bend, Channel Pressure and CC 74 reach the notes of a Channel
/// that joins, over the Pitch Bend Sensitivities the MPE Configuration Message that grew the
/// zone set again: 2 semitones for the Manager Channel and 48 for a Member Channel.
///
/// Spec: m1-100/rx/combine-manager-and-member, m1-100/rx/default-sensitivity
#[test]
fn a_channel_that_joins_is_combined_with_the_managers_bend_at_the_new_sensitivities() {
    let mut rig = Rig::lower_zone(3);
    rig.registered(0, 0, 7);
    rig.registered(1, 0, 12);
    rig.send(0, bend(0x3FFF));
    rig.send(0, pressure(80));
    rig.send(0, control_change(74, 74));
    rig.configure(0, 7);
    let id = rig.strike(5, 60);
    assert_eq!(rig.pitch(id), Some(62.0));
    assert_eq!(rig.pressure_and_timbre(id), Some((80, 74)));
    rig.send(5, bend(0x3FFF));
    assert_eq!(rig.pitch(id), Some(110.0));
}

/// A Channel that moves to the other zone is given what that zone's Manager Channel was told,
/// and one that moves to a zone whose Manager Channel enters MPE control with it is given
/// nothing that Channel had before.
///
/// Spec: m1-100/rx/joining-channel-manager-state, m1-100/rx/zone-change-stops-notes
#[test]
fn a_channel_that_moves_is_given_its_new_managers_state() {
    let mut rig = Rig::lower_zone(7);
    rig.send(0, control_change(7, 30));
    rig.send(0, control_change(64, 127));
    // Channel 15 is in no zone when it is told this, and is cleared as it becomes a Manager.
    rig.send(15, control_change(7, 55));
    rig.configure(15, 9);
    let mut plain = Rig::new(config());
    plain.configure(15, 9);
    for on in 6..=15 {
        assert_eq!(rig.state(on), plain.state(on), "{on}");
        assert!(!rig.channel_notes().is_damper_down(channel(on)), "{on}");
    }
    rig.send(15, control_change(7, 80));
    rig.configure(15, 11);
    let sensitivity = ChannelItem::Value(ChannelValue::PitchBendSensitivity);
    for on in 4..=5 {
        // All but the sensitivity, which is the zone's for its Member Channels.
        let differs: Vec<_> = rig.differs(on, &rig, 15).iter().collect();
        assert_eq!(differs, [sensitivity], "{on}");
        assert!(!rig.channel_notes().is_damper_down(channel(on)), "{on}");
    }
    assert_ne!(rig.state(3).volume(), rig.state(15).volume());
}

/// A Controller Destination Setting that names the Manager Channel routes a Channel that joins,
/// from where the Manager Channel's controller is.
///
/// Spec: m1-100/rx/manager-destination-setting, m1-100/rx/joining-channel-manager-state
#[test]
fn a_channel_that_joins_is_routed_as_the_manager_is() {
    let to_pitch = |controller| {
        let source = setting::ControllerNumber::new(controller).unwrap();
        let destination = Destination {
            parameter: MaybeReserved::Value(ControlledParameter::Pitch),
            range: u7(0x4C),
        };
        let message = setting::Message::new(ControlSource::ControlChange(source), channel(0))
            .with_destination(destination)
            .unwrap();
        Universal::RealTime(universal::RealTime::ControllerDestinationSetting(message))
    };
    let mut rig = Rig::routing_zone(3);
    rig.universal(to_pitch(1));
    rig.send(0, control_change(1, 127));
    rig.configure(0, 7);
    let pitch_control = |rig: &Rig, on| {
        let receiver = rig.receiver.general_midi().universal_receiver();
        receiver.channel_voice_receiver().pitch_control(channel(on))
    };
    assert_eq!(pitch_control(&rig, 5), pitch_control(&rig, 1));
    let id = rig.strike(5, 60);
    let pitch = rig.pitch(id).unwrap();
    assert!((pitch - 72.0).abs() < 0.001, "{pitch}");

    let mut rig = Rig::routing_zone(3);
    rig.universal(to_pitch(74));
    rig.configure(0, 7);
    let id = rig.strike(5, 60);
    rig.send(5, control_change(74, 127));
    assert_eq!(rig.pressure_and_timbre(id), Some((0, 64)));
    let pitch = rig.pitch(id).unwrap();
    assert!((pitch - 72.0).abs() < 0.001, "{pitch}");
}

/// The Manager Channel's tuning program, selected after a System On, is played by a Channel
/// that joins, a program 0 selected again too.
///
/// Spec: m1-100/rx/joining-channel-manager-state
#[test]
fn a_channel_that_joins_plays_the_managers_tuning_program() {
    let mut table = KeyTable::equal_temperament();
    table.set(
        key(60),
        FrequencyData::from_parts(u7(61), tutti_midi1::U14::new(0).unwrap()),
    );
    let dump = Universal::NonRealTime(universal::NonRealTime::MidiTuningStandard(
        NonRealTime::BulkDumpReply {
            program: u7(0),
            name: Name::BLANK,
            table,
        },
    ));
    let mut rig = Rig::new(config());
    rig.universal(dump);
    rig.receiver.reset();
    rig.configure(0, 3);
    rig.receiver.receive(
        channel(0),
        ChannelVoice::RegisteredController {
            controller: Rpn::TUNING_PROGRAM_SELECT,
            value: ControlValue::MIN,
        },
        0,
        |_| None,
    );
    rig.configure(0, 7);
    let id = rig.strike(5, 60);
    assert_eq!(rig.pitch(id), Some(61.0));
}

/// A fresh receiver fed the chase of a zone that grew has its new Channels as the original.
///
/// Spec: m1-100/rx/joining-channel-manager-state
#[test]
fn a_grown_zone_is_chased_as_it_is() {
    let mut original = Rig::lower_zone(3);
    original.send(0, control_change(7, 40));
    original.send(0, control_change(64, 127));
    original.configure(0, 7);
    let mut successor = Rig::new(config());
    original.receiver.chase(|ump| {
        let Ok(Message::Midi2ChannelVoice(address, voice)) = ump.decode() else {
            panic!("{ump:?}");
        };
        successor
            .receiver
            .receive(address.channel, voice, 0, |_| None);
    });
    for on in 0..16 {
        assert_eq!(successor.differs(on, &original, on), ItemSet::EMPTY, "{on}");
        assert_eq!(
            successor.channel_notes().is_damper_down(channel(on)),
            original.channel_notes().is_damper_down(channel(on)),
            "{on}"
        );
    }
}
