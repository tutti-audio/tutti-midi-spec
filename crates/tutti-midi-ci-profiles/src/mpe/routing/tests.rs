use super::*;
use tutti_midi1::{U7, channel_voice::NoteNumber, parameter_number::Rpn};
use tutti_mpe::{profile, zone::MemberCount};
use tutti_ump::midi2;
use tutti_ump::midi2::Attribute;
use tutti_ump::{midi2::BendValue, midi2::ControlValue, midi2::Velocity};

fn ch(n: u8) -> MidiChannel {
    MidiChannel::new(n).unwrap()
}

/// Channels 1 to 4 of a zone: the Manager on Channel 1 and Members on 2 to 4.
fn routing(response: ChannelResponse) -> MessagesUsed {
    MessagesUsed::new(
        profile::Zone::new(ch(0), MemberCount::new(3).unwrap()).unwrap(),
        response,
    )
}

const M: Requirement = Requirement::Mandatory;
const O: Requirement = Requirement::Optional;
const P: Requirement = Requirement::Prohibited;
const U: Requirement = Requirement::Undefined;

fn cc(controller: ControllerNumber) -> midi2::ChannelVoice {
    midi2::ChannelVoice::control_change(controller, ControlValue::MIN)
}

fn rpn(bank: u8, index: u8) -> midi2::ChannelVoice {
    midi2::ChannelVoice::RegisteredController {
        controller: Rpn::new(U7::new(bank).unwrap(), U7::new(index).unwrap()),
        value: ControlValue::MIN,
    }
}

fn note_on() -> midi2::ChannelVoice {
    midi2::ChannelVoice::note_on(NoteNumber::new(60).unwrap(), Velocity::new(0x8000))
}

/// M2-120 Table 15, one row per message: Manager Tx, Manager Rx, Member Tx, Member Rx. The rows
/// that depend on the Channel Response (Program Change and Bank Select on a Member) are below.
/// Spec: m2-120/3.5#1, m2-120/4.3#2, m2-120/4.4#2, m2-120/4.5#3, m2-120/4.7#4, m2-120/4.7#5,
/// m2-120/4.7#7, m2-120/4.7#8, m2-120/4.7#9, m2-120/4.7#10, m2-120/4.7#11, m2-120/4.7#12,
/// m2-120/4.7#13, m2-120/4.7#14, m2-120/4.7#15, m2-120/4.7#16
#[test]
fn table_15_is_the_requirement_of_each_message_on_each_channel() {
    let rows: [(midi2::ChannelVoice, [Requirement; 4]); 14] = [
        (rpn(0, 0), [O, M, P, P]),
        (
            midi2::ChannelVoice::PitchBend(BendValue::CENTER),
            [O, M, O, M],
        ),
        (
            midi2::ChannelVoice::ChannelPressure(ControlValue::MIN),
            [O, M, O, M],
        ),
        (rpn(0x20, 0x20), [O, M, O, M]),
        (cc(ControllerNumber::SOUND_CONTROLLER_5), [O, M, O, M]),
        (rpn(0x20, 0x21), [O, M, O, M]),
        (
            cc(ControllerNumber::ALL_SOUND_OFF),
            [O, Requirement::Recommended, O, Requirement::Recommended],
        ),
        (cc(ControllerNumber::RESET_ALL_CONTROLLERS), [O, M, P, P]),
        (cc(ControllerNumber::ALL_NOTES_OFF), [O, M, P, P]),
        (cc(ControllerNumber::OMNI_MODE_OFF), [P, P, P, P]),
        (cc(ControllerNumber::OMNI_MODE_ON), [P, P, P, P]),
        (cc(ControllerNumber::MONO_MODE_ON), [P, P, P, P]),
        (cc(ControllerNumber::POLY_MODE_ON), [P, P, P, P]),
        (note_on(), [U, U, M, M]),
    ];
    let routing = routing(ChannelResponse::Polyphonic);
    for (voice, [mgr_tx, mgr_rx, mem_tx, mem_rx]) in rows {
        let message = Message::from(voice);
        let at = |role, direction| routing.requirement(role, direction, message);
        assert_eq!(at(Role::Manager, Direction::Transmit), mgr_tx, "{voice:?}");
        assert_eq!(at(Role::Manager, Direction::Receive), mgr_rx, "{voice:?}");
        assert_eq!(at(Role::Member, Direction::Transmit), mem_tx, "{voice:?}");
        assert_eq!(at(Role::Member, Direction::Receive), mem_rx, "{voice:?}");
    }
}

/// M2-120 §4.6: with a polyphonic response Program Change and Bank Select go on the Manager
/// Channel and a Member Channel neither takes nor sends them; with a monophonic one a Member
/// Channel may. The Manager Channel's are optional to send and mandatory to answer either way.
/// Spec: m2-120/4.6#1, m2-120/4.6#2, m2-120/4.6#3, m2-120/4.6#4, m2-120/rx/program-change
#[test]
fn program_change_and_bank_select_on_a_member_depend_on_the_channel_response() {
    let program = midi2::ChannelVoice::ProgramChange {
        program: U7::MIN,
        bank: None,
    };
    for voice in [
        program,
        cc(ControllerNumber::BANK_SELECT),
        cc(ControllerNumber::BANK_SELECT_LSB),
    ] {
        let poly = routing(ChannelResponse::Polyphonic);
        let mono = routing(ChannelResponse::Monophonic);
        assert_eq!(poly.sender_requirement(ch(0), voice), Some(O));
        assert_eq!(poly.sender_requirement(ch(1), voice), Some(P));
        assert_eq!(poly.receiver_reach(ch(0), voice), Some(Reach::AllNotes));
        assert_eq!(poly.receiver_reach(ch(1), voice), None);
        assert_eq!(mono.sender_requirement(ch(1), voice), Some(O));
        assert_eq!(mono.receiver_reach(ch(0), voice), Some(Reach::AllNotes));
        assert_eq!(
            mono.receiver_reach(ch(1), voice),
            Some(Reach::MemberNotes(ch(1)))
        );
        let manager = poly.requirement(Role::Manager, Direction::Receive, Message::from(voice));
        assert_eq!(manager, M);
    }
}

/// M2-120 §4.1: Damper Pedal, Course Tuning and Fine Tuning are sent only on the Manager Channel
/// and ignored on a Member Channel.
/// Spec: m2-120/4.1#1, m2-120/4.1#2
#[test]
fn manager_only_messages_are_sent_on_the_manager_and_ignored_on_a_member() {
    let routing = routing(ChannelResponse::Polyphonic);
    for voice in [cc(ControllerNumber::DAMPER_PEDAL), rpn(0, 1), rpn(0, 2)] {
        assert_eq!(
            routing.sender_requirement(ch(0), voice),
            Some(Requirement::Recommended)
        );
        assert_eq!(
            routing.sender_requirement(ch(2), voice),
            Some(Requirement::Discouraged)
        );
        assert_eq!(routing.receiver_reach(ch(0), voice), Some(Reach::AllNotes));
        assert_eq!(routing.receiver_reach(ch(2), voice), None, "{voice:?}");
    }
    assert_eq!(
        Message::from(cc(ControllerNumber::DAMPER_PEDAL)),
        Message::DamperPedal
    );
    assert_eq!(Message::from(rpn(0, 1)), Message::FineTuning);
    assert_eq!(Message::from(rpn(0, 2)), Message::CoarseTuning);
}

/// M2-120 §4.2, §4.3: Pitch Bend, Channel Pressure and Control Change 74 (and the bipolar
/// controllers) are answered on both kinds of Channel: a Manager Channel's reaches every note, and
/// a Member Channel's the notes of that Channel, which a released note stops following.
/// Spec: m2-120/4.2#1, m2-120/4.3#2, m2-120/4.3#4, m2-120/4.4#2, m2-120/4.5#3
#[test]
fn a_manager_message_reaches_all_notes_and_a_member_message_its_channels_notes() {
    let routing = routing(ChannelResponse::Polyphonic);
    for voice in [
        midi2::ChannelVoice::PitchBend(BendValue::CENTER),
        midi2::ChannelVoice::ChannelPressure(ControlValue::MIN),
        cc(ControllerNumber::SOUND_CONTROLLER_5),
        rpn(0x20, 0x20),
        rpn(0x20, 0x21),
    ] {
        assert_eq!(routing.receiver_reach(ch(0), voice), Some(Reach::AllNotes));
        assert_eq!(
            routing.receiver_reach(ch(3), voice),
            Some(Reach::MemberNotes(ch(3)))
        );
    }
    assert!(Reach::AllNotes.affects_released_notes());
    assert!(!Reach::MemberNotes(ch(3)).affects_released_notes());
}

/// M2-120 §4.7: All Sounds Off is answered on both kinds of Channel, and Reset All Controllers
/// and All Notes Off on the Manager Channel only; Omni and Mono/Poly are never answered.
/// Spec: m2-120/4.7#2, m2-120/4.7#4, m2-120/4.7#5, m2-120/4.7#7, m2-120/4.7#8, m2-120/rx/mode-messages
#[test]
fn mode_messages_are_answered_where_section_4_7_says() {
    let routing = routing(ChannelResponse::Polyphonic);
    let sounds_off = cc(ControllerNumber::ALL_SOUND_OFF);
    assert!(routing.receiver_reach(ch(0), sounds_off).is_some());
    assert!(routing.receiver_reach(ch(1), sounds_off).is_some());
    for voice in [
        cc(ControllerNumber::RESET_ALL_CONTROLLERS),
        cc(ControllerNumber::ALL_NOTES_OFF),
    ] {
        assert!(routing.receiver_reach(ch(0), voice).is_some());
        assert_eq!(routing.receiver_reach(ch(1), voice), None);
    }
    for mode in [124, 125, 126, 127] {
        let voice = cc(ControllerNumber::new(mode).unwrap());
        for channel in 0..4 {
            assert_eq!(
                routing.receiver_reach(ch(channel), voice),
                None,
                "CC#{mode}"
            );
            assert_eq!(
                routing.sender_requirement(ch(channel), voice),
                Some(P),
                "CC#{mode}"
            );
        }
    }
}

/// M2-120 §4.10, §4.11: the Profile does not define the response to Polyphonic Key Pressure or
/// to a MIDI 2 Per-Note Controller, and a message outside the Profile's list is no one's.
/// Spec: m2-120/4.10#1, m2-120/4.11#1
#[test]
fn key_pressure_and_per_note_controllers_are_undefined() {
    let routing = routing(ChannelResponse::Polyphonic);
    let key_pressure = midi2::ChannelVoice::PolyPressure {
        note: NoteNumber::new(60).unwrap(),
        value: ControlValue::MIN,
    };
    let per_note = midi2::ChannelVoice::PerNotePitchBend {
        note: NoteNumber::new(60).unwrap(),
        value: BendValue::CENTER,
    };
    assert_eq!(Message::from(key_pressure), Message::PolyphonicKeyPressure);
    assert_eq!(Message::from(per_note), Message::PerNoteController);
    for voice in [
        key_pressure,
        per_note,
        cc(ControllerNumber::MODULATION_WHEEL),
    ] {
        for channel in [0, 1] {
            assert_eq!(
                routing.sender_requirement(ch(channel), voice),
                Some(U),
                "{voice:?}"
            );
            assert_eq!(
                routing.receiver_reach(ch(channel), voice),
                None,
                "{voice:?}"
            );
        }
    }
}

#[test]
fn a_channel_outside_the_zone_has_no_role() {
    let routing = routing(ChannelResponse::Polyphonic);
    assert_eq!(routing.role(ch(0)), Some(Role::Manager));
    assert_eq!(routing.role(ch(3)), Some(Role::Member));
    assert_eq!(routing.role(ch(4)), None);
    let voice = midi2::ChannelVoice::PitchBend(BendValue::CENTER);
    assert_eq!(routing.sender_requirement(ch(4), voice), None);
    assert_eq!(routing.receiver_reach(ch(4), voice), None);
    let on = midi2::ChannelVoice::NoteOn {
        note: NoteNumber::new(60).unwrap(),
        velocity: Velocity::new(1),
        attribute: Attribute::NoAttributeData,
    };
    assert_eq!(
        routing.receiver_reach(ch(1), on),
        Some(Reach::MemberNotes(ch(1)))
    );
    assert_eq!(routing.receiver_reach(ch(0), on), None);
}
