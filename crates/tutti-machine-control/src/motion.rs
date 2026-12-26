//! The motion states and processes, and the MOTION CONTROL TALLY (RP-013 pp.12, 13 and 56 to 58).

use tutti_universal_sysex::machine_control::{
    Direction, InformationField, Mantissa, McpSuccess, McsSuccess, MotionControlProcess,
    MotionControlState, MotionControlTally, Shift, Speed,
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

/// What the transport was told and what it is doing.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Transport {
    state: MotionControlState,
    state_success: McsSuccess,
    process: MotionControlProcess,
    process_success: McpSuccess,
    /// The speed VARIABLE PLAY, SEARCH or SHUTTLE asked.
    asked: Speed,
    /// Where a LOCATE or a STEP goes.
    target: Option<Moment>,
    deferred: Option<Deferred>,
    pub(crate) position: Moment,
    pub(crate) velocity: Speed,
}

/// How far from a position, in frames, counts as there.
const THERE: f64 = 0.5;

impl Transport {
    /// As at power up: stopped at `position`, with no process.
    pub(crate) fn new(position: Moment, velocity: Speed) -> Self {
        let mut transport = Self {
            state: MotionControlState::Stop,
            state_success: McsSuccess::InTransition,
            process: MotionControlProcess::None,
            process_success: McpSuccess::Active,
            asked: still(),
            target: None,
            deferred: None,
            position,
            velocity,
        };
        transport.judge();
        transport
    }

    /// A motion state command. It ends a process, but a deferred play leaves a LOCATE be.
    pub(crate) fn enter(&mut self, motion: Motion) {
        self.end_process();
        self.state_of(motion);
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
    pub(crate) fn refuse(&mut self, process: MotionControlProcess) {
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

    fn state_of(&mut self, motion: Motion) {
        let (state, asked) = match motion {
            Motion::Stop => (MotionControlState::Stop, still()),
            Motion::Play => (MotionControlState::Play, Speed::PLAY),
            Motion::FastForward => (MotionControlState::FastForward, Speed::PLAY),
            Motion::Rewind => (MotionControlState::Rewind, still()),
            Motion::Pause => (MotionControlState::Pause, still()),
            Motion::Eject => (MotionControlState::Eject, still()),
            Motion::VariablePlay(speed) => (MotionControlState::VariablePlay, speed),
            Motion::Search(speed) => (MotionControlState::Search, speed),
            Motion::Shuttle(speed) => (MotionControlState::Shuttle, speed),
            Motion::Step(target) => {
                self.target = Some(target);
                (MotionControlState::Step, still())
            }
            Motion::Locate(_) | Motion::Chase => return,
        };
        self.state = state;
        self.asked = asked;
        self.state_success = McsSuccess::InTransition;
        self.judge();
    }

    /// The transport is at `position`, moving at `velocity`. Returns the motion state command a
    /// process that has now arrived issues.
    pub(crate) fn moved(&mut self, position: Moment, velocity: Speed) -> Option<Motion> {
        self.position = position;
        self.velocity = velocity;
        let arrived = self.target.is_some_and(|target| {
            is_still(velocity) && position.frames_since(target).abs() < THERE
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
            self.state_of(motion);
            Some(motion)
        } else {
            None
        };
        self.judge();
        issued
    }

    /// Brings the success of the state up to date with the velocity and the position.
    fn judge(&mut self) {
        if self.state_success == McsSuccess::Failure {
            return;
        }
        let going = !is_still(self.velocity);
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
                if is_still(self.asked) {
                    !going
                } else {
                    going && self.velocity.direction() == self.asked.direction()
                }
            }
            MotionControlState::Step => self
                .target
                .is_none_or(|target| self.position.frames_since(target).abs() < THERE),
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
                self.refuse(MotionControlProcess::Locate);
            }
            Motion::Chase if self.process == MotionControlProcess::Chase => {
                self.refuse(MotionControlProcess::Chase);
            }
            Motion::Locate(_) | Motion::Chase => {}
            _ => {
                let mut told = *self;
                told.state_of(motion);
                if told.state == self.state {
                    self.state_success = McsSuccess::Failure;
                }
            }
        }
    }

    /// MOTION CONTROL TALLY. `deviation` is LOCK DEVIATION in frames, which CHASE is judged by.
    pub(crate) fn tally(&self, deviation: f64) -> InformationField {
        let chasing = self.process == MotionControlProcess::Chase
            && self.process_success != McpSuccess::Failure;
        let process_success = if chasing {
            let locked = deviation.abs() < 1.0;
            // In play: forward, at less than twice the play speed.
            let in_play = !is_still(self.velocity)
                && self.velocity.direction() == Direction::Forward
                && self.velocity.shift().get() == 0;
            match (in_play, is_still(self.velocity), locked) {
                (true, _, true) => McpSuccess::Complete,
                (true, _, false) => McpSuccess::Active,
                (false, true, true) => McpSuccess::PARKED,
                (false, ..) => McpSuccess::CHASING_OUT_OF_PLAY,
            }
        } else {
            self.process_success
        };
        InformationField::MotionControlTally(MotionControlTally {
            state: self.state,
            process: self.process,
            state_success: self.state_success,
            process_success,
        })
    }
}

/// No speed.
pub(crate) fn still() -> Speed {
    Speed::new(
        Direction::Forward,
        Shift::new(0).unwrap_or_else(|| unreachable!("0 is a shift")),
        Mantissa::new(0).unwrap_or_else(|| unreachable!("0 is a mantissa")),
    )
}

fn is_still(speed: Speed) -> bool {
    speed.mantissa().get() == 0
}
