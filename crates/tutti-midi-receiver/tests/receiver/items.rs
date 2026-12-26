//! Every item of a channel, through every operation that moves one.

use tutti_midi_receiver::{
    ChannelItem, ChannelValue, DataController, Generator, ItemSet, ParameterCapacity,
};
use tutti_midi_set::Set;
use tutti_midi1::channel_mode::Mode;
use tutti_midi1::channel_voice::Message as Midi1;
#[cfg(feature = "serde")]
use tutti_test_support::range_contract::check_range_serde;
use tutti_test_support::range_contract::{RangeContract, check_range_contract};
use tutti_ump::Message;
use tutti_ump::midi2::Bank;

use super::*;
use tutti_midi_receiver::PerNoteCapacity;

/// The values each item is told: none of them is the channel's starting value.
const WORD: ControlValue = ControlValue::new(0x1234_5678);

/// The message that gives `item` a value it does not start with.
fn sent(item: ChannelItem) -> ChannelVoice {
    // A Registered Controller's MSB is the top 7 bits of its word.
    let msb = |number: u8, value: u32| registered(number, value << 25);
    match item {
        ChannelItem::Value(channel_value) => match channel_value {
            ChannelValue::Program => ChannelVoice::ProgramChange {
                program: U7::new(5).unwrap(),
                bank: Some(Bank {
                    msb: U7::new(1).unwrap(),
                    lsb: U7::new(2).unwrap(),
                }),
            },
            ChannelValue::Pressure => ChannelVoice::ChannelPressure(ControlValue::MAX),
            ChannelValue::PitchBend => bend(u32::MAX),
            ChannelValue::PitchBendSensitivity => msb(0, 12),
            ChannelValue::FineTuning => msb(1, 96),
            ChannelValue::CoarseTuning => msb(2, 65),
            ChannelValue::TuningProgram => msb(3, 3),
            ChannelValue::TuningBank => msb(4, 4),
            ChannelValue::ModulationDepthRange => msb(5, 1),
            ChannelValue::PerNotePitchBendSensitivity => msb(7, 12),
            ChannelValue::Omni => control_change(125, 0),
            ChannelValue::Mono => control_change(126, 1),
            ChannelValue::PortamentoSource => control_change(84, 30),
            ChannelValue::LocalControl => control_change(122, 0),
        },
        ChannelItem::Controller(controller) => ChannelVoice::control_change(controller.get(), WORD),
        ChannelItem::Generator(generator) => ChannelVoice::AssignableController {
            controller: tutti_midi1::parameter_number::Nrpn::new(
                tutti_ump::soundfont_nrpn::BANK,
                U7::new(generator.get()).unwrap(),
            ),
            value: WORD,
        },
    }
}

/// Omni is a mode only of a device with one Basic Channel.
fn config_for(item: ChannelItem) -> Config {
    let mut config = POLY;
    if item == ChannelItem::Value(ChannelValue::Omni) {
        config.channel_notes =
            config
                .channel_notes
                .with_basic_channels(midi1::BasicChannels::One {
                    channel: channel(0),
                    mode: Mode::OmniOffPoly,
                });
    }
    config
}

/// Each item a message sets is reported, kept through a checkpoint and a reset, copied to
/// another channel, chased into a fresh receiver and returned to its start.
#[test]
fn every_item_goes_through_every_operation() {
    for item in ChannelItem::all() {
        let config = config_for(item);
        let fresh = Receiver::<u32>::new(Group::MIN, config);
        let mut receiver = fresh.clone();
        let on = channel(0);
        let other = channel(1);

        receiver.receive(on, sent(item), 1, |_| None);
        let changes = receiver.take_changes();
        assert!(changes.items.contains(item), "{item:?}");
        assert!(changes.channels.contains(on), "{item:?}");
        assert!(receiver.moved(on).contains(item), "{item:?}");
        let set = receiver.items(on);
        assert!(set.differences(&fresh.items(on)).contains(item), "{item:?}");
        assert!(set.message(item).is_some(), "{item:?}");

        let saved = receiver.checkpoint();
        receiver.reset();
        assert_eq!(receiver.items(on), fresh.items(on), "{item:?}");
        assert_eq!(receiver.moved(on), ItemSet::EMPTY, "{item:?}");
        let _ = receiver.restore(&saved);
        assert_eq!(receiver.items(on), set, "{item:?}");
        assert!(receiver.moved(on).contains(item), "{item:?}");

        if item != ChannelItem::Value(ChannelValue::Omni) {
            receiver.copy_channel(on, other, |_, _| Semitones::new(0.0));
            let differs = receiver.items(other).differences(&set);
            assert_eq!(differs, ItemSet::EMPTY, "copied {item:?}");
            assert!(receiver.moved(other).contains(item), "copied {item:?}");
        }

        let mut successor = fresh.clone();
        let mut messages = Vec::new();
        receiver.chase(|ump| messages.push(ump));
        for ump in messages {
            let Ok(Message::Midi2ChannelVoice(address, voice)) = ump.decode() else {
                panic!("a chase message is MIDI 2.0 channel voice");
            };
            let _ = successor.receive(address.channel, voice, 2, |_| None);
        }
        let differs = successor.items(on).differences(&set);
        assert_eq!(differs, ItemSet::EMPTY, "chased {item:?}");

        receiver.return_item(on, item, &config.start, |_, _| Semitones::new(0.0));
        let differs = receiver.items(on).differences(&fresh.items(on));
        assert!(!differs.contains(item), "returned {item:?}");
        assert!(!receiver.moved(on).contains(item), "returned {item:?}");
    }
}

/// A number with no value of its own reads what last arrived, from MIDI 1.0 input too, which
/// the Translator takes up.
#[test]
fn a_controller_the_translator_takes_is_read_by_number() {
    let mut receiver = Receiver::<u32>::new(Group::MIN, POLY);
    for (number, value) in [(0, 121), (32, 3), (101, 0), (100, 5), (6, 64), (38, 9)] {
        let controller = ControllerNumber::new(number).unwrap();
        let message = Midi1::ControlChange {
            controller,
            value: U7::new(value).unwrap(),
        };
        let _ = receiver.translate(channel(0), message);
        let read = receiver.channel(channel(0)).last_told(controller);
        let told = U7::new(value).map(ControlValue::from);
        assert_eq!(read, told, "CC {number}");
    }
}

/// What a message reached is what it says: a Note On changes no item.
#[test]
fn a_note_changes_no_item() {
    let mut receiver = Receiver::<u32>::new(Group::MIN, POLY);
    receiver.receive(channel(3), note_on(60), 1, |_| None);
    let changes = receiver.take_changes();
    assert_eq!(changes.items, ItemSet::EMPTY);
    assert_eq!(changes.channels, Set::from([channel(3)]));
}

/// A Control Change changes its own item and, for an LSB, the item of the MSB whose value it
/// completes (MIDI 1.0 Detailed Specification 4.2.1 p.11).
#[test]
fn an_lsb_changes_the_item_of_its_msb_too() {
    let item = |number: u8| {
        let controller = ControllerNumber::new(number).unwrap();
        ChannelItem::Controller(DataController::new(controller).unwrap())
    };
    let mut receiver = Receiver::<u32>::new(Group::MIN, POLY);
    for (number, expected) in [(7, vec![item(7)]), (39, vec![item(7), item(39)])] {
        receiver.receive(channel(0), control_change(number, 100), 1, |_| None);
        assert_eq!(
            receiver.take_changes().items.iter().collect::<Vec<_>>(),
            expected,
            "CC {number}"
        );
    }
}

/// A generator number is below 100, the generators SoundFont 2.04 addresses by NRPN (section
/// 9.6.2), a parameter capacity is 1 to 1024, and a per-note capacity is at least 1.
#[test]
fn the_range_checked_types_keep_their_ranges() {
    let generator = RangeContract {
        new: Generator::new,
        get: Generator::get,
        valid: &[0, 99],
        invalid: &[100, u8::MAX],
    };
    let capacity = RangeContract {
        new: ParameterCapacity::new,
        get: ParameterCapacity::get,
        valid: &[1, 1024],
        invalid: &[0, 1025],
    };
    let per_note = RangeContract {
        new: PerNoteCapacity::new,
        get: PerNoteCapacity::get,
        valid: &[1, u16::MAX],
        invalid: &[0],
    };
    check_range_contract(&generator);
    check_range_contract(&capacity);
    check_range_contract(&per_note);
    #[cfg(feature = "serde")]
    {
        check_range_serde(&generator);
        check_range_serde(&capacity);
        check_range_serde(&per_note);
    }
}
