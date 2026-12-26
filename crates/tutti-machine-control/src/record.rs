//! Tracks, record, rehearse and record-pause, and the monitor settings (RP-013 pp.21 to 24, 41
//! and 59 to 64).

use tutti_universal_sysex::machine_control::{
    GlobalMonitor, RecordActivity, RecordMode, RecordMonitor, RecordStatus, StandardTrackBitmap,
};

use crate::motion::Motion;

/// What a device records and rehearses now, from
/// [`Output::Record`](crate::Output::Record).
///
/// Specification: RP-013 pp.21 to 23.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Recording {
    /// Whether the tracks record, how, or rehearse, or wait in record-pause.
    pub activity: RecordActivity,
    /// The tracks recording or rehearsing, none when the activity is none or record-pause.
    pub tracks: StandardTrackBitmap,
}

impl Recording {
    /// Neither recording nor rehearsing.
    const IDLE: Self = Self {
        activity: RecordActivity::None,
        tracks: StandardTrackBitmap::NONE,
    };
}

/// A record command of a device that leaves recording to the application, from
/// [`Output::RecordCommand`](crate::Output::RecordCommand).
///
/// Specification: RP-013 pp.21 and 23.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RecordCommand {
    /// RECORD STROBE.
    Strobe,
    /// RECORD EXIT.
    Exit,
    /// RECORD PAUSE.
    Pause,
}

/// The tracks of a device that keeps the record rules.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Recorder {
    /// The tracks the device has.
    available: StandardTrackBitmap,
    pub(crate) mode: RecordMode,
    pub(crate) ready: StandardTrackBitmap,
    pub(crate) sync_monitor: StandardTrackBitmap,
    pub(crate) input_monitor: StandardTrackBitmap,
    pub(crate) mute: StandardTrackBitmap,
    pub(crate) global_monitor: GlobalMonitor,
    pub(crate) record_monitor: RecordMonitor,
    recording: Recording,
}

impl Recorder {
    /// As at power up: record disabled, no track ready, synchronous playback.
    pub(crate) const fn new(available: StandardTrackBitmap) -> Self {
        Self {
            available,
            mode: RecordMode::Disabled,
            ready: StandardTrackBitmap::NONE,
            sync_monitor: StandardTrackBitmap::NONE,
            input_monitor: StandardTrackBitmap::NONE,
            mute: StandardTrackBitmap::NONE,
            global_monitor: GlobalMonitor::PlaybackSynchronous,
            record_monitor: RecordMonitor::RecordOnly,
            recording: Recording::IDLE,
        }
    }

    /// The tracks of `asked` the device has.
    pub(crate) fn has(&self, asked: StandardTrackBitmap) -> StandardTrackBitmap {
        asked.common(self.available)
    }

    pub(crate) const fn recording(&self) -> Recording {
        self.recording
    }

    pub(crate) fn status(&self) -> RecordStatus {
        let Recording { activity, tracks } = self.recording;
        RecordStatus {
            activity,
            record_inhibited: false,
            rehearse_inhibited: false,
            no_tracks_active: activity != RecordActivity::None && tracks.is_empty(),
        }
    }

    /// RECORD STROBE, taken: the ready tracks are in and the others out, as RECORD MODE says.
    /// Assemble and crash record take every track. With no track to take, the device is out.
    pub(crate) fn strobe(&mut self) {
        let (activity, tracks) = match self.mode {
            RecordMode::Insert => (RecordActivity::Recording, self.ready),
            RecordMode::Assemble => (RecordActivity::Assembling, self.available),
            RecordMode::Rehearse => (RecordActivity::Rehearsing, self.ready),
            RecordMode::CrashRecord => (RecordActivity::CrashRecording, self.available),
            // `Local` is stored as what it chose.
            RecordMode::Disabled | RecordMode::Local => {
                (RecordActivity::None, StandardTrackBitmap::NONE)
            }
        };
        self.recording = if tracks.is_empty() {
            Recording::IDLE
        } else {
            Recording { activity, tracks }
        };
    }

    /// RECORD EXIT.
    pub(crate) fn exit(&mut self) {
        self.recording = Recording::IDLE;
    }

    /// RECORD PAUSE, taken.
    pub(crate) fn pause_record(&mut self) {
        self.recording = Recording {
            activity: RecordActivity::RecordPause,
            tracks: StandardTrackBitmap::NONE,
        };
    }

    pub(crate) fn is_record_paused(&self) -> bool {
        self.recording.activity == RecordActivity::RecordPause
    }

    /// What `motion` does to record, rehearse and record-pause.
    pub(crate) fn follow(&mut self, motion: Motion) {
        match motion {
            Motion::Pause => match self.recording.activity {
                RecordActivity::Recording
                | RecordActivity::Assembling
                | RecordActivity::CrashRecording => self.pause_record(),
                RecordActivity::Rehearsing => self.exit(),
                RecordActivity::None | RecordActivity::RecordPause => {}
            },
            Motion::Stop
            | Motion::FastForward
            | Motion::Rewind
            | Motion::Eject
            | Motion::Search(_)
            | Motion::Shuttle(_) => self.exit(),
            // These leave tracks in record, and end record-pause.
            Motion::Play
            | Motion::VariablePlay(_)
            | Motion::Step(_)
            | Motion::Locate(_)
            | Motion::Chase => {
                if self.is_record_paused() {
                    self.exit();
                }
            }
        }
    }
}
