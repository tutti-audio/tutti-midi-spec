//! `tutti_mpe`'s `Sender` over the MPE Profile's zones, against M2-120 sections 3 to 5, with
//! figures written here from the spec. Channels are indices: Ch1 is 0.

use tutti_midi_ci_profiles::mpe::{
    ControllerSupport, Features, PitchBendSupport, Zone as ProfileZone, ZoneSet,
};
use tutti_midi1::channel_voice::{Message as Midi1, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::{PitchBendSensitivity, Rpn};
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_mpe::profile::Zone as Span;
use tutti_mpe::sender::Sender;
use tutti_mpe::zone::{Configuration, Kind, MemberCount};
use tutti_mpe::{Zone as Mpe11Zone, Zones as Mpe11Zones};
use tutti_ump::midi2::{
    Attribute, Bank, BendValue, ChannelVoice, ControlValue, RegisteredPerNoteController, Velocity,
};
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::translation::Translation;
use tutti_ump::{Address, Group, Message, Ump};

const CENTER: u32 = 0x8000_0000;

/// A zone whose Manager is `manager` and that has `members` Members, at the
/// Profile's 48 Hundred Cent Units (section 3.5).
fn zone(manager: u8, members: u8) -> ProfileZone {
    let span = Span::new(MidiChannel::new(manager).unwrap(), count(members)).unwrap();
    ProfileZone::new(span, ProfileZone::DEFAULT_RANGE)
}

/// A sender with one zone: the Manager Ch1 and `members` Members from Ch2.
fn sender(members: u8) -> Sender<ZoneSet<ProfileZone>> {
    let mut sender = Sender::new();
    sender.set_layout(Group::MIN, Some(ZoneSet::single(zone(0, members))));
    sender
}

/// One with its first note played and ended, so the range is sent.
fn started(members: u8) -> Sender<ZoneSet<ProfileZone>> {
    let mut sender = sender(members);
    feed(&mut sender, 0, note_on(0));
    feed(&mut sender, 0, note_off(0));
    sender
}

fn feed_message(
    sender: &mut Sender<ZoneSet<ProfileZone>>,
    message: Message,
) -> Vec<(u8, ChannelVoice)> {
    let mut out = Vec::new();
    sender.feed(message.into(), |ump| match ump.decode() {
        Ok(Message::Midi2ChannelVoice(address, voice)) => out.push((address.channel.get(), voice)),
        other => panic!("not MIDI 2.0 voice: {other:?}"),
    });
    out
}

fn feed(
    sender: &mut Sender<ZoneSet<ProfileZone>>,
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

/// Sensitivity of Per-Note Pitch Bend (RPN 0/7), 7.25 fixed point.
fn note_bend_range(semitones: u32) -> ChannelVoice {
    registered(
        Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND,
        ControlValue::new(semitones << 25),
    )
}

/// The bend `semitones` up is over a range of `range`: the centre plus that part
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

/// **Section 5: the initial values go before the Note On**, bend, third
/// dimension and pressure, and the Manager is sent the range (section 3.5:
/// 48, a whole number of units) before the first. A later note is sent only what
/// its Member does not hold.
/// Spec: m2-120/5#1, m2-120/3.5#5, m2-120/3.5#7
#[test]
fn initial_values_are_sent_before_the_note_on_and_once() {
    let mut zoned = sender(1);
    assert_eq!(
        feed(&mut zoned, 0, note_on(60)),
        [
            (0, bend_range(48)),
            (1, bend(CENTER)),
            (1, slide(CENTER)),
            (1, pressure(0)),
            (1, note_on(60)),
        ]
    );
    assert_eq!(feed(&mut zoned, 0, note_off(60)), [(1, note_off(60))]);
    assert_eq!(feed(&mut zoned, 0, note_on(62)), [(1, note_on(62))]);
}

/// M2-120 section 3.6.1 and Appendix B over the Profile's zones: a note takes an unoccupied
/// Member Channel, and when none is free it shares the one with the fewest active notes. A zone
/// elsewhere stays in its own Channels.
///
/// Spec: m2-120/3.6.1#1, m2-120/3.6.1#2
#[test]
fn a_new_note_takes_a_free_member_channel_and_otherwise_the_least_busy_one() {
    let mut zoned = sender(3);
    let taken: Vec<u8> = (60..65)
        .map(|key| notes(&feed(&mut zoned, 0, note_on(key)))[0].0)
        .collect();
    assert_eq!(taken, [1, 2, 3, 1, 2]);

    let mut high = Sender::new();
    high.set_layout(Group::MIN, Some(ZoneSet::single(zone(12, 3))));
    assert_eq!(notes(&feed(&mut high, 12, note_on(60)))[0].0, 13);
}

/// Appendix B (page 27): of the Channels with the fewest active notes, the one with the oldest
/// last Note Off takes the note, whatever its number.
///
/// Spec: m2-120/3.6.1#1, m2-120/b#1
#[test]
fn of_two_free_member_channels_the_one_released_longest_ago_takes_the_note() {
    let mut zoned = sender(3);
    feed(&mut zoned, 0, note_on(60)); // Ch2
    feed(&mut zoned, 0, note_on(61)); // Ch3
    feed(&mut zoned, 0, note_off(61));
    feed(&mut zoned, 0, note_on(62)); // Ch4, which no note has left
    feed(&mut zoned, 0, note_off(60));
    // Ch2 and Ch3 are free, and Ch3 was left first.
    assert_eq!(notes(&feed(&mut zoned, 0, note_on(63)))[0].0, 2);
}

/// **A note that joins a Member leaves what the Member holds where it is**, which
/// the note there is playing with (section 3.6.1), and a later change of either
/// note is the Member's.
/// Spec: m2-120/3.6.1#2
#[test]
fn a_note_that_joins_a_member_resets_nothing_on_it() {
    let mut zoned = started(1);
    feed(&mut zoned, 0, note_on(60));
    assert_eq!(
        feed(&mut zoned, 0, note_bend(60, 0xFFFF_FFFF)),
        [(1, bend(0xFFFF_FFFF))]
    );
    assert_eq!(feed(&mut zoned, 0, note_on(67)), [(1, note_on(67))]);
    assert_eq!(feed(&mut zoned, 0, note_bend(67, 0)), [(1, bend(0))]);
    // Alone again on it, the next note starts from its own values.
    feed(&mut zoned, 0, note_off(60));
    feed(&mut zoned, 0, note_off(67));
    assert_eq!(
        feed(&mut zoned, 0, note_on(72)),
        [(1, bend(CENTER)), (1, note_on(72))]
    );
}

/// **A note's own bend, pressure and third dimension are its Member's** Pitch
/// Bend, Channel Pressure and Control Change 74, exactly where the ranges are
/// equal and the channel adds nothing.
/// Spec: m2-104/d.2.8#1, m2-120/4.3#1, m2-120/4.4#1, m2-120/4.5#1, m2-120/4.5#2, m2-120/1.2#1
#[test]
fn per_note_expression_is_the_members() {
    let mut zoned = started(2);
    feed(&mut zoned, 0, note_on(60));
    for value in [0, 0x1234_5678, 0xFFFF_FFFF] {
        assert_eq!(
            feed(&mut zoned, 0, note_bend(60, value)),
            [(2, bend(value))]
        );
    }
    assert_eq!(
        feed(&mut zoned, 0, note_pressure(60, 0x4000_0000)),
        [(2, pressure(0x4000_0000))]
    );
    assert_eq!(
        feed(&mut zoned, 0, note_slide(60, 0x1234_5678)),
        [(2, slide(0x1234_5678))]
    );
    // Registered Per-Note Controller 74 is Brightness too (M2-104 Table 22).
    let brightness = ChannelVoice::RegisteredPerNoteController {
        note: NoteNumber::new(60).unwrap(),
        controller: MaybeReserved::Value(RegisteredPerNoteController::SoundController5),
        value: ControlValue::new(0x2000_0000),
    };
    assert_eq!(feed(&mut zoned, 0, brightness), [(2, slide(0x2000_0000))]);
    assert!(
        feed(&mut zoned, 0, brightness).is_empty(),
        "it holds the value"
    );
}

/// **What a note number is told before its Note On is sent ahead of it** (M2-104
/// section 7.4.5: Per-Note Controllers apply to later notes of the number, and
/// section 5: initial values before the Note On).
/// Spec: m2-120/5#1
#[test]
fn a_value_told_before_the_note_on_is_sent_ahead_of_it() {
    let mut zoned = started(1);
    assert!(feed(&mut zoned, 0, note_bend(60, 0xC000_0000)).is_empty());
    assert!(feed(&mut zoned, 0, note_pressure(60, 5)).is_empty());
    assert!(feed(&mut zoned, 0, note_slide(60, 7)).is_empty());
    assert_eq!(
        feed(&mut zoned, 0, note_on(60)),
        [
            (1, bend(0xC000_0000)),
            (1, slide(7)),
            (1, pressure(5)),
            (1, note_on(60)),
        ]
    );
}

/// **A zone whose range changes keeps its notes and tells each of them its
/// bend over the new range**: the range goes to the Manager with the next
/// event, and a note that event does not touch is told again too (section 3.5).
#[test]
fn a_new_range_tells_every_note_of_the_zone_its_bend() {
    let mut zoned = started(3);
    feed(&mut zoned, 2, bend_range(12));
    feed(&mut zoned, 2, note_on(60)); // Ch3
    feed(&mut zoned, 0, note_on(64)); // Ch4
    let sent = feed(&mut zoned, 2, bend(0xFFFF_FFFF));
    assert_bend(&sent, 2, bend_of(12.0, 48.0));
    let wider = ProfileZone::new(
        zone(0, 3).span(),
        PitchBendSensitivity::from_semitones(U7::new(96).unwrap()),
    );
    zoned.set_layout(Group::MIN, Some(ZoneSet::single(wider)));
    // Only the Ch4 note is touched; the Ch3 note's octave is half as far now.
    let sent = feed(&mut zoned, 0, note_pressure(64, CENTER));
    assert!(sent.contains(&(0, bend_range(96))), "{sent:?}");
    let ch3: Vec<_> = sent
        .iter()
        .filter(|(at, v)| *at == 2 && matches!(v, ChannelVoice::PitchBend(_)))
        .copied()
        .collect();
    assert_bend(&ch3, 2, bend_of(12.0, 96.0));
}

/// **The zone has one range, sent on the Manager, the widest its sources need**:
/// a source channel with a Per-Note Pitch Bend Sensitivity of 96 widens the 48
/// the zone starts with, and the notes that sound are bent over the new range.
/// Spec: m2-120/3.5#2, m2-120/3.5#5, m2-120/3.5#7, m2-120/3.5#9
#[test]
fn a_wider_source_widens_the_zones_range_on_the_manager() {
    let mut zoned = started(2);
    feed(&mut zoned, 0, note_on(60)); // Ch3
    feed(&mut zoned, 0, note_bend(60, 0xC000_0000)); // 24 of 48
    let sent = feed(&mut zoned, 1, note_bend_range(96));
    assert_eq!(sent[0], (0, bend_range(96)));
    assert_bend(&sent[1..], 2, bend_of(24.0, 96.0));
    // And back, once that source needs no more.
    let sent = feed(&mut zoned, 1, note_bend_range(48));
    assert_eq!(sent, [(0, bend_range(48)), (2, bend(0xC000_0000))]);
}

/// A narrower source keeps the zone's range, and its notes' bends are scaled to
/// it: half of 24 semitones is a quarter of 48. The range it was told is sent
/// nowhere.
/// Spec: m2-120/3.5#2
#[test]
fn a_narrower_source_is_scaled_to_the_zones_range() {
    let mut zoned = started(1);
    assert!(feed(&mut zoned, 0, note_bend_range(24)).is_empty());
    assert!(feed(&mut zoned, 0, bend_range(7)).is_empty());
    feed(&mut zoned, 0, note_on(60));
    let sent = feed(&mut zoned, 0, note_bend(60, 0xC000_0000));
    assert_bend(&sent, 1, bend_of(12.0, 48.0));
}

/// **Every other message of the Manager is sent on the Manager, and none of a
/// Member's**: a Program Change, Volume and the sustain pedal.
/// Spec: m2-120/4.1#1, m2-120/4.6#1
#[test]
fn channel_messages_are_the_managers_only() {
    let mut zoned = started(2);
    let program = ChannelVoice::ProgramChange {
        program: U7::new(8).unwrap(),
        bank: Some(Bank {
            msb: U7::new(1).unwrap(),
            lsb: U7::new(3).unwrap(),
        }),
    };
    for voice in [
        program,
        control_change(7, 0xFFFF_FFFF),
        control_change(64, 0xFFFF_FFFF),
    ] {
        assert_eq!(feed(&mut zoned, 0, voice), [(0, voice)]);
        assert!(feed(&mut zoned, 1, voice).is_empty(), "{voice:?}");
    }
}

/// **Omni Off, Omni On, Mono Mode On and Poly Mode On are sent on no MPE
/// channel**, and the sender says it sent nothing; on a channel outside the zone
/// they pass.
/// Spec: m2-120/4.7#9, m2-120/4.7#11, m2-120/4.7#13, m2-120/4.7#15
#[test]
fn channel_mode_selects_are_never_sent() {
    let mut zoned = started(2);
    for controller in 124..=127 {
        for channel in [0, 1] {
            let message = Message::Midi2ChannelVoice(
                Address::from(MidiChannel::new(channel).unwrap()),
                control_change(controller, 0),
            );
            assert!(!zoned.feed(message.into(), |sent| panic!("{sent:?}")));
        }
        assert_eq!(
            feed(&mut zoned, 5, control_change(controller, 0)),
            [(5, control_change(controller, 0))]
        );
    }
}

/// **The Manager's Reset All Controllers goes on the Manager and leaves a Member's
/// own bend where its note has it**: the receiver centred the Member with the
/// zone, so it is told again. A Member's is not sent.
/// Spec: m2-120/4.7#3, m2-120/4.7#5
#[test]
fn reset_all_controllers_is_the_managers_and_keeps_the_notes_bend() {
    let mut zoned = started(2);
    feed(&mut zoned, 0, note_on(60)); // Ch3
    feed(&mut zoned, 0, note_bend(60, 0xC000_0000));
    feed(&mut zoned, 0, pressure(0x4000_0000));
    assert_eq!(
        feed(&mut zoned, 0, control_change(121, 0)),
        [(0, control_change(121, 0)), (2, bend(0xC000_0000))],
        "its pressure is 0 with the channel's"
    );
    assert!(feed(&mut zoned, 1, control_change(121, 0)).is_empty());
}

/// **The Manager's All Notes Off and All Sound Off end the zone's notes**: they
/// go on the Manager, and the zone's Members are idle after. A Member source's
/// end its own notes, each with a Note Off.
/// Spec: m2-120/4.7#6, m2-120/4.7#8
#[test]
fn all_notes_off_is_the_managers_and_note_offs_for_a_members() {
    for controller in [120, 123] {
        let mut zoned = started(2);
        feed(&mut zoned, 0, note_on(60)); // Ch3
        feed(&mut zoned, 1, note_on(64)); // Ch2
        assert_eq!(
            feed(&mut zoned, 1, control_change(controller, 0)),
            [(1, note_off(64))]
        );
        assert_eq!(
            feed(&mut zoned, 0, control_change(controller, 0)),
            [(0, control_change(controller, 0))]
        );
        assert!(feed(&mut zoned, 0, note_off(60)).is_empty(), "it is ended");
    }
}

/// **A MIDI 1.0 source follows the same rules**: its Note On takes a Member, one
/// at velocity 0 ends it (M2-104 D.3.1), its Pitch Bend is its notes', and the
/// four Control Changes of RPN 0/0 set that bend's range and are not sent.
/// Spec: m2-120/3.5#2, m2-104/d.3.1#1
#[test]
fn a_midi1_source_follows_the_same_rules() {
    let mut zoned = started(2);
    let mut feed1 = |voice| {
        feed_message(
            &mut zoned,
            Message::Midi1ChannelVoice(Address::from(MidiChannel::new(1).unwrap()), voice),
        )
    };
    let cc1 = |controller, value| Midi1::ControlChange {
        controller: ControllerNumber::new(controller).unwrap(),
        value: U7::new(value).unwrap(),
    };
    let note_on = |velocity| Midi1::NoteOn {
        note: NoteNumber::new(60).unwrap(),
        velocity: U7::new(velocity).unwrap(),
    };
    for select in [cc1(101, 0), cc1(100, 0), cc1(6, 24), cc1(38, 0)] {
        assert!(feed1(select).is_empty(), "{select:?}");
    }
    assert_eq!(notes(&feed1(note_on(0x40))).len(), 1);
    let sent = feed1(Midi1::PitchBend(U14::MIN));
    assert_eq!(sent, [(2, bend(0x4000_0000))], "24 down of 48");
    let off = notes(&feed1(note_on(0)));
    assert!(
        matches!(off[..], [(2, ChannelVoice::NoteOff { .. })]),
        "{off:?}"
    );
}

/// **A zone that stays keeps its notes; one that changes forgets them**, since
/// the receiver stops what sounds there (section 3.3), and starts again with its
/// range and values.
#[test]
fn a_changed_zone_forgets_its_notes_and_another_keeps_its_own() {
    let zones = |second| {
        let both = ZoneSet::single(zone(0, 2)).with(zone(8, second));
        Some(both.unwrap())
    };
    let mut zoned = Sender::new();
    zoned.set_layout(Group::MIN, zones(2));
    feed(&mut zoned, 0, note_on(60));
    feed(&mut zoned, 8, note_on(60));
    zoned.set_layout(Group::MIN, zones(4));
    assert_eq!(feed(&mut zoned, 0, note_off(60)), [(1, note_off(60))]);
    assert!(feed(&mut zoned, 8, note_off(60)).is_empty());
    assert_eq!(feed(&mut zoned, 8, note_on(62))[0], (8, bend_range(48)));
    // With no zone left its channels pass.
    zoned.set_layout(Group::MIN, None);
    assert_eq!(feed(&mut zoned, 8, note_on(62)), [(8, note_on(62))]);
}

/// **To a MIDI 1.0 device the same messages go as MIDI 1.0 bytes** (M2-104
/// D.4.1): the range as the Manager's four Control Changes, the Member's values
/// centred at 0x2000, 0x40 and 0, and the note on the Member.
/// Spec: m2-104/d.4.1#1
#[test]
fn the_midi1_translator_makes_it_midi1() {
    let mut zoned = sender(1);
    let mut bytes = Vec::new();
    let on = Message::Midi2ChannelVoice(Address::from(MidiChannel::MIN), note_on(60));
    zoned.feed(on.into(), |ump| midi1_bytes(ump, &mut bytes));
    assert_eq!(
        bytes,
        [
            vec![0xB0, 101, 0],
            vec![0xB0, 100, 0],
            vec![0xB0, 6, 48],
            vec![0xB0, 38, 0],
            vec![0xE1, 0x00, 0x40],
            vec![0xB1, 74, 0x40],
            vec![0xD1, 0],
            vec![0x91, 60, 0x40],
        ]
    );
}

/// A receiver that declared `pressure` and `third` for the two controls, and
/// Pitch Bend as `bend`.
fn features(
    bend: PitchBendSupport,
    pressure: ControllerSupport,
    third: ControllerSupport,
) -> Features {
    Features {
        pitch_bend: bend,
        channel_pressure: pressure,
        third_dimension_of_control: third,
        ..Features::default()
    }
}

/// A sender with one zone of `members` Members whose receiver declared `features`.
fn sender_declaring(members: u8, features: Features) -> Sender<ZoneSet<ProfileZone>> {
    let mut sender = Sender::new();
    let zone = zone(0, members).with_features(features);
    sender.set_layout(Group::MIN, Some(ZoneSet::single(zone)));
    sender
}

fn bipolar() -> Features {
    features(
        PitchBendSupport::PitchBendSupported,
        ControllerSupport::BipolarControllerSupported,
        ControllerSupport::BipolarControllerSupported,
    )
}

/// The Registered Controller `0x20/index`, as the bipolar controllers are.
fn bipolar_rc(index: u8, data: u32) -> ChannelVoice {
    registered(
        Rpn::new(U7::new(0x20).unwrap(), U7::new(index).unwrap()),
        ControlValue::new(data),
    )
}

/// **A receiver that declared the bipolar controllers is sent them** instead of
/// Channel Pressure and Control Change 74, on a Member, ahead of the Note On
/// and as they change: Registered Controller 0x20/0x20 for Pressure, whose
/// upper half carries it (section 4.9), and 0x20/0x21 for the third dimension,
/// centred at 0x8000_0000. Neither Control Change form is sent with them.
/// Spec: m2-120/4.8#1, m2-120/4.4#5, m2-120/4.5#6, m2-120/4.9#2, m2-120/4.9#3, m2-120/4.9#4
#[test]
fn bipolar_controllers_are_sent_as_their_registered_controllers_and_not_the_control_changes() {
    let mut zoned = sender_declaring(1, bipolar());
    let mut sent = feed(&mut zoned, 1, note_on(60));
    assert_eq!(
        sent,
        [
            (0, bend_range(48)),
            (1, bend(CENTER)),
            (1, bipolar_rc(0x21, CENTER)),
            (1, bipolar_rc(0x20, CENTER)),
            (1, note_on(60)),
        ]
    );
    sent.clear();
    sent.extend(feed(&mut zoned, 1, pressure(CENTER)));
    sent.extend(feed(&mut zoned, 1, slide(0x4000_0000)));
    assert_eq!(
        sent,
        [
            (1, bipolar_rc(0x20, 0xC000_0000)),
            (1, bipolar_rc(0x21, 0x4000_0000)),
        ]
    );
}

/// The same through a MIDI 1.0 device (section 4.9: RPN data is atomic, MSB then
/// LSB, centred at 0x2000): Pressure at rest is RPN 0x20 0x20 at 0x2000, and the
/// third dimension at its centre is RPN 0x20 0x21 at 0x2000.
/// Spec: m2-120/4.9#4
#[test]
fn bipolar_controllers_reach_a_midi1_device_as_rpns_centred_at_0x2000() {
    let mut zoned = sender_declaring(1, bipolar());
    let mut bytes = Vec::new();
    let on = Message::Midi2ChannelVoice(Address::from(MidiChannel::MIN), note_on(60));
    zoned.feed(on.into(), |ump| midi1_bytes(ump, &mut bytes));
    let rpn = |index| {
        [
            vec![0xB1, 101, 0x20],
            vec![0xB1, 100, index],
            vec![0xB1, 6, 0x40],
            vec![0xB1, 38, 0x00],
        ]
    };
    let mut want = vec![
        vec![0xB0, 101, 0],
        vec![0xB0, 100, 0],
        vec![0xB0, 6, 48],
        vec![0xB0, 38, 0],
        vec![0xE1, 0x00, 0x40],
    ];
    want.extend(rpn(0x21));
    want.extend(rpn(0x20));
    want.push(vec![0x91, 60, 0x40]);
    assert_eq!(bytes, want);
}

/// **A control the receiver does not use is not sent**, in either form, and Pitch
/// Bend too (section 3.7: a receiver does not need all three).
#[test]
fn a_control_the_receiver_does_not_use_is_not_sent() {
    let none = features(
        PitchBendSupport::NoSupport,
        ControllerSupport::NoSupport,
        ControllerSupport::NoSupport,
    );
    let mut zoned = sender_declaring(1, none);
    assert_eq!(
        feed(&mut zoned, 0, note_on(60)),
        [(0, bend_range(48)), (1, note_on(60))]
    );
    assert!(feed(&mut zoned, 0, bend(0xC000_0000)).is_empty());
    assert!(feed(&mut zoned, 0, pressure(0x4000_0000)).is_empty());
    assert!(feed(&mut zoned, 0, slide(0x4000_0000)).is_empty());
    assert!(feed(&mut zoned, 0, bipolar_rc(0x20, 0xC000_0000)).is_empty());
    // One control alone: the others still go.
    let only_bend = features(
        PitchBendSupport::PitchBendSupported,
        ControllerSupport::NoSupport,
        ControllerSupport::CcOnlySupported,
    );
    let mut zoned = sender_declaring(1, only_bend);
    assert_eq!(
        feed(&mut zoned, 0, note_on(60)),
        [
            (0, bend_range(48)),
            (1, bend(CENTER)),
            (1, slide(CENTER)),
            (1, note_on(60)),
        ]
    );
}

/// **A source's bipolar controller is its control**: Registered Controller 0x20/0x20
/// is its Channel Pressure over the upper half, and 0x20/0x21 its third
/// dimension as is, whether the zone's receiver takes the Control Change form
/// or the bipolar one, from MIDI 2.0 or from the MIDI 1.0 RPN.
/// Spec: m2-120/4.4#5, m2-120/4.5#6
#[test]
fn a_sources_bipolar_controllers_are_its_pressure_and_third_dimension() {
    let mut zoned = started(1);
    feed(&mut zoned, 1, note_on(60));
    assert_eq!(
        feed(&mut zoned, 1, bipolar_rc(0x20, 0xC000_0000)),
        [(1, pressure(0x8000_0000))]
    );
    assert_eq!(
        feed(&mut zoned, 1, bipolar_rc(0x21, 0x4000_0000)),
        [(1, slide(0x4000_0000))]
    );
    // Below its centre a bipolar Pressure is none.
    assert_eq!(
        feed(&mut zoned, 1, bipolar_rc(0x20, 0x1000_0000)),
        [(1, pressure(0))]
    );
    // The MIDI 1.0 form: RPN 0x20 0x20 at its top, 0x3FFF of 14 bits.
    let mut sent = Vec::new();
    for (controller, value) in [(101, 0x20), (100, 0x20), (6, 0x7F), (38, 0x7F)] {
        let message = Message::Midi1ChannelVoice(
            Address::from(MidiChannel::new(1).unwrap()),
            Midi1::ControlChange {
                controller: ControllerNumber::new(controller).unwrap(),
                value: U7::new(value).unwrap(),
            },
        );
        zoned.feed(message.into(), |ump| match ump.decode() {
            Ok(Message::Midi2ChannelVoice(address, voice)) => {
                sent.push((address.channel.get(), voice))
            }
            other => panic!("not MIDI 2.0 voice: {other:?}"),
        });
    }
    assert_eq!(sent, [(1, pressure(0xFFFF_FFFE))]);
}

/// **A features answer or another range does not stop the notes**: the receiver
/// resets only when a zone's channels change (section 3.3), so the note is still
/// ended on its Member, and the next value goes in the form now declared.
#[test]
fn a_features_answer_keeps_the_notes_and_the_next_value_takes_its_form() {
    let mut zoned = sender(1);
    feed(&mut zoned, 1, note_on(60));
    let zones = ZoneSet::single(zone(0, 1).with_features(bipolar()));
    zoned.set_layout(Group::MIN, Some(zones));
    // The zone is told again: its range on the Manager, and the values the
    // Member holds in the Control Change forms in the forms the receiver
    // declared, though none of them changed.
    assert_eq!(
        feed(&mut zoned, 1, pressure(0)),
        [
            (0, bend_range(48)),
            (1, bend(CENTER)),
            (1, bipolar_rc(0x21, CENTER)),
            (1, bipolar_rc(0x20, CENTER)),
        ]
    );
    assert_eq!(
        feed(&mut zoned, 1, pressure(CENTER)),
        [(1, bipolar_rc(0x20, 0xC000_0000))]
    );
    // A range of its own is no new zone either.
    let wider = ProfileZone::new(
        zone(0, 1).span(),
        PitchBendSensitivity::from_semitones(U7::new(24).unwrap()),
    );
    zoned.set_layout(Group::MIN, Some(ZoneSet::single(wider)));
    assert_eq!(feed(&mut zoned, 1, note_off(60)), [(1, note_off(60))]);
}

fn count(members: u8) -> MemberCount {
    MemberCount::new(members).unwrap()
}

fn mpe11(kind: Kind, members: u8, range: u8) -> Mpe11Zone {
    Mpe11Zone::from(Configuration::new(kind, count(members)))
        .with_member_channel_pitch_bend_sensitivity(PitchBendSensitivity::from_semitones(
            U7::new(range).unwrap(),
        ))
}

/// An MPE 1.1 lower zone of `members` Members (the Master is Ch1) whose Members
/// have `range` semitones.
fn lower(members: u8, range: u8) -> Mpe11Zone {
    mpe11(Kind::Lower, members, range)
}

/// The upper zone (the Master is Ch16).
fn upper(members: u8, range: u8) -> Mpe11Zone {
    mpe11(Kind::Upper, members, range)
}

fn one_zone(zone: Mpe11Zone) -> Option<Mpe11Zones> {
    Some(Mpe11Zones::from_zone(zone))
}

/// What `sender` sends at once when its `group` is given `zones` of MPE 1.1.
fn configure(
    sender: &mut Sender<ZoneSet<ProfileZone>>,
    group: Group,
    zones: Option<Mpe11Zones>,
) -> Vec<Ump> {
    let mut out = Vec::new();
    sender.configure(group, zones, |ump| out.push(ump));
    out
}

/// A sender whose group 1 has one MPE 1.1 lower zone.
fn sender11(members: u8, range: u8) -> Sender<ZoneSet<ProfileZone>> {
    let mut sender = Sender::new();
    configure(&mut sender, Group::MIN, one_zone(lower(members, range)));
    sender
}

/// **Notes take the Members of an MPE 1.1 zone as they take those of a Profile
/// zone of the same channels**: the Member idle longest, then the least loaded.
#[test]
fn notes_take_mpe11_members_as_a_profile_zone_does() {
    let mut profile = sender(3);
    let mut mpe11 = sender11(3, 48);
    for zoned in [&mut profile, &mut mpe11] {
        for (key, member) in [(60, 1), (64, 2)] {
            let sent = feed(zoned, 0, note_on(key));
            assert_eq!(notes(&sent), [(member, note_on(key))]);
        }
        assert_eq!(feed(zoned, 0, note_off(60)), [(1, note_off(60))]);
        for (key, member) in [(67, 3), (71, 1), (74, 2)] {
            let sent = feed(zoned, 0, note_on(key));
            assert_eq!(notes(&sent), [(member, note_on(key))]);
        }
    }
    // The upper zone's Members are the channels below its Master.
    let mut zoned = Sender::new();
    configure(&mut zoned, Group::MIN, one_zone(upper(2, 48)));
    let played: Vec<u8> = [60, 64, 67]
        .map(|key| notes(&feed(&mut zoned, 15, note_on(key)))[0].0)
        .to_vec();
    assert_eq!(played, [13, 14, 13]);
}

/// **MPE Profile zones take precedence on a Group**: while it has them the MPE
/// 1.1 zones are kept, with no message and no use; when they go the 1.1 zones
/// apply, their Configuration Messages ahead of the next packet.
#[test]
fn profile_zones_take_precedence_over_mpe11_zones() {
    let mut zoned = Sender::new();
    zoned.set_layout(Group::MIN, Some(ZoneSet::single(zone(0, 2))));
    assert_eq!(
        configure(&mut zoned, Group::MIN, one_zone(lower(3, 60))),
        []
    );
    // The Profile's range, on its Manager, and its two Members.
    let sent = feed(&mut zoned, 0, note_on(60));
    assert_eq!(sent[0], (0, bend_range(48)));
    assert_eq!(notes(&sent), [(1, note_on(60))]);
    zoned.set_layout(Group::MIN, None);
    let sent = feed(&mut zoned, 0, note_on(62));
    let configuration = registered(Rpn::MPE_CONFIGURATION_MESSAGE, ControlValue::new(3 << 25));
    assert_eq!(sent[0], (0, configuration), "the MCM leads");
    // The zone's Members take its range.
    assert_eq!(sent[1], (1, bend_range(60)));
    assert_eq!(notes(&sent), [(1, note_on(62))]);
    assert_eq!(feed(&mut zoned, 0, note_off(62)), [(1, note_off(62))]);
}

/// An MPE Configuration Message of `members` Member Channels, as fed back.
fn mcm_voice(members: u32) -> ChannelVoice {
    registered(
        Rpn::MPE_CONFIGURATION_MESSAGE,
        ControlValue::new(members << 25),
    )
}

/// **Once MPE Profile zones went, each side is configured again**: the receiver
/// left MPE 1.1 with the Profile, so the zone it had is sent once more, and
/// the side with no zone a message of no Members, ahead of the next note.
#[test]
fn mpe11_zones_are_configured_again_after_a_profile() {
    let mut zoned = sender11(3, 48);
    zoned.set_layout(Group::MIN, Some(ZoneSet::single(zone(0, 2))));
    zoned.set_layout(Group::MIN, None);
    let sent = feed(&mut zoned, 0, note_on(60));
    assert_eq!(sent[..2], [(15, mcm_voice(0)), (0, mcm_voice(3))]);
    assert_eq!(notes(&sent), [(1, note_on(60))]);
    // Told once: the next note has no message.
    assert_eq!(notes(&feed(&mut zoned, 0, note_on(62))), [(2, note_on(62))]);
}

/// The MIDI 1.0 bytes of `ump`, as a device that speaks MIDI 1.0 is sent it.
fn midi1_bytes(ump: Ump, out: &mut Vec<Vec<u8>>) {
    let message = ump.decode().expect("a message");
    let sent = message
        .to_midi1(Translation::Default)
        .expect("a MIDI 1.0 form");
    out.extend(sent.map(|bytes| bytes.as_slice().to_vec()));
}

fn registered(controller: Rpn, value: ControlValue) -> ChannelVoice {
    ChannelVoice::RegisteredController { controller, value }
}

/// M2-120 section 2.2: the Profile enables a zone where MPE 1.1 sends the MPE Configuration
/// Message. A receiver of a Profile zone cannot be resized by one, so the sender does not send
/// it, on the Manager or outside the zone, and keeps the zone it has.
///
/// Spec: m2-120/tx/no-configuration-message
#[test]
fn a_configuration_message_is_not_forwarded_to_a_profile_zone() {
    let mut zoned = sender(7);
    let mcm = registered(Rpn::MPE_CONFIGURATION_MESSAGE, ControlValue::new(3 << 25));
    for channel in [0, 15] {
        let message =
            Message::Midi2ChannelVoice(Address::from(MidiChannel::new(channel).unwrap()), mcm);
        assert!(!zoned.feed(message.into(), |sent| panic!("{sent:?}")));
    }
    let taken: Vec<u8> = (60..64)
        .map(|key| notes(&feed(&mut zoned, 0, note_on(key)))[0].0)
        .collect();
    assert_eq!(taken, [1, 2, 3, 4]);
}

/// **The sender says that an Alternate Translation Mode is active** (M2-104 D.4) while the
/// MPE Profile's zones are in force on the Group, and not once they are gone.
/// Spec: m2-104/d.4#1
#[test]
fn the_profiles_zones_are_reported_as_an_alternate_translation() {
    let mut zoned = Sender::<ZoneSet<ProfileZone>>::new();
    assert!(!zoned.is_alternate_translation_active(Group::MIN));
    zoned.set_layout(Group::MIN, Some(ZoneSet::single(zone(0, 3))));
    assert!(zoned.is_alternate_translation_active(Group::MIN));
    assert!(!zoned.is_alternate_translation_active(Group::new(1).unwrap()));
    zoned.set_layout(Group::MIN, None);
    assert!(!zoned.is_alternate_translation_active(Group::MIN));
}

/// M2-120 section 3.5: one range for both, set on the Manager; the Manager's narrower bend is
/// sent as the part of that range giving the same pitch: the whole of 2 semitones of 48.
/// Spec: m2-120/3.5#10
#[test]
fn a_managers_bend_is_the_part_of_the_one_range_that_gives_its_pitch() {
    let mut zoned = started(2);
    let sent = feed(&mut zoned, 0, bend(0xFFFF_FFFF));
    let [(0, ChannelVoice::PitchBend(value))] = sent[..] else {
        panic!("one Pitch Bend on the Manager: {sent:?}");
    };
    let want = bend_of(2.0, 48.0);
    assert!(
        (f64::from(value.get()) - want).abs() < 4.0,
        "{:#x}",
        value.get()
    );
    // A wider range for the Manager source widens the one range.
    feed(&mut zoned, 0, note_on(60));
    let sent = feed(&mut zoned, 0, bend_range(96));
    assert_eq!(sent[0], (0, bend_range(96)));
    assert_eq!(sent.len(), 2, "{sent:?}");
    let (0, ChannelVoice::PitchBend(value)) = sent[1] else {
        panic!("the bend in the new range: {sent:?}");
    };
    assert_eq!(value.get(), 0xFFFF_FFFF);
}
