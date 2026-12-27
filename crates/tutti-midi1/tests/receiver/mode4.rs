//! Mode 4 on an instrument with one Basic Channel, what one without it does, and System Reset
//! (M1 pp.22 to 25 and 33).

use tutti_midi1::channel_mode::{Mode, NumberOfChannels};
use tutti_midi1::receiver::{Instrument, Mode4};

use super::*;

/// One instrument on Basic Channel `basic`, starting in `mode`.
fn instrument(basic: u8, mode: Mode, mode_4: Mode4) -> Config {
    let one = Instrument::new(channel(basic))
        .with_mode(mode)
        .with_mode_4(mode_4);
    POLY.with_basic_channels(BasicChannels::One(one))
}

fn voices(count: u8) -> Mode4 {
    Mode4::Voices(NumberOfChannels::new(count).unwrap())
}

/// The channels whose voice messages `rig` reads.
fn read(rig: &Rig) -> Vec<u8> {
    (0..16)
        .filter(|&on| rig.receiver.voice_channel(channel(on)) == Some(channel(on)))
        .collect()
}

/// A rig on Basic Channel 2 in Omni Off, Poly, asked for Mode 4 with `m` channels.
fn asked(mode_4: Mode4, m: u8) -> Rig {
    let mut rig = Rig::new(instrument(2, Mode::OmniOffPoly, mode_4));
    rig.control_change(2, 126, m);
    rig
}

/// M1 p.22: the channels N to N+M-1, none above 16, each drive a voice of their own, one note
/// at a time. M above the voices reads a channel for each voice.
///
/// Spec: m1/rx/mode4-channel-range
#[test]
fn mode_4_reads_m_channels_from_the_basic_channel() {
    let mut rig = asked(voices(16), 3);
    assert_eq!(read(&rig), [2, 3, 4]);
    assert_eq!(rig.note_on(3, 60), [start(1, 3, 60)]);
    assert_eq!(rig.note_on(4, 60), [start(2, 4, 60)]);
    assert!(matches!(
        rig.note_on(3, 64)[..],
        [Event::Retarget { from: 1, .. }]
    ));
    assert_eq!(rig.note_on(5, 60), []);
    assert_eq!(rig.note_on(1, 60), []);

    assert_eq!(read(&asked(voices(2), 8)), [2, 3]);

    let mut rig = Rig::new(instrument(14, Mode::OmniOffPoly, voices(16)));
    rig.control_change(14, 126, 8);
    assert_eq!(read(&rig), [14, 15]);
}

/// M1 p.22: an M of 0 is one channel for each voice from N up to 16.
///
/// Spec: m1/rx/mode4-m-zero
#[test]
fn an_m_of_0_is_a_channel_for_each_voice() {
    assert_eq!(read(&asked(voices(4), 0)), [2, 3, 4, 5]);
    assert_eq!(read(&asked(voices(16), 0)), (2..16).collect::<Vec<_>>());
    // An instrument that powers up in Mode 4 reads them all.
    let rig = Rig::new(instrument(2, Mode::OmniOffMono, voices(3)));
    assert_eq!(read(&rig), [2, 3, 4]);
}

/// M1 pp.24 and 25: in Mode 4, All Notes Off ends the notes of the channel it came on alone,
/// and so do Reset All Controllers and All Sound Off with what is theirs. A mode message is
/// read on the Basic Channel alone, and ends the notes of every channel.
///
/// Spec: m1/rx/all-notes-off-mode-4
#[test]
fn all_notes_off_in_mode_4_is_for_its_own_channel() {
    let mut rig = asked(voices(16), 3);
    rig.note_on(2, 60);
    rig.note_on(3, 60);
    rig.note_on(4, 60);
    assert_eq!(rig.control_change(3, 123, 0), [release_without_note_off(2)]);
    assert_eq!(rig.control_change(5, 123, 0), []);
    rig.control_change(4, 64, 127);
    rig.control_change(2, 64, 127);
    rig.control_change(4, 121, 0);
    assert!(!rig.receiver.is_damper_down(channel(4)));
    assert!(rig.receiver.is_damper_down(channel(2)));
    assert_eq!(rig.control_change(4, 120, 0), [Event::Stop(3)]);
    assert_eq!(rig.control_change(3, 127, 0), []);
    assert_eq!(rig.receiver.mode(channel(2)), Mode::OmniOffMono);
    rig.control_change(2, 64, 0);
    rig.note_on(3, 62);
    assert_eq!(
        rig.control_change(2, 127, 0),
        [release_without_note_off(1), release_without_note_off(4)]
    );
    assert_eq!(read(&rig), [2]);
}

/// M1 p.23: an instrument without Mode 4 asked for it changes to Omni On, Poly, or to Omni On,
/// Mono when M is 1, and plays what comes on any channel. One that ignores the message is as
/// it was, its notes too.
///
/// Spec: m1/rx/unimplemented-mode-fallback
#[test]
fn a_mode_4_it_has_not_is_an_alternate_mode_or_nothing() {
    for (m, mode) in [
        (0, Mode::OmniOnPoly),
        (1, Mode::OmniOnMono),
        (2, Mode::OmniOnPoly),
    ] {
        let mut rig = asked(Mode4::Alternate, m);
        assert_eq!(rig.receiver.mode(channel(2)), mode, "M = {m}");
        assert!(rig.receiver.is_fallen_back(channel(2)));
        assert_eq!(rig.note_on(9, 60), [start(1, 2, 60)]);
    }

    let mut rig = Rig::new(instrument(2, Mode::OmniOffPoly, Mode4::Ignored));
    rig.note_on(2, 60);
    assert_eq!(rig.control_change(2, 126, 2), []);
    assert_eq!(rig.receiver.mode(channel(2)), Mode::OmniOffPoly);
    assert!(!rig.receiver.is_fallen_back(channel(2)));
    let mut settings = rig.receiver.mode_settings(channel(2));
    settings.mono = NumberOfChannels::new(2);
    assert_eq!(rig.receiver.set_mode_settings(channel(2), settings), []);
    assert_eq!(rig.receiver.mode(channel(2)), Mode::OmniOffPoly);

    // In Omni On, Mono an Omni Off asks for Mode 4 too.
    let mut rig = Rig::new(instrument(2, Mode::OmniOnMono, Mode4::Ignored));
    assert_eq!(rig.control_change(2, 124, 0), []);
    assert_eq!(rig.receiver.mode(channel(2)), Mode::OmniOnMono);

    let rig = Rig::new(instrument(2, Mode::OmniOffMono, Mode4::Alternate));
    assert_eq!(rig.receiver.mode(channel(2)), Mode::OmniOnPoly);
}

/// M1 p.23: fallen back to Omni On, the receiver stays there through an Omni Off until a Poly
/// message arrives, which leads to Omni Off, Poly. A checkpoint keeps what was asked.
///
/// Spec: m1/rx/fallback-keeps-omni
#[test]
fn a_fallen_back_receiver_keeps_omni_until_a_poly_message() {
    let mut rig = asked(Mode4::Alternate, 2);
    rig.control_change(2, 124, 0);
    assert_eq!(rig.receiver.mode(channel(2)), Mode::OmniOnPoly);
    let saved = rig.receiver.checkpoint();
    rig.control_change(2, 127, 0);
    assert_eq!(rig.receiver.mode(channel(2)), Mode::OmniOffPoly);
    assert!(!rig.receiver.is_fallen_back(channel(2)));
    rig.receiver.restore(&saved);
    assert_eq!(rig.receiver.mode(channel(2)), Mode::OmniOnPoly);
    assert!(rig.receiver.is_fallen_back(channel(2)));

    // Fallen back with M of 1, a Mono On with M of 3 is a new request: the Omni flag it is
    // read under is off.
    let mut rig = asked(Mode4::Alternate, 1);
    rig.control_change(2, 126, 3);
    assert_eq!(rig.receiver.mode(channel(2)), Mode::OmniOnPoly);

    // Omni On, then Mono with M of 2, which Omni On ignores; the Omni Off after it asks for
    // Mode 4 with one channel.
    let mut rig = Rig::new(instrument(2, Mode::OmniOnPoly, Mode4::Alternate));
    rig.control_change(2, 126, 2);
    assert!(!rig.receiver.is_fallen_back(channel(2)));
    rig.control_change(2, 124, 0);
    assert_eq!(rig.receiver.mode(channel(2)), Mode::OmniOnMono);
    assert!(rig.receiver.is_fallen_back(channel(2)));
}

/// M1 p.33: a System Reset returns to the power-up condition, which for the instrument p.21
/// recommends is Omni On, Poly. One that powers up otherwise returns to that.
///
/// Spec: m1/rx/system-reset-omni-poly
#[test]
fn a_reset_returns_to_the_power_up_mode() {
    let one = Instrument::new(channel(2));
    let mut rig = Rig::new(POLY.with_basic_channels(BasicChannels::One(one)));
    rig.control_change(2, 124, 0);
    rig.control_change(2, 126, 1);
    assert_eq!(rig.receiver.mode(channel(2)), Mode::OmniOffMono);
    rig.receiver.reset();
    assert_eq!(rig.receiver.mode(channel(2)), Mode::OmniOnPoly);

    let mut rig = Rig::new(instrument(2, Mode::OmniOffPoly, voices(16)));
    rig.control_change(2, 125, 0);
    rig.receiver.reset();
    assert_eq!(rig.receiver.mode(channel(2)), Mode::OmniOffPoly);
}

/// M1 p.33: a System Reset turns every voice off, a released one and a taken-over one too.
///
/// Spec: m1/rx/system-reset-voices-off
#[test]
fn a_reset_stops_every_sound() {
    let mut rig = Rig::new(MONO);
    rig.note_on(0, 60);
    rig.note_on(0, 62);
    rig.note_on(1, 64);
    rig.note_off(1, 64);
    rig.control_change(2, 64, 127);
    rig.note_on(2, 65);
    let mut stopped: Vec<_> = rig
        .receiver
        .reset()
        .iter()
        .map(|event| match event {
            Event::Stop(id) => *id,
            other => panic!("{other:?}"),
        })
        .collect();
    stopped.sort_unstable();
    assert_eq!(stopped, [1, 2, 3, 4]);
    assert_eq!(rig.sounding(), 0);
    assert!(!rig.receiver.is_damper_down(channel(2)));
}

/// What the instrument does, beside what it was asked: M cut to its voices and to channel 16, and
/// the mode it takes where it has not the one asked (pp. 22 and 23).
#[test]
fn the_mode_settings_in_use_count_the_channels_it_reads() {
    let count = |basic: u8, mode_4: Mode4, m: u8| {
        let mut rig = Rig::new(instrument(basic, Mode::OmniOffPoly, mode_4));
        rig.control_change(basic, 126, m);
        let settings = rig.receiver.mode_settings_in_use(channel(basic));
        (settings.omni, settings.mono.map(NumberOfChannels::get))
    };
    assert_eq!(count(0, voices(4), 3), (false, Some(3)));
    assert_eq!(count(0, voices(4), 7), (false, Some(4)));
    assert_eq!(count(0, voices(4), 0), (false, Some(4)));
    assert_eq!(count(14, voices(16), 5), (false, Some(2)));
    // Without Mode 4 it takes Omni On: Mono for an M of 1, else Poly.
    assert_eq!(count(0, Mode4::Alternate, 1), (true, Some(1)));
    assert_eq!(count(0, Mode4::Alternate, 2), (true, None));
    // With Omni on, M is ignored.
    let mut rig = Rig::new(instrument(0, Mode::OmniOnPoly, voices(4)));
    rig.control_change(0, 126, 3);
    let settings = rig.receiver.mode_settings_in_use(channel(0));
    assert_eq!(settings.mono.map(NumberOfChannels::get), Some(1));
}

/// The controllers a receiver without the mode asked for ignores (p. 23): Table III's continuous
/// ones, without Bank Select (0 and 32) and Data Entry (6 and 38), which carry choices.
#[test]
fn the_continuous_controllers_are_those_of_table_iii() {
    let found: Vec<u8> = (0..128)
        .filter(|&number| ControllerNumber::new(number).unwrap().is_continuous())
        .collect();
    let expected: Vec<u8> = (1..=5)
        .chain(7..=31)
        .chain(33..=37)
        .chain(39..=63)
        .chain(70..=79)
        .chain(91..=95)
        .collect();
    assert_eq!(found, expected);
}
