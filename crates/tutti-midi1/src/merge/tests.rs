use alloc::vec::Vec;

use super::*;
use crate::channel_voice::NoteNumber;
use crate::control_change::ControllerNumber;
use crate::system::RealTime;
use crate::{MidiChannel, U7};

fn voice(channel: u8, message: channel_voice::Message) -> Message {
    Message::ChannelVoice(MidiChannel::new(channel).unwrap(), message)
}

fn on(channel: u8, key: u8) -> Message {
    let note = NoteNumber::new(key).unwrap();
    voice(channel, channel_voice::Message::note_on(note, U7::MAX))
}

fn off(channel: u8, key: u8) -> Message {
    let note = NoteNumber::new(key).unwrap();
    voice(channel, channel_voice::Message::note_off(note, U7::MIN))
}

fn mode(channel: u8, number: u8) -> Message {
    let controller = ControllerNumber::new(number).unwrap();
    voice(
        channel,
        channel_voice::Message::control_change(controller, U7::MIN),
    )
}

fn real(message: RealTime) -> Message {
    Message::System(system::Message::RealTime(message))
}

fn data(byte: u8) -> Message {
    Message::SysEx(sysex::Byte::Data(U7::new(byte).unwrap()))
}

const BEGIN: Message = Message::SysEx(sysex::Byte::Start);
const END: Message = Message::SysEx(sysex::Byte::End);

fn drain<const N: usize>(merger: &mut Merger<N>) -> Vec<Message> {
    core::iter::from_fn(|| merger.pop()).collect()
}

fn fill<const N: usize>(merger: &mut Merger<N>, input: Input, messages: &[Message]) {
    for &message in messages {
        merger.push(input, message).unwrap();
    }
}

/// MIDI 1.0 p. 32: Real Time goes ahead of other messages and into them, and Timing Clock,
/// Start, Continue and Stop keep the order they came in.
///
/// Spec: m1/merge/real-time-priority, m1/merge/real-time-order
#[test]
fn real_time_goes_first_and_keeps_its_order() {
    let mut merger = Merger::<16>::new();
    let clocks = [
        real(RealTime::Stop),
        real(RealTime::TimingClock),
        real(RealTime::Start),
        real(RealTime::TimingClock),
        real(RealTime::Continue),
    ];
    fill(&mut merger, Input::First, &[BEGIN, data(1)]);
    assert_eq!(merger.pop(), Some(BEGIN));
    fill(&mut merger, Input::Second, &clocks[..3]);
    fill(&mut merger, Input::First, &clocks[3..]);
    let mut want = clocks.to_vec();
    want.push(data(1));
    assert_eq!(drain(&mut merger), want);
}

/// The other input's messages do not break a System Exclusive message.
///
/// Spec: m1/merge/nothing-dropped
#[test]
fn an_exclusive_message_is_not_broken_and_nothing_is_lost() {
    let mut merger = Merger::<16>::new();
    fill(&mut merger, Input::First, &[BEGIN, data(1)]);
    fill(&mut merger, Input::Second, &[on(1, 60)]);
    assert_eq!(drain(&mut merger), [BEGIN, data(1)]);
    fill(&mut merger, Input::First, &[END, off(0, 1)]);
    assert_eq!(drain(&mut merger), [END, on(1, 60), off(0, 1)]);

    let mut small = Merger::<2>::new();
    fill(&mut small, Input::First, &[on(0, 1), on(0, 2)]);
    assert_eq!(small.push(Input::First, on(0, 3)), Err(Full(on(0, 3))));
    // The other input and Real Time have their own room.
    fill(&mut small, Input::Second, &[on(0, 4)]);
    fill(&mut small, Input::Second, &[real(RealTime::TimingClock)]);
    assert_eq!(small.pop(), Some(real(RealTime::TimingClock)));
    assert_eq!(drain(&mut small), [on(0, 1), on(0, 2), on(0, 4)]);
    fill(&mut small, Input::First, &[on(0, 3)]);
    assert_eq!(drain(&mut small), [on(0, 3)]);
}

/// MIDI 1.0 p. A-4: an All Notes Off, or a mode message 124 to 127, is not passed on where it
/// would end notes the other source has on.
///
/// Spec: m1/merge/sequencer-checks-all-notes-off, m1/merge/sequencer-withholds-all-notes-off
#[test]
fn an_all_notes_off_does_not_end_the_other_inputs_notes() {
    for number in 123..=127 {
        let mut merger = Merger::<16>::new();
        fill(&mut merger, Input::Second, &[on(2, 60)]);
        fill(
            &mut merger,
            Input::First,
            &[mode(2, number), mode(3, number)],
        );
        assert_eq!(drain(&mut merger), [on(2, 60), mode(3, number)]);
        assert_eq!(merger.filtered(), 1);
        fill(&mut merger, Input::Second, &[off(2, 60)]);
        fill(&mut merger, Input::First, &[mode(2, number)]);
        assert_eq!(drain(&mut merger), [off(2, 60), mode(2, number)]);
    }
    // Its own input's notes are what it is for.
    let mut merger = Merger::<16>::new();
    fill(&mut merger, Input::First, &[on(0, 60), mode(0, 123)]);
    assert_eq!(drain(&mut merger), [on(0, 60), mode(0, 123)]);
}

/// MIDI 1.0 p. A-4: a merger can filter All Notes Off out.
///
/// Spec: m1/merge/filters-all-notes-off
#[test]
fn filtering_leaves_out_every_all_notes_off_and_nothing_else() {
    let mut merger = Merger::<16>::new();
    merger.set_all_notes_off(AllNotesOff::Filter);
    for number in 120..=127 {
        fill(&mut merger, Input::First, &[mode(0, number)]);
    }
    assert_eq!(
        drain(&mut merger),
        [mode(0, 120), mode(0, 121), mode(0, 122)]
    );
    assert_eq!(merger.filtered(), 5);
    merger.set_all_notes_off(AllNotesOff::Pass);
    fill(&mut merger, Input::Second, &[on(0, 1)]);
    fill(&mut merger, Input::First, &[mode(0, 123)]);
    assert_eq!(drain(&mut merger), [on(0, 1), mode(0, 123)]);
}
