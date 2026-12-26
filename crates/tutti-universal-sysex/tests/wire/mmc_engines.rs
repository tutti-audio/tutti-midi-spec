//! The Machine Control controller and device (RP-013): handshakes, the open and closed loop,
//! groups and segmented strings, at constructed instants.

use tutti_midi1::U7;
use tutti_ump::{Instant, sysex7};
use tutti_universal_sysex::machine_control::{
    Command, CommandError, CommandReceiver, Controller, ControllerConfig, ControllerError,
    ControllerEvent, GroupNumber, InformationField, Payload, Segments, Sequence, SystemMaster,
};
use tutti_universal_sysex::mtc::Rate;
use tutti_universal_sysex::{DeviceId, Read, Recipient, read};

fn device_id(number: u8) -> DeviceId {
    DeviceId::new(number).unwrap()
}

fn to_device(number: u8) -> Recipient {
    Recipient::Device(device_id(number))
}

fn parse(bytes: &[u8]) -> Read {
    read(sysex7::Message::try_from(bytes).expect("a framed message"))
}

fn framed(device: u8, sub: u8, data: &[u8]) -> Read {
    parse(&[&[0xF0, 0x7F, device, sub][..], data, &[0xF7]].concat())
}

/// A response of `data` from `device`.
fn response(device: u8, data: &[u8]) -> Read {
    framed(device, 0x07, data)
}

fn instant_at(millis: u64) -> Instant {
    Instant::from_micros(millis * 1_000)
}

fn sent(payload: &Payload) -> Vec<u8> {
    payload.as_bytes().to_vec()
}

fn read_command() -> Sequence<Command> {
    let mut commands = Sequence::new();
    // READ SELECTED TIME CODE.
    let read = framed(0x7F, 0x06, &[0x42, 0x01, 0x01]);
    let Read::Universal(addressed) = read else {
        panic!("{read:?}");
    };
    let tutti_universal_sysex::Universal::RealTime(
        tutti_universal_sysex::universal::RealTime::MachineControl(list),
    ) = addressed.message
    else {
        panic!("not MMC");
    };
    for command in list.iter() {
        commands.push(&command).unwrap();
    }
    commands
}

fn controller(devices: &[u8]) -> Controller {
    let mut controller = Controller::new(ControllerConfig::default());
    for &device in devices {
        controller.add(device_id(device)).unwrap();
    }
    controller
}

fn receive(controller: &mut Controller, message: &Read, millis: u64) -> Vec<ControllerEvent> {
    let mut events = Vec::new();
    controller.receive(message, instant_at(millis), &mut events);
    events
}

/// RP-013 p.2: a controller starts with a closed loop, opens it 2 s after a command whose
/// response does not come, asks at intervals, is not disturbed by further silence, and closes it
/// on a response.
///
/// Spec: rp-013/p.2#10, rp-013/p.2#11, rp-013/p.2#12, rp-013/p.2#13, rp-013/p.2#14
#[test]
fn the_loop_opens_after_two_seconds_and_closes_on_a_response() {
    let mut controller = controller(&[5]);
    assert_eq!(controller.is_loop_open(device_id(5)), Some(false));
    controller
        .send(&read_command(), to_device(5), instant_at(0))
        .unwrap();
    assert_eq!(controller.deadline(), Some(instant_at(2_000)));
    let mut events = Vec::new();
    controller.on_timeout(instant_at(1_999), &mut events);
    assert!(events.is_empty());
    controller.on_timeout(instant_at(2_000), &mut events);
    assert_eq!(events, [ControllerEvent::LoopOpen(device_id(5))]);
    for round in 1..4 {
        events.clear();
        controller.on_timeout(instant_at(2_000 + 2_000 * round), &mut events);
        let [ControllerEvent::Send(ask)] = &events[..] else {
            panic!("{events:?}");
        };
        assert_eq!(sent(ask)[..4], [0x7F, 5, 0x06, 0x42]);
    }
    let events = receive(&mut controller, &response(5, &[0x01, 0, 0, 0, 0, 0]), 9_000);
    assert_eq!(events, [ControllerEvent::LoopClosed(device_id(5))]);
    assert_eq!(controller.is_loop_open(device_id(5)), Some(false));
    assert_eq!(controller.deadline(), None);
}

/// RP-013 pp.43 and 74: after a device's WAIT only WAIT and RESUME go to it, until its RESUME;
/// a device that has sent neither is ready.
///
/// Spec: rp-013/p.74#1, rp-013/p.74#3, rp-013/p.74#6, rp-013/p.74#8, rp-013/p.43#4
#[test]
fn a_wait_stops_all_but_handshakes() {
    let mut controller = controller(&[5, 6]);
    let play = Sequence::play();
    assert!(controller.send(&play, to_device(5), instant_at(0)).is_ok());
    let events = receive(&mut controller, &response(5, &[0x7C]), 1);
    assert_eq!(events, [ControllerEvent::Waiting(device_id(5))]);
    let waiting = Err(ControllerError::Waiting(device_id(5)));
    assert_eq!(controller.send(&play, to_device(5), instant_at(2)), waiting);
    assert_eq!(
        controller.send(&play, Recipient::AllCall, instant_at(2)),
        waiting
    );
    assert!(controller.send(&play, to_device(6), instant_at(2)).is_ok());
    let mut resume = Sequence::new();
    resume.push(&Command::Resume).unwrap();
    assert!(
        controller
            .send(&resume, to_device(5), instant_at(2))
            .is_ok()
    );
    let events = receive(&mut controller, &response(5, &[0x7F]), 3);
    assert_eq!(events, [ControllerEvent::Resumed(device_id(5))]);
    assert!(controller.send(&play, to_device(5), instant_at(4)).is_ok());
}

/// RP-013 p.73: one de-segmentation for each device; WAIT and RESUME leave a string in progress,
/// another response ends it.
///
/// Spec: rp-013/p.73#3, rp-013/p.73#4
#[test]
fn each_device_has_its_own_segmented_response() {
    // SELECTED TIME CODE, then RECORD MODE: 9 bytes, cut at 4.
    let string: Vec<U7> = [0x4C, 0x01, 0x01]
        .iter()
        .cycle()
        .take(60)
        .map(|&b| U7::new(b).unwrap())
        .collect();
    let segments: Vec<Vec<u8>> = Segments::new(&string)
        .unwrap()
        .map(|segment| {
            let mut fields = Sequence::<InformationField>::new();
            fields
                .push(&InformationField::ResponseSegment(segment))
                .unwrap();
            let payload = fields.payload(device_id(5)).unwrap();
            payload.as_bytes()[3..].to_vec()
        })
        .collect();
    assert_eq!(segments.len(), 2);
    let mut controller = controller(&[5, 6]);
    let mut events = Vec::new();
    let count = |controller: &mut Controller, message: &Read, events: &mut Vec<_>| {
        controller
            .receive(message, instant_at(0), events)
            .map(|response| response.fields.count())
    };
    let first = |device| response(device, &segments[0]);
    let last = |device| response(device, &segments[1]);
    assert_eq!(count(&mut controller, &first(5), &mut events), None);
    assert_eq!(count(&mut controller, &first(6), &mut events), None);
    assert_eq!(
        count(&mut controller, &response(5, &[0x7C]), &mut events),
        None
    );
    assert_eq!(
        count(&mut controller, &response(5, &[0x7F]), &mut events),
        None
    );
    assert_eq!(count(&mut controller, &last(5), &mut events), Some(20));
    // Device 6 sends another response first.
    let other = response(6, &[0x4C, 0x01, 0x01]);
    assert_eq!(count(&mut controller, &other, &mut events), Some(1));
    assert_eq!(count(&mut controller, &last(6), &mut events), None);
}

/// RP-013 p.3: a response another controller asked for is taken too.
///
/// Spec: rp-013/p.3#4
#[test]
fn a_response_nobody_here_asked_for_is_taken() {
    let mut controller = controller(&[]);
    let message = response(9, &[0x4C, 0x01, 0x01]);
    let mut events = Vec::new();
    let got = controller
        .receive(&message, instant_at(0), &mut events)
        .unwrap();
    assert_eq!(got.from, device_id(9));
    assert_eq!(got.fields.count(), 1);
}

/// RP-013 pp.6, 3 and 54: a COMMAND ERROR is answered with COMMAND ERROR RESET, and errors stay
/// disabled in an open loop or with detection off.
///
/// Spec: rp-013/p.6#6, rp-013/p.3#5, rp-013/p.54#4
#[test]
fn errors_are_reset_and_enabled_in_a_closed_loop_only() {
    // COMMAND ERROR: enabled, level 7F, error 20 hex, no command.
    let error = response(5, &[0x43, 0x04, 0x00, 0x7F, 0x20, 0x00]);
    let mut on = controller(&[5]);
    let events = receive(&mut on, &error, 0);
    let [ControllerEvent::Send(reset)] = &events[..] else {
        panic!("{events:?} for {error:?}");
    };
    assert_eq!(sent(reset), [0x7F, 5, 0x06, 0x0C]);
    assert!(on.set_error_level(device_id(5), U7::MAX).is_ok());
    on.send(&read_command(), to_device(5), instant_at(0))
        .unwrap();
    on.on_timeout(instant_at(2_000), &mut Vec::new());
    assert_eq!(
        on.set_error_level(device_id(5), U7::MAX),
        Err(ControllerError::OpenLoop(device_id(5)))
    );
    assert!(on.set_error_level(device_id(5), U7::MIN).is_ok());

    let mut off = Controller::new(ControllerConfig {
        error_detection: false,
        ..ControllerConfig::default()
    });
    off.add(device_id(5)).unwrap();
    assert!(receive(&mut off, &error, 0).is_empty());
    assert_eq!(
        off.set_error_level(device_id(5), U7::MAX),
        Err(ControllerError::ErrorDetectionOff)
    );
}

/// RP-013 pp.31 and 39: a group number no device uses as its own, sent to all devices, and never
/// a system master.
///
/// Spec: rp-013/p.31#3, rp-013/p.39#6, rp-013/p.39#8
#[test]
fn a_group_is_no_device() {
    let mut controller = controller(&[5]);
    let group = GroupNumber::new(100).unwrap();
    assert_eq!(
        controller.assign_group(GroupNumber::new(5).unwrap(), &[device_id(5)]),
        Err(ControllerError::GroupNumber(device_id(5)))
    );
    let message = controller.assign_group(group, &[device_id(5)]).unwrap();
    // To all devices: `52 04 00 64 05`.
    assert_eq!(sent(&message), [0x7F, 0x7F, 0x06, 0x52, 0x03, 0x00, 100, 5]);
    assert_eq!(
        controller.add(device_id(100)),
        Err(ControllerError::GroupNumber(device_id(100)))
    );
    assert_eq!(
        controller.assign_system_master(SystemMaster::Device(device_id(100))),
        Err(ControllerError::GroupNumber(device_id(100)))
    );
    // A WAIT from a device of the group stops a command to the group.
    receive(&mut controller, &response(5, &[0x7C]), 0);
    assert_eq!(
        controller.send(&Sequence::play(), to_device(100), instant_at(1)),
        Err(ControllerError::Waiting(device_id(5)))
    );
}

/// RP-013 p.55: MMC RESET, then TIME STANDARD (25 frames is `20` hex).
///
/// Spec: rp-013/p.55#2
#[test]
fn a_time_standard_changes_after_a_reset() {
    let message = controller(&[])
        .set_time_standard(Rate::Fps25, Recipient::AllCall, instant_at(0))
        .unwrap();
    assert_eq!(
        sent(&message),
        [0x7F, 0x7F, 0x06, 0x0D, 0x40, 0x03, 0x45, 0x01, 0x20]
    );
}

/// RP-013 p.3: a device acts on its own ID, the all-call and its groups, and no other.
///
/// Spec: rp-013/p.3#1
#[test]
fn a_device_takes_what_is_addressed_to_it() {
    let mut device = CommandReceiver::new(device_id(5));
    let play = |to: u8| framed(to, 0x06, &[0x02]);
    let got = |device: &mut CommandReceiver, to| device.receive(&play(to)).collect::<Vec<_>>();
    assert_eq!(got(&mut device, 5), [Ok(Command::Play)]);
    assert_eq!(got(&mut device, 0x7F), [Ok(Command::Play)]);
    assert_eq!(got(&mut device, 100), []);
    // GROUP ASSIGN 100, device 5.
    let assign = framed(0x7F, 0x06, &[0x52, 0x03, 0x00, 100, 5]);
    assert_eq!(device.receive(&assign).count(), 0);
    assert_eq!(got(&mut device, 100), [Ok(Command::Play)]);
    // MMC RESET leaves every group.
    assert_eq!(device.receive(&framed(5, 0x06, &[0x0D])).count(), 1);
    assert_eq!(got(&mut device, 100), []);
}

#[test]
fn a_device_joins_segments_and_leaves_out_a_locate_to_nowhere() {
    let mut device = CommandReceiver::new(device_id(5));
    let string: Vec<U7> = [0x02; 60].map(|b: u8| U7::new(b).unwrap()).to_vec();
    let mut segments = Segments::new(&string).unwrap().map(|segment| {
        let mut commands = Sequence::<Command>::new();
        commands.push(&Command::CommandSegment(segment)).unwrap();
        parse(
            &[
                &[0xF0][..],
                commands.payload(to_device(5)).as_bytes(),
                &[0xF7],
            ]
            .concat(),
        )
    });
    assert_eq!(device.receive(&segments.next().unwrap()).count(), 0);
    assert_eq!(device.receive(&segments.next().unwrap()).count(), 60);
    // LOCATE to a blank time code, then a command in error.
    let blank = framed(5, 0x06, &[0x44, 0x06, 0x01, 0x00, 0x00, 0x40, 0x00, 0x00]);
    assert_eq!(device.receive(&blank).count(), 0);
    assert_eq!(device.blank_locates(), 1);
    let bad = framed(5, 0x06, &[0x4A, 0x01, 0x03]);
    let got: Vec<Result<Command, CommandError>> = device.receive(&bad).collect();
    assert!(matches!(got[..], [Err(_)]), "{got:?}");
    assert_eq!(device.discarded_segments().total(), 0);
}

#[test]
fn a_controller_keeps_no_more_than_it_was_built_for() {
    let mut controller = Controller::new(ControllerConfig {
        devices: 1,
        ..ControllerConfig::default()
    });
    controller.add(device_id(1)).unwrap();
    controller.add(device_id(1)).unwrap();
    assert_eq!(controller.add(device_id(2)), Err(ControllerError::Full));
}
