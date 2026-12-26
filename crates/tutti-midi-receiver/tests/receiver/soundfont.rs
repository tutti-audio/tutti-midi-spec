//! SoundFont 2.04's NRPN messages (section 9.6), sent as MIDI 1.0 Control Changes and as MIDI
//! 2.0 Assignable Controllers.

use tutti_midi1::channel_voice::Message as Midi1;
use tutti_midi1::parameter_number::Nrpn;
use tutti_ump::Message;
use tutti_ump::soundfont_nrpn::{control_changes, control_range, offset};

use super::*;

/// A receiver whose MIDI 1.0 input has NRPNs turned on.
const NRPNS: Config = Config {
    reads_nrpn: true,
    ..POLY
};

/// Feeds the MIDI 1.0 Control Changes of channel `on` as a receiver reads them.
fn midi1(rig: &mut Rig, on: u8, changes: &[(u8, u8)]) -> Vec<ChannelVoice> {
    let mut read = Vec::new();
    for &(controller, value) in changes {
        let message = Midi1::ControlChange {
            controller: ControllerNumber::new(controller).unwrap(),
            value: U7::new(value).unwrap(),
        };
        if let Some(voice) = rig.receiver.translate(channel(on), message) {
            rig.send(on, voice);
            read.push(voice);
        }
    }
    read
}

/// What generator `index` of channel `on` is moved by.
fn moved(rig: &Rig, on: u8, index: u8) -> i16 {
    let nrpn = Nrpn::new(U7::new(120).unwrap(), U7::new(index).unwrap());
    offset(rig.receiver.channel(channel(on)).assignable(nrpn).unwrap())
}

/// Section 9.6.2: MSB 120 and an LSB below 100 select the generator of that number; section
/// 9.6.3: the Data Entry is zero at `0x2000` and a step is one unit.
///
/// Spec: sf2/9.6.2#select, sf2/9.6.3#zero-offset
#[test]
fn an_nrpn_of_bank_120_moves_its_generator() {
    let mut rig = Rig::new(NRPNS);
    midi1(&mut rig, 3, &[(99, 120), (98, 8), (38, 5), (6, 0x41)]);
    assert_eq!(moved(&rig, 3, 8), 128 + 5);
    assert_eq!(moved(&rig, 3, 9), 0);
    assert_eq!(moved(&rig, 4, 8), 0);
    midi1(&mut rig, 3, &[(38, 0), (6, 0)]);
    assert_eq!(moved(&rig, 3, 8), -8192);
    midi1(&mut rig, 3, &[(38, 127), (6, 127)]);
    assert_eq!(moved(&rig, 3, 8), 8191);
}

/// Section 9.6.3: the value applies at the Data Entry MSB, with the LSB sent most recently; a
/// later LSB waits for the next MSB.
///
/// Spec: sf2/9.6.3#applied-at-msb
#[test]
fn a_value_applies_at_its_msb_with_the_last_lsb() {
    let mut rig = Rig::new(NRPNS);
    assert_eq!(midi1(&mut rig, 0, &[(99, 120), (98, 8), (38, 3)]), []);
    assert_eq!(moved(&rig, 0, 8), 0);
    assert_eq!(midi1(&mut rig, 0, &[(6, 0x40)]).len(), 1);
    assert_eq!(moved(&rig, 0, 8), 3);
    assert_eq!(midi1(&mut rig, 0, &[(38, 9)]), []);
    assert_eq!(moved(&rig, 0, 8), 3);
    midi1(&mut rig, 0, &[(6, 0x41)]);
    assert_eq!(moved(&rig, 0, 8), 128 + 9);
    // The LSB goes by the last one sent, whatever was selected then.
    midi1(&mut rig, 0, &[(98, 9), (6, 0x40)]);
    assert_eq!(moved(&rig, 0, 9), 9);
    assert_eq!(rig.receiver.losses(), tutti_units::Losses::ZERO);
}

/// Section 9.6.1: an LSB goes with the most recently sent MSB, so one MSB serves the LSBs that
/// follow. Section 9.6.2: an LSB under another MSB is no SoundFont selection.
///
/// Spec: sf2/9.6.1#running-status
#[test]
fn each_select_goes_by_the_last_one_sent() {
    let mut rig = Rig::new(NRPNS);
    midi1(
        &mut rig,
        0,
        &[(99, 120), (98, 8), (6, 0x41), (98, 9), (6, 0x42)],
    );
    assert_eq!((moved(&rig, 0, 8), moved(&rig, 0, 9)), (128, 256));
    // Another device's NRPN is not SoundFont's, and leaves none selected.
    midi1(
        &mut rig,
        0,
        &[(99, 5), (6, 0x43), (98, 8), (6, 0x43), (99, 120), (6, 0x43)],
    );
    assert_eq!((moved(&rig, 0, 8), moved(&rig, 0, 9)), (128, 256));
}

/// Section 9.6.3: Data Entry is SoundFont's only while no RPN was sent more recently than the
/// NRPN.
///
/// Spec: sf2/9.6.3#rpn-ends-it
#[test]
fn an_rpn_takes_the_data_entry() {
    for select in [100, 101] {
        let mut rig = Rig::new(NRPNS);
        midi1(&mut rig, 0, &[(99, 120), (98, 8), (select, 0), (6, 0x41)]);
        assert_eq!(moved(&rig, 0, 8), 0, "CC {select}");
        midi1(&mut rig, 0, &[(98, 8), (6, 0x41)]);
        assert_eq!(moved(&rig, 0, 8), 128, "CC {select}");
    }
}

/// Section 9.6.2: LSBs of 100 to 102 make the number 100, 1000 or 10000 more, which names no
/// generator, so the selection is ignored and the one before stays; the number is over at its
/// LSB below 100; 103 to 127 are ignored.
///
/// Spec: sf2/9.6.2#large-numbers, sf2/9.6.2#unrecognized
#[test]
fn an_lsb_of_100_or_more_selects_no_other_generator() {
    for setup in [100, 101, 102] {
        let mut rig = Rig::new(NRPNS);
        midi1(
            &mut rig,
            0,
            &[(99, 120), (98, 8), (98, setup), (98, 9), (6, 0x41)],
        );
        assert_eq!((moved(&rig, 0, 8), moved(&rig, 0, 9)), (128, 0), "{setup}");
        midi1(&mut rig, 0, &[(98, 9), (6, 0x41)]);
        assert_eq!(moved(&rig, 0, 9), 128, "{setup}");
    }
    let mut rig = Rig::new(NRPNS);
    midi1(
        &mut rig,
        0,
        &[(99, 120), (98, 8), (98, 103), (98, 127), (6, 0x41)],
    );
    assert_eq!(moved(&rig, 0, 8), 128);
}

/// Section 9.2 (RP-015): Reset All Controllers selects no parameter and keeps the values.
///
/// Spec: sf2/9.2#reset-all-controllers
#[test]
fn reset_all_controllers_ends_the_selection_and_keeps_the_values() {
    let mut rig = Rig::new(NRPNS);
    midi1(
        &mut rig,
        0,
        &[(99, 120), (98, 8), (6, 0x41), (121, 0), (6, 0x42)],
    );
    assert_eq!(moved(&rig, 0, 8), 128);
}

/// A new receiver, and one reset, has nothing selected and nothing moved.
#[test]
fn a_reset_receiver_has_no_selection_and_no_offsets() {
    let mut rig = Rig::new(NRPNS);
    midi1(&mut rig, 0, &[(99, 120), (98, 8), (6, 0x41)]);
    rig.receiver.reset();
    assert_eq!(moved(&rig, 0, 8), 0);
    midi1(&mut rig, 0, &[(6, 0x42)]);
    assert_eq!(moved(&rig, 0, 8), 0);
}

/// M2-104 sections 7.4.7 and 7.4.8: the same generators by MIDI 2.0's Assignable Controllers,
/// absolute and relative, and a chase tells a successor each.
/// Spec: m2-104/rx/relative-assignable
#[test]
fn an_assignable_controller_of_bank_120_moves_its_generator_and_is_chased() {
    let nrpn = Nrpn::new(U7::new(120).unwrap(), U7::new(8).unwrap());
    let mut source = Rig::new(NRPNS);
    source.send(
        2,
        ChannelVoice::AssignableController {
            controller: nrpn,
            value: ControlValue::from(tutti_midi1::U14::new(0x2001).unwrap()),
        },
    );
    assert_eq!(moved(&source, 2, 8), 1);
    source.send(
        2,
        ChannelVoice::RelativeAssignableController {
            controller: nrpn,
            data: 5 << 18,
        },
    );
    assert_eq!(moved(&source, 2, 8), 6);
    let mut successor = Rig::new(NRPNS);
    source.receiver.chase(|ump| match ump.decode() {
        Ok(Message::Midi2ChannelVoice(address, voice)) => {
            successor.send(address.channel.get(), voice);
        }
        other => panic!("{other:?}"),
    });
    assert_eq!(moved(&successor, 2, 8), 6);
}

/// Section 9.6.3: a range of more than 8192 units is halved until it is 8192 or less, and a
/// smaller one is left as it is.
///
/// Spec: sf2/9.6.3#control-range
#[test]
fn a_wide_generator_range_is_halved_to_8192_or_less() {
    for (useful, control) in [
        (960, 960),
        (8192, 8192),
        (8193, 4096),
        (12_000, 6000),
        (24_000, 6000),
    ] {
        assert_eq!(control_range(useful), control, "{useful}");
    }
}

/// [`control_changes`] moves the generator by the whole value, the LSB included, of a receiver
/// left with another LSB, with an RPN selected, or waiting for the second LSB of a number of 100
/// or more.
///
/// Spec: sf2/9.6.3#applied-at-msb
#[test]
fn the_control_changes_of_a_value_give_the_whole_of_it() {
    let value = ControlValue::new(0x1550_0000);
    let sent = control_changes(U7::new(8).unwrap(), value)
        .unwrap()
        .map(|(controller, value)| (controller.get(), value.get()));
    for left in [
        &[][..],
        &[(38, 77)],
        &[(101, 0), (100, 0)],
        &[(99, 120), (98, 100)],
    ] {
        let mut rig = Rig::new(NRPNS);
        midi1(&mut rig, 0, left);
        midi1(&mut rig, 0, &sent);
        assert_eq!(moved(&rig, 0, 8), offset(value), "{left:?}");
    }
    assert_eq!(control_changes(U7::new(100).unwrap(), value), None);
}

/// MIDI 1.0, Non-Registered Parameter Numbers: their reception is off until it is turned on, for
/// SoundFont's numbers like every other. The select still ends the registered one before it.
///
/// Spec: m1/rx/nrpn-disabled-at-power-up
#[test]
fn midi1_nrpns_are_off_until_the_config_turns_them_on() {
    let mut rig = Rig::new(POLY);
    let read = midi1(
        &mut rig,
        3,
        &[(101, 0), (100, 0), (99, 120), (98, 8), (6, 0x41)],
    );
    assert_eq!(read, []);
    assert_eq!(moved(&rig, 3, 8), 0);
    let read = midi1(&mut rig, 3, &[(99, 3), (98, 4), (6, 9), (38, 0), (96, 0)]);
    assert!(
        !read
            .iter()
            .any(|voice| matches!(voice, ChannelVoice::AssignableController { .. })),
        "{read:?}"
    );
    assert_eq!(rig.receiver.parameters(channel(3)).count(), 0);
}
