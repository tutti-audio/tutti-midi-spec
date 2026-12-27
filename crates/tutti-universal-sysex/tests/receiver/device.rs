//! Downloadable Sounds and Scalable Polyphony messages: what the device is told of itself.

use tutti_midi_receiver::{
    Channel, Parameter, Reset, ResetList, ResetLists, ResetValues, Unlisted,
};
use tutti_midi1::parameter_number::Nrpn;
use tutti_ump::midi2::{Bank, BendValue};
use tutti_ump::reserved::MaybeReserved;
use tutti_units::Losses;
use tutti_universal_sysex::controller_destination_setting::{
    self as setting, ControlSource, ControlledParameter, Destination, Routing,
};
use tutti_universal_sysex::dls;
use tutti_universal_sysex::key_based_instrument_control::{
    self as key_based, Control, ControllerNumber as KeyController,
};
use tutti_universal_sysex::receiver::{DLS_CHANNEL_PRIORITY, DLS_RESET, Dls};
use tutti_universal_sysex::scalable_polyphony::{ChannelMip, MipTable, MipValue};

use super::*;

fn all_call(message: Universal) -> Addressed {
    Addressed {
        device_id: Recipient::AllCall,
        message,
    }
}

fn dls_message(message: dls::Message) -> Addressed {
    all_call(Universal::NonRealTime(universal::NonRealTime::Dls(message)))
}

fn mip(pairs: &[(u8, u8)]) -> Addressed {
    let table = pairs
        .iter()
        .try_fold(MipTable::new(), |table, &(on, polyphony)| {
            table.with_pair(ChannelMip {
                channel: channel(on),
                polyphony: MipValue::new(polyphony).unwrap(),
            })
        })
        .unwrap();
    all_call(Universal::RealTime(universal::RealTime::ScalablePolyphony(
        table,
    )))
}

fn receiver(config: Config) -> Receiver<u32> {
    Receiver::new(Group::MIN, config)
}

fn read(receiver: &mut Receiver<u32>, on: u8, message: ChannelVoice, id: u32) -> Vec<Event<u32>> {
    receiver.receive(channel(on), message, id, |_| None);
    receiver.events()
}

fn hear(receiver: &mut Receiver<u32>, message: Addressed) -> Vec<Event<u32>> {
    receiver.receive_universal(message);
    receiver.events()
}

fn full(controller: ControllerNumber) -> ChannelVoice {
    ChannelVoice::control_change(controller, ControlValue::MAX)
}

/// What a caller keeps of the receiver, to refresh by what the changes name.
#[derive(Clone, Debug, PartialEq)]
struct Kept {
    items: Vec<Channel>,
    /// What each controller number was last told.
    told: Vec<Vec<Option<ControlValue>>>,
    parameters: Vec<Vec<(Parameter, ControlValue)>>,
    keys: Vec<Vec<Control>>,
    routes: Vec<Routing>,
    master: device_control::master::Master,
    tunings: Vec<(u8, u8)>,
}

impl Kept {
    /// Whether every item, told number and value `now` has is this one's.
    fn has(&self, now: &Self) -> bool {
        self.items
            .iter()
            .zip(&now.items)
            .all(|(kept, now)| kept.differences(now).is_empty())
            && self.told == now.told
            && self.parameters == now.parameters
            && self.keys == now.keys
            && self.routes == now.routes
            && self.master == now.master
            && self.tunings == now.tunings
    }

    fn new(receiver: &Receiver<u32>) -> Self {
        let base = receiver.channel_voice_receiver();
        Self {
            items: MidiChannel::all().map(|on| base.items(on)).collect(),
            told: MidiChannel::all()
                .map(|on| {
                    (0..128)
                        .filter_map(ControllerNumber::new)
                        .map(|number| base.channel(on).last_received(number))
                        .collect()
                })
                .collect(),
            parameters: MidiChannel::all()
                .map(|on| base.parameters(on).collect())
                .collect(),
            keys: MidiChannel::all()
                .map(|on| receiver.key_values(on, key(36)).collect())
                .collect(),
            routes: MidiChannel::all()
                .map(|on| receiver.controller_destinations(on))
                .collect(),
            master: *receiver.master(),
            tunings: MidiChannel::all()
                .map(|on| {
                    let settings = base.channel(on);
                    (
                        settings.tuning_bank().get(),
                        settings.tuning_program().get(),
                    )
                })
                .collect(),
        }
    }

    /// Takes again only what the changes name.
    fn refresh(&mut self, receiver: &mut Receiver<u32>) {
        let changes = receiver.take_changes();
        let now = Self::new(receiver);
        for on in MidiChannel::all() {
            let at = on.index();
            if changes.base.channels.contains(on) {
                for item in changes.base.items.iter() {
                    self.items[at].copy_item(&now.items[at], item);
                }
            }
            if changes.base.channels.contains(on) {
                let named = (0..128)
                    .filter_map(ControllerNumber::new)
                    .filter(|&number| changes.base.controllers.contains(number));
                for number in named {
                    let number = usize::from(number.get());
                    self.told[at][number] = now.told[at][number];
                }
            }
            if changes.base.parameters.contains(on) {
                self.parameters[at].clone_from(&now.parameters[at]);
            }
            if changes.keys.contains(on) {
                self.keys[at].clone_from(&now.keys[at]);
            }
            if changes.routes.contains(on) {
                self.routes[at] = now.routes[at];
            }
        }
        if changes.tuning {
            self.tunings = now.tunings;
        }
        if changes.master {
            self.master = now.master;
        }
    }
}

/// DLS Level 2.2 section 1.11: DLS On puts the controllers back. A caller that keeps copies and
/// takes again only what the changes name has what the receiver has.
#[test]
fn what_dls_on_returns_is_named_in_the_changes() {
    let mut receiver = receiver(config(poly(16)));
    for on in [0, 9] {
        for number in [1, 7, 10, 11, 64, 65, 66, 67, 68, 69, 71, 91, 93] {
            let message = full(ControllerNumber::new(number).unwrap());
            read(&mut receiver, on, message, 1);
        }
        read(
            &mut receiver,
            on,
            ChannelVoice::ChannelPressure(ControlValue::MAX),
            1,
        );
        read(
            &mut receiver,
            on,
            ChannelVoice::PitchBend(BendValue::MAX),
            1,
        );
        let program = ChannelVoice::ProgramChange {
            program: U7::new(5).unwrap(),
            bank: None,
        };
        read(&mut receiver, on, program, 1);
        read(
            &mut receiver,
            on,
            registered(Rpn::PITCH_BEND_SENSITIVITY, 9 << 25),
            1,
        );
        read(
            &mut receiver,
            on,
            registered(Rpn::TUNING_PROGRAM_SELECT, 3 << 25),
            1,
        );
        let parameter = ChannelVoice::AssignableController {
            controller: Nrpn::new(U7::new(1).unwrap(), U7::new(8).unwrap()),
            value: ControlValue::MAX,
        };
        read(&mut receiver, on, parameter, 1);
        let value = Control {
            controller: KeyController::PAN,
            value: U7::MAX,
        };
        let keyed = key_based::Message::new(channel(on), key(36))
            .with_control(value)
            .unwrap();
        hear(
            &mut receiver,
            all_call(Universal::RealTime(
                universal::RealTime::KeyBasedInstrumentControl(keyed),
            )),
        );
        let source = setting::ControllerNumber::new(7).unwrap();
        let routed = setting::Message::new(ControlSource::ControlChange(source), channel(on))
            .with_destination(Destination {
                parameter: MaybeReserved::Value(ControlledParameter::Pitch),
                range: U7::new(0x42).unwrap(),
            })
            .unwrap();
        hear(
            &mut receiver,
            all_call(Universal::RealTime(
                universal::RealTime::ControllerDestinationSetting(routed),
            )),
        );
        read(&mut receiver, on, full(ControllerNumber::CHANNEL_VOLUME), 1);
    }
    let mut kept = Kept::new(&receiver);
    let _ = receiver.take_changes();

    hear(&mut receiver, dls_message(dls::Message::On));
    let now = Kept::new(&receiver);
    assert!(!kept.has(&now), "something was returned");
    kept.refresh(&mut receiver);
    assert!(kept.has(&now), "{kept:?}\n{now:?}");
    for on in [0, 9] {
        assert_eq!(receiver.selected_registered(channel(on)), None);
    }
}

/// Every controller DLS section 1.11 lists, two pedals and a sound controller it does not, a
/// program, a parameter, both pressures of a channel and the three ranges and tunings, all away
/// from where they start.
fn moved_everything() -> Receiver<u32> {
    let mut receiver = receiver(config(poly(16)));
    for number in [1, 7, 10, 11, 64, 66, 67, 71, 91, 93] {
        let message = full(ControllerNumber::new(number).unwrap());
        read(&mut receiver, 0, message, 1);
    }
    let program = ChannelVoice::ProgramChange {
        program: U7::new(5).unwrap(),
        bank: None,
    };
    for message in [
        program,
        ChannelVoice::ChannelPressure(ControlValue::MAX),
        ChannelVoice::PitchBend(BendValue::MAX),
        registered(Rpn::PITCH_BEND_SENSITIVITY, 9 << 25),
        registered(Rpn::CHANNEL_FINE_TUNING, u32::MAX),
        registered(Rpn::CHANNEL_COARSE_TUNING, u32::MAX),
        ChannelVoice::AssignableController {
            controller: Nrpn::new(U7::new(1).unwrap(), U7::new(8).unwrap()),
            value: ControlValue::MAX,
        },
    ] {
        read(&mut receiver, 0, message, 1);
    }
    receiver
}

/// The controllers as 7-bit values.
fn seven_bits<const N: usize>(receiver: &Receiver<u32>, numbers: [u8; N]) -> [u8; N] {
    let settings = receiver.channel_voice_receiver().channel(channel(0));
    numbers.map(|number| {
        let number = ControllerNumber::new(number).unwrap();
        settings.controller(number).to_u7().get()
    })
}

/// The pressure, the bend, the bend range, and the two tunings.
fn pitch_settings(receiver: &Receiver<u32>) -> (f64, f64, f64, f64) {
    let settings = receiver.channel_voice_receiver().channel(channel(0));
    (
        settings.pressure().get(),
        settings.pitch_bend().get(),
        settings.pitch_bend_sensitivity().get(),
        settings.channel_tuning().get(),
    )
}

fn program_and_parameter(receiver: &Receiver<u32>) -> (Option<u8>, usize) {
    let base = receiver.channel_voice_receiver();
    let program = base.channel(channel(0)).program();
    (
        program.map(|program| program.number.get()),
        base.parameters(channel(0)).count(),
    )
}

/// DLS Level 2.2 section 1.11: DLS On sets the listed values to these figures. The other
/// pedals, the sound controllers, the program and the parameters stay.
///
/// Spec: dls-2.2/1.11#1, dls-2.2/1.11#2
#[test]
fn dls_on_sets_the_power_on_values_and_nothing_else() {
    let mut receiver = moved_everything();
    hear(&mut receiver, dls_message(dls::Message::On));
    assert_eq!(
        seven_bits(&receiver, [1, 7, 10, 11, 64, 91, 93]),
        [0, 100, 64, 127, 0, 40, 0]
    );
    assert_eq!(seven_bits(&receiver, [66, 67, 71]), [127, 127, 127]);
    assert_eq!(pitch_settings(&receiver), (0.0, 0.0, 2.0, 0.0));
    assert_eq!(program_and_parameter(&receiver), (Some(5), 1));
    assert_eq!(receiver.selected_registered(channel(0)), None);
}

/// DLS Level 2.2 section 1.9.1: in DLS mode Reset All Controllers with data 127 returns every
/// controller and the ranges and tunings, and with data 0 every controller but Volume and Pan.
/// The mode, a restored one too, is what says so; after DLS Off it is RP-015 again, which keeps
/// the sound controllers.
///
/// Spec: dls-2.2/1.9.1#1, dls-2.2/1.9.1#2
#[test]
fn reset_all_controllers_follows_the_dls_lists_in_dls_mode() {
    let reset = |receiver: &mut Receiver<u32>, value| {
        let message = ChannelVoice::control_change(ControllerNumber::RESET_ALL_CONTROLLERS, value);
        read(receiver, 0, message, 1);
    };
    let moved = |receiver: &mut Receiver<u32>| {
        for number in [1, 7, 10, 11, 71, 91] {
            let message = full(ControllerNumber::new(number).unwrap());
            read(receiver, 0, message, 1);
        }
    };
    let numbers = [1, 7, 10, 11, 71, 91];
    let sound = INITIAL
        .controller(ControllerNumber::new(71).unwrap())
        .to_u7()
        .get();

    let mut receiver = moved_everything();
    hear(&mut receiver, dls_message(dls::Message::On));
    let saved = receiver.checkpoint();
    receiver.reset();
    receiver.restore(&saved).unwrap();

    moved(&mut receiver);
    read(
        &mut receiver,
        0,
        registered(Rpn::PITCH_BEND_SENSITIVITY, 9 << 25),
        1,
    );
    reset(&mut receiver, ControlValue::MIN);
    assert_eq!(
        seven_bits(&receiver, numbers),
        [0, 127, 127, 127, sound, 40]
    );
    assert_eq!(pitch_settings(&receiver).2, 9.0);

    moved(&mut receiver);
    reset(&mut receiver, ControlValue::MAX);
    assert_eq!(seven_bits(&receiver, numbers), [0, 100, 64, 127, sound, 40]);
    assert_eq!(pitch_settings(&receiver), (0.0, 0.0, 2.0, 0.0));
    assert_eq!(program_and_parameter(&receiver), (Some(5), 1));

    hear(&mut receiver, dls_message(dls::Message::Off));
    moved(&mut receiver);
    reset(&mut receiver, ControlValue::MAX);
    assert_eq!(seven_bits(&receiver, [7, 71, 91]), [127, 127, 127]);
}

/// DLS section 1.11: the damper is up after DLS On, so a note it kept is released; the notes
/// stay.
#[test]
fn dls_on_lifts_the_pedals_and_ends_no_note() {
    let mut receiver = receiver(config(poly(16)));
    read(&mut receiver, 0, ChannelVoice::PitchBend(BendValue::MAX), 0);
    read(&mut receiver, 0, full(ControllerNumber::DAMPER_PEDAL), 0);
    read(&mut receiver, 0, note_on(60), 1);
    let off = ChannelVoice::note_off(key(60), Velocity::CENTER);
    read(&mut receiver, 0, off, 0);
    let events = hear(&mut receiver, dls_message(dls::Message::On));
    assert!(
        events.iter().any(|event| matches!(
            event,
            Event::Note(channel_voice::midi1::receiver::Event::Release { id: 1, .. })
        )),
        "{events:?}"
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::ChannelPitch { .. })),
        "{events:?}"
    );
    assert_eq!(
        receiver.channel_voice_receiver().pitch(1),
        Some(Semitones::new(60.0))
    );
}

/// DLS section 1.4.5: static priority at DLS On, off and on again by the Voice Allocation
/// messages, which a device not in DLS mode ignores. A reset leaves DLS mode.
///
/// Spec: dls-1/p.8#1, dls-1/p.8#2, dls-2.2/1.4.5#1, dls-2.2/1.4.5#2, dls-2.2/1.4.5#3, dls-2.2/1.4.5#4, dls-2.2/1.4.5#5
#[test]
fn the_dls_mode_follows_its_messages() {
    let mut receiver = receiver(config(poly(16)));
    hear(&mut receiver, dls_message(dls::Message::VoiceAllocationOff));
    assert_eq!(receiver.dls(), Dls::Off);
    assert!(!receiver.take_changes().dls);
    for (message, priority) in [
        (dls::Message::On, true),
        (dls::Message::VoiceAllocationOff, false),
        (dls::Message::VoiceAllocationOn, true),
        (dls::Message::VoiceAllocationOff, false),
    ] {
        hear(&mut receiver, dls_message(message));
        let on = Dls::On {
            static_priority: priority,
        };
        assert_eq!(receiver.dls(), on, "{message:?}");
    }
    hear(&mut receiver, dls_message(dls::Message::Off));
    assert_eq!(receiver.dls(), Dls::Off);
    hear(&mut receiver, dls_message(dls::Message::On));
    receiver.reset();
    assert_eq!(receiver.dls(), Dls::Off);
    assert_eq!(
        DLS_CHANNEL_PRIORITY.map(|on| on.get()),
        [9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 12, 13, 14, 15]
    );
}

/// SP-MIDI sections 2.2 and 3.5.2: a channel above the device's polyphony, or not listed, is
/// muted. What it had down is let up as by a Note Off, so a pedal still keeps it; it starts no
/// note and takes everything else. The message resets nothing, and a reset unmutes all.
///
/// Spec: spmidi-1.0b/2.2#2, spmidi-1.0b/2.3.2#1, spmidi-1.0b/3.1#2, spmidi-1.0b/3.1.1#1, spmidi-1.0b/3.1.3#2, spmidi-1.0b/3.5#1, spmidi-1.0b/3.5.2#1, spmidi-1.0b/3.5.2#2
#[test]
fn a_muted_channel_lets_its_keys_up_and_starts_no_note() {
    let small = Config {
        polyphony: MipValue::new(8).unwrap(),
        ..config(poly(16))
    };
    let mut receiver = receiver(small);
    assert!(MidiChannel::all().all(|on| !receiver.is_muted(on)));
    read(&mut receiver, 1, full(ControllerNumber::PAN), 0);
    read(&mut receiver, 0, note_on(60), 1);
    read(&mut receiver, 1, note_on(62), 2);
    read(&mut receiver, 1, note_on(64), 3);
    read(&mut receiver, 2, full(ControllerNumber::DAMPER_PEDAL), 0);
    read(&mut receiver, 2, note_on(65), 4);
    let events = hear(&mut receiver, mip(&[(0, 8), (1, 9)]));
    let released: Vec<u32> = events
        .iter()
        .filter_map(|event| match event {
            Event::Note(channel_voice::midi1::receiver::Event::Release { id, .. }) => Some(*id),
            _ => None,
        })
        .collect();
    assert_eq!(released, [2, 3], "{events:?}");
    let settings = receiver.channel_voice_receiver().channel(channel(1));
    assert_eq!(
        settings.controller(ControllerNumber::PAN),
        ControlValue::MAX
    );
    assert!(receiver.take_changes().mip);
    assert_eq!(
        MidiChannel::all()
            .filter(|&on| !receiver.is_muted(on))
            .collect::<Vec<_>>(),
        [channel(0)]
    );
    assert_eq!(read(&mut receiver, 1, note_on(67), 5), []);
    read(&mut receiver, 1, full(ControllerNumber::CHANNEL_VOLUME), 0);
    let settings = receiver.channel_voice_receiver().channel(channel(1));
    assert_eq!(
        settings.controller(ControllerNumber::CHANNEL_VOLUME),
        ControlValue::MAX
    );
    let saved = receiver.checkpoint();
    receiver.reset();
    assert!(!receiver.is_muted(channel(1)));
    receiver.restore(&saved).unwrap();
    assert!(receiver.is_muted(channel(1)));
    assert_eq!(receiver.losses(), Losses::ZERO);
}

/// On a Mono channel, letting the keys up gives the sound to none of them.
#[test]
fn muting_a_mono_channel_starts_no_other_key() {
    let mut receiver = receiver(config(poly(16)));
    receiver.set_mono(channel(1), true);
    read(&mut receiver, 1, note_on(60), 1);
    read(&mut receiver, 1, note_on(62), 2);
    let events = hear(&mut receiver, mip(&[(0, 8)]));
    assert!(
        !events.iter().any(|event| matches!(
            event,
            Event::Note(
                channel_voice::midi1::receiver::Event::Start(_)
                    | channel_voice::midi1::receiver::Event::Retrigger { .. }
                    | channel_voice::midi1::receiver::Event::Retarget { .. }
            )
        )),
        "{events:?}"
    );
    let notes = receiver.channel_voice_receiver().channel_notes();
    assert_eq!(notes.keys_down(channel(1)).count(), 0);
}

static KEEPS_MODULATION: ResetList = ResetList {
    controllers: &[(ControllerNumber::MODULATION_WHEEL, Reset::Keep)],
    parameters: &[],
    settings: &[],
    unlisted: Unlisted::Rp015,
    values: ResetValues::Any,
};

/// The lists a Profile has on a channel are the app's: DLS On and Off leave them, and they
/// decide before the lists of DLS mode. A channel takes two of them.
#[test]
fn a_list_of_the_app_stays_through_dls_mode() {
    let modulation_after_reset = |receiver: &mut Receiver<u32>| {
        read(receiver, 0, full(ControllerNumber::MODULATION_WHEEL), 1);
        let message = ChannelVoice::control_change(
            ControllerNumber::RESET_ALL_CONTROLLERS,
            ControlValue::MAX,
        );
        read(receiver, 0, message, 1);
        seven_bits(receiver, [1])
    };
    let mut lists = ResetLists::NONE;
    lists.push(&KEEPS_MODULATION).unwrap();

    let mut before = receiver(config(poly(16)));
    before.set_reset_lists(channel(0), lists).unwrap();
    let mut during = receiver(config(poly(16)));
    for receiver in [&mut before, &mut during] {
        hear(receiver, dls_message(dls::Message::On));
    }
    during.set_reset_lists(channel(0), lists).unwrap();
    for receiver in [&mut before, &mut during] {
        assert_eq!(modulation_after_reset(receiver), [127]);
        assert_eq!(receiver.reset_lists(channel(0)), lists);
        receiver.reset();
        assert_eq!(receiver.reset_lists(channel(0)), lists);
        hear(receiver, dls_message(dls::Message::On));
        assert_eq!(modulation_after_reset(receiver), [127]);
        hear(receiver, dls_message(dls::Message::Off));
        assert_eq!(receiver.reset_lists(channel(0)), lists);
        assert_eq!(modulation_after_reset(receiver), [127]);
        receiver
            .set_reset_lists(channel(0), ResetLists::NONE)
            .unwrap();
        assert_eq!(modulation_after_reset(receiver), [0]);
    }

    lists.push(&KEEPS_MODULATION).unwrap();
    lists.push(&DLS_RESET).unwrap();
    assert_eq!(before.set_reset_lists(channel(0), lists), Err(&DLS_RESET));
    assert_eq!(before.reset_lists(channel(0)), ResetLists::NONE);
}

/// A Program Change brings the bank that says melodic or drums, on any channel, for the
/// instrument to pick its default bank by.
///
/// Spec: dls-2.2/1.4.6#3, dls-2.2/1.4.6#4
#[test]
fn a_program_change_names_a_melodic_or_a_drum_bank_on_any_channel() {
    let mut rig = Rig::new(config(poly(16)));
    for on in [0, 9, 15] {
        for msb in [0x79, 0x78] {
            let bank = Bank {
                msb: u7(msb),
                lsb: U7::MIN,
            };
            let program = ChannelVoice::ProgramChange {
                program: u7(3),
                bank: Some(bank),
            };
            rig.send(on, program);
            let told = rig.channel_state(on).program().expect("a program");
            assert_eq!((told.bank, told.number), (Some(bank), u7(3)), "{on} {msb}");
        }
    }
}
