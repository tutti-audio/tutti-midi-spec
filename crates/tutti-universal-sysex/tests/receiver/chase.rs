//! The chase: the messages that bring a fresh receiver to where another is.

use core::ops::ControlFlow;
use tutti_midi_receiver::{ReportAmount, ReportCursor, ReportRequest, ReportState};
use tutti_midi_set::Set;
use tutti_midi1::parameter_number::Nrpn;
use tutti_ump::Message;
use tutti_ump::midi2::BendValue;
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::stream::Protocol;
use tutti_units::Losses;
use tutti_universal_sysex::DeviceId;
use tutti_universal_sysex::controller_destination_setting::{
    self as setting, ControlSource, ControlledParameter, Destination,
};
use tutti_universal_sysex::dls;
use tutti_universal_sysex::key_based_instrument_control::{
    self as key_based, Control, ControllerNumber as KeyController,
};
use tutti_universal_sysex::receiver::{ChaseCursor, Checkpoint, Dls};
use tutti_universal_sysex::scalable_polyphony::{ChannelMip, MipTable, MipValue};
use tutti_universal_sysex::tuning::{
    FrequencyData, KeyChange, KeyChanges, Offsets, ScaleOctave, SingleNoteTuningChangeBank,
};

use super::*;
use tutti_midi_receiver::ChannelItem;

fn hear(receiver: &mut Receiver<u32>, to: Recipient, message: Universal) {
    receiver.receive_universal(Addressed {
        device_id: to,
        message,
    });
}

fn real_time(receiver: &mut Receiver<u32>, message: universal::RealTime) {
    hear(receiver, Recipient::AllCall, Universal::RealTime(message));
}

fn non_real_time(receiver: &mut Receiver<u32>, message: universal::NonRealTime) {
    hear(
        receiver,
        Recipient::AllCall,
        Universal::NonRealTime(message),
    );
}

fn destinations(
    receiver: &mut Receiver<u32>,
    on: u8,
    source: ControlSource,
    parameter: ControlledParameter,
    range: u8,
) {
    let message = setting::Message::new(source, channel(on))
        .with_destination(Destination {
            parameter: MaybeReserved::Value(parameter),
            range: U7::new(range).unwrap(),
        })
        .unwrap();
    real_time(
        receiver,
        universal::RealTime::ControllerDestinationSetting(message),
    );
}

fn keyed(receiver: &mut Receiver<u32>, on: u8, of: u8, controller: KeyController, value: u8) {
    let message = key_based::Message::new(channel(on), key(of))
        .with_control(Control {
            controller,
            value: U7::new(value).unwrap(),
        })
        .unwrap();
    real_time(
        receiver,
        universal::RealTime::KeyBasedInstrumentControl(message),
    );
}

/// Reads every packet of `source`'s chase into `target`, and returns how many there were.
fn chase(source: &Receiver<u32>, target: &mut Receiver<u32>) -> usize {
    let mut packets = Vec::new();
    source.chase(|packet| packets.push(packet));
    let mut reader = universal::Reader::new(Group::MIN, DeviceId::DEFAULT);
    for &packet in &packets {
        match packet.decode() {
            Ok(Message::Midi2ChannelVoice(address, message)) => {
                target.receive(address.channel, message, 9, |_| None);
            }
            Ok(Message::SysEx7(..)) => {
                if let Some(universal::Received::Message(addressed)) = reader.push(packet) {
                    target.receive_universal(addressed);
                }
            }
            other => panic!("{other:?}"),
        }
    }
    packets.len()
}

/// A receiver that was told something of every kind a chase writes.
fn told() -> Receiver<u32> {
    let mut source = Receiver::<u32>::new(Group::MIN, config(poly(16)));
    let on = |source: &mut Receiver<u32>, at: u8, message: ChannelVoice| {
        source.receive(channel(at), message, 1, |_| None);
    };
    on(&mut source, 2, ChannelVoice::PitchBend(BendValue::MAX));
    non_real_time(&mut source, universal::NonRealTime::Dls(dls::Message::On));
    non_real_time(
        &mut source,
        universal::NonRealTime::Dls(dls::Message::VoiceAllocationOff),
    );
    for (bank, program, of, to) in [(0, 0, 60, 61), (0, 3, 62, 65)] {
        let mut changes = KeyChanges::new();
        changes
            .push_within_capacity(KeyChange {
                key: key(of),
                frequency: FrequencyData::equal_tempered(key(to)),
            })
            .unwrap();
        let change = SingleNoteTuningChangeBank {
            bank: U7::new(bank).unwrap(),
            program: U7::new(program).unwrap(),
            changes,
        };
        non_real_time(
            &mut source,
            universal::NonRealTime::MidiTuningStandard(
                NonRealTime::SingleNoteTuningChangeWithBank(change),
            ),
        );
    }
    let mut steps = Offsets::<U7>::ZERO;
    steps.0[4] = U7::new(14).unwrap();
    let octave = ScaleOctave {
        channels: Set::from_iter([channel(4), channel(5)]),
        offsets: steps,
    };
    non_real_time(
        &mut source,
        universal::NonRealTime::MidiTuningStandard(NonRealTime::ScaleOctaveTuning1Byte(octave)),
    );
    for (to, message) in [
        (
            Recipient::AllCall,
            device_control::Message::MasterVolume(U14::CENTER),
        ),
        (
            Recipient::Device(DeviceId::DEFAULT),
            device_control::Message::MasterBalance(U14::MIN),
        ),
        (
            Recipient::AllCall,
            device_control::Message::MasterCoarseTuning(U7::new(0x41).unwrap()),
        ),
    ] {
        let message = universal::RealTime::DeviceControl(message);
        hear(&mut source, to, Universal::RealTime(message));
    }
    let program = ChannelVoice::ProgramChange {
        program: U7::new(5).unwrap(),
        bank: None,
    };
    on(&mut source, 2, program);
    on(
        &mut source,
        2,
        ChannelVoice::ChannelPressure(ControlValue::MAX),
    );
    on(
        &mut source,
        2,
        ChannelVoice::control_change(ControllerNumber::CHANNEL_VOLUME, ControlValue::MIN),
    );
    let parameter = ChannelVoice::AssignableController {
        controller: Nrpn::new(U7::new(1).unwrap(), U7::new(8).unwrap()),
        value: ControlValue::MAX,
    };
    on(&mut source, 2, parameter);
    destinations(
        &mut source,
        2,
        ControlSource::ChannelPressure,
        ControlledParameter::Pitch,
        0x42,
    );
    destinations(
        &mut source,
        2,
        ControlSource::PolyKeyPressure,
        ControlledParameter::Amplitude,
        0x50,
    );
    let volume = setting::ControllerNumber::new(7).unwrap();
    destinations(
        &mut source,
        2,
        ControlSource::ControlChange(volume),
        ControlledParameter::Pitch,
        0x4C,
    );
    on(
        &mut source,
        2,
        ChannelVoice::control_change(ControllerNumber::CHANNEL_VOLUME, ControlValue::CENTER),
    );
    keyed(&mut source, 2, 36, KeyController::PAN, 3);
    keyed(&mut source, 2, 36, KeyController::NOTE_VOLUME, 90);
    let table = MipTable::new()
        .with_pair(ChannelMip {
            channel: channel(2),
            polyphony: MipValue::new(8).unwrap(),
        })
        .unwrap();
    real_time(&mut source, universal::RealTime::ScalablePolyphony(table));
    source
}

/// The chase of a receiver that was told of every kind of state brings a fresh one there.
#[test]
fn a_chase_brings_a_fresh_receiver_to_the_source() {
    let source = told();
    let mut target = Receiver::<u32>::new(Group::MIN, config(poly(16)));
    let packets = chase(&source, &mut target);
    assert!(packets <= source.config().chase_messages(), "{packets}");

    assert_eq!(
        target.dls(),
        Dls::On {
            static_priority: false
        }
    );
    assert_eq!(target.master(), source.master());
    for (bank, program, of) in [(0, 0, 60), (0, 3, 62)] {
        let [bank, program] = [bank, program].map(|number| U7::new(number).unwrap());
        assert_eq!(
            target.tuning().table(bank, program),
            source.tuning().table(bank, program),
        );
        let moved = target.tuning().program_offset(bank, program, key(of));
        assert_ne!(moved, Semitones::new(0.0), "{bank:?} {program:?}");
    }
    for at in MidiChannel::all() {
        for of in [60, 64] {
            assert_eq!(
                target.tuning().scale_octave_offset(at, key(of)),
                source.tuning().scale_octave_offset(at, key(of)),
            );
        }
        let base = |of: &Receiver<u32>| of.channel_voice_receiver().items(at);
        // A routed controller's own value acts nowhere, and no chase writes it.
        let acts_alike = |item: &ChannelItem| match item {
            ChannelItem::Controller(data) => {
                let acts = |of: &Receiver<u32>| of.acting_controller(at, data.get());
                acts(&target) == acts(&source)
            }
            _ => false,
        };
        let differs = base(&target).differences(&base(&source));
        assert_eq!(differs.iter().find(|item| !acts_alike(item)), None);
        assert_eq!(
            target.controller_destinations(at),
            source.controller_destinations(at),
        );
        assert_eq!(
            target.key_values(at, key(36)).collect::<Vec<_>>(),
            source.key_values(at, key(36)).collect::<Vec<_>>(),
        );
        assert_eq!(target.is_muted(at), source.is_muted(at));
        assert_eq!(
            target.pitch_of_key(at, key(60)),
            source.pitch_of_key(at, key(60)),
        );
        let parameters = |of: &Receiver<u32>| {
            of.channel_voice_receiver()
                .parameters(at)
                .collect::<Vec<_>>()
        };
        assert_eq!(parameters(&target), parameters(&source));
    }
    let routed = target.controller_destinations(channel(2));
    let position = routed.control_change.map(|control| control.position);
    assert_eq!(position, Some(ControlValue::CENTER));
    assert_eq!(target.losses(), Losses::ZERO);
}

/// A receiver told nothing has nothing to chase.
#[test]
fn a_fresh_receiver_chases_no_message() {
    let source = Receiver::<u32>::new(Group::MIN, config(poly(16)));
    source.chase(|packet| panic!("{packet:?}"));
}

/// A routed controller's messages move its destinations alone, and a MIDI Message Report still
/// reads where the sender last put it.
#[test]
fn a_report_reads_the_routed_controller_where_it_is() {
    let source = told();
    let mut state = ReportState::new(source.config().channel_voice);
    source.report_state_into(&mut state).unwrap();
    let request = ReportRequest {
        amount: ReportAmount::NonDefault,
        kinds: state.reportable(Protocol::Midi2),
        protocol: Protocol::Midi2,
        defaults: &ChannelSettings::DEFAULT,
    };
    let mut cursor = ReportCursor::default();
    let mut volume = Vec::new();
    while let Some(packet) = state.next_report(channel(2), &request, &mut cursor) {
        if let Ok(Message::Midi2ChannelVoice(_, ChannelVoice::ControlChange { controller, value })) =
            packet.decode()
            && controller == ControllerNumber::CHANNEL_VOLUME
        {
            volume.push(value);
        }
    }
    assert_eq!(volume, [ControlValue::CENTER]);
}

/// A target that was just reset was told nothing, so the record of it is a new one, made
/// without allocating, and takes what is sent afterwards as a new one does.
#[test]
fn a_reset_record_is_a_new_one() {
    let source = told();
    let record = |record: &mut Checkpoint| {
        let mut cursor = ChaseCursor::default();
        let done = source.chase_paced(record, &mut cursor, |_| ControlFlow::Continue(()));
        assert_eq!(done, Ok(ControlFlow::Continue(())));
    };
    let new = Checkpoint::new(source.config());
    let mut sent = new.clone();
    record(&mut sent);
    assert!(sent != new);
    let mut as_new = new.clone();
    record(&mut as_new);

    assert_no_alloc::assert_no_alloc(|| sent.reset());
    assert!(sent == new);
    record(&mut sent);
    assert!(sent == as_new);
}

/// The tuning programs a channel selects are written before the channels, and the others last:
/// the channels the notes play on are right before the first packet of a program no channel
/// selects.
#[test]
fn a_chase_writes_the_programs_no_channel_selects_last() {
    let mut source = told();
    let mut changes = KeyChanges::new();
    let change = KeyChange {
        key: key(64),
        frequency: FrequencyData::equal_tempered(key(67)),
    };
    changes.push_within_capacity(change).unwrap();
    let stored = SingleNoteTuningChangeBank {
        bank: U7::MIN,
        program: u7(1),
        changes,
    };
    let stored = NonRealTime::SingleNoteTuningChangeWithBank(stored);
    non_real_time(
        &mut source,
        universal::NonRealTime::MidiTuningStandard(stored),
    );
    let select = registered(Rpn::TUNING_PROGRAM_SELECT, 3 << 25);
    source.receive(channel(2), select, 1, |_| None);

    let mut packets = Vec::new();
    source.chase(|packet| packets.push(packet));
    let mut target = Receiver::<u32>::new(Group::MIN, config(poly(16)));
    let mut reader = universal::Reader::new(Group::MIN, DeviceId::DEFAULT);
    let program = |of: &Receiver<u32>, number: u8, at: u8| {
        of.tuning().program_offset(U7::MIN, u7(number), key(at))
    };
    let channels = |of: &Receiver<u32>| -> Vec<_> {
        MidiChannel::all()
            .map(|on| *of.channel_voice_receiver().channel(on))
            .collect()
    };
    // The target's channels and selected programs as each Universal message started.
    let mut started = None;
    let mut before_the_other = None;
    let mut selected_before_the_channels = None;
    for packet in packets {
        match packet.decode() {
            Ok(Message::Midi2ChannelVoice(address, message)) => {
                selected_before_the_channels
                    .get_or_insert_with(|| [program(&target, 0, 60), program(&target, 3, 62)]);
                target.receive(address.channel, message, 9, |_| None);
            }
            _ => {
                let start = started.take().unwrap_or_else(|| channels(&target));
                let Some(universal::Received::Message(addressed)) = reader.push(packet) else {
                    started = Some(start);
                    continue;
                };
                let without = program(&target, 1, 64);
                target.receive_universal(addressed);
                if program(&target, 1, 64) != without {
                    before_the_other = Some(start);
                }
            }
        }
    }
    let semitone = |of: u8, to: u8| Semitones::new(f64::from(to) - f64::from(of));
    assert_eq!(
        selected_before_the_channels,
        Some([semitone(60, 61), semitone(62, 65)])
    );
    assert_eq!(program(&target, 1, 64), semitone(64, 67));
    assert_eq!(before_the_other, Some(channels(&target)));
    assert_eq!(
        target
            .channel_voice_receiver()
            .channel(channel(2))
            .tuning_program(),
        u7(3)
    );
}
