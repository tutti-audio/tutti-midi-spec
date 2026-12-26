//! The motion states and processes, and the MOTION CONTROL TALLY (RP-013 pp.12, 13 and 56 to 58).

use tutti_universal_sysex::machine_control::{
    Direction, InformationField, McpSuccess, McsSuccess, MotionControlProcess, MotionControlState,
    MotionControlTally, Speed,
};
use tutti_universal_sysex::mtc::Moment;

/// A movement of the transport: what a command asks of the application, and what the application
/// says was done at the device itself.
///
/// Specification: RP-013 pp.12 and 13.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Motion {
    /// STOP.
    Stop,
    /// PLAY.
    Play,
    /// FAST FORWARD.
    FastForward,
    /// REWIND.
    Rewind,
    /// PAUSE: stop ready to play.
    Pause,
    /// EJECT.
    Eject,
    /// VARIABLE PLAY at this speed.
    VariablePlay(Speed),
    /// SEARCH at this speed.
    Search(Speed),
    /// SHUTTLE at this speed.
    Shuttle(Speed),
    /// STEP: move to this position, and stop.
    Step(Moment),
    /// LOCATE: move to this position, and stop.
    Locate(Moment),
    /// CHASE: follow the master at the requested offset.
    Chase,
}

/// A play that waits for a LOCATE to end.
#[derive(Clone, Copy, Debug)]
enum Deferred {
    Play,
    VariablePlay(Speed),
}

/// What the transport was last asked for and what it is doing.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Transport {
    state: MotionControlState,
    state_success: McsSuccess,
    process: MotionControlProcess,
    process_success: McpSuccess,
    /// The speed VARIABLE PLAY, SEARCH or SHUTTLE asked.
    requested_speed: Speed,
    /// Where a LOCATE or a STEP goes.
    target: Option<Moment>,
    deferred: Option<Deferred>,
    /// The play is locked to its frame reference.
    pub(crate) resolved: bool,
    pub(crate) position: Moment,
    pub(crate) velocity: Speed,
}

/// How far from a position, in frames, counts as there.
const ARRIVAL_TOLERANCE: f64 = 0.5;

impl Transport {
    /// As at power up: stopped at `position`, with no process.
    pub(crate) fn new(position: Moment, velocity: Speed) -> Self {
        let mut transport = Self {
            state: MotionControlState::Stop,
            state_success: McsSuccess::InTransition,
            process: MotionControlProcess::None,
            process_success: McpSuccess::Active,
            requested_speed: Speed::STOPPED,
            target: None,
            deferred: None,
            resolved: false,
            position,
            velocity,
        };
        transport.update_state_success();
        transport
    }

    /// The last motion state command.
    pub(crate) const fn state(&self) -> MotionControlState {
        self.state
    }

    /// Whether the transport stands for a STOP or a PAUSE, with no process (RP-013 p.22).
    pub(crate) fn is_completely_stopped(&self) -> bool {
        matches!(
            self.state,
            MotionControlState::Stop | MotionControlState::Pause
        ) && self.state_success == McsSuccess::Achieved
            && self.process == MotionControlProcess::None
    }

    /// A motion state command. It ends a process, but a deferred play leaves a LOCATE be.
    pub(crate) fn enter(&mut self, motion: Motion) {
        self.end_process();
        self.set_state(motion);
    }

    /// A motion process command.
    pub(crate) fn start(&mut self, motion: Motion) {
        self.deferred = None;
        self.process_success = McpSuccess::Active;
        match motion {
            Motion::Locate(target) => {
                self.process = MotionControlProcess::Locate;
                self.target = Some(target);
            }
            _ => {
                self.process = MotionControlProcess::Chase;
                self.target = None;
            }
        }
    }

    /// A motion process command that could not be carried out.
    pub(crate) fn mark_process_failed(&mut self, process: MotionControlProcess) {
        self.deferred = None;
        self.target = None;
        self.process = process;
        self.process_success = McpSuccess::Failure;
    }

    /// Whether a LOCATE is under way.
    pub(crate) fn is_locating(&self) -> bool {
        self.process == MotionControlProcess::Locate
            && !matches!(
                self.process_success,
                McpSuccess::Complete | McpSuccess::Failure
            )
    }

    /// DEFERRED PLAY, or with `speed` DEFERRED VARIABLE PLAY. Returns what to do now: nothing
    /// while a LOCATE is under way.
    pub(crate) fn defer(&mut self, speed: Option<Speed>) -> Option<Motion> {
        if self.is_locating() {
            (self.deferred, self.process_success) = match speed {
                None => (Some(Deferred::Play), McpSuccess::DeferredPlayPending),
                Some(speed) => (
                    Some(Deferred::VariablePlay(speed)),
                    McpSuccess::DeferredVariablePlayPending,
                ),
            };
            None
        } else {
            let motion = speed.map_or(Motion::Play, Motion::VariablePlay);
            self.enter(motion);
            Some(motion)
        }
    }

    /// STEP by `frames`, which is added to a STEP still under way. Returns what to do.
    pub(crate) fn step(&mut self, frames: f64) -> Motion {
        let from = match (self.state, self.target) {
            (MotionControlState::Step, Some(target))
                if self.process == MotionControlProcess::None =>
            {
                target
            }
            _ => self.position,
        };
        let target = Moment::wrapping(from.rate, from.frames + frames);
        let motion = Motion::Step(target);
        self.enter(motion);
        motion
    }

    fn end_process(&mut self) {
        self.process = MotionControlProcess::None;
        self.process_success = McpSuccess::Active;
        self.deferred = None;
        self.target = None;
    }

    fn set_state(&mut self, motion: Motion) {
        let (state, speed) = match motion {
            Motion::Stop => (MotionControlState::Stop, Speed::STOPPED),
            Motion::Play => (MotionControlState::Play, Speed::PLAY),
            Motion::FastForward => (MotionControlState::FastForward, Speed::PLAY),
            Motion::Rewind => (MotionControlState::Rewind, Speed::STOPPED),
            Motion::Pause => (MotionControlState::Pause, Speed::STOPPED),
            Motion::Eject => (MotionControlState::Eject, Speed::STOPPED),
            Motion::VariablePlay(speed) => (MotionControlState::VariablePlay, speed),
            Motion::Search(speed) => (MotionControlState::Search, speed),
            Motion::Shuttle(speed) => (MotionControlState::Shuttle, speed),
            Motion::Step(target) => {
                self.target = Some(target);
                (MotionControlState::Step, Speed::STOPPED)
            }
            Motion::Locate(_) | Motion::Chase => return,
        };
        self.state = state;
        self.resolved = false;
        self.requested_speed = speed;
        self.state_success = McsSuccess::InTransition;
        self.update_state_success();
    }

    /// The transport is at `position`, moving at `velocity`. Returns the motion state command a
    /// process that has now arrived issues.
    pub(crate) fn update_position(&mut self, position: Moment, velocity: Speed) -> Option<Motion> {
        self.position = position;
        self.velocity = velocity;
        let arrived = self.target.is_some_and(|target| {
            velocity.is_stopped() && position.frames_since(target).abs() < ARRIVAL_TOLERANCE
        });
        let locating = self.process == MotionControlProcess::Locate
            && self.process_success != McpSuccess::Failure;
        let issued = if locating && arrived {
            self.target = None;
            let motion = match self.deferred.take() {
                Some(deferred) => {
                    self.end_process();
                    match deferred {
                        Deferred::Play => Motion::Play,
                        Deferred::VariablePlay(speed) => Motion::VariablePlay(speed),
                    }
                }
                None => {
                    self.process_success = McpSuccess::Complete;
                    Motion::Pause
                }
            };
            self.set_state(motion);
            Some(motion)
        } else {
            None
        };
        self.update_state_success();
        issued
    }

    /// Brings the success of the state up to date with the velocity and the position.
    fn update_state_success(&mut self) {
        if self.state_success == McsSuccess::Failure {
            return;
        }
        let going = !self.velocity.is_stopped();
        let forward = self.velocity.direction() == Direction::Forward;
        let achieved = match self.state {
            MotionControlState::Stop | MotionControlState::Pause | MotionControlState::Eject => {
                !going
            }
            MotionControlState::Play | MotionControlState::FastForward => going && forward,
            MotionControlState::Rewind => going && !forward,
            MotionControlState::VariablePlay
            | MotionControlState::Search
            | MotionControlState::Shuttle => {
                if self.requested_speed.is_stopped() {
                    !going
                } else {
                    going && self.velocity.direction() == self.requested_speed.direction()
                }
            }
            MotionControlState::Step => self
                .target
                .is_none_or(|target| self.position.frames_since(target).abs() < ARRIVAL_TOLERANCE),
        };
        self.state_success = match (achieved, self.state) {
            (true, _) => McsSuccess::Achieved,
            (false, MotionControlState::Step) => McsSuccess::StepInProgress,
            (false, _) => McsSuccess::InTransition,
        };
    }

    /// The application could not do `motion`.
    pub(crate) fn fail(&mut self, motion: Motion) {
        match motion {
            Motion::Locate(_) if self.process == MotionControlProcess::Locate => {
                self.mark_process_failed(MotionControlProcess::Locate);
            }
            Motion::Chase if self.process == MotionControlProcess::Chase => {
                self.mark_process_failed(MotionControlProcess::Chase);
            }
            Motion::Locate(_) | Motion::Chase => {}
            _ => {
                let mut candidate = *self;
                candidate.set_state(motion);
                if candidate.state == self.state {
                    self.state_success = McsSuccess::Failure;
                }
            }
        }
    }

    /// MOTION CONTROL TALLY. `deviation` is LOCK DEVIATION in frames, which CHASE is judged by.
    /// With `free_resolve` a PLAY under way is not successful until it is locked (p.57).
    pub(crate) fn tally(&self, deviation: f64, free_resolve: bool) -> InformationField {
        let chasing = self.process == MotionControlProcess::Chase
            && self.process_success != McpSuccess::Failure;
        let process_success = if chasing {
            let locked = deviation.abs() < 1.0;
            // In play: forward, at less than twice the play speed.
            let in_play = !self.velocity.is_stopped()
                && self.velocity.direction() == Direction::Forward
                && self.velocity.shift().get() == 0;
            match (in_play, self.velocity.is_stopped(), locked) {
                (true, _, true) => McpSuccess::Complete,
                (true, _, false) => McpSuccess::Active,
                (false, true, true) => McpSuccess::PARKED,
                (false, ..) => McpSuccess::CHASING_OUT_OF_PLAY,
            }
        } else {
            self.process_success
        };
        let unlocked = free_resolve
            && !self.resolved
            && self.state == MotionControlState::Play
            && self.state_success == McsSuccess::Achieved;
        InformationField::MotionControlTally(MotionControlTally {
            state: self.state,
            process: self.process,
            state_success: if unlocked {
                McsSuccess::NotResolved
            } else {
                self.state_success
            },
            process_success,
        })
    }
}
