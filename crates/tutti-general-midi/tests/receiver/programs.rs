//! The bank and program each channel plays (GM2 sections 3.2 and 3.3.1).

use tutti_general_midi::receiver::Program;
use tutti_midi1::channel_voice::Message;

use super::*;

fn program(msb: U7, lsb: u8, number: u8) -> Program {
    Program {
        bank: Bank { msb, lsb: u7(lsb) },
        number: u7(number),
    }
}

fn select(program: u8, msb: U7, lsb: u8) -> ChannelVoice {
    ChannelVoice::ProgramChange {
        program: u7(program),
        bank: Some(Bank { msb, lsb: u7(lsb) }),
    }
}

/// GM2 sections 3.2 and 3.3.1: program 00H of bank 79H/00H on every channel but 10, whose
/// default is 78H/00H, and again after GM2 System On.
///
/// Spec: gm2/rx/program-change, gm2/rx/bank-select, gm2/rx/rhythm-channels, dls-2.2/1.4.6#5,
/// dls-2.2/1.4.6#6
#[test]
fn channels_start_at_the_default_bank_and_program_of_their_role() {
    let defaults = |rig: &Rig| {
        for on in 0..16 {
            let msb = if on == 9 {
                PERCUSSION_BANK
            } else {
                SOUND_SET_BANK
            };
            let got = rig.receiver.program(channel(on));
            assert_eq!(got, program(msb, 0, 0), "channel {on}");
        }
    };
    let mut rig = Rig::new(config());
    defaults(&rig);
    for on in [0, 9, 10] {
        rig.send(on, select(5, PERCUSSION_BANK, 2));
    }
    rig.universal(ALL, general_midi(gm::Mode::Level2SystemOn));
    defaults(&rig);
}

/// GM2 section 3.3.1: a MIDI 1.0 sender's CC 0 (the MSB) and CC 32 (the LSB) change nothing
/// until the Program Change, which takes both; a later Program Change with neither keeps them.
///
/// Spec: gm2/rx/bank-select, gm2/rx/program-change, m1/p.13#8, m1/p.13#9, m1/p.13#10,
/// dls-2.2/1.4.6#1, m2-113/b#1
#[test]
fn a_bank_select_is_taken_with_its_msb_and_lsb_at_the_program_change() {
    let mut rig = Rig::new(config());
    let cc = |controller, value| Message::ControlChange {
        controller: ControllerNumber::new(controller).unwrap(),
        value: u7(value),
    };
    let send = |rig: &mut Rig, message| {
        if let Some(voice) = rig.receiver.translate(channel(10), message) {
            rig.send(10, voice);
        }
        rig.receiver.program(channel(10))
    };
    let start = program(SOUND_SET_BANK, 0, 0);
    assert_eq!(send(&mut rig, cc(0, 0x78)), start);
    assert_eq!(send(&mut rig, cc(32, 3)), start);
    assert_eq!(
        send(&mut rig, Message::ProgramChange(u7(25))),
        program(PERCUSSION_BANK, 3, 25)
    );
    assert_eq!(
        send(&mut rig, Message::ProgramChange(u7(40))),
        program(PERCUSSION_BANK, 3, 40)
    );
}

/// GM2 sections 2.4 and 3.3.1: the MSB is the role's. A channel that does not switch keeps its
/// set whatever bank comes, and a Sound Set bank on it, when it is a Rhythm Channel, leaves its
/// Drum Set.
///
/// Spec: gm2/rx/bank-select, gm2/rx/rhythm-channels
#[test]
fn the_bank_msb_follows_the_role() {
    let mut rig = Rig::new(config());
    rig.send(0, select(7, PERCUSSION_BANK, 1));
    assert_eq!(
        rig.receiver.program(channel(0)),
        program(SOUND_SET_BANK, 1, 7)
    );
    rig.send(0, select(8, U7::MIN, 2));
    assert_eq!(
        rig.receiver.program(channel(0)),
        program(SOUND_SET_BANK, 2, 8)
    );

    let none = Level2::new().with_switchable_channels(Set::EMPTY);
    let fixed = only(GeneralMidi::Level2(none));
    let mut rig = Rig::new(fixed);
    rig.send(9, select(16, PERCUSSION_BANK, 0));
    rig.send(9, select(40, SOUND_SET_BANK, 4));
    assert_eq!(
        rig.receiver.program(channel(9)),
        program(PERCUSSION_BANK, 0, 16)
    );

    rig.receiver.set_role(channel(9), Role::Melody);
    assert_eq!(
        rig.receiver.program(channel(9)),
        program(SOUND_SET_BANK, 0, 16)
    );
}
