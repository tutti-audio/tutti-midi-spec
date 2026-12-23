//! Function Block discovery: what a peer sends of its blocks, read and repaired, and what ends the step.

use super::*;

// Function Blocks that do not all arrive: the protocol is chosen, so the discovery ends
// with the blocks it has after the retries, not as unanswered, and reports the block that
// never came as absent: it invents none.
#[test]
fn missing_function_blocks_end_the_connection_with_what_came() {
    let t0 = Instant::from_micros(0);
    let mut c = initiator_reading_blocks(t0, 2);
    assert_eq!(
        c.receives(block_info_message(0), after_millis(t0, 20)),
        None
    );
    // The Info of block 1 is missing: no grace, the step retries.
    assert_eq!(c.deadline(), Some(after_millis(t0, 1000)));
    assert_eq!(
        c.elapsed(after_millis(t0, 1000)),
        Some(Event::Send(Ump::masked([0xF010_FF03, 0, 0, 0])))
    );
    c.elapsed(after_millis(t0, 2000));
    assert_eq!(
        c.elapsed(after_millis(t0, 3000)),
        Some(Event::Ended(ExitStatus::Finished))
    );
    let heard = c.reader();
    assert_eq!(
        heard.configuration().unwrap().protocol,
        MaybeReserved::Value(Protocol::Midi1)
    );
    assert!(heard.block_info(block_number(0)).is_some());
    assert!(heard.block_info(block_number(1)).is_none());
    assert_eq!(
        heard.endpoint().unwrap_err(),
        discovery::NotComplete::MissingBlock(block_number(1))
    );
}

// A peer that sends no Name for a block with no name gets the grace after the last
// Info, and the connection then ends with what it has.
#[test]
fn a_peer_that_sends_no_name_ends_after_the_grace() {
    let t0 = Instant::from_micros(0);
    let mut c = initiator_reading_blocks(t0, 1);
    assert_eq!(
        c.receives(block_info_message(0), after_millis(t0, 20)),
        None
    );
    assert_eq!(c.deadline(), Some(after_millis(t0, 120)));
    assert_eq!(c.elapsed(after_millis(t0, 119)), None);
    assert_eq!(
        c.elapsed(after_millis(t0, 120)),
        Some(Event::Ended(ExitStatus::Finished))
    );
    assert!(c.reader().block_info(block_number(0)).is_some());
    assert_eq!(c.reader().block_name(block_number(0)), None);
    assert_eq!(c.deadline(), None);
}

// A Name that follows its block's Info within the grace is kept, and when every
// block has both the connection ends without waiting.
#[test]
fn a_name_within_the_grace_is_kept() {
    let t0 = Instant::from_micros(0);
    let mut c = initiator_reading_blocks(t0, 2);
    c.receives(block_info_message(0), t0);
    c.receives(block_info_message(1), after_millis(t0, 5));
    assert_eq!(c.deadline(), Some(after_millis(t0, 105)));
    assert_eq!(
        c.receives(
            block_name_packet(0, Form::Complete, b"zero"),
            after_millis(t0, 10)
        ),
        None
    );
    let a = c.receives(
        block_name_packet(1, Form::Complete, b"one"),
        after_millis(t0, 20),
    );
    assert_eq!(a, Some(Event::Ended(ExitStatus::Finished)));
    let name = |n| {
        learned(&c)
            .block(block_number(n))
            .unwrap()
            .name()
            .as_str()
            .to_owned()
    };
    assert_eq!(name(0), "zero");
    assert_eq!(name(1), "one");
}

// §7.1.7: the numbers are `0..NFB`, NFB being what Endpoint Info declared. An
// Info for another number is not a block of this Endpoint, before or after the
// ending, and does not raise the count the connection waits for.
#[test]
fn a_block_outside_the_declared_count_is_not_read() {
    let t0 = Instant::from_micros(0);
    let mut c = in_blocks_declaring(t0, 2, false);
    c.receives(block_info_message(5), t0);
    assert_eq!(c.dropped(), Losses::lost(1));
    c.receives(block_info_message(0), t0);
    c.receives(block_info_message(1), t0);
    c.receives(block_name_packet(0, Form::Complete, b"a"), t0);
    assert_eq!(
        c.receives(block_name_packet(1, Form::Complete, b"b"), t0),
        Some(Event::Ended(ExitStatus::Finished))
    );
    assert_eq!(
        c.receives(block_info_message(6), after_millis(t0, 10)),
        None
    );
    assert_eq!(c.dropped(), Losses::lost(2));
    assert_eq!(learned(&c).blocks().len(), 2);
    assert_eq!(c.reader().block_info(block_number(5)), None);
}

// §7.1.7: Function Block numbers are 0 to 31, so an Endpoint Info that declares
// more is refused, not clamped: the Endpoint is never heard, and the step ends
// as a silent peer's does.
#[test]
fn a_declared_count_above_32_is_refused() {
    let t0 = Instant::from_micros(0);
    let (mut c, _) = begin(t0);
    // A count of 33 or more is reserved, so no sender builds one: it is read
    // from the packet, as a peer's is.
    let info = |count: u8| {
        Ump::masked([0xF001_0101, u32::from(count) << 24 | 0x300, 0, 0])
            .decode()
            .unwrap()
    };
    assert_eq!(c.receives(info(33), t0), None);
    assert_eq!(
        c.receives(notification(Protocol::Midi2, false, false), t0),
        None
    );
    assert_eq!(c.dropped(), Losses::lost(1));
    c.elapsed(after_millis(t0, 1000));
    c.elapsed(after_millis(t0, 2000));
    assert_eq!(
        c.elapsed(after_millis(t0, 3000)),
        Some(Event::Ended(ExitStatus::Unanswered))
    );
    // 32 is the most there are, and is heard: with the Notification it is asked for MIDI 2.0.
    let (mut c, _) = begin(t0);
    assert_eq!(c.receives(info(32), t0), None);
    assert_eq!(
        c.receives(notification(Protocol::Midi1, false, false), t0),
        Some(Event::Send(Ump::masked([0xF005_0200, 0, 0, 0])))
    );
    assert_eq!(c.dropped(), Losses::ZERO);
}

// §7.1.4: a name arrives as a Start, Continues and an End. A packet with no Start before it
// is no name, and what the discovery refuses it counts, once.
#[test]
fn a_name_packet_that_lost_its_start_is_counted() {
    let t0 = Instant::from_micros(0);
    let (mut c, _) = begin(t0);
    c.receives(name_packet(Form::End, b"orphan"), t0);
    assert_eq!(c.dropped(), Losses::lost(1));
    c.receives(name_packet(Form::Continue, b"orphan"), t0);
    assert_eq!(c.dropped(), Losses::lost(2));
}

// Function Block Name packets of two blocks may interleave (M2-104 7.1, 7.1.9):
// each name assembles from its own block's packets only.
#[test]
fn block_names_of_two_blocks_do_not_mix() {
    let t0 = Instant::from_micros(0);
    let mut c = initiator_reading_blocks(t0, 2);
    c.receives(block_info_message(0), t0);
    c.receives(block_info_message(1), t0);
    c.receives(block_name_packet(0, Form::Start, b"0123456789abc"), t0);
    c.receives(block_name_packet(1, Form::Start, b"ABCDEFGHIJKLM"), t0);
    c.receives(block_name_packet(0, Form::End, b"def"), t0);
    // Both names are in, with both Infos: discovery ends at once, before the grace.
    assert_eq!(
        c.receives(block_name_packet(1, Form::End, b"end"), t0),
        Some(Event::Ended(ExitStatus::Finished))
    );
    let endpoint = learned(&c);
    let name = |n| {
        endpoint
            .block(block_number(n))
            .unwrap()
            .name()
            .as_str()
            .to_owned()
    };
    assert_eq!(name(0), "0123456789abcdef");
    assert_eq!(name(1), "ABCDEFGHIJKLMend");
}

// A block the peer declares inactive on a static Endpoint, a hint its direction rules out and
// a MIDI 1.0 port over several Groups are reported as received: the initiator repairs none.
#[test]
fn a_malformed_declaration_is_reported_as_received() {
    let t0 = Instant::from_micros(0);
    let Message::Stream(Stream::FunctionBlockInfo(mut sent)) = block_info_message(0) else {
        unreachable!()
    };
    sent.active = false;
    sent.direction = MaybeReserved::Value(function_block::Direction::Output);
    sent.user_interface_hint = function_block::UserInterfaceHint::Receiver;
    sent.midi1 = Some(MaybeReserved::Value(
        function_block::Midi1Bandwidth::Unrestricted,
    ));
    sent.groups_spanned = function_block::GroupsSpanned::new(2).unwrap().into();
    let mut c = in_blocks_declaring(t0, 1, true);
    c.receives(stream(Stream::FunctionBlockInfo(sent)), t0);
    assert_eq!(
        c.receives(block_name_packet(0, Form::Complete, b""), t0),
        Some(Event::Ended(ExitStatus::Finished))
    );
    assert_eq!(c.reader().block_info(block_number(0)), Some(&sent));
    assert!(c.reader().info().unwrap().static_function_blocks);
}
