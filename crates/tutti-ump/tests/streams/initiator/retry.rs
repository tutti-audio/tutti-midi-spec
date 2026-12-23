//! A peer that does not answer: the step is sent again, then the peer is read as MIDI 1.0.

use super::*;

// No reply at all: sent again at each step timeout, three attempts in all, then the peer has
// not answered. Nothing is made up for it: the initiator heard nothing. Time is passed as
// values.
#[test]
fn a_silent_peer_ends_unanswered_after_the_retries() {
    let t0 = Instant::from_micros(0);
    let (mut c, first) = begin(t0);
    let first = sent_discovery(first);
    assert_eq!(c.elapsed(after_millis(t0, 999)), None);
    assert_eq!(c.elapsed(after_millis(t0, 1000)), Some(Event::Send(first)));
    assert_eq!(c.deadline(), Some(after_millis(t0, 2000)));
    assert_eq!(c.elapsed(after_millis(t0, 1500)), None);
    assert_eq!(c.elapsed(after_millis(t0, 2000)), Some(Event::Send(first)));
    assert_eq!(c.elapsed(after_millis(t0, 2999)), None);
    assert_eq!(
        c.elapsed(after_millis(t0, 3000)),
        Some(Event::Ended(ExitStatus::Unanswered))
    );
    assert_eq!(c.exit_status(), Some(ExitStatus::Unanswered));
    assert_eq!(c.reader().info(), None);
    assert_eq!(c.reader().configuration(), None);
    assert_eq!(c.elapsed(after_millis(t0, 9000)), None);
}

// A reply to a retry is as good as to the first send.
#[test]
fn a_retry_that_is_answered_goes_on() {
    let t0 = Instant::from_micros(0);
    let (mut c, first) = begin(t0);
    let first = sent_discovery(first);
    let Some(Event::Send(again)) = c.elapsed(after_millis(t0, 1000)) else {
        panic!()
    };
    assert_eq!(again, first);
    let mut peer = device();
    let (end, _) = run(&mut c, &mut peer, again, after_millis(t0, 1100));
    assert_eq!(end, Some(Event::Ended(ExitStatus::Finished)));
}

// A peer that told us something but never its Stream Configuration has not answered the
// step: the initiator ends unanswered, and reports what the peer did say and no
// configuration.
#[test]
fn a_peer_that_never_notifies_its_configuration_ends_unanswered() {
    let t0 = Instant::from_micros(0);
    let (mut c, _) = begin(t0);
    let mut peer = device();
    let replies = ask(&mut peer, discovery_asking(true, false));
    for r in replies {
        assert_eq!(c.receives(decoded_message(r), t0), None);
    }
    c.elapsed(after_millis(t0, 1000));
    c.elapsed(after_millis(t0, 2000));
    assert_eq!(
        c.elapsed(after_millis(t0, 3000)),
        Some(Event::Ended(ExitStatus::Unanswered))
    );
    assert_eq!(c.reader().configuration(), None);
    assert_eq!(
        c.reader().name().unwrap().as_str(),
        "A long endpoint name of 40 characters!"
    );
}

// A Request nobody answers ends unanswered, though the peer's capabilities say MIDI 2.0: they
// stay as the peer declared them.
#[test]
fn an_unanswered_request_ends_unanswered() {
    let t0 = Instant::from_micros(0);
    let mut c = requested(t0);
    assert_eq!(
        c.elapsed(after_millis(t0, 1000)),
        Some(Event::Send(Ump::masked([0xF005_0203, 0, 0, 0])))
    );
    c.elapsed(after_millis(t0, 2000));
    assert_eq!(
        c.elapsed(after_millis(t0, 3000)),
        Some(Event::Ended(ExitStatus::Unanswered))
    );
    let info = c.reader().info().unwrap();
    assert_eq!(info.protocols, Some(discovery::Protocols::Both));
    assert_eq!(
        c.reader().configuration().unwrap().protocol,
        MaybeReserved::Value(Protocol::Midi1)
    );
}

// M2-104 §7.1.2: an Endpoint Info that declares neither Protocol leaves nothing to request.
// The initiator ends with that case named, and reports the Info as received.
#[test]
fn an_endpoint_info_with_no_protocol_ends_with_no_protocol() {
    let t0 = Instant::from_micros(0);
    let (mut c, _) = begin(t0);
    let info = stream(Stream::EndpointInfo(stream::EndpointInfo {
        version: UmpVersion::V1_1,
        static_function_blocks: false,
        number_of_function_blocks: function_block::Count::new(0).unwrap().into(),
        protocols: None,
        rx_jr: false,
        tx_jr: false,
    }));
    assert_eq!(c.receives(info, t0), None);
    assert_eq!(
        c.receives(notification(Protocol::Midi1, false, false), t0),
        Some(Event::Ended(ExitStatus::NoProtocol))
    );
    assert_eq!(c.reader().info().unwrap().protocols, None);
    assert_eq!(c.deadline(), None);
}

// M2-104 gives no timeout, number of sends or grace: the caller's `Timing` is what the
// machine waits by, not a figure of its own.
#[test]
fn the_waits_are_the_callers_figures() {
    let timing = Timing::new(
        Duration::from_secs(2),
        NonZeroU8::new(2).unwrap(),
        Duration::from_millis(7),
    );
    let mut out = Vec::new();
    let mut c = Initiator::new(wanted(), timing, Instant::from_micros(0), &mut out);
    assert_eq!(c.deadline(), Some(Instant::from_micros(2_000_000)));
    assert_eq!(c.elapsed(Instant::from_micros(1_999_000)), None);
    assert!(matches!(
        c.elapsed(Instant::from_micros(2_000_000)),
        Some(Event::Send(_))
    ));
    assert_eq!(
        c.elapsed(Instant::from_micros(4_000_000)),
        Some(Event::Ended(ExitStatus::Unanswered))
    );
}
