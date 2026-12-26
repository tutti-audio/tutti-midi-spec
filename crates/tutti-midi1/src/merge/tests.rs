use alloc::vec::Vec;

use super::*;
use crate::channel_voice::NoteNumber;
use crate::control_change::ControllerNumber;
use crate::system::RealTime;
use crate::{MidiChannel, U7};

fn voice(channel: u8, message: channel_voice::Message) -> Message {
    Message::ChannelVoice(MidiChannel::new(channel).unwrap(), message)
}

fn note_on(channel: u8, key: u8) -> Message {
    let note = NoteNumber::new(key).unwrap();
    voice(channel, channel_voice::Message::note_on(note, U7::MAX))
}

fn note_off(channel: u8, key: u8) -> Message {
    let note = NoteNumber::new(key).unwrap();
    voice(channel, channel_voice::Message::note_off(note, U7::MIN))
}

fn mode_message(channel: u8, number: u8) -> Message {
    let controller = ControllerNumber::new(number).unwrap();
    voice(
        channel,
        channel_voice::Message::control_change(controller, U7::MIN),
    )
}

fn real_time(message: RealTime) -> Message {
    Message::System(system::Message::RealTime(message))
}

fn data_byte(byte: u8) -> Message {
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
        real_time(RealTime::Stop),
        real_time(RealTime::TimingClock),
        real_time(RealTime::Start),
        real_time(RealTime::TimingClock),
        real_time(RealTime::Continue),
    ];
    fill(&mut merger, Input::First, &[BEGIN, data_byte(1)]);
    assert_eq!(merger.pop(), Some(BEGIN));
    fill(&mut merger, Input::Second, &clocks[..3]);
    fill(&mut merger, Input::First, &clocks[3..]);
    let mut want = clocks.to_vec();
    want.push(data_byte(1));
    assert_eq!(drain(&mut merger), want);
}

/// The other input's messages do not break a System Exclusive message.
///
/// Spec: m1/merge/nothing-dropped
#[test]
fn an_exclusive_message_is_not_broken_and_nothing_is_lost() {
    let mut merger = Merger::<16>::new();
    fill(&mut merger, Input::First, &[BEGIN, data_byte(1)]);
    fill(&mut merger, Input::Second, &[note_on(1, 60)]);
    assert_eq!(drain(&mut merger), [BEGIN, data_byte(1)]);
    fill(&mut merger, Input::First, &[END, note_off(0, 1)]);
    assert_eq!(drain(&mut merger), [END, note_on(1, 60), note_off(0, 1)]);

    let mut small = Merger::<2>::new();
    fill(&mut small, Input::First, &[note_on(0, 1), note_on(0, 2)]);
    assert_eq!(
        small.push(Input::First, note_on(0, 3)),
        Err(Full(note_on(0, 3)))
    );
    // The other input and Real Time have their own room.
    fill(&mut small, Input::Second, &[note_on(0, 4)]);
    fill(
        &mut small,
        Input::Second,
        &[real_time(RealTime::TimingClock)],
    );
    assert_eq!(small.pop(), Some(real_time(RealTime::TimingClock)));
    assert_eq!(
        drain(&mut small),
        [note_on(0, 1), note_on(0, 2), note_on(0, 4)]
    );
    fill(&mut small, Input::First, &[note_on(0, 3)]);
    assert_eq!(drain(&mut small), [note_on(0, 3)]);
}

/// MIDI 1.0 p. A-4: an All Notes Off, or a mode message 124 to 127, is not passed on where it
/// would end notes the other source has on.
///
/// Spec: m1/merge/sequencer-checks-all-notes-off, m1/merge/sequencer-withholds-all-notes-off
#[test]
fn an_all_notes_off_does_not_end_the_other_inputs_notes() {
    for number in 123..=127 {
        let mut merger = Merger::<16>::new();
        fill(&mut merger, Input::Second, &[note_on(2, 60)]);
        fill(
            &mut merger,
            Input::First,
            &[mode_message(2, number), mode_message(3, number)],
        );
        assert_eq!(
            drain(&mut merger),
            [note_on(2, 60), mode_message(3, number)]
        );
        assert_eq!(merger.filtered(), 1);
        fill(&mut merger, Input::Second, &[note_off(2, 60)]);
        fill(&mut merger, Input::First, &[mode_message(2, number)]);
        assert_eq!(
            drain(&mut merger),
            [note_off(2, 60), mode_message(2, number)]
        );
    }
    // Its own input's notes are what it is for.
    let mut merger = Merger::<16>::new();
    fill(
        &mut merger,
        Input::First,
        &[note_on(0, 60), mode_message(0, 123)],
    );
    assert_eq!(drain(&mut merger), [note_on(0, 60), mode_message(0, 123)]);
}

/// MIDI 1.0 p. A-4: a merger can filter All Notes Off out.
///
/// Spec: m1/merge/filters-all-notes-off
#[test]
fn filtering_leaves_out_every_all_notes_off_and_nothing_else() {
    let mut merger = Merger::<16>::new();
    merger.set_all_notes_off(AllNotesOff::Filter);
    for number in 120..=127 {
        fill(&mut merger, Input::First, &[mode_message(0, number)]);
    }
    assert_eq!(
        drain(&mut merger),
        [
            mode_message(0, 120),
            mode_message(0, 121),
            mode_message(0, 122)
        ]
    );
    assert_eq!(merger.filtered(), 5);
    merger.set_all_notes_off(AllNotesOff::Pass);
    fill(&mut merger, Input::Second, &[note_on(0, 1)]);
    fill(&mut merger, Input::First, &[mode_message(0, 123)]);
    assert_eq!(drain(&mut merger), [note_on(0, 1), mode_message(0, 123)]);
}

/// MIDI 1.0 p. 33: a System Reset off a wire is not echoed. The notes its input had on are
/// ended in its place, after what came before it, save one the other input has on too.
///
/// Spec: m1/tx/system-reset-no-echo
#[test]
fn a_system_reset_is_not_sent_on_and_its_inputs_notes_are_ended() {
    let ended = |channel, key| {
        let note = NoteNumber::new(key).unwrap();
        voice(
            channel,
            channel_voice::Message::note_off_without_velocity(note),
        )
    };
    let mut merger = Merger::<16>::new();
    fill(&mut merger, Input::First, &[note_on(0, 60), note_on(9, 64)]);
    fill(&mut merger, Input::Second, &[note_on(9, 64)]);
    fill(
        &mut merger,
        Input::First,
        &[real_time(RealTime::Reset), note_on(0, 62)],
    );
    assert_eq!(
        drain(&mut merger),
        [
            note_on(0, 60),
            note_on(9, 64),
            ended(0, 60),
            note_on(9, 64),
            note_on(0, 62),
        ]
    );
    // What the reset ended is not ended again, and the note after it is on.
    fill(&mut merger, Input::First, &[real_time(RealTime::Reset)]);
    assert_eq!(drain(&mut merger), [ended(0, 62)]);
    // A reset in the middle of an exclusive message ends it with the notes.
    fill(&mut merger, Input::First, &[note_on(0, 65), BEGIN]);
    assert_eq!(drain(&mut merger), [note_on(0, 65), BEGIN]);
    fill(&mut merger, Input::Second, &[note_on(1, 1)]);
    fill(&mut merger, Input::First, &[real_time(RealTime::Reset)]);
    assert_eq!(drain(&mut merger), [ended(0, 65), note_on(1, 1)]);
}
