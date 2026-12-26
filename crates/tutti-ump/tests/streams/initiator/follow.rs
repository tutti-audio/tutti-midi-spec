//! A peer that goes on talking after a negotiated ending: what the discovery follows and what it
//! ignores.

use super::*;

// A reply after the connection ended changes nothing.
#[test]
fn a_reply_after_settling_is_ignored() {
    let t0 = Instant::from_micros(0);
    let (mut c, first) = begin(t0);
    let first = sent_discovery(first);
    c.elapsed(after_millis(t0, 1000));
    c.elapsed(after_millis(t0, 2000));
    c.elapsed(after_millis(t0, 3000));
    let mut peer = device();
    for r in answers(&mut peer, first) {
        assert_eq!(c.receives(decoded_message(r), after_millis(t0, 3100)), None);
    }
    assert_eq!(c.reader().info(), None);
    assert_eq!(c.reader().configuration(), None);
    assert_eq!(c.exit_status(), Some(ExitStatus::Unanswered));
}

// §7.1.6.1 step 3: the Protocol and JR Timestamps in use are what the last
// Stream Configuration Notification says, so one after a negotiated ending is
// followed (and answered `Changed`); one that repeats what is kept is not.
#[test]
fn a_notification_after_a_negotiated_ending_is_followed() {
    let t0 = Instant::from_micros(0);
    let (mut c, first) = begin(t0);
    let first = sent_discovery(first);
    let mut peer = midi1_device(None);
    let (end, _) = run(&mut c, &mut peer, first, t0);
    assert_eq!(end, Some(Event::Ended(ExitStatus::Finished)));
    assert_eq!(
        c.reader().configuration().unwrap().protocol,
        MaybeReserved::Value(Protocol::Midi1)
    );
    assert_eq!(
        c.receives(notification(Protocol::Midi2, true, false), t0),
        Some(Event::Changed)
    );
    let active = c.reader().configuration().unwrap();
    assert_eq!(active.protocol, MaybeReserved::Value(Protocol::Midi2));
    assert!(active.rx_jr && !active.tx_jr);
    assert_eq!(
        c.receives(notification(Protocol::Midi2, true, false), t0),
        None
    );
}

/// A connection that has ended with `n` blocks, 0 to n-1, all named, and
/// declares its blocks `is_static`.
fn ended_with_blocks(t0: Instant, n: u8, is_static: bool) -> Initiator {
    let mut c = in_blocks_declaring(t0, n, is_static);
    for i in 0..n {
        c.receives(block_info_message(i), t0);
    }
    for i in 0..n {
        c.receives(block_name_packet(i, Form::Complete, b"old"), t0);
    }
    assert_eq!(c.exit_status(), Some(ExitStatus::Finished));
    c
}

fn info_moved(n: u8, first_group: u8) -> Message {
    let Message::Stream(Stream::FunctionBlockInfo(mut info)) = block_info_message(n) else {
        unreachable!()
    };
    info.first_group = Group::new(first_group).unwrap().into();
    stream(Stream::FunctionBlockInfo(info))
}

// §6.1.1: an Endpoint that declares its blocks static changes none of
// the properties of its Function Blocks after initial discovery: a Function
// Block Info or Name after the ending is not read.
#[test]
fn static_function_blocks_ignore_a_later_info_and_name() {
    let t0 = Instant::from_micros(0);
    let mut c = ended_with_blocks(t0, 2, true);
    let before = learned(&c);
    assert_eq!(c.receives(info_moved(1, 9), after_millis(t0, 50)), None);
    assert_eq!(
        c.receives(
            block_name_packet(1, Form::Complete, b"new"),
            after_millis(t0, 50)
        ),
        None
    );
    assert_eq!(learned(&c), before);
}

// §7.1.8 and §7.1.9: an Endpoint that has not declared its blocks static sends
// a Notification when a property changes, and the connection follows it.
/// Spec: m2-104/6.1#2, m2-104/6.1#3, m2-104/6.1.1#4
#[test]
fn function_blocks_that_are_not_static_follow_a_later_info_and_name() {
    let t0 = Instant::from_micros(0);
    let mut c = ended_with_blocks(t0, 2, false);
    assert_eq!(
        c.receives(info_moved(1, 9), after_millis(t0, 50)),
        Some(Event::Changed)
    );
    let endpoint = learned(&c);
    let moved = endpoint.block(block_number(1)).unwrap();
    assert_eq!(moved.groups().first().get(), 9);
    // The Info carries no name: the one kept stays.
    assert_eq!(moved.name().as_str(), "old");
    // The same Info again changes nothing.
    assert_eq!(c.receives(info_moved(1, 9), after_millis(t0, 60)), None);
    assert_eq!(
        c.receives(
            block_name_packet(1, Form::Complete, b"new"),
            after_millis(t0, 70)
        ),
        Some(Event::Changed)
    );
    let endpoint = learned(&c);
    assert_eq!(
        endpoint.block(block_number(1)).unwrap().name().as_str(),
        "new"
    );
    assert_eq!(
        endpoint
            .block(block_number(0))
            .unwrap()
            .groups()
            .first()
            .get(),
        0
    );
}
