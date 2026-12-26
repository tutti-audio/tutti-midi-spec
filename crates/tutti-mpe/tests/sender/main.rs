//! The `sender::Sender` over MPE 1.1 zones, against M1-100 sections 2 and Appendix A, with
//! figures written here from the spec. Channels are indices: Ch1 is 0.

mod idle_longest;

use tutti_midi1::channel_voice::{Message as Midi1, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::{PitchBendSensitivity, Rpn};
use tutti_midi1::system::{self, RealTime};
use tutti_midi1::{MidiChannel, U7};
use tutti_mpe::sender::{MemberChoice, MemberMode, ModeError, Sender};
use tutti_mpe::zone::{Configuration, Kind, MemberCount};
use tutti_mpe::{Zone, Zones};
use tutti_ump::midi2::{
    Attribute, BendValue, ChannelVoice, ControlValue, PerNoteManagement, Pitch,
    RegisteredPerNoteController, Velocity,
};
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::translation::Translation;
use tutti_ump::{Address, Group, Message, Ump};

const CENTER: u32 = 0x8000_0000;

/// A sender configured with one zone: the Manager Ch1 and `members` Members from Ch2.
fn sender(members: u8) -> Sender {
    let mut sender = Sender::<Zones>::new();
    configure(&mut sender, Group::MIN, one_zone(lower(members, 48)));
    sender
}

/// A sender configured with one zone whose Members have `range` semitones.
fn sender_with_range(members: u8, range: u8) -> Sender {
    let mut sender = Sender::<Zones>::new();
    configure(&mut sender, Group::MIN, one_zone(lower(members, range)));
    sender
}

/// One with its first note played and ended, so the range is sent.
fn started(members: u8) -> Sender {
    let mut sender = sender(members);
    feed(&mut sender, 0, note_on(0));
    feed(&mut sender, 0, note_off(0));
    sender
}

fn feed_message<C: MemberChoice>(
    sender: &mut Sender<Zones, C>,
    message: Message,
) -> Vec<(u8, ChannelVoice)> {
    let mut out = Vec::new();
    sender.feed(message.into(), |ump| match ump.decode() {
        Ok(Message::Midi2ChannelVoice(address, voice)) => out.push((address.channel.get(), voice)),
        other => panic!("not MIDI 2.0 voice: {other:?}"),
    });
    out
}

fn feed<C: MemberChoice>(
    sender: &mut Sender<Zones, C>,
    channel: u8,
    voice: ChannelVoice,
) -> Vec<(u8, ChannelVoice)> {
    feed_message(
        sender,
        Message::Midi2ChannelVoice(Address::from(MidiChannel::new(channel).unwrap()), voice),
    )
}

/// The Note Ons and Note Offs of `sent`.
fn notes(sent: &[(u8, ChannelVoice)]) -> Vec<(u8, ChannelVoice)> {
    let is_note = |v: &ChannelVoice| {
        matches!(
            v,
            ChannelVoice::NoteOn { .. } | ChannelVoice::NoteOff { .. }
        )
    };
    sent.iter().copied().filter(|(_, v)| is_note(v)).collect()
}

fn note_on(key: u8) -> ChannelVoice {
    ChannelVoice::NoteOn {
        note: NoteNumber::new(key).unwrap(),
        velocity: Velocity::CENTER,
        attribute: Attribute::NoAttributeData,
    }
}

fn note_off(key: u8) -> ChannelVoice {
    ChannelVoice::note_off(NoteNumber::new(key).unwrap(), Velocity::DEFAULT_RELEASE)
}

fn bend(value: u32) -> ChannelVoice {
    ChannelVoice::PitchBend(BendValue::new(value))
}

fn note_bend(key: u8, value: u32) -> ChannelVoice {
    ChannelVoice::PerNotePitchBend {
        note: NoteNumber::new(key).unwrap(),
        value: BendValue::new(value),
    }
}

fn pressure(value: u32) -> ChannelVoice {
    ChannelVoice::ChannelPressure(ControlValue::new(value))
}

fn note_pressure(key: u8, value: u32) -> ChannelVoice {
    ChannelVoice::PolyPressure {
        note: NoteNumber::new(key).unwrap(),
        value: ControlValue::new(value),
    }
}

fn control_change(controller: u8, value: u32) -> ChannelVoice {
    ChannelVoice::ControlChange {
        controller: ControllerNumber::new(controller).unwrap(),
        value: ControlValue::new(value),
    }
}

fn slide(value: u32) -> ChannelVoice {
    control_change(74, value)
}

fn note_slide(key: u8, value: u32) -> ChannelVoice {
    ChannelVoice::AssignablePerNoteController {
        note: NoteNumber::new(key).unwrap(),
        controller: 74,
        value: ControlValue::new(value),
    }
}

/// Pitch Bend Sensitivity (RPN 0/0), whole semitones in the top 7 bits.
fn bend_range(semitones: u32) -> ChannelVoice {
    registered(
        Rpn::PITCH_BEND_SENSITIVITY,
        ControlValue::new(semitones << 25),
    )
}

/// RPN 0/7 gives the range of Per-Note Pitch Bend as a 7.25 fixed-point number.
fn note_bend_range(semitones: u32) -> ChannelVoice {
    registered(
        Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND,
        ControlValue::new(semitones << 25),
    )
}

/// The bend `semitones` up is over a range of `range`: the centre plus that part
/// The Sender Example of section C.4: +7 semitones at a sensitivity of 48 on a Member.
/// The example's word, 9387, is section C.3's `round(7 * 8192 / 48) + 8192`, which C.3 says a
/// sender "could" compute. This sender computes in MIDI 2.0 (`0x92AAAAAB`, the figure of M2-120
/// section C.2), and a Translator makes MIDI 1.0 of that by the bit shift of M2-115 section 3.4,
/// which gives 9386: one step, 0.006 semitones, below the example.
///
/// Spec: m1-100/c.4
#[test]
fn the_section_c_4_bend_is_the_midi_2_word_and_translates_to_one_step_below_the_example() {
    let mut sender = sender(15);
    let note = ChannelVoice::NoteOn {
        note: NoteNumber::new(60).unwrap(),
        velocity: Velocity::CENTER,
        attribute: Attribute::Pitch7_9(Pitch::from_q7_9(67 << 9)),
    };
    let message = Message::Midi2ChannelVoice(Address::from(MidiChannel::MIN), note);
    let mut bends = Vec::new();
    sender.feed(message.into(), |ump| {
        if let Ok(sent @ Message::Midi2ChannelVoice(_, ChannelVoice::PitchBend(value))) =
            ump.decode()
        {
            let midi1: Vec<Vec<u8>> = sent
                .to_midi1(Translation::Default)
                .unwrap()
                .map(|bytes| bytes.as_slice().to_vec())
                .collect();
            bends.push((value.get(), midi1));
        }
    });
    let lsb = (9386 & 0x7F) as u8;
    let msb = (9386 >> 7) as u8;
    assert_eq!(bends, [(0x92AA_AAAB, vec![vec![0xE1, lsb, msb]])]);
}

/// of the half range above it (M2-104 section 7.4.11).
fn bend_of(semitones: f64, range: f64) -> f64 {
    f64::from(CENTER) + semitones / range * f64::from(0x7FFF_FFFF)
}

fn assert_bend(sent: &[(u8, ChannelVoice)], channel: u8, want: f64) {
    let [(at, ChannelVoice::PitchBend(value))] = sent else {
        panic!("one Pitch Bend: {sent:?}");
    };
    assert_eq!(*at, channel);
    // One step of the receiver's 14-bit bend is 2^18 of these.
    let off = (f64::from(value.get()) - want).abs();
    assert!(off < 4.0, "{:#x} is {off} from {want}", value.get());
}

fn member_count(members: u8) -> MemberCount {
    MemberCount::new(members).unwrap()
}

fn zone(kind: Kind, members: u8, range: u8) -> Zone {
    Zone::from(Configuration::new(kind, member_count(members)))
        .with_member_channel_pitch_bend_sensitivity(PitchBendSensitivity::from_semitones(
            U7::new(range).unwrap(),
        ))
}

/// An MPE 1.1 lower zone of `members` Members (the Manager is Ch1) whose Members
/// have `range` semitones.
fn lower(members: u8, range: u8) -> Zone {
    zone(Kind::Lower, members, range)
}

/// The upper zone (the Manager is Ch16).
fn upper(members: u8, range: u8) -> Zone {
    zone(Kind::Upper, members, range)
}

fn one_zone(zone: Zone) -> Option<Zones> {
    Some(Zones::from_zone(zone))
}

fn two_zones(first: Zone, second: Zone) -> Option<Zones> {
    Some(Zones::from_zone(first).with(second).unwrap())
}

/// What `sender` sends at once when its `group` is configured with `zones`.
fn configure<C: MemberChoice>(
    sender: &mut Sender<Zones, C>,
    group: Group,
    zones: Option<Zones>,
) -> Vec<Ump> {
    let mut out = Vec::new();
    sender.configure(group, zones, |ump| out.push(ump));
    out
}

/// The MPE Configuration Message of M1-100 section 2.2.1 as a UMP: Registered
/// Controller 0/6 (M2-104 section 7.4.7) on `channel`, the count in the top
/// 7 bits of the data.
fn mcm(group: u32, channel: u32, members: u32) -> Ump {
    Ump::masked([
        0x4020_0006 | (group << 24) | (channel << 16),
        members << 25,
        0,
        0,
    ])
}

/// An MPE Configuration Message of `members` Member Channels, as fed back.
fn mcm_voice(members: u32) -> ChannelVoice {
    registered(
        Rpn::MPE_CONFIGURATION_MESSAGE,
        ControlValue::new(members << 25),
    )
}

fn registered(controller: Rpn, value: ControlValue) -> ChannelVoice {
    ChannelVoice::RegisteredController { controller, value }
}

/// **The initial values go before the Note On** (M1-100 section 2.4, page 16): bend, third
/// dimension and pressure, on the note's Member, after the range.
///
/// Spec: m1-100/tx/initial-values, rp-053/table-1, m1-100/a.4.3
#[test]
fn initial_values_are_sent_before_the_note_on() {
    let mut zoned = sender(1);
    assert_eq!(
        feed(&mut zoned, 0, note_on(60)),
        [
            (1, bend_range(48)),
            (1, bend(CENTER)),
            (1, slide(CENTER)),
            (1, pressure(0)),
            (1, note_on(60)),
        ]
    );
}

/// **A new note has a Member of its own while one is unoccupied, and then shares one**
/// (M1-100 section 2.2.4.1, page 13).
///
/// Spec: m1-100/tx/own-channel
#[test]
fn a_new_note_has_its_own_member_until_none_is_unoccupied() {
    let mut zoned = started(3);
    let members: Vec<u8> = [60, 62, 64, 65]
        .map(|key| notes(&feed(&mut zoned, 0, note_on(key)))[0].0)
        .to_vec();
    let mut own = members[..3].to_vec();
    own.sort_unstable();
    assert_eq!(own, [1, 2, 3]);
    assert!((1..=3).contains(&members[3]), "{members:?}");
}

/// **An MPE 1.1 Manager Channel is sent no All Sound Off** (M1-100 Appendix E, page 27), so
/// the Manager's goes to every Member Channel, and the zone's notes are ended.
///
/// Spec: m1-100/tx/mode-messages
#[test]
fn the_managers_all_sound_off_goes_to_every_member() {
    let mut zoned = started(2);
    feed(&mut zoned, 0, note_on(60));
    let off = control_change(120, 0);
    assert_eq!(feed(&mut zoned, 0, off), [(1, off), (2, off)]);
    assert!(feed(&mut zoned, 0, note_off(60)).is_empty(), "it is ended");
}

/// **The Manager Channel is sent Omni Off and no Omni On, Mono Mode On or Poly Mode On**
/// (M1-100 Appendix E, page 27), and the sender says what it did not send.
///
/// Spec: m1-100/tx/mode-messages, m1-100/e#omni-on-tx
#[test]
fn the_manager_is_sent_omni_off_and_no_other_mode_select() {
    let mut zoned = started(2);
    let omni_off = control_change(124, 0);
    assert_eq!(feed(&mut zoned, 0, omni_off), [(0, omni_off)]);
    for controller in 125..=127 {
        let message = Message::Midi2ChannelVoice(
            Address::from(MidiChannel::MIN),
            control_change(controller, 0),
        );
        assert!(!zoned.feed(message.into(), |sent| panic!("{sent:?}")));
    }
}

/// **A zone's messages, such as the Damper Pedal, are sent on the Manager Channel only**
/// (M1-100 section 2.3.1, page 15).
///
/// Spec: m1-100/tx/zone-messages-on-manager
#[test]
fn a_zone_message_is_sent_on_the_manager_only() {
    let mut zoned = started(2);
    let pedal = control_change(64, 0xFFFF_FFFF);
    assert_eq!(feed(&mut zoned, 0, pedal), [(0, pedal)]);
    assert!(feed(&mut zoned, 1, pedal).is_empty());
}

/// **A bend range changed by a delta is the sum** (M2-104 section 7.4.8): 2
/// semitones of channel bend and 10 more, and 48 of per-note bend and 12 more, for
/// which the zone is sent 60.
#[test]
fn a_bend_range_is_changed_by_a_delta() {
    let delta = |rpn: Rpn, semitones: i32| ChannelVoice::RelativeRegisteredController {
        controller: rpn,
        data: semitones << 25,
    };
    let mut zoned = started(1);
    feed(&mut zoned, 1, note_on(60));
    feed(&mut zoned, 1, delta(Rpn::PITCH_BEND_SENSITIVITY, 10));
    let sent = feed(&mut zoned, 1, bend(0xFFFF_FFFF));
    assert_bend(&sent, 1, bend_of(12.0, 48.0));
    feed(&mut zoned, 1, bend(CENTER));
    let sent = feed(
        &mut zoned,
        1,
        delta(Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND, 12),
    );
    assert_eq!(sent[0], (1, bend_range(60)));
    let sent = feed(&mut zoned, 1, note_bend(60, 0xFFFF_FFFF));
    assert_bend(&sent, 1, bend_of(60.0, 60.0));
}

/// **A sensitivity of 100 cents or more is no range** and is ignored: the source keeps its
/// 2 semitones.
///
/// Spec: m2-104/rx/bend-sensitivity
#[test]
fn a_bend_range_with_100_cents_is_ignored() {
    let mut zoned = started(1);
    feed(&mut zoned, 1, note_on(60));
    let data = ControlValue::new((12 << 25) | (100 << 18));
    feed(&mut zoned, 1, registered(Rpn::PITCH_BEND_SENSITIVITY, data));
    let sent = feed(&mut zoned, 1, bend(0xFFFF_FFFF));
    assert_bend(&sent, 1, bend_of(2.0, 48.0));
}

/// **The same key struck again ends its earlier note** on the same Member, so one
/// Note Off later ends the only one sounding.
#[test]
fn a_key_struck_again_ends_its_note_and_keeps_its_member() {
    let mut zoned = started(2);
    feed(&mut zoned, 0, note_on(60));
    assert_eq!(
        feed(&mut zoned, 0, note_on(60)),
        [(2, note_off(60)), (2, note_on(60))]
    );
    assert_eq!(feed(&mut zoned, 0, note_off(60)), [(2, note_off(60))]);
    assert!(feed(&mut zoned, 0, note_off(60)).is_empty(), "none sounds");
}

/// **The same key on two source channels is two notes**, each ended by its own
/// channel's Note Off; and every channel of the zone is a source, its Members
/// too.
#[test]
fn a_key_of_two_source_channels_is_two_notes() {
    let mut zoned = started(3);
    let first = notes(&feed(&mut zoned, 0, note_on(60)));
    let second = notes(&feed(&mut zoned, 2, note_on(60)));
    assert_eq!((first[0].0, second[0].0), (2, 3));
    assert_eq!(feed(&mut zoned, 2, note_off(60)), [(3, note_off(60))]);
    assert_eq!(feed(&mut zoned, 0, note_off(60)), [(2, note_off(60))]);
}

/// **A source channel's Pitch Bend bends its notes and no other channel's**: an
/// octave up over its own range of 12 is a quarter of the zone's 48, on the
/// Members of that channel's notes; it is not sent on the Manager, whose bend
/// moves every note (section 4.2).
#[test]
fn a_source_channels_bend_moves_its_own_notes() {
    let mut zoned = started(3);
    feed(&mut zoned, 2, bend_range(12));
    feed(&mut zoned, 2, note_on(60)); // Ch3
    feed(&mut zoned, 0, note_on(64)); // Ch4
    let sent = feed(&mut zoned, 2, bend(0xFFFF_FFFF));
    assert_bend(&sent, 2, bend_of(12.0, 48.0));
    // The note's own bend adds to it: 12 + 24 semitones.
    let sent = feed(&mut zoned, 2, note_bend(60, 0xC000_0000));
    assert_bend(&sent, 2, bend_of(36.0, 48.0));
    // Past the range it is the range's end.
    let sent = feed(&mut zoned, 2, note_bend(60, 0xFFFF_FFFF));
    assert_eq!(sent, [(2, bend(0xFFFF_FFFF))]);
}

/// **A source channel's Pressure and third dimension are its notes'**: the
/// greater pressure of the two, and the note's own third dimension where it was
/// told one.
#[test]
fn a_source_channels_pressure_and_third_dimension_are_its_notes() {
    let mut zoned = started(2);
    feed(&mut zoned, 1, note_on(60)); // Ch3
    feed(&mut zoned, 1, note_on(64)); // Ch2
    feed(&mut zoned, 1, note_pressure(60, 0x6000_0000));
    assert_eq!(
        feed(&mut zoned, 1, pressure(0x4000_0000)),
        [(1, pressure(0x4000_0000))],
        "the other note holds a greater one"
    );
    feed(&mut zoned, 1, note_slide(60, 1));
    assert_eq!(feed(&mut zoned, 1, slide(2)), [(1, slide(2))]);
}

/// **A Note On's pitch is the Member's bend** (M2-104 section 7.4.1's Pitch 7.25
/// attribute), and the attribute is not sent too; a later Registered Per-Note
/// Controller 3 moves the note.
#[test]
fn a_notes_pitch_is_its_members_bend() {
    let mut zoned = started(1);
    let q7_25 = |semitones: f64| Pitch::from_q7_25((semitones * f64::from(1u32 << 25)) as u32);
    let on = ChannelVoice::NoteOn {
        note: NoteNumber::new(60).unwrap(),
        velocity: Velocity::CENTER,
        attribute: Attribute::Pitch7_9(q7_25(60.5)),
    };
    let sent = feed(&mut zoned, 0, on);
    assert_eq!(sent[1], (1, note_on(60)));
    assert_bend(&sent[..1], 1, bend_of(0.5, 48.0));
    let moved = ChannelVoice::RegisteredPerNoteController {
        note: NoteNumber::new(60).unwrap(),
        controller: MaybeReserved::Value(RegisteredPerNoteController::Pitch7_25),
        value: ControlValue::new(q7_25(64.0).q7_25()),
    };
    let sent = feed(&mut zoned, 0, moved);
    assert_bend(&sent, 1, bend_of(4.0, 48.0));
}

/// **A detached note takes no more changes, and a reset number's controllers are
/// at their defaults** (M2-104 section 7.4.5): what the number is told next is
/// for its next note.
#[test]
fn per_note_management_detaches_the_note_and_resets_the_number() {
    let manage = |management| ChannelVoice::PerNoteManagement {
        note: NoteNumber::new(60).unwrap(),
        management,
    };
    let mut zoned = started(2);
    feed(&mut zoned, 0, note_on(60)); // Ch3
    feed(&mut zoned, 0, note_bend(60, 0xC000_0000));
    assert!(feed(&mut zoned, 0, manage(PerNoteManagement::DetachAndReset)).is_empty());
    assert!(
        feed(&mut zoned, 0, note_bend(60, 1)).is_empty(),
        "it is detached"
    );
    // A reset of an attached note is heard at once.
    feed(&mut zoned, 0, note_off(60));
    feed(&mut zoned, 0, note_on(60)); // Ch2, with the bend of 1
    assert_eq!(
        feed(&mut zoned, 0, manage(PerNoteManagement::Reset)),
        [(1, bend(CENTER))]
    );
}

/// **A per-note controller MPE has no message for is not sent**, and the sender
/// says so (section 4.11 defines none).
#[test]
fn a_per_note_controller_mpe_does_not_carry_is_refused() {
    let mut zoned = started(1);
    feed(&mut zoned, 0, note_on(60));
    for voice in [
        ChannelVoice::RegisteredPerNoteController {
            note: NoteNumber::new(60).unwrap(),
            controller: MaybeReserved::Value(RegisteredPerNoteController::Pan),
            value: ControlValue::new(1),
        },
        ChannelVoice::AssignablePerNoteController {
            note: NoteNumber::new(60).unwrap(),
            controller: 10,
            value: ControlValue::new(1),
        },
    ] {
        let message = Message::Midi2ChannelVoice(Address::from(MidiChannel::MIN), voice);
        assert!(!zoned.feed(message.into(), |sent| panic!("{sent:?}")));
    }
}

/// **A Group or channel with no zone passes everything as it is**, a MIDI 1.0
/// message in its own form.
#[test]
fn outside_a_zone_everything_passes_unchanged() {
    let mut zoned = started(2);
    let outside = Address::from(MidiChannel::new(3).unwrap());
    let other_group = Address {
        group: Group::new(1).unwrap(),
        channel: MidiChannel::MIN,
    };
    for message in [
        Message::Midi2ChannelVoice(outside, note_on(60)),
        Message::Midi2ChannelVoice(other_group, note_bend(60, 1)),
        Message::Midi1ChannelVoice(
            other_group,
            Midi1::ControlChange {
                controller: ControllerNumber::new(101).unwrap(),
                value: U7::new(0).unwrap(),
            },
        ),
    ] {
        let mut sent = Vec::new();
        assert!(zoned.feed(message.into(), |ump| sent.push(ump)));
        assert_eq!(sent, [Ump::from(message)]);
    }
}

/// **What the receiver holds is not assumed once it may not be what it was
/// told**: the range and the note's values are sent again at the next note.
#[test]
fn values_the_receiver_may_not_hold_are_sent_again() {
    let mut zoned = started(1);
    zoned.resend();
    assert_eq!(
        feed(&mut zoned, 0, note_on(60)),
        [
            (1, bend_range(48)),
            (1, bend(CENTER)),
            (1, slide(CENTER)),
            (1, pressure(0)),
            (1, note_on(60)),
        ]
    );
}

/// A bend after that is over the range the zone has, not the one it starts with:
/// 24 semitones of 96, with the range sent ahead of it.
#[test]
fn a_bend_after_a_range_to_send_again_is_over_the_zones_range() {
    let mut zoned = started(1);
    feed(&mut zoned, 0, note_bend_range(96));
    feed(&mut zoned, 0, note_on(60));
    zoned.resend();
    let sent = feed(&mut zoned, 0, note_bend(60, 0xA000_0000));
    assert_eq!(sent[0], (1, bend_range(96)));
    assert_bend(&sent[1..2], 1, bend_of(24.0, 96.0));
}

/// A zone that goes forgets a note its source, a Member, plays on a lower Member.
#[test]
fn a_zone_that_changes_forgets_a_note_of_a_higher_source() {
    let mut zoned = sender(3);
    feed(&mut zoned, 3, note_on(60)); // on Ch2
    configure(&mut zoned, Group::MIN, one_zone(lower(5, 48)));
    assert!(feed(&mut zoned, 3, note_off(60)).is_empty());
    assert_eq!(notes(&feed(&mut zoned, 3, note_on(60))), [(1, note_on(60))]);
}

/// **An MPE 1.1 zone an app chose is one MPE Configuration Message on its
/// Manager**: Ch1 for the lower zone and Ch16 for the upper (M1-100 section
/// 2.2.1), in the Group it is chosen for. A zone that is already configured is
/// not sent again.
/// Spec: m2-104/d.4.2#1, m1-100/tx/one-configuration-message-per-zone
#[test]
fn a_zone_is_one_mcm_on_its_manager() {
    let mut zoned = Sender::<Zones>::new();
    assert_eq!(
        configure(&mut zoned, Group::MIN, one_zone(lower(7, 48))),
        [mcm(0, 0, 7)]
    );
    let both = two_zones(lower(7, 48), upper(5, 48));
    assert_eq!(
        configure(&mut zoned, Group::MIN, both),
        [mcm(0, 15, 5)],
        "only the zone that starts"
    );
    let other = Group::new(3).unwrap();
    assert_eq!(
        configure(&mut zoned, other, one_zone(upper(4, 48))),
        [mcm(3, 15, 4)]
    );
    assert_eq!(configure(&mut zoned, other, one_zone(upper(4, 48))), []);
}

/// **A zone that goes is an MCM with no Member Channels** (section 2.2.1), a
/// zone with other Member Channels is its new count, and a zone with another
/// range only is nothing (the Members' range is not in an MCM).
#[test]
fn a_zone_that_goes_is_an_mcm_of_no_members() {
    let mut zoned = Sender::<Zones>::new();
    let both = two_zones(lower(7, 48), upper(5, 48));
    assert_eq!(
        configure(&mut zoned, Group::MIN, both),
        [mcm(0, 0, 7), mcm(0, 15, 5)]
    );
    assert_eq!(
        configure(&mut zoned, Group::MIN, one_zone(lower(7, 60))),
        [mcm(0, 15, 0)]
    );
    assert_eq!(
        configure(&mut zoned, Group::MIN, one_zone(lower(4, 60))),
        [mcm(0, 0, 4)]
    );
    assert_eq!(configure(&mut zoned, Group::MIN, None), [mcm(0, 0, 0)]);
    assert_eq!(configure(&mut zoned, Group::MIN, None), []);
}

/// **A Member range other than the receiver's default is sent to every Member
/// Channel of the zone**, not to the Manager (section 2.2.5), before the first
/// note.
/// Spec: m1-100/tx/member-sensitivity, m1-100/2.2.5#2
#[test]
fn a_member_range_goes_to_every_member_and_not_the_manager() {
    let mut zoned = sender_with_range(3, 60);
    assert_eq!(
        feed(&mut zoned, 0, note_on(60)),
        [
            (1, bend_range(60)),
            (2, bend_range(60)),
            (3, bend_range(60)),
            (1, bend(CENTER)),
            (1, slide(CENTER)),
            (1, pressure(0)),
            (1, note_on(60)),
        ]
    );
    // The range is not sent again to the next Member.
    assert_eq!(
        feed(&mut zoned, 0, note_on(62)),
        [
            (2, bend(CENTER)),
            (2, slide(CENTER)),
            (2, pressure(0)),
            (2, note_on(62)),
        ]
    );
}

/// **A zone whose Member Channels change ends its notes** (section 2.2.3), one
/// that only has another range keeps them.
#[test]
fn a_zone_with_other_channels_ends_its_notes() {
    let mut zoned = sender(3);
    feed(&mut zoned, 0, note_on(60));
    assert_eq!(
        configure(&mut zoned, Group::MIN, one_zone(lower(3, 60))),
        []
    );
    assert_eq!(feed(&mut zoned, 0, note_off(60)), [(1, note_off(60))]);
    feed(&mut zoned, 0, note_on(60));
    assert_eq!(
        configure(&mut zoned, Group::MIN, one_zone(lower(2, 60))),
        [mcm(0, 0, 2)]
    );
    assert_eq!(feed(&mut zoned, 0, note_off(60)), []);
}

/// **A zone that goes is turned off before another one takes its channels**:
/// going from an upper zone of 15 Members to a lower one of 15, the upper
/// Manager's message comes first, while Ch16 is still its own (M1-100 section
/// 2.2.1: the most recent message takes precedence).
#[test]
fn a_zone_that_goes_is_turned_off_before_the_zone_that_takes_its_channels() {
    let mut zoned = Sender::<Zones>::new();
    configure(&mut zoned, Group::MIN, one_zone(upper(15, 48)));
    assert_eq!(
        configure(&mut zoned, Group::MIN, one_zone(lower(15, 48))),
        [mcm(0, 15, 0), mcm(0, 0, 15)]
    );
}

/// **A Configuration Message the device refused is sent again**: every side is
/// told what it is ahead of the next packet, and the notes of the zone are
/// forgotten, since the receiver that takes the message ends them (section
/// 2.2.3).
#[test]
fn a_refused_configuration_is_sent_again_ahead_of_the_next_packet() {
    let mut zoned = sender(3);
    feed(&mut zoned, 0, note_on(60));
    zoned.resend_configuration(Group::MIN);
    let sent = feed(&mut zoned, 0, note_off(60));
    assert_eq!(sent, [(15, mcm_voice(0)), (0, mcm_voice(3))]);
    // A turned-off zone is told so again.
    configure(&mut zoned, Group::MIN, None);
    zoned.resend_configuration(Group::MIN);
    assert_eq!(
        feed(&mut zoned, 0, note_on(60)),
        [(0, mcm_voice(0)), (15, mcm_voice(0)), (0, note_on(60))]
    );
}

/// Every packet `packet` becomes.
fn fed(sender: &mut Sender, packet: Ump) -> Vec<Ump> {
    let mut out = Vec::new();
    assert!(sender.feed(packet, |ump| out.push(ump)));
    out
}

fn system_reset(group: Group) -> Ump {
    Message::System(group, system::Message::RealTime(RealTime::Reset)).into()
}

fn voice_on(group: Group, channel: u8, voice: ChannelVoice) -> Ump {
    let channel = MidiChannel::new(channel).unwrap();
    Message::Midi2ChannelVoice(Address { group, channel }, voice).into()
}

fn midi1_cc(channel: u8, controller: ControllerNumber, value: u8) -> Ump {
    let address = Address::from(MidiChannel::new(channel).unwrap());
    let change = Midi1::ControlChange {
        controller,
        value: U7::new(value).unwrap(),
    };
    Message::Midi1ChannelVoice(address, change).into()
}

/// **A System Reset returns its Group to power-up** (MIDI 1.0, System Reset), where a sender has
/// no zone, and is passed on: no zone of either kind stays, no Configuration Message still to be
/// sent goes out, and what was in a zone passes unchanged. Another Group keeps its zone.
/// Spec: m1/tx/system-reset
#[test]
fn a_system_reset_leaves_its_group_with_no_zone_and_no_message_to_send() {
    let other = Group::new(1).unwrap();
    let mut zoned = sender(3);
    configure(&mut zoned, other, one_zone(lower(3, 48)));
    zoned.set_layout(Group::MIN, one_zone(lower(5, 48)));
    feed(&mut zoned, 0, note_on(60));
    zoned.resend_configuration(Group::MIN);

    let reset = system_reset(Group::MIN);
    assert_eq!(fed(&mut zoned, reset), [reset]);
    assert!(!zoned.is_alternate_translation_active(Group::MIN));
    for voice in [note_off(60), note_on(62), bend(0)] {
        let packet = voice_on(Group::MIN, 0, voice);
        assert_eq!(fed(&mut zoned, packet), [packet]);
    }
    assert!(zoned.is_alternate_translation_active(other));
}

/// **Nothing from before a System Reset reaches a zone configured after it**: the zone is one
/// Configuration Message, as a new sender's is; the first note takes the first Member with the
/// default range, bend, third dimension and pressure; and a Data Entry finds no parameter
/// selected, so the source's sensitivity stays 2 semitones.
/// Spec: m1/tx/system-reset
#[test]
fn a_zone_configured_after_a_system_reset_starts_as_a_new_senders() {
    let mut zoned = sender(3);
    for voice in [
        note_bend_range(96),
        bend(0xFFFF_FFFF),
        pressure(0x4000_0000),
        slide(0x2000_0000),
        note_on(60),
    ] {
        feed(&mut zoned, 1, voice);
    }
    // RPN 0/0 is selected on Ch1.
    fed(&mut zoned, midi1_cc(1, ControllerNumber::RPN_MSB, 0));
    fed(&mut zoned, midi1_cc(1, ControllerNumber::RPN_LSB, 0));
    zoned.resend_configuration(Group::MIN);
    fed(&mut zoned, system_reset(Group::MIN));

    assert_eq!(
        configure(&mut zoned, Group::MIN, one_zone(lower(3, 48))),
        [mcm(0, 0, 3)]
    );
    assert_eq!(
        feed(&mut zoned, 1, note_on(62)),
        [
            (1, bend_range(48)),
            (2, bend_range(48)),
            (3, bend_range(48)),
            (1, bend(CENTER)),
            (1, slide(CENTER)),
            (1, pressure(0)),
            (1, note_on(62)),
        ]
    );
    fed(
        &mut zoned,
        midi1_cc(1, ControllerNumber::DATA_ENTRY_MSB, 12),
    );
    fed(&mut zoned, midi1_cc(1, ControllerNumber::DATA_ENTRY_LSB, 0));
    assert_bend(
        &feed(&mut zoned, 1, bend(0xFFFF_FFFF)),
        1,
        bend_of(2.0, 48.0),
    );
}

/// The channel each Note On of `keys`, played on `source`, is sent on.
fn channels_taken(sender: &mut Sender, source: u8, keys: impl IntoIterator<Item = u8>) -> Vec<u8> {
    keys.into_iter()
        .map(|key| notes(&feed(sender, source, note_on(key)))[0].0)
        .collect()
}

/// M1-100 section 2.2.1: the receiver takes a forwarded MPE Configuration Message, so the
/// sender's zone becomes what the receiver's does.
///
/// Spec: m1-100/tx/forwarded-configuration
#[test]
fn a_forwarded_configuration_message_resizes_the_senders_zone() {
    let mut zoned = sender(7);
    assert_eq!(feed(&mut zoned, 0, mcm_voice(3)), [(0, mcm_voice(3))]);
    assert_eq!(channels_taken(&mut zoned, 0, 60..64), [1, 2, 3, 1]);
}

/// M1-100 section 2.2.1: the newer zone takes the channels it names from the older one. The
/// message is on Channel 16, in no zone of the sender until it is read.
///
/// Spec: m1-100/tx/forwarded-configuration
#[test]
fn a_forwarded_configuration_of_the_upper_zone_takes_channels_from_the_lower() {
    let mut zoned = sender(7);
    assert_eq!(feed(&mut zoned, 15, mcm_voice(10)), [(15, mcm_voice(10))]);
    // Ch2 to Ch5 are left to the lower zone, Ch6 to Ch15 are the upper zone's.
    assert_eq!(channels_taken(&mut zoned, 0, 60..65), [1, 2, 3, 4, 1]);
    assert_eq!(channels_taken(&mut zoned, 15, 60..62), [5, 6]);
}

/// M1-100 section 2.2.1: Channel 16 is the Upper Zone's Manager Channel also while the Lower
/// Zone has it as a Member.
///
/// Spec: m1-100/tx/forwarded-configuration
#[test]
fn a_configuration_message_on_a_channel_16_member_is_read_as_the_upper_zones() {
    let mut zoned = sender(15);
    assert_eq!(feed(&mut zoned, 15, mcm_voice(5)), [(15, mcm_voice(5))]);
    assert_eq!(channels_taken(&mut zoned, 15, [60]), [10]);
    assert_eq!(channels_taken(&mut zoned, 0, 61..71).last(), Some(&1));
}

/// A sender with no zone takes the zone of a message it passes on.
///
/// Spec: m1-100/tx/forwarded-configuration
#[test]
fn a_sender_with_no_zone_takes_the_zone_of_a_forwarded_configuration_message() {
    let mut zoned = Sender::new();
    assert_eq!(feed(&mut zoned, 0, mcm_voice(2)), [(0, mcm_voice(2))]);
    assert_eq!(channels_taken(&mut zoned, 0, 60..63), [1, 2, 1]);
}

/// M1-100 sections 2.2.1 and 2.2.3: no Member Channels turns the zone off, and the receiver
/// stops its notes.
///
/// Spec: m1-100/tx/forwarded-configuration
#[test]
fn a_forwarded_configuration_of_no_members_ends_the_senders_zone() {
    let mut zoned = sender(7);
    feed(&mut zoned, 0, note_on(60));
    assert_eq!(feed(&mut zoned, 0, mcm_voice(0)), [(0, mcm_voice(0))]);
    assert_eq!(feed(&mut zoned, 0, note_off(60)), [(0, note_off(60))]);
    assert_eq!(feed(&mut zoned, 0, note_on(61)), [(0, note_on(61))]);
}

/// M1-100 section 2.2.5: a receiver sets its sensitivities anew at every Configuration Message,
/// one that changes no channel too, so the sender sends its range again. The note sounding
/// stays.
///
/// Spec: m1-100/tx/forwarded-configuration
#[test]
fn the_range_is_sent_again_after_a_forwarded_configuration_message() {
    let mut zoned = sender(2);
    feed(&mut zoned, 0, note_bend_range(96));
    feed(&mut zoned, 0, note_on(60));
    assert_eq!(feed(&mut zoned, 0, mcm_voice(2)), [(0, mcm_voice(2))]);
    let sent = feed(&mut zoned, 0, note_on(61));
    assert_eq!(sent[..2], [(1, bend_range(96)), (2, bend_range(96))]);
    assert_eq!(feed(&mut zoned, 0, note_off(60)), [(1, note_off(60))]);
}

/// A MIDI 1.0 source's Configuration Message is complete at its Data Entry MSB: M1-100 section
/// 2.2.1 gives the LSB no function, and its example sends none.
///
/// Spec: m1-100/tx/forwarded-configuration
#[test]
fn a_midi_1_configuration_message_is_read_at_its_data_entry_msb() {
    for (mut zoned, passed) in [(sender(7), 0), (Sender::new(), 2)] {
        let mut sent = Vec::new();
        for (controller, value) in [(101, 0), (100, 6), (6, 3)] {
            let message = Message::Midi1ChannelVoice(
                Address::from(MidiChannel::MIN),
                Midi1::ControlChange {
                    controller: ControllerNumber::new(controller).unwrap(),
                    value: U7::new(value).unwrap(),
                },
            );
            assert!(zoned.feed(message.into(), |ump| sent.push(ump)));
        }
        // In a zone the selects are read and not passed on; outside one they pass.
        assert_eq!(sent.len(), passed + 1);
        assert_eq!(
            sent.last(),
            Some(&Ump::from(Message::midi2(
                Address::from(MidiChannel::MIN),
                mcm_voice(3)
            )))
        );
        assert_eq!(channels_taken(&mut zoned, 0, 60..64), [1, 2, 3, 1]);
    }
}

/// Zones another part of the application put in force are changed by a forwarded message as the
/// sender's own are.
///
/// Spec: m1-100/tx/forwarded-configuration
#[test]
fn a_forwarded_configuration_message_resizes_a_layouts_zone() {
    let mut zoned = Sender::new();
    zoned.set_layout(Group::MIN, one_zone(lower(7, 48)));
    assert_eq!(feed(&mut zoned, 0, mcm_voice(3)), [(0, mcm_voice(3))]);
    assert_eq!(channels_taken(&mut zoned, 0, 60..64), [1, 2, 3, 1]);
}

/// **The sender says that an Alternate Translation Mode is in use** (M2-104 D.4.2) when its
/// zones came by no Profile: chosen by the application, or enabled by an MPE Configuration
/// Message from a source. It is per Group, and ends with the zones.
/// Spec: m2-104/d.4.2#2
#[test]
fn zones_without_a_profile_are_reported_as_an_alternate_translation() {
    let other = Group::new(3).unwrap();
    let mut zoned = Sender::<Zones>::new();
    assert!(!zoned.is_alternate_translation_active(Group::MIN));
    configure(&mut zoned, Group::MIN, one_zone(lower(7, 48)));
    assert!(zoned.is_alternate_translation_active(Group::MIN));
    assert!(!zoned.is_alternate_translation_active(other));
    configure(&mut zoned, Group::MIN, None);
    assert!(!zoned.is_alternate_translation_active(Group::MIN));

    // Ch1's MCM of 7 Member Channels, and then of none, from a source.
    zoned.feed(mcm(0, 0, 7), |_| {});
    assert!(zoned.is_alternate_translation_active(Group::MIN));
    zoned.feed(mcm(0, 0, 0), |_| {});
    assert!(!zoned.is_alternate_translation_active(Group::MIN));
}

// ---- The Manager's own values, and Mode switching ---------------------------

/// M1-100 sections 2.2.6 to 2.2.8 and Appendix F: the Manager Channel carries the zone's Pitch
/// Bend, Channel Pressure and CC 74, the Member its note's own.
/// Spec: m1-100/2.2.6
#[test]
fn a_manager_sources_values_are_the_zones_on_the_manager_channel() {
    let mut zoned = started(2);
    feed(&mut zoned, 2, note_on(60));
    for voice in [bend(0xC000_0000), pressure(0x4000_0000), slide(0x2000_0000)] {
        assert_eq!(feed(&mut zoned, 0, voice), [(0, voice)], "{voice:?}");
    }
    // A note of the Manager source takes none of them on its Member.
    let sent = feed(&mut zoned, 0, note_on(64));
    let managers = [bend(0xC000_0000), pressure(0x4000_0000), slide(0x2000_0000)];
    assert!(
        sent.iter().all(|(_, voice)| !managers.contains(voice)),
        "{sent:?}"
    );
    assert_eq!(sent.last().map(|(_, voice)| *voice), Some(note_on(64)));
    // And a source of its own keeps its values on its note.
    let sent = feed(&mut zoned, 2, pressure(0x8000_0000));
    assert_eq!(sent, [(2, pressure(0x8000_0000))]);
}

/// M1-100 section 2.2.5: Manager and Member ranges are separate, so the Manager source's RPN
/// 0/0 is the Manager's, and its bend goes as it is.
/// Spec: m1-100/2.2.6
#[test]
fn a_manager_sources_range_is_the_manager_channels() {
    let mut zoned = started(1);
    feed(&mut zoned, 0, note_on(60));
    assert_eq!(feed(&mut zoned, 0, bend_range(12)), [(0, bend_range(12))]);
    assert_eq!(
        feed(&mut zoned, 0, bend(0xFFFF_FFFF)),
        [(0, bend(0xFFFF_FFFF))]
    );
}

/// What the Manager Channel has not been told since the zone was set is told before a note.
/// Spec: m1-100/2.2.6
#[test]
fn a_manager_bend_is_sent_again_before_a_note_after_a_resend() {
    let mut zoned = started(1);
    feed(&mut zoned, 0, bend(0xC000_0000));
    zoned.resend();
    let sent = feed(&mut zoned, 1, note_on(60));
    let bend_position = sent
        .iter()
        .position(|message| *message == (0, bend(0xC000_0000)));
    let note_position = sent.iter().position(|message| message.1 == note_on(60));
    assert!(
        bend_position < note_position && bend_position.is_some(),
        "{sent:?}"
    );
}

/// M1-100 section 2.2.4: a zone starts in Mode 3, so configuring sends no Mode message; section
/// 2.2.4.3: Mono Mode On (with the Member count) or Poly Mode On goes to the lowest numbered
/// Member Channel, after the notes have their Note Offs. Section 2.2.4.2: the only global
/// channel is the Manager.
/// Spec: m1-100/2.2.4, m1-100/2.2.4.2, m1-100/2.2.4.3
#[test]
fn a_mode_switch_goes_to_the_lowest_member_channel() {
    let mut zoned = Sender::<Zones>::new();
    let sent = configure(&mut zoned, Group::MIN, one_zone(lower(3, 48)));
    assert_eq!(sent, [mcm(0, 0, 3)]);
    feed(&mut zoned, 1, note_on(60));
    let mut out = Vec::new();
    zoned
        .switch_mode(Group::MIN, MidiChannel::MIN, MemberMode::Mono, |ump| {
            out.push(ump)
        })
        .unwrap();
    let words: Vec<_> = out.iter().map(|ump| ump.words()).collect();
    // Note Off for 60 on channel 2, then CC 126 = 3 on channel 2.
    assert_eq!(
        words,
        [
            vec![0x4081_3C00, 0x8000_0000],
            vec![0x40B1_7E00, 0x0600_0000]
        ]
    );
    out.clear();
    zoned
        .switch_mode(Group::MIN, MidiChannel::MIN, MemberMode::Poly, |ump| {
            out.push(ump)
        })
        .unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].words(), [0x40B1_7F00, 0]);
    // A global controller still goes to the Manager alone.
    assert_eq!(
        feed(&mut zoned, 0, bend(0xC000_0000)),
        [(0, bend(0xC000_0000))]
    );
    assert_eq!(
        zoned.switch_mode(
            Group::MIN,
            MidiChannel::new(1).unwrap(),
            MemberMode::Mono,
            |_| {}
        ),
        Err(ModeError::NoZone)
    );
}

/// M1-100 section 2.2.7: a sender sends no Poly Pressure on a Member Channel. What a source
/// presses on one note, sounding or about to, goes out as Channel Pressure on its Member.
///
/// Spec: m1-100/tx/no-poly-pressure-on-members
#[test]
fn poly_pressure_goes_out_as_the_members_channel_pressure() {
    let mut zoned = sender(3);
    assert_eq!(feed(&mut zoned, 1, note_pressure(60, 0x4000_0000)), []);
    let started = feed(&mut zoned, 1, note_on(60));
    assert!(started.contains(&(1, pressure(0x4000_0000))), "{started:?}");
    assert!(
        !started
            .iter()
            .any(|(_, voice)| matches!(voice, ChannelVoice::PolyPressure { .. }))
    );
    assert_eq!(
        feed(&mut zoned, 1, note_pressure(60, 0x8000_0000)),
        [(1, pressure(0x8000_0000))]
    );
    // The MIDI 1.0 form.
    let midi1 = Message::Midi1ChannelVoice(
        Address::from(MidiChannel::new(1).unwrap()),
        Midi1::PolyphonicKeyPressure {
            note: NoteNumber::new(60).unwrap(),
            pressure: U7::MAX,
        },
    );
    let sent = fed(&mut zoned, midi1.into());
    let [packet] = sent[..] else {
        panic!("one message: {sent:?}");
    };
    assert!(
        matches!(
            packet.decode(),
            Ok(Message::Midi2ChannelVoice(to, ChannelVoice::ChannelPressure(_)))
                if to.channel.get() == 1
        ),
        "{:?}",
        packet.decode()
    );
}

/// M1-100 section 2.3.3: in Mode 3 a sender sends no Program Change or Bank Select on a
/// Member Channel. The zone's program is the Manager Channel's.
///
/// Spec: m1-100/2.3.3
#[test]
fn no_program_change_or_bank_select_goes_to_a_member_channel() {
    let mut zoned = sender(3);
    feed(&mut zoned, 1, note_on(60));
    let program = ChannelVoice::ProgramChange {
        program: U7::new(5).unwrap(),
        bank: Some(tutti_ump::midi2::Bank {
            msb: U7::new(1).unwrap(),
            lsb: U7::new(1).unwrap(),
        }),
    };
    assert_eq!(feed(&mut zoned, 1, program), []);
    assert_eq!(feed(&mut zoned, 0, program), [(0, program)]);
    // The MIDI 1.0 forms: Bank Select, then Program Change.
    let channel = MidiChannel::new(1).unwrap();
    for voice in [
        Midi1::control_change(ControllerNumber::BANK_SELECT, U7::new(1).unwrap()),
        Midi1::control_change(ControllerNumber::BANK_SELECT_LSB, U7::new(1).unwrap()),
        Midi1::ProgramChange(U7::new(5).unwrap()),
    ] {
        let message = Message::Midi1ChannelVoice(Address::from(channel), voice);
        let mut sent = Vec::new();
        zoned.feed(message.into(), |ump| sent.push(ump));
        assert_eq!(sent, [], "{voice:?}");
    }
}

/// M1-100 section A.4.1: a note's Pitch Bend goes out before its Note Off and none after it,
/// whether the bend is the note's own or its source channel's.
///
/// Spec: m1-100/a.4.1
#[test]
fn a_released_note_is_bent_no_more() {
    let mut zoned = sender(3);
    feed(&mut zoned, 1, note_on(60));
    assert_eq!(feed(&mut zoned, 1, note_bend(60, 0xFFFF_FFFF)).len(), 1);
    assert_eq!(feed(&mut zoned, 1, note_off(60)), [(1, note_off(60))]);
    assert_eq!(feed(&mut zoned, 1, note_bend(60, 0)), []);
    assert_eq!(feed(&mut zoned, 1, bend(0)), []);
}

/// M2-104 section 7.4.5: after a Reset the note has no value of its own, so its Member is told
/// its source channel's third dimension again.
#[test]
fn a_reset_note_follows_its_source_channel_again() {
    let mut zoned = started(1);
    feed(&mut zoned, 1, slide(1 << 30));
    feed(&mut zoned, 1, note_on(60));
    assert_eq!(
        feed(&mut zoned, 1, note_slide(60, 1 << 31)),
        [(1, slide(1 << 31))]
    );
    let reset = ChannelVoice::PerNoteManagement {
        note: NoteNumber::new(60).unwrap(),
        management: PerNoteManagement::Reset,
    };
    assert_eq!(feed(&mut zoned, 1, reset), [(1, slide(1 << 30))]);
}
