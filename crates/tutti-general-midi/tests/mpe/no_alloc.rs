//! Nothing allocates after `new`, on the receiver or on its clone, and no call reports more
//! than [`Receiver::max_events`].

use assert_no_alloc::assert_no_alloc;
use tutti_general_midi::mpe::Receiver;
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
    let mut count = |events: usize| {
        assert!(events <= max, "{events} of {max}");
        most = most.max(events);
    };
    let count_members = MemberCount::new(15).unwrap();
    let zones = Zones::from_zone(Configuration::new(Kind::Lower, count_members).into());
    count(receiver.set_layout(Some(zones)).len());
    let send = |receiver: &mut Receiver<u32>, on: u8, message, id: u32| match receiver
        .translate(channel(on), message)
    {
        Some(voice) => receiver
            .receive(channel(on), voice, id, |_| None)
            .events
            .len(),
        None => 0,
    };
    for id in 0..200_u32 {
        let on = 1 + (id % 15) as u8;
        count(send(receiver, on, note_on(30 + (id % 80) as u8), id));
    }
    for message in [
        control_change(64, 127),
        bend(0x3FFF),
        pressure(64),
        control_change(123, 0),
        control_change(121, 0),
        control_change(7, 20),
    ] {
        count(send(receiver, 0, message, 0));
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
        count(receiver.receive_universal(routed(source)).events.len());
        count(send(receiver, 0, pressure(100), 0));
        count(send(receiver, 0, control_change(74, 100), 0));
    }
    // Member Channels that join are given what the Manager Channel was told.
    for members in [3, 15] {
        let members = MemberCount::new(members).unwrap();
        let zone = Configuration::new(Kind::Lower, members);
        count(
            receiver
                .set_layout(Some(Zones::from_zone(zone.into())))
                .len(),
        );
    }
    let tuning = real_time(device_control::Message::MasterCoarseTuning(u7(0x42)));
    let system_on = Universal::NonRealTime(universal::NonRealTime::GeneralMidi(
        gm::Mode::Level2SystemOn,
    ));
    count(
        receiver
            .receive_universal(support::universal(tuning))
            .events
            .len(),
    );
    for id in 0..80_u32 {
        count(send(receiver, 1 + (id % 15) as u8, note_on(60), 1_000 + id));
    }
    receiver.stop_fading(1_000);
    receiver.release(1_001);
    receiver.end(1_002);
    count(receiver.turn_voices_off().len());
    let mut packets = 0;
    receiver.chase(|_| packets += 1);
    count(
        receiver
            .receive_universal(support::universal(system_on))
            .events
            .len(),
    );
    count(receiver.set_layout(None).len());
    for id in 0..80_u32 {
        count(send(receiver, 1 + (id % 15) as u8, note_on(60), 2_000 + id));
    }
    count(receiver.system_reset().len());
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
