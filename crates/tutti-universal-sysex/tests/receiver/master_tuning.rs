//! Master Fine and Coarse Tuning (CA-025) as part of every channel's pitch, and the Master
//! Volume and Balance the receiver keeps.

use tutti_ump::midi2::BendValue;

use super::*;

/// CA-025 p.2: fine tuning is 100/8192 cents a step about `00 40`: `00 00` is -100 cents,
/// `00 40` is A440 and `7F 7F` is +8191 steps; every channel moves.
///
/// Spec: ca-025/rx/master-tuning
#[test]
fn master_fine_tuning_is_a_hundred_over_8192_cents_a_step() {
    let mut rig = Rig::new(config(poly(16)));
    let moved = channel_pitches(&rig.universal(fine_tuning(0)));
    assert_eq!(moved.len(), 16, "every channel");
    assert!(moved.iter().all(|&(_, pitch)| pitch == -1.0), "-100 cents");
    let moved = channel_pitches(&rig.universal(fine_tuning(0x3FFF)));
    assert_eq!(moved[0].1, 8191.0 / 8192.0);
    let moved = channel_pitches(&rig.universal(fine_tuning(0x2000)));
    assert!(moved.iter().all(|&(_, pitch)| pitch == 0.0), "A440");
}

/// CA-025 p.2: coarse tuning is a semitone a step about `00 40`; `00 00` is -64 semitones and
/// `00 7F` +63.
///
/// Spec: ca-025/rx/master-tuning, gm2/rx/master-coarse-range
#[test]
fn master_coarse_tuning_is_a_semitone_a_step() {
    let mut rig = Rig::new(config(poly(16)));
    for (msb, semitones) in [(0x00, -64.0), (0x40, 0.0), (0x4C, 12.0), (0x7F, 63.0)] {
        let moved = channel_pitches(&rig.universal(coarse_tuning(msb)));
        assert_eq!(moved.len(), 16);
        assert!(
            moved.iter().all(|&(_, pitch)| pitch == semitones),
            "{msb:#x}: {moved:?}"
        );
    }
}

/// CA-025: the total displacement is the sum of the displacement of Master Fine Tuning and
/// that of Fine Tuning using RPN, and likewise coarse; the channel's wheel adds as it always
/// did, and a sounding note's pitch carries the sum.
///
/// Spec: ca-025/rx/master-tuning
#[test]
fn the_master_tuning_sums_with_the_channels_own_tuning_and_wheel() {
    let mut rig = Rig::new(config(poly(16)));
    rig.strike(0, 60);
    // Channel Coarse Tuning (RPN 2) +3 on channel 0: the MSB is 64 + 3.
    rig.send(0, registered(Rpn::CHANNEL_COARSE_TUNING, 67 << 25));
    let moved = channel_pitches(&rig.universal(coarse_tuning(0x42)));
    let pitch_of = |on: u8| moved.iter().find(|&&(c, _)| c == on).unwrap().1;
    assert_eq!(pitch_of(0), 5.0, "+2 master and +3 channel");
    assert_eq!(pitch_of(1), 2.0);
    assert_eq!(rig.pitch(1), Some(65.0));
    // A full wheel up on channel 1 spans the default 2 semitones.
    let bend = rig.send(1, ChannelVoice::PitchBend(BendValue::MAX));
    assert!((channel_pitches(&bend)[0].1 - 4.0).abs() < 1e-3);
}

/// CA-025 p.2: the message is not to shift the notes of a key-based instrument, so a channel
/// left out of the tuned ones keeps its pitch, and is moved by its own wheel alone.
///
/// Spec: ca-025/rx/master-tuning
#[test]
fn a_channel_that_takes_no_tuning_is_not_retuned() {
    let mut rig = Rig::new(config(poly(16)));
    let melodic = MidiChannel::all().filter(|c| c.get() != 9).collect();
    rig.receiver.set_tuned_channels(melodic);
    let moved = channel_pitches(&rig.universal(coarse_tuning(0x4C)));
    assert_eq!(moved.len(), 15);
    assert!(moved.iter().all(|&(c, pitch)| c != 9 && pitch == 12.0));
    let bend = rig.send(9, ChannelVoice::PitchBend(BendValue::MAX));
    assert!(
        (channel_pitches(&bend)[0].1 - 2.0).abs() < 1e-3,
        "the wheel alone"
    );
}

/// The channels that take the Master Tuning can change while it is set: the ones whose pitch
/// that moves are told.
#[test]
fn a_change_of_the_tuned_channels_moves_their_pitch() {
    let mut rig = Rig::new(config(poly(16)));
    rig.universal(coarse_tuning(0x4C));
    let without = |on: u8| MidiChannel::all().filter(|c| c.get() != on).collect();
    let out = {
        rig.receiver.set_tuned_channels(without(9));
        rig.receiver.events()
    };
    let moved = channel_pitches(&out);
    assert!(moved.contains(&(9, 0.0)), "{moved:?}");
    let out = {
        rig.receiver.set_tuned_channels(without(8));
        rig.receiver.events()
    };
    let moved = channel_pitches(&out);
    assert!(
        moved.contains(&(8, 0.0)) && moved.contains(&(9, 12.0)),
        "{moved:?}"
    );
}

/// GM2 section 4.9.1 (p.22): System On returns the device to its initial status, in which
/// Master Volume is `7F 7F` (section 4.1, p.16) and the master tunings are `40 00` (sections
/// 4.2 and 4.3, p.16), and M1 p.57 keeps what each ID was sent apart: both IDs return, and so
/// does the balance, to its centre. A copy keeps what the original had.
#[test]
fn a_reset_returns_every_master_setting_to_its_default() {
    let mut rig = Rig::new(config(poly(16)));
    let own = Recipient::Device(tutti_universal_sysex::DeviceId::DEFAULT);
    rig.universal(coarse_tuning(0x4C));
    rig.universal(fine_tuning(0));
    for device_id in [own, Recipient::AllCall] {
        for message in [
            device_control::Message::MasterVolume(U14::MIN),
            device_control::Message::MasterBalance(U14::MIN),
        ] {
            let message = device_control(message);
            rig.receiver
                .receive_universal(Addressed { device_id, message });
        }
    }
    let copy = rig.receiver.clone();
    assert_eq!(copy.master(), rig.receiver.master());
    assert_eq!(
        copy.channel_voice_receiver()
            .channel_pitch(channel(0))
            .get(),
        11.0
    );
    rig.receiver.reset();
    let master = rig.receiver.master();
    assert_eq!(master.tuning().get(), 0.0);
    assert_eq!(master.volumes(), [U14::MAX; 2]);
    assert_eq!(master.balances(), [U14::CENTER; 2]);
    let channel_pitch = rig
        .receiver
        .channel_voice_receiver()
        .channel_pitch(channel(0));
    assert_eq!(channel_pitch.get(), 0.0);
}

/// M1 p.57: the volume and balance received on the device's own ID and on the All Call ID are
/// kept apart. They move no pitch.
/// Spec: m1/device-control/own-volume-power-up
#[test]
fn the_master_volume_and_balance_are_kept_by_their_recipient() {
    let mut rig = Rig::new(config(poly(16)));
    let own = Recipient::Device(tutti_universal_sysex::DeviceId::DEFAULT);
    let heard = |device_id, message| Addressed {
        device_id,
        message: device_control(message),
    };
    let balance = device_control::Message::MasterBalance(U14::MAX);
    assert!({
        rig.receiver.receive_universal(heard(own, balance));
        rig.receiver.events().is_empty()
    });
    assert_eq!(rig.receiver.master().balances(), [U14::CENTER, U14::MAX]);
    let volume = device_control::Message::MasterVolume(U14::MIN);
    assert!({
        rig.receiver
            .receive_universal(heard(Recipient::AllCall, volume));
        rig.receiver.events().is_empty()
    });
    assert_eq!(rig.receiver.master().volumes(), [U14::MIN, U14::MAX]);
}

/// DLS 2.2 section 1.8.12.2: RPN 1 moves the pitch from -100 cents to one step under +100
/// cents, in steps of 1/8192 of a semitone.
///
/// Spec: dls-2.2/1.8.12.2#1
#[test]
fn channel_fine_tuning_runs_a_semitone_each_way_in_8192_steps() {
    let mut rig = Rig::new(config(poly(16)));
    let mut tuned = |data: u16| {
        let value = ControlValue::from_registered(
            Rpn::CHANNEL_FINE_TUNING.index(),
            U14::new(data).unwrap(),
        );
        rig.send(
            0,
            ChannelVoice::RegisteredController {
                controller: Rpn::CHANNEL_FINE_TUNING,
                value,
            },
        );
        rig.receiver
            .channel_voice_receiver()
            .channel_pitch(channel(0))
            .get()
    };
    assert_eq!(tuned(0), -1.0);
    assert_eq!(tuned(0x2001), 1.0 / 8_192.0);
    assert_eq!(tuned(0x3FFF), 8_191.0 / 8_192.0);
}
