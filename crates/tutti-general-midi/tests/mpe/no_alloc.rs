//! Nothing allocates after `new`, on the receiver or on its clone, and no call reports more
//! than [`Receiver::max_events`].

use core::ops::ControlFlow;

use assert_no_alloc::assert_no_alloc;
use tutti_general_midi::mpe::{ChaseCursor, Checkpoint, Receiver};
use tutti_mpe::Zones;
use tutti_mpe::zone::{Configuration, Kind, MemberCount};
use tutti_ump::reserved::MaybeReserved;
use tutti_units::Losses;
use tutti_universal_sysex::controller_destination_setting::{
    self as setting, ControlSource, ControlledParameter, Destination,
};
use tutti_universal_sysex::{Universal, device_control, gm, universal};

use crate::support::{self, *};

/// Every entry point past capacity, the longest of them among them: a Manager Channel's
/// message over 64 notes of 15 Member Channels, a Master Tuning, a System On and a change of
/// zones.
fn play(receiver: &mut Receiver<u32>) -> usize {
    let max = Receiver::<u32>::max_events(&receiver.general_midi().config());
    let mut most = 0;
    let mut count = |receiver: &mut Receiver<u32>| {
        let events = core::iter::from_fn(|| receiver.next_event()).count();
        assert!(events <= max, "{events} of {max}");
        most = most.max(events);
    };
    let count_members = MemberCount::new(15).unwrap();
    let zones = Zones::from_zone(Configuration::new(Kind::Lower, count_members).into());
    receiver.set_layout(Some(zones));
    count(receiver);
    let send = |receiver: &mut Receiver<u32>, on: u8, message, id: u32| {
        if let Some(voice) = receiver.translate(channel(on), message) {
            receiver.receive(channel(on), voice, id, |_| None);
        }
    };
    for id in 0..200_u32 {
        let on = 1 + (id % 15) as u8;
        send(receiver, on, note_on(30 + (id % 80) as u8), id);
        count(receiver);
    }
    for message in [
        control_change(64, 127),
        bend(0x3FFF),
        pressure(64),
        control_change(123, 0),
        control_change(121, 0),
        control_change(7, 20),
    ] {
        send(receiver, 0, message, 0);
        count(receiver);
    }
    // The Manager Channel's settings reach all 16 Channels, one replacing another.
    let routed = |source| {
        let message = setting::Message::new(source, channel(0)).with_destination(Destination {
            parameter: MaybeReserved::Value(ControlledParameter::Pitch),
            range: u7(0x4C),
        });
        let message = universal::RealTime::ControllerDestinationSetting(message.unwrap());
        support::universal(Universal::RealTime(message))
    };
    let cc = |number| ControlSource::ControlChange(setting::ControllerNumber::new(number).unwrap());
    for source in [ControlSource::ChannelPressure, cc(74), cc(16), cc(74)] {
        receiver.receive_universal(routed(source));
        count(receiver);
        send(receiver, 0, pressure(100), 0);
        count(receiver);
        send(receiver, 0, control_change(74, 100), 0);
        count(receiver);
    }
    // Member Channels that join are given what the Manager Channel was told.
    for members in [3, 15] {
        let members = MemberCount::new(members).unwrap();
        let zone = Configuration::new(Kind::Lower, members);
        receiver.set_layout(Some(Zones::from_zone(zone.into())));
        count(receiver);
    }
    let tuning = real_time(device_control::Message::MasterCoarseTuning(u7(0x42)));
    let system_on = Universal::NonRealTime(universal::NonRealTime::GeneralMidi(
        gm::Mode::Level2SystemOn,
    ));
    receiver.receive_universal(support::universal(tuning));
    count(receiver);
    for id in 0..80_u32 {
        send(receiver, 1 + (id % 15) as u8, note_on(60), 1_000 + id);
        count(receiver);
    }
    receiver.stop_fading(1_000);
    receiver.release(1_001);
    receiver.end(1_002);
    receiver.turn_voices_off();
    count(receiver);
    receiver.receive_universal(support::universal(system_on));
    count(receiver);
    receiver.set_layout(None);
    count(receiver);
    for id in 0..80_u32 {
        send(receiver, 1 + (id % 15) as u8, note_on(60), 2_000 + id);
        count(receiver);
    }
    receiver.system_reset();
    count(receiver);
    receiver.forget_notes();
    receiver.reset();
    most
}

#[test]
fn a_full_receiver_and_its_copy_allocate_nothing() {
    let zone = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
    let mut receiver: Receiver<u32> = Receiver::new(tutti_ump::Group::MIN, config())
        .with_initialized_layout(Some(Zones::from_zone(zone.into())));
    let mut copy = receiver.clone();
    let (most, again) = assert_no_alloc(|| (play(&mut receiver), play(&mut copy)));
    assert_eq!(most, again);
    // It was long: more than one event for each of 64 notes.
    assert!(most > 64, "{most}");
    assert_ne!(receiver.losses(), Losses::ZERO);
}

/// A paced chase, its lift and its walk back to the start allocate nothing.
#[test]
fn a_paced_chase_allocates_nothing() {
    let mut source = Rig::routing_zone(7);
    for message in [control_change(64, 127), control_change(7, 20), bend(0x3000)] {
        source.send(0, message);
        source.send(2, message);
    }
    source.universal(Universal::RealTime(
        universal::RealTime::ControllerDestinationSetting(
            setting::Message::new(ControlSource::ChannelPressure, channel(0))
                .with_destination(Destination {
                    parameter: MaybeReserved::Value(ControlledParameter::Pitch),
                    range: u7(0x4C),
                })
                .unwrap(),
        ),
    ));
    let source = source.receiver;
    let mut told = Checkpoint::new(routing_config());
    let mut packets = 0;
    let mut emit = |_| {
        packets += 1;
        ControlFlow::Continue(())
    };
    assert_no_alloc(|| {
        let mut cursor = ChaseCursor::default();
        let _ = source
            .chase_paced(&mut told, &mut cursor, &mut emit)
            .unwrap();
        let _ = source.lift_switches(&mut told, &cursor, &mut emit).unwrap();
        let _ = source
            .chase_to_start_paced(&mut told, &mut ChaseCursor::default(), &mut emit)
            .unwrap();
    });
    assert!(packets > 16, "{packets}");
}
