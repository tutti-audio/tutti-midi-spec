use alloc::vec::Vec;

use tutti_midi1::{MidiChannel, U7, channel_voice};

use super::*;

fn instant(micros: u64) -> Instant {
    Instant::from_micros(micros)
}

fn note(key: u8) -> Ump {
    let note = channel_voice::NoteNumber::new(key).unwrap();
    let message = channel_voice::Message::note_on(note, U7::MAX);
    Message::midi1(crate::Address::from(MidiChannel::MIN), message).into()
}

fn clock(tick: u64) -> Ump {
    packet(Jr::Clock(Timestamp::masked(tick)))
}

fn stamp(tick: u64) -> Ump {
    packet(Jr::Timestamp(Timestamp::masked(tick)))
}

fn enabled_configuration() -> stream::Configuration {
    let mut configuration = stream::Configuration::MIDI1;
    configuration.tx_jr = true;
    configuration
}

fn written(sender: &mut Sender, when: u64, message: Ump) -> Vec<Ump> {
    let mut out = Vec::new();
    sender
        .write(instant(when), message, |packet| {
            out.push(packet);
            true
        })
        .unwrap();
    out
}

/// M2-104 sections 7.1.6.2 and 7.2.2.2: asked to, the sender stamps every message, one stamp
/// for messages within the same tick of 32 microseconds, and sends in the order to be played.
///
/// Spec: m2-104/7.1.6.2#4, m2-104/7.2.2.2#1, m2-104/7.2.2.2#4
#[test]
fn every_tick_of_messages_has_one_stamp_before_it() {
    let mut sender = Sender::new(instant(0), ClockInterval::MAX);
    assert_eq!(written(&mut sender, 320, note(1)), [note(1)], "off");
    sender.set_configuration(enabled_configuration());
    assert_eq!(written(&mut sender, 320, note(1)), [stamp(10), note(1)]);
    assert_eq!(written(&mut sender, 351, note(2)), [note(2)]);
    assert_eq!(written(&mut sender, 352, note(3)), [stamp(11), note(3)]);
    assert_eq!(
        sender.write(instant(319), note(4), |_| true),
        Err(WriteError::Earlier)
    );
    // The same ticks again, one wrap later, are stamped again.
    let wrap = 32 * 0x1_0000;
    assert_eq!(
        written(&mut sender, 352 + wrap, note(5)),
        [stamp(11), note(5)]
    );
}

/// M2-104 section 7.2.2.1: a JR Clock at least every 250 ms.
///
/// Spec: m2-104/7.2.2.1#2
#[test]
fn a_clock_is_due_within_250_ms_of_the_last() {
    let mut sender = Sender::new(instant(64), ClockInterval::MAX);
    assert_eq!(sender.on_timeout(instant(64)), None);
    sender.set_configuration(enabled_configuration());
    assert_eq!(sender.on_timeout(instant(64)), Some(clock(2)));
    assert_eq!(sender.deadline(), Some(instant(250_064)));
    assert_eq!(sender.on_timeout(instant(250_063)), None);
    assert!(sender.on_timeout(instant(250_064)).is_some());
    assert_eq!(ClockInterval::new(250_001), None);
}

/// M2-104 sections 7.2.2.1 and 7.2.2.2: the sender's times are mapped onto the receiver's
/// clock by the JR Clocks, with a delay from their jitter, and the order of arrival is kept.
///
/// Spec: m2-104/7.2.2.1#4, m2-104/7.2.2.2#2, m2-104/7.2.2.2#3, m2-104/7.2.2.2#5,
/// m2-104/4.1.1#1
#[test]
fn a_message_plays_at_its_time_plus_the_measured_jitter() {
    let mut receiver = Receiver::new(Duration::from_millis(10));
    // Sender ticks 0 and 1000 (32 ms) arrive 5 ms and 7 ms later on the receiver's clock.
    receiver.push(clock(0), instant(5_000));
    receiver.push(clock(1_000), instant(39_000));
    assert_eq!(receiver.delay(), Duration::from_micros(2_000));
    receiver.push(stamp(2_000), instant(70_000));
    // 64 000 us of the sender, plus 5 000 of the shortest trip, plus 2 000.
    let played = receiver.push(note(1), instant(70_000));
    assert_eq!(played, Some((instant(71_000), note(1))));
    // A later packet with an earlier stamp does not overtake.
    receiver.push(stamp(1_000), instant(70_100));
    assert_eq!(
        receiver.push(note(2), instant(70_100)),
        Some((instant(71_000), note(2)))
    );

    let mut limited = Receiver::new(Duration::from_micros(500));
    limited.push(clock(0), instant(5_000));
    limited.push(clock(1_000), instant(39_000));
    limited.push(stamp(2_000), instant(69_000));
    assert_eq!(
        limited.push(note(1), instant(69_000)).unwrap().0,
        instant(69_500)
    );
}

/// M2-104 section 7.2.2.3: before a JR Clock arrives, messages play at once.
///
/// Spec: m2-104/7.2.2.3#1
#[test]
fn before_a_clock_a_message_plays_at_once() {
    let mut receiver = Receiver::new(Duration::from_millis(10));
    receiver.push(stamp(9_000), instant(10));
    assert_eq!(
        receiver.push(note(1), instant(20)),
        Some((instant(20), note(1)))
    );
}

/// The 16 bit clock wraps every 2.097152 s, also across a gap longer than that; the spacing
/// of the JR Clocks says nothing.
///
/// Spec: m2-104/7.2.2.1#6
#[test]
fn times_stay_right_across_wraps_and_uneven_clocks() {
    let mut receiver = Receiver::new(Duration::from_millis(10));
    receiver.push(clock(65_000), instant(65_000 * 32));
    // 5 s later, more than two wraps.
    let tick = 65_000 + 156_250;
    receiver.push(clock(tick), instant(tick * 32));
    assert_eq!(receiver.delay(), Duration::ZERO);
    receiver.push(stamp(tick + 10), instant(tick * 32));
    assert_eq!(
        receiver.push(note(1), instant(tick * 32)).unwrap().0,
        instant((tick + 10) * 32)
    );
}

/// M2-104 section 7.2.2.3: without JR support, a receiver plays at once and asks the sender to
/// stop.
///
/// Spec: m2-104/7.2.2.3#2
#[test]
fn a_receiver_without_jr_asks_for_it_to_stop_once() {
    let mut input = TimestampStripper::new(Protocol::Midi1);
    assert_eq!(input.push(clock(1)), (None, None));
    let (play, request) = input.push(stamp(2));
    assert_eq!(play, None);
    let mut off = stream::Configuration::MIDI1;
    off.tx_jr = false;
    assert_eq!(request, Some(Stream::ConfigurationRequest(off)));
    assert_eq!(input.push(stamp(3)), (None, None));
    assert_eq!(input.push(note(1)), (Some(note(1)), None));
    let done = Ump::from(Stream::ConfigurationNotification(off));
    assert_eq!(input.push(done), (Some(done), None));
    assert!(input.push(stamp(4)).1.is_some(), "turned on again");
}

/// M2-104 section 7.1.6.2: a sender that asked its peer to receive JR Timestamps sends none
/// until the peer's Stream Configuration Notification says it does.
///
/// Spec: m2-104/7.1.6.2#3
#[test]
fn no_stamp_is_sent_to_a_peer_before_its_notification() {
    let mut sender = Sender::new(instant(0), ClockInterval::MAX);
    assert_eq!(written(&mut sender, 320, note(1)), [note(1)], "asked");
    assert_eq!(sender.on_timeout(instant(320)), None);
    // A peer that sends them and does not take them.
    let mut reply = stream::Configuration::MIDI1;
    reply.tx_jr = true;
    sender.set_peer_configuration(reply);
    assert_eq!(written(&mut sender, 352, note(2)), [note(2)]);
    reply.rx_jr = true;
    reply.tx_jr = false;
    sender.set_peer_configuration(reply);
    assert_eq!(written(&mut sender, 384, note(3)), [stamp(12), note(3)]);
    assert!(sender.on_timeout(instant(384)).is_some());
}

/// M2-104 section 7.1.6.2: a receiver that asked its peer to send JR Timestamps does not
/// expect them until the reply: what comes without one plays as it arrives, also once JR
/// Clocks have arrived.
///
/// Spec: m2-104/7.1.6.2#5
#[test]
fn a_message_without_a_stamp_plays_as_it_arrives() {
    let mut receiver = Receiver::new(Duration::from_millis(10));
    // Trips of 5 and 10 ms: a stamp for the last tick would play at 74 ms.
    receiver.push(clock(0), instant(5_000));
    receiver.push(clock(1_000), instant(42_000));
    receiver.push(clock(2_000), instant(69_000));
    assert_eq!(
        receiver.push(note(1), instant(70_000)),
        Some((instant(70_000), note(1)))
    );
}
