//! The two-phase commit controller (MSC section 6): what it has sent and is yet to be answered,
//! and when it gives up.

use core::time::Duration;

use tutti_midi1::U7;
use tutti_units::Losses;
use tutti_universal_sysex::show_control::{
    Command, CommandFormat, Cue, Disposition, MAX_PAYLOAD, Message, SequenceNumber, StatusCode,
};
use tutti_universal_sysex::tutti_ump::Instant;
use tutti_universal_sysex::universal::{Payload, RealTime};
use tutti_universal_sysex::{Addressed, DeviceId, Read, Recipient, Universal};

use crate::QueueFull;
use crate::bounded::{Queue, Table};
use crate::config::Config;

/// How long STANDING_BY and CANCELLED are waited for (section 6.4.2), and COMPLETE where the
/// maximum time states none.
const ANSWER_TIME: Duration = Duration::from_secs(2);

/// The name of one cue a [`CommitController`] has sent a STANDBY for, until it is finished
/// with.
///
/// # Examples
///
/// ```
/// use tutti_show_control::{CommitController, ControllerError, ControllerOutput};
/// use tutti_ump::Instant;
///
/// # fn go_when_ready(
/// #     controller: &mut CommitController,
/// #     now: Instant,
/// # ) -> Result<(), ControllerError> {
/// while let Some(output) = controller.poll() {
///     if let ControllerOutput::StandingBy { request, .. } = output {
///         let go = controller.go(request, now)?;
///         // Send `go`.
///     }
/// }
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RequestId(u64);

/// Why a cue failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Failure {
    /// The device sent ABORT with this status.
    Aborted(StatusCode),
    /// No answer came in time.
    TimedOut,
    /// The answer's checksum did not hold. Its sequence number, by which this cue is named,
    /// may be the damaged part.
    BadChecksum,
    /// The answer names another cue than was sent.
    CueMismatch,
}

/// What [`CommitController::poll`] reports, or gives to be sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ControllerOutput {
    /// A message to send.
    Send(Payload<MAX_PAYLOAD>),
    /// The cue is ready: [`go`](CommitController::go) may be sent.
    StandingBy {
        /// The cue's request.
        request: RequestId,
        /// The most time the device says the cue takes.
        max_time: Duration,
    },
    /// The device says the cue has run to its end.
    Completed {
        /// The cue's request, which is finished with.
        request: RequestId,
    },
    /// The device answered a CANCEL.
    Cancelled {
        /// The cue's request, finished with unless the cue is completing.
        request: RequestId,
        /// What became of the cue.
        disposition: Disposition,
    },
    /// The last message about the cue was not carried out. The request is kept for
    /// [`retry`](CommitController::retry) and [`cancel`](CommitController::cancel) until its
    /// room is needed. Nothing else is cancelled: see
    /// [`cancel_all`](CommitController::cancel_all).
    Failed {
        /// The cue's request.
        request: RequestId,
        /// Why.
        failure: Failure,
    },
    /// An error ended [`resynchronise`](CommitController::resynchronise): the operator is
    /// needed (section 6.4.4).
    RetryFailed {
        /// The device that was being brought back.
        device: DeviceId,
    },
}

/// Why a [`CommitController`] sent nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum ControllerError {
    /// There is no such request: it is finished with.
    #[error("no such request")]
    NoSuchRequest,
    /// The cue is not at a step this can be done at.
    #[error("the cue is not at a step this can be done at")]
    WrongStep,
    /// The ID is a group's: an answer does not say which device sent it (section 2.2).
    #[error("a group ID, whose answers could not be told apart")]
    Group,
    /// No more requests can be kept.
    #[error("too many cues")]
    Full,
    /// A cue of this number with other cue data values is running (section 6.8).
    #[error("a cue of this number with other data values is running")]
    SameNumberRunning,
    /// The cue is too long for a message.
    #[error("the cue is too long for a message")]
    CueTooLong,
    /// No more outputs can wait: [`poll`](CommitController::poll) until `None`.
    #[error("too many outputs waiting")]
    QueueFull,
}

#[derive(Clone, Copy, Debug)]
enum Step {
    /// STANDBY is sent.
    Asking {
        sequence: SequenceNumber,
        by: Instant,
    },
    /// STANDING_BY is received.
    Standing { max_time: Duration },
    /// GO_2PC is sent.
    Running {
        sequence: SequenceNumber,
        max_time: Duration,
        by: Instant,
    },
    /// The STANDBY failed.
    NotReady,
    /// The device aborted the GO_2PC.
    Aborted { max_time: Duration },
    /// The GO_2PC failed with no ABORT of it, so that the cue may be running.
    Unknown,
    /// COMPLETE is received, and a CANCEL is yet to be answered.
    Done,
}

#[derive(Clone, Copy, Debug)]
enum Cancel {
    None,
    Sent {
        sequence: SequenceNumber,
        by: Instant,
    },
    Failed,
}

#[derive(Clone, Copy, Debug)]
struct Request {
    id: RequestId,
    device: DeviceId,
    format: CommandFormat,
    cue: Cue,
    data: [U7; 4],
    step: Step,
    cancel: Cancel,
    /// Being brought back by `resynchronise`.
    resyncing: bool,
}

impl Request {
    fn has_failed(&self) -> bool {
        matches!(
            self.step,
            Step::NotReady | Step::Aborted { .. } | Step::Unknown
        ) || matches!(self.cancel, Cancel::Failed)
    }

    /// Whether `number` is pending in this request.
    fn awaits(&self, number: SequenceNumber) -> bool {
        matches!(
            self.step,
            Step::Asking { sequence, .. } | Step::Running { sequence, .. } if sequence == number
        ) || matches!(self.cancel, Cancel::Sent { sequence, .. } if sequence == number)
    }
}

/// What a sequence number names.
#[derive(Clone, Copy, Debug)]
enum Named {
    Step(usize),
    Cancel(usize),
}

/// A controller of the two-phase commit command set: it sends STANDBY, GO_2PC and CANCEL,
/// matches the answers to them by sequence number, and times them.
///
/// Each call that sends returns the message's bytes. Give it every message
/// [`read`](tutti_universal_sysex::read) returns, then [`poll`](Self::poll) until `None`; call
/// [`on_timeout`](Self::on_timeout) at [`deadline`](Self::deadline). See the
/// [crate documentation](crate#two-phase-commit).
///
/// # Examples
///
/// A cue from STANDBY to GO_2PC:
///
/// ```
/// use tutti_show_control::{CommitController, Config, ControllerOutput};
/// use tutti_ump::Instant;
/// use tutti_universal_sysex::DeviceId;
/// use tutti_universal_sysex::show_control::{CommandFormat, Cue};
///
/// let config = Config::new(DeviceId::new(9).unwrap(), CommandFormat::Sound);
/// let mut controller = CommitController::new(config);
/// let now = Instant::from_micros(0);
/// let device = DeviceId::new(1).unwrap();
/// let cue = Cue::new("12")?;
/// let (request, standby) =
///     controller.standby(device, CommandFormat::Sound, cue, None, now)?;
/// // Send `standby`, then give the controller what comes back.
/// # let _ = (request, standby);
/// assert!(controller.deadline().is_some());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug)]
pub struct CommitController {
    config: Config,
    requests: Table<Request>,
    outputs: Queue<ControllerOutput>,
    now: Instant,
    named: u64,
    /// The last sequence number used.
    sequence: u16,
    losses: Losses,
    checksum_errors: Losses,
    unmatched: Losses,
    timeouts: Losses,
}

impl CommitController {
    /// Makes a controller with no request. The [`Config`]'s ID, groups and exchange capacity
    /// are the controller's: it takes the answers sent to it or to all. It keeps at most 8191
    /// requests, since each may have two of the 16,383 sequence numbers pending.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn new(config: Config) -> Self {
        // Each request may have two numbers pending, of the 16,383 there are.
        let requests = config.exchange_capacity.min(0x1FFF);
        Self {
            config,
            requests: Table::new(requests),
            outputs: Queue::new(requests.saturating_mul(2).saturating_add(2)),
            now: Instant::from_micros(0),
            named: 0,
            sequence: 0,
            losses: Losses::default(),
            checksum_errors: Losses::default(),
            unmatched: Losses::default(),
            timeouts: Losses::default(),
        }
    }

    /// Sends a STANDBY for `cue` to `device`, with the cue data values `data`, or zeros where
    /// they are not known (section 5, STANDBY). A request of the same cue and device that is
    /// not running gives way to this one. A controller with no room drops a failed request for
    /// this one, which then can be neither retried nor cancelled.
    ///
    /// # Errors
    ///
    /// [`ControllerError::Group`], [`ControllerError::Full`] and
    /// [`ControllerError::CueTooLong`].
    pub fn standby(
        &mut self,
        device: DeviceId,
        format: CommandFormat,
        cue: Cue,
        data: Option<[U7; 4]>,
        now: Instant,
    ) -> Result<(RequestId, Payload<MAX_PAYLOAD>), ControllerError> {
        self.on_timeout(now);
        if (0x70..=0x7E).contains(&device.get()) {
            return Err(ControllerError::Group);
        }
        let data = data.unwrap_or([U7::MIN; 4]);
        let sequence = self.next_sequence();
        let payload = payload(
            device,
            format,
            Command::Standby {
                sequence,
                data,
                cue,
            },
        )?;
        // The device takes the new STANDBY in place of an old one.
        self.requests.retain(|old| {
            old.device != device
                || old.cue != cue
                || matches!(old.step, Step::Running { .. } | Step::Done)
                || matches!(old.cancel, Cancel::Sent { .. })
        });
        if self.requests.is_full()
            && let Some(at) = self.requests.iter().position(Request::has_failed)
        {
            self.requests.remove(at);
        }
        self.named += 1;
        let id = RequestId(self.named);
        let request = Request {
            id,
            device,
            format,
            cue,
            data,
            step: Step::Asking {
                sequence,
                by: self.after(ANSWER_TIME),
            },
            cancel: Cancel::None,
            resyncing: false,
        };
        self.requests
            .push(request)
            .map_err(|_| ControllerError::Full)?;
        self.sequence = sequence.get();
        Ok((id, payload))
    }

    /// Sends the GO_2PC of a cue that is standing by, with the data values of its STANDBY.
    ///
    /// # Errors
    ///
    /// [`ControllerError::NoSuchRequest`], [`ControllerError::WrongStep`] for a cue that is
    /// not standing by, and [`ControllerError::SameNumberRunning`].
    pub fn go(
        &mut self,
        request: RequestId,
        now: Instant,
    ) -> Result<Payload<MAX_PAYLOAD>, ControllerError> {
        self.on_timeout(now);
        let at = self.find(request)?;
        let entry = self.requests[at];
        let (Step::Standing { max_time }, Cancel::None) = (entry.step, entry.cancel) else {
            return Err(ControllerError::WrongStep);
        };
        self.run(at, max_time)
    }

    /// Sends a CANCEL of the cue.
    ///
    /// # Errors
    ///
    /// [`ControllerError::NoSuchRequest`], and [`ControllerError::WrongStep`] while a CANCEL
    /// of it is yet to be answered.
    pub fn cancel(
        &mut self,
        request: RequestId,
        now: Instant,
    ) -> Result<Payload<MAX_PAYLOAD>, ControllerError> {
        self.on_timeout(now);
        let at = self.find(request)?;
        if matches!(self.requests[at].cancel, Cancel::Sent { .. }) {
            return Err(ControllerError::WrongStep);
        }
        self.requests[at].resyncing = false;
        self.send_cancel(at)
    }

    /// Sends a CANCEL for each cue that has one to be sent: those asked about, standing by,
    /// running and failed. This is the recovery section 6.4.3 begins on an ABORT that calls for
    /// it, which the application judges.
    ///
    /// # Errors
    ///
    /// [`ControllerError::QueueFull`]; nothing is sent then.
    ///
    /// See [the type's example](Self#examples).
    pub fn cancel_all(&mut self, now: Instant) -> Result<(), ControllerError> {
        self.on_timeout(now);
        self.room(self.requests.len())?;
        for at in 0..self.requests.len() {
            if matches!(self.requests[at].cancel, Cancel::Sent { .. }) {
                continue;
            }
            self.requests[at].resyncing = false;
            if let Ok(payload) = self.send_cancel(at) {
                self.report(ControllerOutput::Send(payload));
            }
        }
        Ok(())
    }

    /// Sends again the message of a failed cue, with a new sequence number (sections 6.4.4 and
    /// 6.6): a STANDBY or a CANCEL however it failed, a GO_2PC only when the device aborted it.
    ///
    /// After a GO_2PC that failed any other way the cue may be running, and section 6.4.4 leaves
    /// it to the operator: [`cancel`](Self::cancel) it, or send a new
    /// [`standby`](Self::standby).
    ///
    /// # Errors
    ///
    /// [`ControllerError::NoSuchRequest`], [`ControllerError::WrongStep`] for a cue that has
    /// not failed or whose GO_2PC failed with no ABORT, and [`ControllerError::SameNumberRunning`].
    pub fn retry(
        &mut self,
        request: RequestId,
        now: Instant,
    ) -> Result<Payload<MAX_PAYLOAD>, ControllerError> {
        self.on_timeout(now);
        let at = self.find(request)?;
        let entry = self.requests[at];
        match (entry.step, entry.cancel) {
            (_, Cancel::Failed) => self.send_cancel(at),
            (Step::NotReady, Cancel::None) => self.send_standby(at),
            (Step::Aborted { max_time }, Cancel::None) => self.run(at, max_time),
            _ => Err(ControllerError::WrongStep),
        }
    }

    /// Brings `device` back after a message was lost, which it cannot be asked to send again
    /// (section 6.4.4): each cue it said it was standing by for, and that has had no GO_2PC, is
    /// cancelled and, once cancelled, sent STANDBY again. A running cue is left alone. The
    /// first error ends this with [`ControllerOutput::RetryFailed`].
    ///
    /// # Errors
    ///
    /// [`ControllerError::QueueFull`]; nothing is sent then.
    ///
    /// See [the type's example](Self#examples).
    pub fn resynchronise(&mut self, device: DeviceId, now: Instant) -> Result<(), ControllerError> {
        self.on_timeout(now);
        self.room(self.requests.len())?;
        for at in 0..self.requests.len() {
            let entry = self.requests[at];
            let standing = matches!(entry.step, Step::Standing { .. });
            if entry.device != device || !standing || !matches!(entry.cancel, Cancel::None) {
                continue;
            }
            self.requests[at].resyncing = true;
            if let Ok(payload) = self.send_cancel(at) {
                self.report(ControllerOutput::Send(payload));
            }
        }
        Ok(())
    }

    /// Takes a message received at `now`. A message that is not an answer to this controller
    /// changes nothing.
    ///
    /// An answer is matched to what is pending by its sequence number alone, whatever its
    /// command format. One that arrives exactly when its time has run out is late.
    ///
    /// # Errors
    ///
    /// [`QueueFull`] when too many outputs wait to be polled; the message was then not acted
    /// on.
    ///
    /// See [the type's example](Self#examples).
    pub fn receive(&mut self, message: &Read, now: Instant) -> Result<(), QueueFull> {
        self.on_timeout(now);
        let (to, message, damaged) = match message {
            Read::Universal(Addressed {
                device_id,
                message: Universal::RealTime(RealTime::ShowControl(message)),
            }) => (*device_id, message, false),
            Read::BadShowControlChecksum { bad, message } => (bad.device_id, message, true),
            _ => return Ok(()),
        };
        let command = message.command();
        let (Command::StandingBy { sequence, .. }
        | Command::Complete { sequence, .. }
        | Command::Cancelled { sequence, .. }
        | Command::Abort { sequence, .. }) = command
        else {
            return Ok(());
        };
        if !self.config.is_addressed(to) {
            return Ok(());
        }
        if self.outputs.room() < 2 {
            self.losses += Losses::refused(1);
            return Err(QueueFull);
        }
        let named = self.named_by(sequence);
        if damaged {
            self.checksum_errors += Losses::refused(1);
            if let Some(named) = named {
                self.fail(named, Failure::BadChecksum);
            }
            return Ok(());
        }
        let Some(named) = named else {
            self.unmatched += Losses::refused(1);
            return Ok(());
        };
        match (command, named) {
            (Command::Abort { status, .. }, _) => self.fail(named, Failure::Aborted(status)),
            (Command::StandingBy { max_time, cue, .. }, Named::Step(at))
                if matches!(self.requests[at].step, Step::Asking { .. }) =>
            {
                if cue.is_some_and(|cue| cue != self.requests[at].cue) {
                    self.fail(named, Failure::CueMismatch);
                } else {
                    // A negative time states none.
                    let max_time = max_time.duration().unwrap_or(Duration::ZERO);
                    let request = &mut self.requests[at];
                    request.step = Step::Standing { max_time };
                    request.resyncing = false;
                    let request = request.id;
                    self.report(ControllerOutput::StandingBy { request, max_time });
                }
            }
            (Command::Complete { cue, .. }, Named::Step(at))
                if matches!(self.requests[at].step, Step::Running { .. }) =>
            {
                if cue.is_some_and(|cue| cue != self.requests[at].cue) {
                    self.fail(named, Failure::CueMismatch);
                } else {
                    let request = self.requests[at].id;
                    if matches!(self.requests[at].cancel, Cancel::Sent { .. }) {
                        self.requests[at].step = Step::Done;
                    } else {
                        self.requests.remove(at);
                    }
                    self.report(ControllerOutput::Completed { request });
                }
            }
            (Command::Cancelled { status, .. }, Named::Cancel(at)) => {
                match Disposition::try_from(status) {
                    Ok(disposition) => self.cancelled(at, disposition),
                    Err(_) => self.unmatched += Losses::refused(1),
                }
            }
            _ => self.unmatched += Losses::refused(1),
        }
        Ok(())
    }

    /// Returns the next thing to send or to report, or `None` when there is none.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::CommitController;
    ///
    /// # fn run(controller: &mut CommitController) {
    /// while let Some(output) = controller.poll() {
    ///     // Send what is to be sent, and show the operator the rest.
    /// }
    /// # }
    /// ```
    pub fn poll(&mut self) -> Option<ControllerOutput> {
        while self.outputs.is_empty() {
            let (time, named) = self.next_expiry()?;
            if time > self.now {
                return None;
            }
            self.timeouts += Losses::refused(1);
            self.fail(named, Failure::TimedOut);
        }
        self.outputs.pop()
    }

    /// Says that the time is `now`. Then [`poll`](Self::poll).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::CommitController;
    /// use tutti_ump::Instant;
    ///
    /// # fn wake(controller: &mut CommitController, now: Instant) {
    /// controller.on_timeout(now);
    /// while let Some(output) = controller.poll() {
    ///     // A cue that has timed out.
    /// }
    /// # }
    /// ```
    pub fn on_timeout(&mut self, now: Instant) {
        self.now = self.now.max(now);
    }

    /// Returns when to call [`on_timeout`](Self::on_timeout), or `None` while no answer is
    /// waited for.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        if !self.outputs.is_empty() {
            return Some(self.now);
        }
        Some(self.next_expiry()?.0)
    }

    /// The messages refused because too many outputs waited.
    #[must_use]
    pub const fn losses(&self) -> Losses {
        self.losses
    }

    /// The answers whose checksum did not hold.
    #[must_use]
    pub const fn checksum_errors(&self) -> Losses {
        self.checksum_errors
    }

    /// The answers to this controller that answer nothing pending.
    #[must_use]
    pub const fn unmatched(&self) -> Losses {
        self.unmatched
    }

    /// The answers that did not come in time.
    #[must_use]
    pub const fn timeouts(&self) -> Losses {
        self.timeouts
    }

    fn find(&self, request: RequestId) -> Result<usize, ControllerError> {
        self.requests
            .iter()
            .position(|entry| entry.id == request)
            .ok_or(ControllerError::NoSuchRequest)
    }

    fn room(&self, outputs: usize) -> Result<(), ControllerError> {
        if self.outputs.room() < outputs {
            return Err(ControllerError::QueueFull);
        }
        Ok(())
    }

    fn after(&self, time: Duration) -> Instant {
        self.now.checked_add(time).unwrap_or(self.now)
    }

    /// The number after the last one used that nothing pending has, from 1 to 16,383.
    fn next_sequence(&self) -> SequenceNumber {
        let mut number = self.sequence;
        loop {
            number = number % 0x3FFF + 1;
            // Every number from 1 to 3FFF is one, and fewer are pending than there are.
            if let Some(sequence) = SequenceNumber::new(number)
                && !self.requests.iter().any(|request| request.awaits(sequence))
            {
                return sequence;
            }
        }
    }

    /// What `sequence` is pending on, in time to answer it.
    fn named_by(&self, sequence: SequenceNumber) -> Option<Named> {
        self.requests.iter().enumerate().find_map(|(at, request)| {
            match request.cancel {
                Cancel::Sent {
                    sequence: pending,
                    by,
                } if pending == sequence && self.now < by => return Some(Named::Cancel(at)),
                _ => {}
            }
            match request.step {
                Step::Asking {
                    sequence: pending,
                    by,
                }
                | Step::Running {
                    sequence: pending,
                    by,
                    ..
                } if pending == sequence && self.now < by => Some(Named::Step(at)),
                _ => None,
            }
        })
    }

    fn next_expiry(&self) -> Option<(Instant, Named)> {
        self.requests
            .iter()
            .enumerate()
            .flat_map(|(at, request)| {
                let step = match request.step {
                    Step::Asking { by, .. } | Step::Running { by, .. } => {
                        Some((by, Named::Step(at)))
                    }
                    _ => None,
                };
                let cancel = match request.cancel {
                    Cancel::Sent { by, .. } => Some((by, Named::Cancel(at))),
                    _ => None,
                };
                [step, cancel].into_iter().flatten()
            })
            .min_by_key(|&(time, _)| time)
    }

    fn send_standby(&mut self, at: usize) -> Result<Payload<MAX_PAYLOAD>, ControllerError> {
        let Request {
            device,
            format,
            cue,
            data,
            ..
        } = self.requests[at];
        let sequence = self.next_sequence();
        let payload = payload(
            device,
            format,
            Command::Standby {
                sequence,
                data,
                cue,
            },
        )?;
        self.sequence = sequence.get();
        self.requests[at].step = Step::Asking {
            sequence,
            by: self.after(ANSWER_TIME),
        };
        Ok(payload)
    }

    fn run(
        &mut self,
        at: usize,
        max_time: Duration,
    ) -> Result<Payload<MAX_PAYLOAD>, ControllerError> {
        let Request {
            device,
            format,
            cue,
            data,
            ..
        } = self.requests[at];
        let clashes = self.requests.iter().any(|other| {
            matches!(other.step, Step::Running { .. })
                && other.cue.number() == cue.number()
                && other.data != data
        });
        if clashes {
            return Err(ControllerError::SameNumberRunning);
        }
        let sequence = self.next_sequence();
        let payload = payload(
            device,
            format,
            Command::Go2pc {
                sequence,
                data,
                cue,
            },
        )?;
        self.sequence = sequence.get();
        // 125% of the stated time (section 6.4.2).
        let limit = if max_time.is_zero() {
            ANSWER_TIME
        } else {
            max_time.saturating_add(max_time / 4)
        };
        self.requests[at].step = Step::Running {
            sequence,
            max_time,
            by: self.after(limit),
        };
        Ok(payload)
    }

    fn send_cancel(&mut self, at: usize) -> Result<Payload<MAX_PAYLOAD>, ControllerError> {
        let Request {
            device,
            format,
            cue,
            ..
        } = self.requests[at];
        let sequence = self.next_sequence();
        let payload = payload(device, format, Command::Cancel { sequence, cue })?;
        self.sequence = sequence.get();
        self.requests[at].cancel = Cancel::Sent {
            sequence,
            by: self.after(ANSWER_TIME),
        };
        Ok(payload)
    }

    fn cancelled(&mut self, at: usize, disposition: Disposition) {
        let request = self.requests[at].id;
        if self.requests[at].resyncing {
            // Forgotten by the device, so it is asked anew.
            if matches!(
                disposition,
                Disposition::Terminated | Disposition::NotStandingBy
            ) {
                self.requests[at].cancel = Cancel::None;
                if let Ok(payload) = self.send_standby(at) {
                    self.report(ControllerOutput::Send(payload));
                }
                return;
            }
            self.end_resynchronising(at);
        }
        let done = matches!(self.requests[at].step, Step::Done);
        if disposition == Disposition::Completing && !done {
            self.requests[at].cancel = Cancel::None;
        } else {
            self.requests.remove(at);
        }
        self.report(ControllerOutput::Cancelled {
            request,
            disposition,
        });
    }

    /// The message named was not carried out.
    fn fail(&mut self, named: Named, failure: Failure) {
        let at = match named {
            Named::Step(at) => {
                let request = &mut self.requests[at];
                request.step = match request.step {
                    Step::Running { max_time, .. } => match failure {
                        Failure::Aborted(_) => Step::Aborted { max_time },
                        _ => Step::Unknown,
                    },
                    _ => Step::NotReady,
                };
                at
            }
            Named::Cancel(at) => {
                self.requests[at].cancel = Cancel::Failed;
                at
            }
        };
        let request = self.requests[at].id;
        self.report(ControllerOutput::Failed { request, failure });
        if self.requests[at].resyncing {
            self.end_resynchronising(at);
        }
    }

    /// The resending to the device of the request at `at` has failed.
    fn end_resynchronising(&mut self, at: usize) {
        let device = self.requests[at].device;
        for request in self.requests.iter_mut() {
            if request.device == device {
                request.resyncing = false;
            }
        }
        self.report(ControllerOutput::RetryFailed { device });
    }

    fn report(&mut self, output: ControllerOutput) {
        // Room is seen to before anything is done.
        if self.outputs.push(output).is_err() {
            self.losses += Losses::refused(1);
        }
    }
}

/// The bytes of `command` to `device`.
fn payload(
    device: DeviceId,
    format: CommandFormat,
    command: Command,
) -> Result<Payload<MAX_PAYLOAD>, ControllerError> {
    let message = Message::new(format, command).map_err(|_| ControllerError::CueTooLong)?;
    Ok(message.payload(Recipient::Device(device)))
}
