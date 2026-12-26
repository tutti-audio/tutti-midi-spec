//! Record, rehearse, record-pause, the tracks and the monitor fields.
//!
//! The device has audio tracks 1 to 3 and video. In a track bitmap the first byte holds video
//! (`01`), track 1 (`20`) and track 2 (`40`), and the second track 3 (`01`). RECORD STATUS is
//! `4D 01 ss` with the activity in the low four bits of `ss` and No Tracks Active in bit 6.

use tutti_machine_control::{Config, ControlledDevice, Motion, Output, RecordCommand, Recording};
use tutti_universal_sysex::machine_control::{
    AudioTrack, Direction, InformationField, RecordActivity, Speed, StandardTrackBitmap, Track,
};
use tutti_universal_sysex::mtc::{Moment, Rate};

use crate::rig::{at, config, device_id, error_code, outputs, read_field, send, speed};

const STOP: u8 = 0x01;
const PLAY: u8 = 0x02;
const DEFERRED_PLAY: u8 = 0x03;
const FAST_FORWARD: u8 = 0x04;
const REWIND: u8 = 0x05;
const STROBE: u8 = 0x06;
const EXIT: u8 = 0x07;
const RECORD_PAUSE: u8 = 0x08;
const PAUSE: u8 = 0x09;
const EJECT: u8 = 0x0A;
const MMC_RESET: u8 = 0x0D;

/// Record modes: ATR record, assemble, rehearse and crash record.
const INSERT: u8 = 0x01;
const ASSEMBLE: u8 = 0x02;
const REHEARSE: u8 = 0x04;
const CRASH: u8 = 0x05;

fn bitmap(tracks: &[u16]) -> StandardTrackBitmap {
    tracks
        .iter()
        .map(|&number| Track::Audio(AudioTrack::new(number).unwrap()))
        .fold(StandardTrackBitmap::NONE, StandardTrackBitmap::with)
}

fn all() -> StandardTrackBitmap {
    bitmap(&[1, 2, 3]).with(Track::Video)
}

fn taped() -> Config {
    config().with_tracks(all())
}

fn run(device: &mut ControlledDevice, commands: &[u8]) -> Vec<Output> {
    send(device, commands).unwrap();
    outputs(device)
}

/// A device with tracks 1 and 3 ready and the record mode `mode`.
fn armed(mode: u8) -> ControlledDevice {
    let mut device = ControlledDevice::new(taped());
    run(&mut device, &[0x40, 0x03, 0x4C, 0x01, mode]);
    run(&mut device, &[0x40, 0x04, 0x4F, 0x02, 0x20, 0x01]);
    device
}

/// The transport moves at play speed.
fn roll(device: &mut ControlledDevice) {
    let position = Moment::wrapping(Rate::Fps30, 100.0);
    device.set_position(position, Speed::PLAY, at(0));
}

/// A device that plays, with tracks 1 and 3 in record.
fn recording() -> ControlledDevice {
    let mut device = armed(INSERT);
    run(&mut device, &[PLAY]);
    roll(&mut device);
    run(&mut device, &[STROBE]);
    device
}

fn now(activity: RecordActivity, tracks: StandardTrackBitmap) -> Output {
    Output::Record(Recording { activity, tracks })
}

fn inserting() -> Output {
    now(RecordActivity::Recording, bitmap(&[1, 3]))
}

fn idle() -> Output {
    now(RecordActivity::None, StandardTrackBitmap::NONE)
}

fn record_paused() -> Output {
    now(RecordActivity::RecordPause, StandardTrackBitmap::NONE)
}

/// The activity RECORD STATUS reports.
fn status(device: &mut ControlledDevice) -> u8 {
    let field = read_field(device, 0x4D);
    assert_eq!(field[..2], [0x4D, 0x01]);
    field[2]
}

/// In play a strobe puts the ready tracks in record, before the play motion is reached too, and
/// changes neither mode nor speed. A second takes out those no longer ready.
///
/// Spec: rp-013/p.60#5, rp-013/p.21#4, rp-013/p.21#5, rp-013/p.22#7, rp-013/p.22#11, rp-013/p.60#3,
/// rp-013/p.61#2, rp-013/p.61#7, rp-013/p.61#8, rp-013/p.62#1
#[test]
fn a_strobe_in_play_records_the_ready_tracks() {
    let mut device = armed(INSERT);
    run(&mut device, &[PLAY]);
    // The transport has not yet moved.
    assert_eq!(run(&mut device, &[STROBE]), [inserting()]);
    assert_eq!(status(&mut device), 0x01);
    assert_eq!(read_field(&mut device, 0x4E), [0x4E, 0x02, 0x20, 0x01]);
    // Readying track 2 alone records nothing until the next strobe.
    assert_eq!(
        run(&mut device, &[0x40, 0x03, 0x4F, 0x01, 0x40]),
        [Output::Setting(InformationField::TrackRecordReady(bitmap(
            &[2]
        )))]
    );
    assert_eq!(read_field(&mut device, 0x4E), [0x4E, 0x02, 0x20, 0x01]);
    assert_eq!(
        run(&mut device, &[STROBE]),
        [now(RecordActivity::Recording, bitmap(&[2]))]
    );
}

/// With no track ready, or with record disabled, a strobe records nothing; from a stop it still
/// plays.
///
/// Spec: rp-013/p.22#4, rp-013/p.22#6, rp-013/p.60#2
#[test]
fn a_strobe_with_nothing_to_record_only_plays() {
    for mut device in [ControlledDevice::new(taped()), armed(0x00)] {
        run(&mut device, &[STOP]);
        assert_eq!(run(&mut device, &[STROBE]), [Output::Move(Motion::Play)]);
        assert_eq!(status(&mut device), 0x00);
    }
}

/// From a complete stop after STOP or PAUSE a strobe plays and records. While winding, or before
/// the transport stands, or with a LOCATE as the last process, it does nothing.
///
/// Spec: rp-013/p.22#1, rp-013/p.22#3
#[test]
fn a_strobe_starts_play_only_from_a_complete_stop() {
    for stop in [STOP, PAUSE] {
        let mut device = armed(INSERT);
        run(&mut device, &[stop]);
        assert_eq!(
            run(&mut device, &[STROBE]),
            [Output::Move(Motion::Play), inserting()]
        );
    }
    let mut winding = armed(INSERT);
    run(&mut winding, &[FAST_FORWARD]);
    assert_eq!(run(&mut winding, &[STROBE]), []);

    let mut stopping = armed(INSERT);
    roll(&mut stopping);
    run(&mut stopping, &[STOP]);
    assert_eq!(run(&mut stopping, &[STROBE]), []);

    let mut located = armed(INSERT);
    let locate = [0x44, 0x06, 0x01, 0x60, 0x00, 0x00, 0x00, 0x00];
    run(&mut located, &locate);
    located.set_position(Moment::wrapping(Rate::Fps30, 0.0), Speed::STOPPED, at(0));
    outputs(&mut located);
    assert_eq!(run(&mut located, &[STROBE]), []);
}

/// RECORD STROBE VARIABLE records under the same conditions, and from a stop plays at its speed.
///
/// Spec: rp-013/p.41#3, rp-013/p.41#4
#[test]
fn a_variable_strobe_plays_at_its_speed_from_a_stop() {
    let half = speed(Direction::Forward, 0x2000);
    let strobe = [0x55, 0x03, 0x00, 0x40, 0x00];
    let mut device = armed(INSERT);
    run(&mut device, &[STOP]);
    assert_eq!(
        run(&mut device, &strobe),
        [Output::Move(Motion::VariablePlay(half)), inserting()]
    );
    let mut playing = armed(REHEARSE);
    run(&mut playing, &[PLAY]);
    assert_eq!(
        run(&mut playing, &strobe),
        [now(RecordActivity::Rehearsing, bitmap(&[1, 3]))]
    );
}

/// Each record mode shows in RECORD STATUS; assemble and crash record take every track whatever
/// is ready, and leave the ready tracks as they are.
///
/// Spec: rp-013/p.60#7, rp-013/p.60#9, rp-013/p.60#10, rp-013/p.61#5
#[test]
fn assemble_and_crash_record_take_every_track() {
    for (mode, activity, code) in [
        (ASSEMBLE, RecordActivity::Assembling, 0x02),
        (CRASH, RecordActivity::CrashRecording, 0x05),
    ] {
        let mut device = armed(mode);
        run(&mut device, &[PLAY]);
        assert_eq!(run(&mut device, &[STROBE]), [now(activity, all())]);
        assert_eq!(status(&mut device), code);
        assert_eq!(read_field(&mut device, 0x4E), [0x4E, 0x02, 0x61, 0x01]);
        assert_eq!(read_field(&mut device, 0x4F), [0x4F, 0x02, 0x20, 0x01]);
    }
    let mut insert = recording();
    assert_eq!(status(&mut insert), 0x01);
    let mut rehearse = armed(REHEARSE);
    run(&mut rehearse, &[PLAY, STROBE]);
    assert_eq!(status(&mut rehearse), 0x04);
}

/// RECORD EXIT, and every command that winds, stops or ejects, takes the tracks out. The plays
/// leave them in.
///
/// Spec: rp-013/p.20#2, rp-013/p.20#3, rp-013/p.23#1
#[test]
fn what_takes_tracks_out_of_record() {
    let search: &[u8] = &[0x46, 0x03, 0x01, 0x00, 0x00];
    let shuttle: &[u8] = &[0x47, 0x03, 0x01, 0x00, 0x00];
    let out: [&[u8]; 7] = [
        &[EXIT],
        &[STOP],
        &[FAST_FORWARD],
        &[REWIND],
        &[EJECT],
        search,
        shuttle,
    ];
    for commands in out {
        let mut device = recording();
        assert!(
            run(&mut device, commands).contains(&idle()),
            "{commands:02X?}"
        );
        assert_eq!(status(&mut device), 0x00);
    }
    let variable: &[u8] = &[0x45, 0x03, 0x01, 0x00, 0x00];
    for commands in [&[PLAY], &[DEFERRED_PLAY], variable] {
        let mut device = recording();
        run(&mut device, commands);
        assert_eq!(status(&mut device), 0x01, "{commands:02X?}");
    }
    // A STOP at the device itself takes them out too.
    let mut device = recording();
    device.set_motion(Motion::Stop, at(0));
    assert_eq!(outputs(&mut device), [idle()]);
}

/// A STOP that keeps monitoring still takes the tracks out, with no record-pause.
///
/// Spec: rp-013/p.58#10
#[test]
fn a_monitoring_stop_leaves_no_record_pause() {
    let mut device = recording();
    run(&mut device, &[0x40, 0x03, 0x4A, 0x01, 0x01]);
    assert_eq!(
        run(&mut device, &[STOP]),
        [idle(), Output::Move(Motion::Stop)]
    );
}

/// PAUSE while recording enters record-pause, which the status tallies; while rehearsing it
/// leaves rehearse.
///
/// Spec: rp-013/p.23#11, rp-013/p.24#4, rp-013/p.24#5, rp-013/p.61#4
#[test]
fn pause_while_recording_is_record_pause() {
    let mut device = recording();
    assert_eq!(
        run(&mut device, &[PAUSE]),
        [record_paused(), Output::Move(Motion::Pause)]
    );
    assert_eq!(status(&mut device), 0x06 | 0x40);

    let mut rehearsing = armed(REHEARSE);
    run(&mut rehearsing, &[PLAY, STROBE]);
    assert_eq!(
        run(&mut rehearsing, &[PAUSE]),
        [idle(), Output::Move(Motion::Pause)]
    );
}

/// RECORD PAUSE is taken only after a PAUSE, which it does not wait to see achieved, and records
/// nothing.
///
/// Spec: rp-013/p.23#2, rp-013/p.23#3
#[test]
fn record_pause_is_taken_only_after_a_pause() {
    for before in [STOP, PLAY, REWIND] {
        let mut device = armed(INSERT);
        run(&mut device, &[before]);
        assert_eq!(run(&mut device, &[RECORD_PAUSE]), [], "after {before:02X}");
    }
    let mut device = armed(INSERT);
    roll(&mut device);
    run(&mut device, &[PAUSE]);
    assert_eq!(run(&mut device, &[RECORD_PAUSE]), [record_paused()]);
    assert_eq!(read_field(&mut device, 0x4E), [0x4E, 0x00]);
}

/// In record-pause, PAUSE and RECORD PAUSE change nothing, RECORD EXIT returns to PAUSE, and a
/// strobe of either kind resumes play and record.
///
/// Spec: rp-013/p.22#8, rp-013/p.23#5, rp-013/p.23#6, rp-013/p.23#7, rp-013/p.23#8,
/// rp-013/p.23#9
#[test]
fn what_commands_do_in_record_pause() {
    let paused = || {
        let mut device = recording();
        run(&mut device, &[PAUSE]);
        device
    };
    let mut device = paused();
    run(&mut device, &[PAUSE, RECORD_PAUSE]);
    assert_eq!(status(&mut device) & 0x0F, 0x06);
    assert_eq!(run(&mut device, &[EXIT]), [idle()]);
    // The last motion state is still PAUSE: `48 03 ms ..`.
    assert_eq!(read_field(&mut device, 0x48)[2], PAUSE);

    // The transport has not stopped yet: record-pause is left all the same.
    assert_eq!(
        run(&mut paused(), &[STROBE]),
        [Output::Move(Motion::Play), inserting()]
    );
    let half = speed(Direction::Forward, 0x2000);
    assert_eq!(
        run(&mut paused(), &[0x55, 0x03, 0x00, 0x40, 0x00]),
        [Output::Move(Motion::VariablePlay(half)), inserting()]
    );
}

/// Any other motion command leaves record-pause first, so no play records after it.
///
/// Spec: rp-013/p.23#10
#[test]
fn a_motion_command_leaves_record_pause() {
    let step: &[u8] = &[0x48, 0x01, 0x01];
    let locate: &[u8] = &[0x44, 0x06, 0x01, 0x60, 0x00, 0x02, 0x00, 0x00];
    for commands in [&[PLAY], &[DEFERRED_PLAY], &[STOP], step, locate] {
        let mut device = recording();
        run(&mut device, &[PAUSE]);
        assert!(
            run(&mut device, commands).contains(&idle()),
            "{commands:02X?}"
        );
    }
}

/// A LOCATE under way does not stop recording; the PAUSE it ends with is a record-pause.
///
/// Spec: rp-013/p.22#12
#[test]
fn a_motion_process_leaves_recording() {
    let mut device = recording();
    let locate = [0x44, 0x06, 0x01, 0x60, 0x00, 0x02, 0x00, 0x00];
    run(&mut device, &locate);
    assert_eq!(status(&mut device), 0x01);
    device.set_position(Moment::wrapping(Rate::Fps30, 60.0), Speed::STOPPED, at(0));
    assert_eq!(
        outputs(&mut device),
        [Output::Move(Motion::Pause), record_paused()]
    );
}

/// A WRITE of a track bitmap clears every track it leaves out, and keeps none the device does
/// not have. MASKED WRITE changes the bits of its mask.
///
/// Spec: rp-013/p.11#8
#[test]
fn track_bitmaps_hold_the_tracks_the_device_has() {
    let mut device = ControlledDevice::new(taped());
    // All seven bits of two bytes, then track 2 alone.
    run(&mut device, &[0x40, 0x04, 0x62, 0x02, 0x7D, 0x7F]);
    assert_eq!(read_field(&mut device, 0x62), [0x62, 0x02, 0x61, 0x01]);
    run(&mut device, &[0x40, 0x03, 0x62, 0x01, 0x40]);
    assert_eq!(read_field(&mut device, 0x62), [0x62, 0x01, 0x40]);
    // MASKED WRITE `41 04 name byte mask data`: track 3 in the second byte.
    let outputs = run(&mut device, &[0x41, 0x04, 0x62, 0x01, 0x03, 0x03]);
    assert_eq!(
        outputs,
        [Output::Setting(InformationField::TrackMute(bitmap(&[
            2, 3
        ])))]
    );
    assert_eq!(read_field(&mut device, 0x62), [0x62, 0x02, 0x40, 0x01]);
    for name in [0x4F, 0x52, 0x53] {
        run(&mut device, &[0x41, 0x04, name, 0x00, 0x20, 0x20]);
        assert_eq!(read_field(&mut device, name), [name, 0x01, 0x20]);
    }
}

/// Playback is synchronous at power up, repro falls back to it on a device with no repro head,
/// and a READ of a monitor field gives that setting alone.
///
/// Spec: rp-013/p.62#4, rp-013/p.62#5, rp-013/p.64#1
#[test]
fn the_monitor_fields_are_settings() {
    let repro = [0x40, 0x03, 0x50, 0x01, 0x02];
    let mut device = ControlledDevice::new(taped());
    assert_eq!(read_field(&mut device, 0x50), [0x50, 0x01, 0x00]);
    run(&mut device, &repro);
    assert_eq!(read_field(&mut device, 0x50), [0x50, 0x01, 0x00]);
    let mut headed = ControlledDevice::new(taped().with_repro_playback());
    run(&mut headed, &repro);
    assert_eq!(read_field(&mut headed, 0x50), [0x50, 0x01, 0x02]);
    // Input monitoring of track 1 does not show in TRACK SYNC MONITOR, or the other way.
    run(&mut device, &[0x40, 0x03, 0x53, 0x01, 0x20]);
    run(&mut device, &[0x40, 0x03, 0x52, 0x01, 0x40]);
    run(&mut device, &[0x40, 0x03, 0x50, 0x01, 0x01]);
    assert_eq!(read_field(&mut device, 0x53), [0x53, 0x01, 0x20]);
    assert_eq!(read_field(&mut device, 0x52), [0x52, 0x01, 0x40]);
    // RECORD MONITOR, and its local choice.
    run(&mut device, &[0x40, 0x03, 0x51, 0x01, 0x02]);
    assert_eq!(read_field(&mut device, 0x51), [0x51, 0x01, 0x02]);
    run(&mut device, &[0x40, 0x03, 0x51, 0x01, 0x7F]);
    assert_eq!(read_field(&mut device, 0x51), [0x51, 0x01, 0x00]);
}

/// MMC RESET ends the recording and clears the tracks.
#[test]
fn a_reset_ends_recording() {
    let mut device = recording();
    assert_eq!(run(&mut device, &[MMC_RESET]), [Output::Reset]);
    assert_eq!(status(&mut device), 0x00);
    assert_eq!(read_field(&mut device, 0x4F), [0x4F, 0x00]);
}

/// A device with record commands and rules of its own hands each on, whatever the transport
/// does, and keeps no track field.
#[test]
fn record_commands_are_handed_to_the_application() {
    let mut device = ControlledDevice::new(config().with_record_commands());
    let pressed = |command| Output::RecordCommand(command);
    assert_eq!(
        run(&mut device, &[FAST_FORWARD, STROBE, EXIT, RECORD_PAUSE]),
        [
            Output::Move(Motion::FastForward),
            pressed(RecordCommand::Strobe),
            pressed(RecordCommand::Exit),
            pressed(RecordCommand::Pause),
        ]
    );
    // READ of RECORD STATUS: a RESPONSE ERROR names it.
    assert_eq!(read_field(&mut device, 0x4D), [0x42, 0x01, 0x4D]);
}

/// A device with no record does not support the commands, and one with record commands alone
/// does not support MASKED WRITE.
#[test]
fn record_commands_need_record() {
    let without = config();
    let commands = Config::new(device_id(5)).with_record_commands();
    for (config, message) in [
        (without, &[STROBE][..]),
        (commands, &[0x41, 0x04, 0x4F, 0x00, 0x20, 0x20]),
    ] {
        let mut device = ControlledDevice::new(config);
        run(&mut device, &[0x40, 0x03, 0x44, 0x01, 0x7F]);
        let answers = run(&mut device, message);
        let [Output::Send(payload)] = answers[..] else {
            panic!("{answers:?}");
        };
        // Unsupported command.
        assert_eq!(error_code(&payload.as_bytes()[3..]), 0x40);
        assert_eq!(device.losses().refused, 1);
    }
}
