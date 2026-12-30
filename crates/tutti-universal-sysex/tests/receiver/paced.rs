//! A chase written a packet at a time, from the record of what the target was told.

use core::ops::ControlFlow;
use tutti_midi_receiver::PutBacks;

use tutti_midi_receiver::ChannelItem;
use tutti_midi1::parameter_number::Nrpn;
use tutti_ump::midi2::BendValue;
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::stream::Protocol;
use tutti_ump::{Message, Ump};
use tutti_universal_sysex::DeviceId;
use tutti_universal_sysex::controller_destination_setting::{
    self as setting, ControlSource, ControlledParameter, Destination, Ranges,
};
use tutti_universal_sysex::dls;
use tutti_universal_sysex::key_based_instrument_control::{
    self as key_based, Control, ControllerNumber as KeyController,
};
use tutti_universal_sysex::receiver::{ChaseCursor, ChaseRecord, Checkpoint, TUNING_DUMP_PACKETS};
use tutti_universal_sysex::scalable_polyphony::{ChannelMip, MipTable, MipValue};
use tutti_universal_sysex::tuning::{KeyTable, Name};

use super::*;

/// [`config`] reading NRPNs, which a MIDI 1.0 stream has its Assignable Controllers as.
fn nrpn_config() -> Config {
    let mut config = config(poly(16));
    config.channel_voice.reads_nrpn = true;
    config
}

/// The numbers MIDI 1.0 leaves undefined that CA-022 can route.
const UNDEFINED: [u8; 21] = [
    3, 9, 14, 15, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 85, 86, 87, 89, 90,
];

/// A seeded generator of the random streams.
pub(super) struct SplitMix64(pub(super) u64);

impl SplitMix64 {
    pub(super) fn below(&mut self, bound: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut bits = self.0;
        bits = (bits ^ (bits >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        bits = (bits ^ (bits >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (bits ^ (bits >> 31)) % bound
    }

    pub(super) fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len() as u64) as usize]
    }

    /// Mostly `00H`, `40H` and `7FH`, so that values come back to where they started.
    pub(super) fn seven(&mut self) -> u8 {
        let any = self.below(128) as u8;
        self.pick(&[0x00, 0x40, 0x7F, any])
    }
}

fn sent(to: Recipient, message: Universal) -> Sent {
    Sent::Universal(Box::new(Addressed {
        device_id: to,
        message,
    }))
}

pub(super) enum Sent {
    Voice(MidiChannel, ChannelVoice),
    Universal(Box<Addressed>),
}

/// A message of either kind, with values MIDI 1.0 can carry.
pub(super) fn any(random: &mut SplitMix64) -> Sent {
    let on = channel(random.below(3) as u8);
    let kind = random.below(20);
    let value = random.seven();
    let seven = ControlValue::from_u7(u7(value));
    let voice = |message| Sent::Voice(on, message);
    let system = |message| sent(Recipient::AllCall, message);
    match kind {
        0..=2 => {
            // The last two are Data Increment and Decrement.
            let number = random.pick(&[
                1, 7, 10, 11, 64, 65, 66, 67, 68, 69, 71, 91, 93, 3, 9, 96, 97,
                // The low parts of the pairs.
                33, 39, 43,
            ]);
            let controller = ControllerNumber::new(number).unwrap();
            voice(ChannelVoice::control_change(controller, seven))
        }
        3 => voice(ChannelVoice::ChannelPressure(seven)),
        4 => voice(ChannelVoice::ProgramChange {
            program: u7(random.below(3) as u8),
            bank: None,
        }),
        5 => voice(registered(
            Rpn::MODULATION_DEPTH_RANGE,
            u32::from(value) << 25,
        )),
        6 => {
            let rpn = random.pick(&[Rpn::TUNING_PROGRAM_SELECT, Rpn::TUNING_BANK_SELECT]);
            let number = if rpn == Rpn::TUNING_BANK_SELECT {
                0
            } else {
                random.below(3) as u8
            };
            voice(registered(rpn, u32::from(number) << 25))
        }
        7 => voice(ChannelVoice::AssignableController {
            // Bank 120 is SoundFont's generators, which are settings.
            controller: Nrpn::new(u7(random.pick(&[1, 120])), u7(random.below(3) as u8)),
            // What a Data Entry of two bytes carries.
            value: ControlValue::from_u14(U14::new(u16::from(value) * 129).unwrap()),
        }),
        8 => {
            let message = random.pick(&[
                dls::Message::On,
                dls::Message::Off,
                dls::Message::VoiceAllocationOff,
                dls::Message::VoiceAllocationOn,
            ]);
            system(Universal::NonRealTime(universal::NonRealTime::Dls(message)))
        }
        9 => {
            let of = 60 + random.below(3) as u8;
            let to = random.pick(&[of, of + 1, 100]);
            let change = key_change(of, frequency_data(to, 0));
            let program = random.below(3) as u8;
            system(note_change(
                Timing::NonRealTime,
                Some(0),
                program,
                &[change],
            ))
        }
        10 => {
            let cent = random.pick(&[-20, 0, 13]);
            let channels = 1 << on.get() | 1 << random.below(16);
            let class = random.below(2) as usize * 4;
            system(scale_octave(
                Timing::NonRealTime,
                channels,
                cents(&[(class, cent)]),
            ))
        }
        11 => {
            let to = random.pick(&[Recipient::AllCall, Recipient::Device(DeviceId::DEFAULT)]);
            let level = random.pick(&[U14::MIN, U14::CENTER, U14::MAX]);
            let coarse = u7(random.pick(&[0x3E, 0x40, 0x43]));
            let message = random.pick(&[
                device_control::Message::MasterVolume(level),
                device_control::Message::MasterBalance(level),
                device_control::Message::MasterFineTuning(level),
                device_control::Message::MasterCoarseTuning(coarse),
            ]);
            sent(to, device_control(message))
        }
        12..=14 => {
            let source = match random.below(4) {
                0 => ControlSource::ChannelPressure,
                1 => ControlSource::PolyKeyPressure,
                _ => {
                    // Data Entry, a switch, and a number the chase would take as unused.
                    let number = random.pick(&[1, 7, 6, 64, 66, 67, 3, 11]);
                    let number = setting::ControllerNumber::new(number).unwrap();
                    ControlSource::ControlChange(number)
                }
            };
            let empty = setting::Message::new(source, on);
            let message = if random.below(3) == 0 {
                empty
            } else {
                empty
                    .with_destination(Destination {
                        parameter: MaybeReserved::Value(ControlledParameter::Pitch),
                        range: u7(random.pick(&[0x40, 0x42, 0x4C])),
                    })
                    .unwrap()
            };
            let message = universal::RealTime::ControllerDestinationSetting(message);
            system(Universal::RealTime(message))
        }
        15..=17 => {
            let controller = random.pick(&[
                KeyController::PAN,
                KeyController::NOTE_VOLUME,
                KeyController::REVERB_SEND,
                KeyController::FINE_TUNING,
                KeyController::new(0x27).unwrap(),
            ]);
            let message = key_based::Message::new(on, key(36 + random.below(2) as u8))
                .with_control(Control {
                    controller,
                    value: u7(value),
                })
                .unwrap();
            let message = universal::RealTime::KeyBasedInstrumentControl(message);
            system(Universal::RealTime(message))
        }
        18 => {
            let table = MipTable::new()
                .with_pair(ChannelMip {
                    channel: on,
                    polyphony: MipValue::new(1 + random.below(20) as u8).unwrap(),
                })
                .unwrap();
            let message = universal::RealTime::ScalablePolyphony(table);
            system(Universal::RealTime(message))
        }
        _ => {
            let bend = random.pick(&[BendValue::MIN, BendValue::CENTER, BendValue::MAX]);
            voice(ChannelVoice::PitchBend(bend))
        }
    }
}

pub(super) fn hear(receiver: &mut Receiver<u32>, message: Sent) {
    match message {
        Sent::Voice(on, message) => {
            receiver.receive(on, message, 0, |_| None);
        }
        Sent::Universal(addressed) => {
            receiver.receive_universal(*addressed);
        }
    }
}

/// A target: what it has, the record of it, and the reader of its System Exclusive.
struct Target {
    receiver: Receiver<u32>,
    told: Checkpoint,
    reader: universal::Reader,
}

impl Target {
    fn new() -> Self {
        Self {
            receiver: Receiver::new(Group::MIN, nrpn_config()),
            told: Checkpoint::new(nrpn_config()),
            reader: universal::Reader::new(Group::MIN, DeviceId::DEFAULT),
        }
    }

    /// Takes a message the caller sends it, outside a chase.
    fn play(&mut self, message: Sent) {
        match &message {
            Sent::Voice(on, message) => self.told.record_sent(*on, *message),
            Sent::Universal(addressed) => self.told.record_sent_universal(addressed),
        }
        hear(&mut self.receiver, message);
    }

    fn feed(receiver: &mut Receiver<u32>, reader: &mut universal::Reader, packet: Ump) {
        match packet.decode() {
            Ok(Message::Midi2ChannelVoice(address, message)) => {
                receiver.receive(address.channel, message, 9, |_| None);
            }
            Ok(Message::Midi1ChannelVoice(address, message)) => {
                if let Some(message) = receiver.translate(address.channel, message) {
                    receiver.receive(address.channel, message, 9, |_| None);
                }
            }
            Ok(Message::SysEx7(..)) => {
                if let Some(universal::Received::Message(addressed)) = reader.push(packet) {
                    receiver.receive_universal(addressed);
                }
            }
            other => panic!("{other:?}"),
        }
    }

    /// Takes at most `count` packets of the chase from `source`, one for each call. Returns
    /// whether the chase is over.
    fn take(&mut self, source: &Receiver<u32>, cursor: &mut ChaseCursor, count: usize) -> bool {
        for _ in 0..count {
            let (receiver, reader) = (&mut self.receiver, &mut self.reader);
            let flow = source
                .chase_paced(&mut self.told, cursor, |packet| {
                    Self::feed(receiver, reader, packet);
                    ControlFlow::Break(())
                })
                .unwrap();
            if flow.is_continue() {
                return true;
            }
        }
        false
    }

    /// The same for the whole return to the start.
    fn return_to_start(&mut self, source: &Receiver<u32>, protocol: Protocol) {
        let (receiver, reader) = (&mut self.receiver, &mut self.reader);
        let flow = source
            .chase_to_start_paced(&mut self.told, &mut ChaseCursor::new(protocol), |packet| {
                Self::feed(receiver, reader, packet);
                ControlFlow::Continue(())
            })
            .unwrap();
        assert!(flow.is_continue());
    }

    /// Asserts that the target is where `source` is, in all but what
    /// [`Receiver::chase_paced`] names as staying.
    fn assert_has(&self, source: &Receiver<u32>, protocol: Protocol, what: &str) {
        let target = &self.receiver;
        assert_eq!(target.dls(), source.dls(), "{what}");
        let (wanted, had) = (source.master(), target.master());
        assert_eq!(had.volumes(), wanted.volumes(), "{what}");
        assert_eq!(had.balances(), wanted.balances(), "{what}");
        assert_eq!(had.fine_tuning(), wanted.fine_tuning(), "{what}");
        assert_eq!(had.coarse_tuning(), wanted.coarse_tuning(), "{what}");
        for program in 0..3 {
            for number in (0..128).filter_map(NoteNumber::new) {
                assert_eq!(
                    target.tuning().program_offset(U7::MIN, u7(program), number),
                    source.tuning().program_offset(U7::MIN, u7(program), number),
                    "{what}: program {program} {number:?}"
                );
            }
        }
        for on in MidiChannel::all() {
            for number in 0..12 {
                assert_eq!(
                    target.tuning().scale_octave_offset(on, key(number)),
                    source.tuning().scale_octave_offset(on, key(number)),
                    "{what}: {on:?} {number}"
                );
            }
        }
        for on in (0..3).map(channel) {
            self.assert_channel(source, protocol, on, &format!("{what}: {on:?}"));
        }
        for on in MidiChannel::all() {
            assert_eq!(
                target.is_muted(on),
                source.is_muted(on),
                "{what}: {on:?} muted"
            );
        }
    }

    fn assert_channel(
        &self,
        source: &Receiver<u32>,
        protocol: Protocol,
        on: MidiChannel,
        what: &str,
    ) {
        let target = &self.receiver;
        let routing = target.controller_destinations(on);
        let wanted = source.controller_destinations(on);
        assert_eq!(routing.channel_pressure, wanted.channel_pressure, "{what}");
        assert_eq!(routing.poly_pressure, wanted.poly_pressure, "{what}");
        let base = |of: &Receiver<u32>| *of.channel_voice_receiver().channel(on);
        match (wanted.control_change, routing.control_change) {
            (Some(wanted), had) => {
                let had = had.expect(what);
                assert_eq!(had.controller, wanted.controller, "{what}");
                assert_eq!(had.ranges, wanted.ranges, "{what}");
                assert_eq!(had.position.to_u7(), wanted.position.to_u7(), "{what}");
            }
            (None, None) => {}
            (None, Some(had)) => {
                // A route of nothing, on a number the source was never told.
                assert_eq!(had.ranges, Ranges::default(), "{what}");
                assert!(UNDEFINED.contains(&had.controller.get()), "{what}: {had:?}");
                let number = ControllerNumber::new(had.controller.get()).unwrap();
                let data = tutti_midi_receiver::DataController::new(number).unwrap();
                let moved = source.channel_voice_receiver().moved(on);
                assert!(!moved.contains(ChannelItem::Controller(data)), "{what}");
            }
        }
        // A routed controller's own value is heard by nothing. On MIDI 1.0 a target that
        // routes Data Entry takes no parameter.
        let routed = routing
            .control_change
            .map(|control| control.controller.get());
        let mut left = Vec::new();
        base(source).chase(&base(target), |voice| {
            // The routed controller, with the low part of a pair.
            let unheard = matches!(voice, ChannelVoice::ControlChange { controller, .. }
                if routed.is_some_and(|routed| controller.get() == routed
                    || routed < 32 && controller.get() == routed + 32));
            let refused = protocol == Protocol::Midi1
                && routed == Some(6)
                && matches!(
                    voice,
                    ChannelVoice::RegisteredController { .. }
                        | ChannelVoice::AssignableController { .. }
                );
            // A pedal or switch goes by the position the notes have it in, below.
            let switch = matches!(voice, ChannelVoice::ControlChange { controller, .. }
                if (64..70).contains(&controller.get()));
            if !unheard && !refused && !switch {
                left.push(voice);
            }
        });
        assert_eq!(left, [], "{what}");
        // The pedals and switches as the notes have them, routed or not.
        let pedals = |of: &Receiver<u32>| {
            let notes = of.channel_voice_receiver().channel_notes();
            [
                notes.is_damper_down(on),
                notes.is_portamento_on(on),
                notes.is_sostenuto_down(on),
                notes.is_soft_down(on),
                notes.is_legato_on(on),
                notes.is_hold_2_down(on),
            ]
        };
        assert_eq!(pedals(target), pedals(source), "{what}: pedals");
        if !(protocol == Protocol::Midi1 && routed == Some(6)) {
            for (parameter, value) in source.channel_voice_receiver().parameters(on) {
                let had = target.channel_voice_receiver().parameter(on, parameter);
                assert_eq!(had, Some(value), "{what}: {parameter:?}");
            }
        }
        for number in [36, 37].map(key) {
            for control in source.key_values(on, number) {
                let had = target.key_value(on, number, control.controller);
                assert_eq!(had, Some(control.value), "{what}: {number:?} {control:?}");
            }
            for had in target.key_values(on, number) {
                if source.key_value(on, number, had.controller).is_some() {
                    continue;
                }
                let stays = [
                    KeyController::PAN,
                    KeyController::REVERB_SEND,
                    KeyController::new(0x27).unwrap(),
                ];
                assert!(
                    stays.contains(&had.controller) || had.value == u7(0x40),
                    "{what}: {number:?} {had:?}"
                );
            }
        }
    }

    /// The record is of the target: a chase from the target's own checkpoint has no more to
    /// write than one from the record, which is none.
    fn assert_done(&mut self, source: &Receiver<u32>, protocol: Protocol, what: &str) {
        let mut own = self.receiver.checkpoint();
        for told in [&mut self.told, &mut own] {
            let flow = source.chase_paced(told, &mut ChaseCursor::new(protocol), |packet| {
                panic!("{what}: {packet:?}")
            });
            assert_eq!(flow, Ok(ControlFlow::Continue(())));
        }
    }
}

/// What an app does to the source with no message: each moves values a chase has to find.
fn act(source: &mut Receiver<u32>, random: &mut SplitMix64) {
    let on = channel(random.below(3) as u8);
    let start = INITIAL.with_midi1(ControllerNumber::PAN, u7(random.seven()));
    let program = u7(random.below(3) as u8);
    match random.below(8) {
        0 => source.reset(),
        1 => {
            source.set_start(on, &start);
            source.reset_channel(on);
        }
        2 => source.copy_channel(on, channel(random.below(3) as u8)),
        3 => source.reset_controllers(on),
        4 => source.clear_channel(on),
        5 => {
            let kept = source.checkpoint();
            source.reset();
            source.restore(&kept).unwrap();
        }
        6 => {
            let table = KeyTable::from_pitches(|number| {
                Some(Semitones::new(f64::from(number.get().min(126) + 1)))
            });
            source.set_table(U7::MIN, program, table.unwrap()).unwrap();
        }
        _ => {
            let name = Name::new([u7(b'a' + random.below(3) as u8); 16]);
            source.set_name(U7::MIN, program, name).unwrap();
        }
    }
}

fn play(source: &mut Receiver<u32>, random: &mut SplitMix64, count: u64) {
    for _ in 0..random.below(count) {
        if random.below(24) == 0 {
            act(source, random);
        } else {
            hear(source, any(random));
        }
    }
}

/// Source and target each take a stream of both kinds of message. A chase stopped after any
/// packet, sometimes with a new cursor, with the caller's messages between, ends with the
/// target where the source is, on both protocols, and a return to the start ends where a fresh
/// receiver is.
#[test]
fn a_paced_chase_brings_any_target_to_any_source() {
    for stream in 0..200_u64 {
        let mut random = SplitMix64(0xC4A5 ^ (stream + 1));
        let protocol = if stream % 2 == 0 {
            Protocol::Midi2
        } else {
            Protocol::Midi1
        };
        let what = format!("stream {stream}, {protocol:?}");
        let mut source = Receiver::<u32>::new(Group::MIN, nrpn_config());
        let mut target = Target::new();
        play(&mut source, &mut random, 80);
        for _ in 0..random.below(80) {
            target.play(any(&mut random));
        }

        let mut cursor = ChaseCursor::new(protocol);
        for _ in 0..random.below(6) {
            target.take(&source, &mut cursor, random.below(12) as usize);
            if random.below(3) == 0 {
                cursor = ChaseCursor::new(protocol);
            }
            for _ in 0..random.below(4) {
                play(&mut source, &mut random, 6);
            }
        }
        // A new walk, for what moved behind the cursor.
        let mut cursor = ChaseCursor::new(protocol);
        assert!(target.take(&source, &mut cursor, 100_000), "{what}");
        assert!(target.take(&source, &mut ChaseCursor::new(protocol), 100_000));
        target.assert_has(&source, protocol, &what);
        target.assert_done(&source, protocol, &what);

        target.return_to_start(&source, protocol);
        let fresh = Receiver::<u32>::new(Group::MIN, nrpn_config());
        target.assert_has(&fresh, protocol, &format!("{what}, to start"));
    }
}

/// A tuning dump cut after any packet and walked again with a new cursor arrives whole.
#[test]
fn a_dump_cut_anywhere_arrives_whole_from_a_new_cursor() {
    let mut source = Receiver::<u32>::new(Group::MIN, nrpn_config());
    let changes: Vec<KeyChange> = (0..120)
        .map(|number| key_change(number, frequency_data(number + 1, 0)))
        .collect();
    hear(
        &mut source,
        sent(
            Recipient::AllCall,
            note_change(Timing::NonRealTime, Some(0), 2, &changes),
        ),
    );
    for cut in 0..TUNING_DUMP_PACKETS {
        let mut target = Target::new();
        assert!(!target.take(&source, &mut ChaseCursor::default(), cut));
        let mut packets = 0;
        let (receiver, reader) = (&mut target.receiver, &mut target.reader);
        let flow = source.chase_paced(&mut target.told, &mut ChaseCursor::default(), |packet| {
            packets += 1;
            Target::feed(receiver, reader, packet);
            ControlFlow::Continue(())
        });
        assert_eq!(flow, Ok(ControlFlow::Continue(())));
        assert_eq!(packets, TUNING_DUMP_PACKETS, "cut after {cut}");
        target.assert_has(&source, Protocol::Midi2, "after the cut");
    }
}

/// DLS 2.2 section 1.11: DLS On writes values into every channel, so a value the source then
/// moved back to its configured start still has to reach the target.
#[test]
fn a_value_moved_back_after_dls_on_reaches_the_target() {
    let mut source = Receiver::<u32>::new(Group::MIN, nrpn_config());
    let on = Universal::NonRealTime(universal::NonRealTime::Dls(dls::Message::On));
    hear(&mut source, sent(Recipient::AllCall, on));
    let volume = ControllerNumber::CHANNEL_VOLUME;
    let start = INITIAL.controller(volume);
    hear(
        &mut source,
        Sent::Voice(channel(0), ChannelVoice::control_change(volume, start)),
    );
    let mut target = Target::new();
    assert!(target.take(&source, &mut ChaseCursor::default(), 1000));
    let had = target.receiver.channel_voice_receiver();
    assert_eq!(had.channel(channel(0)).controller(volume), start);
    // Section 1.11 sets Volume to 100, which is not the start here.
    assert_ne!(start, ControlValue::from_u7(u7(100)));
}

/// A target that listens on another Group gets every packet on it, and its record reads by it.
#[test]
fn a_cursor_writes_on_its_group() {
    let mut source = Receiver::<u32>::new(Group::MIN, nrpn_config());
    let mut random = SplitMix64(0x6E0);
    play(&mut source, &mut random, 80);
    let mut told = Checkpoint::new(nrpn_config());
    let mut packets = 0;
    let cursor = &mut ChaseCursor::new(Protocol::Midi1).with_group(Group::MAX);
    let flow = source.chase_paced(&mut told, cursor, |packet| {
        packets += 1;
        let group = packet.decode().unwrap().group();
        assert_eq!(group, Some(Group::MAX));
        ControlFlow::Continue(())
    });
    assert_eq!(flow, Ok(ControlFlow::Continue(())));
    assert!(packets > 0);
    let cursor = &mut ChaseCursor::new(Protocol::Midi1).with_group(Group::MAX);
    let flow = source.chase_paced(&mut told, cursor, |packet| panic!("{packet:?}"));
    assert_eq!(flow, Ok(ControlFlow::Continue(())));
}

fn control_route(on: u8, number: u8) -> Sent {
    let number = setting::ControllerNumber::new(number).unwrap();
    let message = setting::Message::new(ControlSource::ControlChange(number), channel(on))
        .with_destination(Destination {
            parameter: MaybeReserved::Value(ControlledParameter::Pitch),
            range: u7(0x4C),
        })
        .unwrap();
    let message = universal::RealTime::ControllerDestinationSetting(message);
    sent(Recipient::AllCall, Universal::RealTime(message))
}

fn route_of(target: &Target) -> Option<(u8, bool)> {
    let routing = target.receiver.controller_destinations(channel(0));
    let control = routing.control_change?;
    let empty = control.ranges == Ranges::default();
    Some((control.controller.get(), empty))
}

/// CA-022 routes one Control Change, and routing another returns the one before to its job.
/// Where the source routes none, the chase routes nothing to the first number MIDI 1.0 leaves
/// undefined that the source was never told, so that the target's mod wheel works again.
#[test]
fn a_route_the_source_lacks_moves_to_a_number_nobody_uses() {
    let wheel = ControllerNumber::MODULATION_WHEEL;
    for (told, spare) in [(0, 3), (1, 9), (2, 14)] {
        let mut source = Receiver::<u32>::new(Group::MIN, config(poly(16)));
        for number in &UNDEFINED[..told] {
            let number = ControllerNumber::new(*number).unwrap();
            let message = ChannelVoice::control_change(number, ControlValue::MAX);
            hear(&mut source, Sent::Voice(channel(0), message));
        }
        let mut target = Target::new();
        target.play(control_route(0, wheel.get()));
        assert!(target.take(&source, &mut ChaseCursor::default(), 1000));
        assert_eq!(route_of(&target), Some((spare, true)));
        let message = ChannelVoice::control_change(wheel, ControlValue::MAX);
        target.play(Sent::Voice(channel(0), message));
        let had = target.receiver.channel_voice_receiver().channel(channel(0));
        assert_eq!(had.controller(wheel), ControlValue::MAX);
    }

    // Told every one of them, the source leaves none to move to.
    let mut source = Receiver::<u32>::new(Group::MIN, config(poly(16)));
    for number in UNDEFINED {
        let number = ControllerNumber::new(number).unwrap();
        let message = ChannelVoice::control_change(number, ControlValue::MAX);
        hear(&mut source, Sent::Voice(channel(0), message));
    }
    let mut target = Target::new();
    target.play(control_route(0, wheel.get()));
    assert!(target.take(&source, &mut ChaseCursor::default(), 1000));
    assert_eq!(route_of(&target), Some((wheel.get(), true)));
}

/// CA-023, "[nn,vv]": `40H` is the factory default of a relative value, so that a key the
/// source left alone goes back to it; an absolute value, and the low part of a pair, has no
/// value that says so.
#[test]
fn a_key_value_the_source_lacks_goes_back_where_40h_says_so() {
    let source = Receiver::<u32>::new(Group::MIN, config(poly(16)));
    let low = KeyController::new(0x27).unwrap();
    let relative = [
        KeyController::NOTE_VOLUME,
        KeyController::new(0x47).unwrap(),
        KeyController::FINE_TUNING,
    ];
    let stays = [
        KeyController::PAN,
        KeyController::REVERB_SEND,
        KeyController::CHORUS_SEND,
        low,
    ];
    let mut target = Target::new();
    for controller in relative.into_iter().chain(stays) {
        let value = u7(90);
        let message = key_based::Message::new(channel(0), key(36))
            .with_control(Control { controller, value })
            .unwrap();
        let message = universal::RealTime::KeyBasedInstrumentControl(message);
        target.play(sent(Recipient::AllCall, Universal::RealTime(message)));
    }
    assert!(target.take(&source, &mut ChaseCursor::default(), 1000));
    let had = |controller| target.receiver.key_value(channel(0), key(36), controller);
    for controller in relative {
        assert_eq!(had(controller), Some(u7(0x40)), "{controller:?}");
    }
    for controller in stays {
        assert_eq!(had(controller), Some(u7(90)), "{controller:?}");
    }
    target.assert_done(&source, Protocol::Midi2, "keys");
}

/// A record whose keeper sends the routings of one channel itself.
struct Unrouted {
    told: Checkpoint,
    channel: MidiChannel,
}

impl tutti_midi_receiver::ChaseRecord for Unrouted {
    fn channel_voice(&self) -> &tutti_midi_receiver::Receiver<u8> {
        self.told.channel_voice()
    }

    fn record_put_backs(&mut self, put_backs: PutBacks) {
        self.told.record_put_backs(put_backs);
    }

    fn set_group(&mut self, group: Group) {
        self.told.set_group(group);
    }

    fn translate(
        &mut self,
        on: MidiChannel,
        message: tutti_midi1::channel_voice::Message,
    ) -> Option<ChannelVoice> {
        self.told.translate(on, message)
    }

    fn record_sent(&mut self, on: MidiChannel, message: ChannelVoice) {
        self.told.record_sent(on, message);
    }
}

impl ChaseRecord for Unrouted {
    fn universal_receiver(&self) -> &Receiver<u8> {
        self.told.universal_receiver()
    }

    fn record_sent_universal(&mut self, sent: &Addressed) {
        self.told.record_sent_universal(sent);
    }

    fn skips_routing(&self, on: MidiChannel) -> bool {
        on == self.channel
    }
}

/// The walk writes no Channel Pressure or Control Change routing of a channel its record skips,
/// and the routings of the other channels and the Poly Pressure routing of that one.
#[test]
fn a_record_that_skips_a_routing_is_left_it() {
    let config = config(poly(16));
    let mut source = Receiver::<u32>::new(Group::MIN, config);
    let modulation = setting::ControllerNumber::new(1).unwrap();
    let sources = [
        ControlSource::ControlChange(modulation),
        ControlSource::ChannelPressure,
        ControlSource::PolyKeyPressure,
    ];
    for on in [0, 1] {
        for of in sources {
            let pitch = Destination {
                parameter: MaybeReserved::Value(ControlledParameter::Pitch),
                range: u7(0x4C),
            };
            let message = setting::Message::new(of, channel(on))
                .with_destination(pitch)
                .unwrap();
            let message = universal::RealTime::ControllerDestinationSetting(message);
            source.receive_universal(Addressed {
                device_id: Recipient::AllCall,
                message: Universal::RealTime(message),
            });
        }
    }
    let mut record = Unrouted {
        told: Checkpoint::new(config),
        channel: channel(0),
    };
    let mut cursor = ChaseCursor::default();
    let flow = source
        .chase_paced(&mut record, &mut cursor, |_| ControlFlow::Continue(()))
        .unwrap();
    assert!(flow.is_continue());
    let told = |on| {
        record
            .told
            .universal_receiver()
            .controller_destinations(channel(on))
    };
    assert_eq!(told(1), source.controller_destinations(channel(1)));
    let left = told(0);
    assert_eq!(left.control_change, None);
    assert_eq!(left.channel_pressure, Ranges::default());
    assert_eq!(
        left.poly_pressure,
        source.controller_destinations(channel(0)).poly_pressure
    );
    assert_ne!(left.poly_pressure, Ranges::default());
}

/// A Master Volume at full and a tuning at its centre say something to an instrument an earlier
/// song left elsewhere, and are sent once.
#[test]
fn master_settings_stated_at_their_start_are_chased_to_an_unknown_instrument() {
    let mut source = Receiver::<u32>::new(Group::MIN, nrpn_config());
    for message in [
        device_control::Message::MasterVolume(U14::MAX),
        device_control::Message::MasterFineTuning(U14::CENTER),
    ] {
        hear(
            &mut source,
            sent(Recipient::AllCall, device_control(message)),
        );
    }
    let messages = |told: &mut Checkpoint| {
        let mut count = 0;
        let flow = source.chase_paced(told, &mut ChaseCursor::default(), |packet| {
            // Each is a payload of six bytes, so one packet.
            assert!(
                matches!(packet.decode(), Ok(Message::SysEx7(..))),
                "{packet:?}"
            );
            count += 1;
            ControlFlow::Continue(())
        });
        assert_eq!(flow, Ok(ControlFlow::Continue(())));
        count
    };
    let mut unknown = Checkpoint::for_unknown_instrument(nrpn_config());
    assert_eq!(messages(&mut unknown), 2);
    assert_eq!(messages(&mut unknown), 0);
    assert_eq!(messages(&mut Checkpoint::new(nrpn_config())), 0);
}
