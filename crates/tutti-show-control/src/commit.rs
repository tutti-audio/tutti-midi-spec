//! The two-phase commit device (MSC sections 5 and 6): the exchanges it has been asked for, what
//! it answers them, and when.

use core::time::Duration;

use tutti_midi1::U7;
use tutti_units::Losses;
use tutti_universal_sysex::show_control::{
    Command, CommandFormat, Cue, Disposition, MAX_PAYLOAD, Message, Refusal, SequenceNumber,
    StandardTimeSpecification, StatusCode,
};
use tutti_universal_sysex::tutti_ump::Instant;
use tutti_universal_sysex::universal::{Payload, RealTime};
use tutti_universal_sysex::{Addressed, Read, Universal};

use crate::QueueFull;
use crate::bounded::{Queue, Table};
use crate::config::Config;

/// How long a STANDBY or a CANCEL may be without its answer (section 6.4.2).
const ANSWER_TIME: Duration = Duration::from_secs(2);

/// The name of one STANDBY, from [`CommitOutput::Ready`] until its cue is finished with.
///
/// # Examples
///
/// Answering what a [`CommitDevice`] asks, by the name it gives:
///
/// ```
/// use core::time::Duration;
/// use tutti_show_control::{CommitDevice, CommitError, CommitOutput};
/// use tutti_ump::Instant;
///
/// # fn carry_out(device: &mut CommitDevice, now: Instant) -> Result<(), CommitError> {
/// while let Some(output) = device.poll() {
///     if let CommitOutput::Ready { exchange, .. } = output {
///         device.ready(exchange, Duration::from_secs(5), now)?;
///     }
/// }
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ExchangeId(u64);

/// What [`CommitDevice::poll`] asks of the application, or gives it to send.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CommitOutput {
    /// A STANDBY: make the cue ready, then answer with [`ready`](CommitDevice::ready) or
    /// [`refuse`](CommitDevice::refuse).
    Ready {
        /// The exchange to answer.
        exchange: ExchangeId,
        /// The cue.
        cue: Cue,
        /// The cue data values `d1` to `d4` (section 6.8), for the application to check those
        /// it uses.
        data: [U7; 4],
    },
    /// A GO_2PC: run the cue, then say [`completed`](CommitDevice::completed), or
    /// [`refuse`](CommitDevice::refuse) if it cannot be run to its end.
    Go {
        /// The exchange of the cue.
        exchange: ExchangeId,
        /// The cue.
        cue: Cue,
        /// The cue data values of the GO_2PC, which need not be those of the STANDBY.
        data: [U7; 4],
    },
    /// A CANCEL of a cue that is running: decide what becomes of it and say so with
    /// [`cancelled`](CommitDevice::cancelled).
    Cancel {
        /// The exchange of the cue.
        exchange: ExchangeId,
    },
    /// A response to send.
    Send(Payload<MAX_PAYLOAD>),
    /// A running cue has passed the maximum time its STANDING_BY gave. Nothing is sent: the
    /// controller times it out by itself, and [`completed`](CommitDevice::completed) still
    /// sends COMPLETE.
    Late {
        /// The exchange of the cue.
        exchange: ExchangeId,
    },
    /// The time to answer a CANCEL has passed with no
    /// [`cancelled`](CommitDevice::cancelled). No answer is made up.
    Undecided {
        /// The exchange of the cue.
        exchange: ExchangeId,
    },
}

/// Why a [`CommitDevice`] did not take an answer of the application.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum CommitError {
    /// There is no such exchange: it is finished with, was replaced by another STANDBY or
    /// cancelled, or was not answered in time.
    #[error("no such exchange")]
    NoSuchExchange,
    /// The exchange is not at the step this answers.
    #[error("the exchange is not waiting for this answer")]
    WrongStep,
    /// The status may not be sent in answer to this message (section 6.7).
    #[error("a status this message is not answered with")]
    WrongStatus,
    /// The maximum time is a day or more.
    #[error("a maximum time of a day or more")]
    TimeTooLong,
    /// No more outputs can wait: [`poll`](CommitDevice::poll) until `None`.
    #[error("too many outputs waiting")]
    QueueFull,
}

/// A CANCEL of a running cue that is yet to be answered.
#[derive(Clone, Copy, Debug)]
struct Cancel {
    sequence: SequenceNumber,
    /// When it is too late to answer it, until that has been said.
    by: Option<Instant>,
}

#[derive(Clone, Copy, Debug)]
enum Step {
    /// A STANDBY the application is yet to answer.
    Asked {
        sequence: SequenceNumber,
        by: Instant,
    },
    /// STANDING_BY is sent.
    Standing { max_time: Duration },
    /// GO_2PC is received.
    Running {
        sequence: SequenceNumber,
        /// When the maximum time has passed, until that has been said.
        late_at: Option<Instant>,
        cancel: Option<Cancel>,
    },
}

/// One cue a STANDBY has named. There is one for a cue at a time.
#[derive(Clone, Copy, Debug)]
struct Exchange {
    id: ExchangeId,
    cue: Cue,
    format: CommandFormat,
    step: Step,
}

/// What time has brought about.
#[derive(Clone, Copy, Debug)]
enum Expiry {
    Standby,
    Late,
    Cancel,
}

/// A device of the two-phase commit command set: it answers STANDBY, GO_2PC and CANCEL, and
/// asks the application to run its cues.
///
/// It keeps the exchanges and nothing about a cue: whether it knows one, and how long it takes,
/// is the application's to say.
///
/// Give it every message [`read`](tutti_universal_sysex::read) returns, with the instant, then
/// [`poll`](Self::poll) until `None`; call [`on_timeout`](Self::on_timeout) at
/// [`deadline`](Self::deadline). See the [crate documentation](crate#two-phase-commit).
///
/// # Examples
///
/// A STANDBY answered:
///
/// ```
/// use core::time::Duration;
/// use tutti_show_control::{CommitDevice, CommitOutput, Config};
/// use tutti_midi1::U7;
/// use tutti_ump::{Instant, sysex7};
/// use tutti_universal_sysex::show_control::{
///     Command, CommandFormat, Cue, Message, SequenceNumber,
/// };
/// use tutti_universal_sysex::{DeviceId, Recipient, read};
///
/// let config = Config::new(DeviceId::DEFAULT, CommandFormat::Sound);
/// let mut device = CommitDevice::new(config);
/// let standby = Command::Standby {
///     sequence: SequenceNumber::new(1).unwrap(),
///     data: [U7::MIN; 4],
///     cue: Cue::new("12")?,
/// };
/// let message = Message::new(CommandFormat::Sound, standby)?;
/// // As it arrives, between F0 and F7.
/// let mut bytes = vec![0xF0];
/// let payload = message.payload(Recipient::AllCall);
/// bytes.extend(payload.as_slice().iter().map(|byte| byte.get()));
/// bytes.push(0xF7);
/// let now = Instant::from_micros(0);
/// device.receive(&read(sysex7::Message::try_from(&bytes[..])?), now)?;
///
/// let Some(CommitOutput::Ready { exchange, .. }) = device.poll() else {
///     panic!()
/// };
/// device.ready(exchange, Duration::from_secs(5), now)?;
/// let Some(CommitOutput::Send(standing_by)) = device.poll() else {
///     panic!()
/// };
/// # let _ = standing_by;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug)]
pub struct CommitDevice {
    config: Config,
    exchanges: Table<Exchange>,
    outputs: Queue<CommitOutput>,
    now: Instant,
    named: u64,
    overridden: bool,
    losses: Losses,
    checksum_errors: Losses,
    timeouts: Losses,
    late_cues: Losses,
    undecided_cancels: Losses,
}

impl CommitDevice {
    /// Makes a device with no exchange.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::{CommitDevice, Config};
    /// use tutti_universal_sysex::DeviceId;
    /// use tutti_universal_sysex::show_control::CommandFormat;
    ///
    /// let config = Config::new(DeviceId::DEFAULT, CommandFormat::Machinery);
    /// let device = CommitDevice::new(config.with_exchange_capacity(8));
    /// assert_eq!(device.deadline(), None);
    /// ```
    #[must_use]
    pub fn new(config: Config) -> Self {
        let exchanges = config.exchange_capacity;
        Self {
            config,
            exchanges: Table::new(exchanges),
            // An override answers each exchange with two outputs at most.
            outputs: Queue::new(exchanges.saturating_mul(2).saturating_add(2)),
            now: Instant::from_micros(0),
            named: 0,
            overridden: false,
            losses: Losses::default(),
            checksum_errors: Losses::default(),
            timeouts: Losses::default(),
            late_cues: Losses::default(),
            undecided_cancels: Losses::default(),
        }
    }

    /// Takes a message received at `now`. A message that is not a STANDBY, GO_2PC or CANCEL
    /// for this device changes nothing.
    ///
    /// # Errors
    ///
    /// [`QueueFull`] when too many outputs wait to be polled. The message was then not acted
    /// on; an application that polls until `None` after each message never sees this.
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
        let format = message.format();
        if !self.config.accepts(to, format) {
            return Ok(());
        }
        let command = message.command();
        let (Command::Standby { sequence, .. }
        | Command::Go2pc { sequence, .. }
        | Command::Cancel { sequence, .. }) = command
        else {
            return Ok(());
        };
        if self.outputs.is_full() {
            self.losses += Losses::refused(1);
            return Err(QueueFull);
        }
        if damaged {
            self.checksum_errors += Losses::refused(1);
            self.abort(format, sequence, StatusCode::CHECKSUM_ERROR);
            return Ok(());
        }
        match command {
            Command::Standby { data, cue, .. } => self.standby(format, sequence, data, cue),
            Command::Go2pc { data, cue, .. } => self.go(format, sequence, data, cue),
            Command::Cancel { cue, .. } => self.cancel(format, sequence, cue),
            _ => {}
        }
        Ok(())
    }

    /// Returns the next thing to do, or `None` when there is none.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::CommitDevice;
    ///
    /// # fn send_all(device: &mut CommitDevice) {
    /// while let Some(output) = device.poll() {
    ///     // Send what is to be sent, and start what is asked.
    /// }
    /// # }
    /// ```
    pub fn poll(&mut self) -> Option<CommitOutput> {
        while self.outputs.is_empty() {
            let (at, expiry) = self.next_expiry()?;
            if self.expiry_time(at, expiry) > Some(self.now) {
                return None;
            }
            self.expire(at, expiry);
        }
        self.outputs.pop()
    }

    /// Says that the time is `now`. Then [`poll`](Self::poll).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::CommitDevice;
    /// use tutti_ump::Instant;
    ///
    /// # fn wake(device: &mut CommitDevice, now: Instant) {
    /// device.on_timeout(now);
    /// while let Some(output) = device.poll() {
    ///     // An answer that time has brought about.
    /// }
    /// # }
    /// ```
    pub fn on_timeout(&mut self, now: Instant) {
        self.now = self.now.max(now);
    }

    /// Returns when to call [`on_timeout`](Self::on_timeout), or `None` while nothing waits for
    /// a time.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::{CommitDevice, Config};
    /// use tutti_universal_sysex::DeviceId;
    /// use tutti_universal_sysex::show_control::CommandFormat;
    ///
    /// let device = CommitDevice::new(Config::new(DeviceId::DEFAULT, CommandFormat::Sound));
    /// assert_eq!(device.deadline(), None);
    /// ```
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        if !self.outputs.is_empty() {
            return Some(self.now);
        }
        let (at, expiry) = self.next_expiry()?;
        self.expiry_time(at, expiry)
    }

    /// Answers a [`CommitOutput::Ready`]: the cue is ready, and takes at most `max_time` to
    /// run. STANDING_BY is the next output.
    ///
    /// The time may be longer than the cue takes, never shorter, and counts any wait for an
    /// operator (section 5, STANDING_BY). A `max_time` of zero states no time, and the cue is
    /// late after two seconds.
    ///
    /// # Errors
    ///
    /// [`CommitError::NoSuchExchange`], after two seconds less the margin among other things;
    /// [`CommitError::WrongStep`]; [`CommitError::TimeTooLong`]; [`CommitError::QueueFull`].
    pub fn ready(
        &mut self,
        exchange: ExchangeId,
        max_time: Duration,
        now: Instant,
    ) -> Result<(), CommitError> {
        self.on_timeout(now);
        let at = self.find(exchange)?;
        let Step::Asked { sequence, by } = self.exchanges[at].step else {
            return Err(CommitError::WrongStep);
        };
        // Too late: the ABORT that says so is the next output.
        if self.now >= by {
            return Err(CommitError::NoSuchExchange);
        }
        let written =
            StandardTimeSpecification::rounded_up(max_time).ok_or(CommitError::TimeTooLong)?;
        self.room(1)?;
        let Exchange { cue, format, .. } = self.exchanges[at];
        self.exchanges[at].step = Step::Standing { max_time };
        self.send(
            format,
            Command::StandingBy {
                sequence,
                max_time: written,
                cue: Some(cue),
            },
        );
        Ok(())
    }

    /// Says that the cue cannot be made ready, or cannot be run to its end: ABORT with
    /// `refusal` is the next output, and the exchange is finished with.
    ///
    /// A cue data value the application does not accept is answered this way with the
    /// status of the lowest numbered one that is wrong (section 6.8), and one it does not use
    /// is not to be checked.
    ///
    /// # Errors
    ///
    /// [`CommitError::NoSuchExchange`]; [`CommitError::WrongStep`] for a cue that is standing
    /// by, which there is no message to abort (see
    /// [`discard_standing`](Self::discard_standing)); [`CommitError::WrongStatus`];
    /// [`CommitError::QueueFull`].
    pub fn refuse(
        &mut self,
        exchange: ExchangeId,
        refusal: Refusal,
        now: Instant,
    ) -> Result<(), CommitError> {
        self.on_timeout(now);
        let at = self.find(exchange)?;
        let (sequence, answers) = match self.exchanges[at].step {
            Step::Asked { sequence, by } if self.now < by => (sequence, refusal.answers_standby()),
            Step::Asked { .. } => return Err(CommitError::NoSuchExchange),
            Step::Running { sequence, .. } => (sequence, refusal.answers_go()),
            Step::Standing { .. } => return Err(CommitError::WrongStep),
        };
        if !answers {
            return Err(CommitError::WrongStatus);
        }
        self.room(1)?;
        let format = self.exchanges[at].format;
        self.exchanges.remove(at);
        self.abort(format, sequence, refusal.status());
        Ok(())
    }

    /// Says that a running cue has ended: COMPLETE is the next output, after CANCELLED
    /// "completing" if a CANCEL of it is unanswered.
    ///
    /// # Errors
    ///
    /// [`CommitError::NoSuchExchange`]; [`CommitError::WrongStep`] for a cue that is not
    /// running; [`CommitError::QueueFull`].
    ///
    /// See [the type's example](Self#examples).
    pub fn completed(&mut self, exchange: ExchangeId, now: Instant) -> Result<(), CommitError> {
        self.on_timeout(now);
        let at = self.find(exchange)?;
        let Step::Running {
            sequence, cancel, ..
        } = self.exchanges[at].step
        else {
            return Err(CommitError::WrongStep);
        };
        self.room(2)?;
        let Exchange { cue, format, .. } = self.exchanges[at];
        self.exchanges.remove(at);
        if let Some(cancel) = cancel {
            self.cancelled_as(format, cancel.sequence, Disposition::Completing);
        }
        self.send(
            format,
            Command::Complete {
                sequence,
                cue: Some(cue),
            },
        );
        Ok(())
    }

    /// Answers a [`CommitOutput::Cancel`] with what becomes of the cue: CANCELLED is the next
    /// output.
    ///
    /// With [`Disposition::Completing`] the cue runs on, and [`completed`](Self::completed)
    /// follows. With the others the exchange is finished with: a cue that was paused goes on
    /// after a new STANDBY and GO_2PC, which the application tells apart by the cue it
    /// paused.
    ///
    /// # Errors
    ///
    /// [`CommitError::NoSuchExchange`]; [`CommitError::WrongStep`] when no CANCEL waits for an
    /// answer; [`CommitError::WrongStatus`] for "not standing by" and "manual override", which
    /// the device says by itself; [`CommitError::QueueFull`].
    pub fn cancelled(
        &mut self,
        exchange: ExchangeId,
        disposition: Disposition,
        now: Instant,
    ) -> Result<(), CommitError> {
        self.on_timeout(now);
        if matches!(
            disposition,
            Disposition::NotStandingBy | Disposition::ManualOverride
        ) {
            return Err(CommitError::WrongStatus);
        }
        let at = self.find(exchange)?;
        let Step::Running {
            sequence,
            late_at,
            cancel: Some(cancel),
        } = self.exchanges[at].step
        else {
            return Err(CommitError::WrongStep);
        };
        self.room(1)?;
        let format = self.exchanges[at].format;
        if disposition == Disposition::Completing {
            self.exchanges[at].step = Step::Running {
                sequence,
                late_at,
                cancel: None,
            };
        } else {
            self.exchanges.remove(at);
        }
        self.cancelled_as(format, cancel.sequence, disposition);
        Ok(())
    }

    /// Forgets a cue that is standing by, so that another has room: a GO_2PC for it is then
    /// answered "not standing by".
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::{CommitDevice, CommitError, ExchangeId};
    ///
    /// # fn unload(device: &mut CommitDevice, exchange: ExchangeId) -> Result<(), CommitError> {
    /// // The application unloads the cue it had made ready.
    /// device.discard_standing(exchange)?;
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// [`CommitError::NoSuchExchange`]; [`CommitError::WrongStep`] for a cue that is not
    /// standing by.
    pub fn discard_standing(&mut self, exchange: ExchangeId) -> Result<(), CommitError> {
        let at = self.find(exchange)?;
        let Step::Standing { .. } = self.exchanges[at].step else {
            return Err(CommitError::WrongStep);
        };
        self.exchanges.remove(at);
        Ok(())
    }

    /// The operator takes over (section 6.4.5). Each running cue's GO_2PC is answered ABORT
    /// "manual override initiated", what else waits for an answer gets that of an override,
    /// and every exchange is forgotten. Until [`end_override`](Self::end_override) each
    /// STANDBY, GO_2PC and CANCEL is answered that the operator has taken over, and none is
    /// acted on.
    ///
    /// A cue that was running may still end. Its GO_2PC has had its ABORT, so
    /// [`completed`](Self::completed) then returns [`CommitError::NoSuchExchange`] and no
    /// COMPLETE is sent, after [`end_override`](Self::end_override) too.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::{CommitDevice, CommitError};
    /// use tutti_ump::Instant;
    ///
    /// # fn operator(device: &mut CommitDevice, now: Instant) -> Result<(), CommitError> {
    /// device.begin_override(now)?;
    /// while let Some(output) = device.poll() {
    ///     // Send the ABORTs.
    /// }
    /// device.end_override();
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// [`CommitError::QueueFull`]; nothing is changed then.
    pub fn begin_override(&mut self, now: Instant) -> Result<(), CommitError> {
        self.on_timeout(now);
        self.room(self.exchanges.len() * 2)?;
        self.overridden = true;
        for at in 0..self.exchanges.len() {
            let Exchange { format, step, .. } = self.exchanges[at];
            match step {
                Step::Asked { sequence, .. } => {
                    self.abort(format, sequence, StatusCode::MANUAL_OVERRIDE_IN_PROGRESS);
                }
                Step::Standing { .. } => {}
                Step::Running {
                    sequence, cancel, ..
                } => {
                    self.abort(format, sequence, StatusCode::MANUAL_OVERRIDE);
                    if let Some(cancel) = cancel {
                        let status = Disposition::ManualOverride;
                        self.cancelled_as(format, cancel.sequence, status);
                    }
                }
            }
        }
        self.exchanges.clear();
        Ok(())
    }

    /// The operator hands back: messages are acted on again. A controller begins each cue
    /// anew with STANDBY.
    ///
    /// See [`begin_override`](Self::begin_override)'s example.
    pub fn end_override(&mut self) {
        self.overridden = false;
    }

    /// The messages refused because too many outputs waited.
    #[must_use]
    pub const fn losses(&self) -> Losses {
        self.losses
    }

    /// The messages whose checksum did not hold.
    #[must_use]
    pub const fn checksum_errors(&self) -> Losses {
        self.checksum_errors
    }

    /// The STANDBYs the application did not answer in time.
    #[must_use]
    pub const fn timeouts(&self) -> Losses {
        self.timeouts
    }

    /// The cues that ran past their maximum time.
    #[must_use]
    pub const fn late_cues(&self) -> Losses {
        self.late_cues
    }

    /// The CANCELs the application did not decide in time.
    #[must_use]
    pub const fn undecided_cancels(&self) -> Losses {
        self.undecided_cancels
    }

    fn find(&self, exchange: ExchangeId) -> Result<usize, CommitError> {
        self.exchanges
            .iter()
            .position(|entry| entry.id == exchange)
            .ok_or(CommitError::NoSuchExchange)
    }

    fn find_cue(&self, cue: &Cue) -> Option<usize> {
        self.exchanges.iter().position(|entry| entry.cue == *cue)
    }

    fn room(&self, outputs: usize) -> Result<(), CommitError> {
        if self.outputs.room() < outputs {
            return Err(CommitError::QueueFull);
        }
        Ok(())
    }

    /// The instant an answer must be made by, for a message received now.
    fn answer_by(&self) -> Instant {
        let time = ANSWER_TIME.saturating_sub(self.config.answer_margin);
        self.now.checked_add(time).unwrap_or(self.now)
    }

    fn standby(
        &mut self,
        format: CommandFormat,
        sequence: SequenceNumber,
        data: [U7; 4],
        cue: Cue,
    ) {
        if self.overridden {
            return self.abort(format, sequence, StatusCode::MANUAL_OVERRIDE_IN_PROGRESS);
        }
        if let Some(at) = self.find_cue(&cue) {
            if matches!(self.exchanges[at].step, Step::Running { .. }) {
                return self.abort(format, sequence, StatusCode::CUE_OUT_OF_SEQUENCE);
            }
            self.exchanges.remove(at);
        }
        self.named += 1;
        let exchange = Exchange {
            id: ExchangeId(self.named),
            cue,
            format,
            step: Step::Asked {
                sequence,
                by: self.answer_by(),
            },
        };
        match self.exchanges.push(exchange) {
            Ok(()) => self.ask(CommitOutput::Ready {
                exchange: exchange.id,
                cue,
                data,
            }),
            Err(_) => self.abort(format, sequence, StatusCode::TOO_MANY_CUES_ACTIVE),
        }
    }

    fn go(&mut self, format: CommandFormat, sequence: SequenceNumber, data: [U7; 4], cue: Cue) {
        if self.overridden {
            return self.abort(format, sequence, StatusCode::MANUAL_OVERRIDE_IN_PROGRESS);
        }
        let standing = self
            .find_cue(&cue)
            .and_then(|at| match self.exchanges[at].step {
                Step::Standing { max_time } => Some((at, max_time)),
                _ => None,
            });
        let Some((at, max_time)) = standing else {
            return self.abort(format, sequence, StatusCode::NOT_STANDING_BY);
        };
        // A maximum time of zero states none.
        let max_time = if max_time.is_zero() {
            ANSWER_TIME
        } else {
            max_time
        };
        self.exchanges[at].format = format;
        self.exchanges[at].step = Step::Running {
            sequence,
            late_at: self.now.checked_add(max_time),
            cancel: None,
        };
        let exchange = self.exchanges[at].id;
        self.ask(CommitOutput::Go {
            exchange,
            cue,
            data,
        });
    }

    fn cancel(&mut self, format: CommandFormat, sequence: SequenceNumber, cue: Cue) {
        if self.overridden {
            return self.cancelled_as(format, sequence, Disposition::ManualOverride);
        }
        let Some(at) = self.find_cue(&cue) else {
            return self.cancelled_as(format, sequence, Disposition::NotStandingBy);
        };
        let by = self.answer_by();
        let entry = &mut self.exchanges[at];
        match &mut entry.step {
            Step::Asked { .. } | Step::Standing { .. } => {
                self.exchanges.remove(at);
                self.cancelled_as(format, sequence, Disposition::Terminated);
            }
            Step::Running { cancel, .. } => {
                *cancel = Some(Cancel {
                    sequence,
                    by: Some(by),
                });
                let exchange = entry.id;
                self.ask(CommitOutput::Cancel { exchange });
            }
        }
    }

    fn expiry_time(&self, at: usize, expiry: Expiry) -> Option<Instant> {
        match (self.exchanges[at].step, expiry) {
            (Step::Asked { by, .. }, Expiry::Standby) => Some(by),
            (Step::Running { late_at, .. }, Expiry::Late) => late_at,
            (Step::Running { cancel, .. }, Expiry::Cancel) => cancel?.by,
            _ => None,
        }
    }

    /// What time brings about first.
    fn next_expiry(&self) -> Option<(usize, Expiry)> {
        let kinds = [Expiry::Standby, Expiry::Late, Expiry::Cancel];
        (0..self.exchanges.len())
            .flat_map(|at| kinds.map(|expiry| (at, expiry)))
            .filter_map(|(at, expiry)| Some((self.expiry_time(at, expiry)?, at, expiry)))
            .min_by_key(|&(time, _, _)| time)
            .map(|(_, at, expiry)| (at, expiry))
    }

    fn expire(&mut self, at: usize, expiry: Expiry) {
        let Exchange {
            id, format, step, ..
        } = self.exchanges[at];
        match (step, expiry) {
            (Step::Asked { sequence, .. }, Expiry::Standby) => {
                self.timeouts += Losses::refused(1);
                self.exchanges.remove(at);
                self.abort(format, sequence, StatusCode::UNKNOWN);
            }
            (
                Step::Running {
                    sequence, cancel, ..
                },
                Expiry::Late,
            ) => {
                self.late_cues += Losses::refused(1);
                self.exchanges[at].step = Step::Running {
                    sequence,
                    late_at: None,
                    cancel,
                };
                self.ask(CommitOutput::Late { exchange: id });
            }
            (
                Step::Running {
                    sequence,
                    late_at,
                    cancel: Some(cancel),
                },
                Expiry::Cancel,
            ) => {
                self.undecided_cancels += Losses::refused(1);
                self.exchanges[at].step = Step::Running {
                    sequence,
                    late_at,
                    cancel: Some(Cancel { by: None, ..cancel }),
                };
                self.ask(CommitOutput::Undecided { exchange: id });
            }
            _ => {}
        }
    }

    fn abort(&mut self, format: CommandFormat, sequence: SequenceNumber, status: StatusCode) {
        self.send(format, Command::Abort { status, sequence });
    }

    fn cancelled_as(
        &mut self,
        format: CommandFormat,
        sequence: SequenceNumber,
        disposition: Disposition,
    ) {
        let status = StatusCode::from(disposition);
        self.send(format, Command::Cancelled { status, sequence });
    }

    fn send(&mut self, format: CommandFormat, command: Command) {
        // Every status put here is one its message may carry, so this is always a message.
        if let Ok(message) = Message::new(format, command) {
            let payload = message.payload(self.config.controller);
            self.ask(CommitOutput::Send(payload));
        }
    }

    fn ask(&mut self, output: CommitOutput) {
        // Room is seen to before anything is done.
        if self.outputs.push(output).is_err() {
            self.losses += Losses::refused(1);
        }
    }
}
