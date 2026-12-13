use super::{RunPart, SysexRun, Then};

/// SMF 1.0 section 3.2: a divided message is an `F0` event and `F7` events, the
/// last ending in `F7`; a meta event between its packets touches nothing.
/// Spec: smf/sysex-events
#[test]
fn a_divided_message_closes_on_its_f7_packet() {
    let mut run = SysexRun::new();
    assert_eq!(run.feed(RunPart::Start, 0).then, Then::Continues);
    assert_eq!(run.feed(RunPart::Meta, 1).then, Then::Outside);
    assert_eq!(
        run.feed(RunPart::Escape { ends: false }, 2).then,
        Then::Continues
    );
    let closed = run.feed(RunPart::Escape { ends: true }, 3);
    assert_eq!(closed.then, Then::Closed(vec![0, 2, 3]));
    assert!(closed.interrupted.is_empty());
    assert!(run.finish().is_empty());
}

/// SMF 1.0 section 3.2: a channel message or another `F0` event between the
/// packets cuts the message short, and a track that ends inside one has it
/// open.
/// Spec: smf/sysex-events
#[test]
fn a_channel_message_or_an_f0_event_interrupts_the_open_message() {
    for interrupter in [RunPart::Channel, RunPart::Whole, RunPart::Raw] {
        let mut run = SysexRun::new();
        run.feed(RunPart::Start, 0);
        let fed = run.feed(interrupter, 1);
        assert_eq!((fed.interrupted, fed.then), (vec![0], Then::Outside));
        assert!(run.finish().is_empty());
    }
    let mut run = SysexRun::new();
    run.feed(RunPart::Start, 0);
    let fed = run.feed(RunPart::Start, 1);
    assert_eq!((fed.interrupted, fed.then), (vec![0], Then::Continues));
    assert_eq!(run.finish(), vec![1]);
}

/// SMF 1.0 section 3.2: an `F7` event with no message open is the escape of
/// arbitrary bytes.
/// Spec: smf/sysex-events
#[test]
fn an_f7_event_outside_a_message_is_a_bare_escape() {
    let mut run = SysexRun::new();
    assert_eq!(run.feed(RunPart::Escape { ends: true }, 0).then, Then::Bare);
    assert_eq!(
        run.feed(RunPart::Escape { ends: false }, 1).then,
        Then::Bare
    );
}
