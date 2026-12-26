//! [`CueDevice`]: the cues it keeps, and what each command does to them.

use core::cmp::Ordering;
use core::time::Duration;

use tutti_midi1::{U7, U14};
use tutti_units::Losses;
use tutti_universal_sysex::mtc;
use tutti_universal_sysex::show_control::{
    Command, Cue, CueField, MAX_CUE_BYTES, StandardTimeSpecification,
};
use tutti_universal_sysex::tutti_ump::Instant;
use tutti_universal_sysex::universal::RealTime;
use tutti_universal_sysex::{Addressed, Read, Recipient, Universal};

use crate::bounded::{Queue, Table};
use crate::clock::{Arm, Chase, Clock, Follow};
use crate::config::{Config, Paths};

/// How a cue is started.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CueKind {
    /// By a command.
    Manual,
    /// By a command, or by the clock of its list when that reaches the Go Time (RP-002
    /// section 5, GO/JAM_CLOCK).
    AutoFollow(StandardTimeSpecification),
}

/// A cue of the table.
#[derive(Clone, Copy, Debug)]
struct Entry {
    cue: Cue,
    /// The Go Time of an Auto Follow cue.
    follow: Option<Follow>,
}

/// What [`CueDevice::poll`] asks of the application.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Output {
    /// Start the cue, or start it again.
    Start {
        /// The cue, as the app added it.
        cue: Cue,
        /// How long the change is to take, or `None` for the cue's own time.
        duration: Option<Duration>,
    },
    /// Take the cue to its off state.
    GoOff {
        /// The cue.
        cue: Cue,
        /// How long the change is to take, or `None` for the cue's own time.
        duration: Option<Duration>,
    },
    /// Halt the change the cue is making, so that [`Output::Resume`] can go on with it.
    Stop {
        /// The cue.
        cue: Cue,
    },
    /// Go on with the change of a stopped cue.
    Resume {
        /// The cue.
        cue: Cue,
    },
    /// Put the cue in standby: make ready what it takes to start it at once.
    Load {
        /// The cue.
        cue: Cue,
    },
    /// Give a generic control a value.
    Set {
        /// The control. [`LightingFunction`](tutti_universal_sysex::show_control::LightingFunction)
        /// names those of lighting.
        control: U14,
        /// The value.
        value: U14,
        /// How long the change is to take, or `None` for at once.
        duration: Option<Duration>,
    },
    /// Run a macro.
    Fire(U7),
    /// Turn every function and output off, without changing the settings of the controls.
    AllOff,
    /// Bring every function and output back as it was before [`Output::AllOff`].
    Restore,
    /// End every cue and bring every timed function to its state at power up, without changing
    /// the settings of the controls. A [`Output::Load`] follows for the first cue of each list.
    Reset,
}

/// A message refused because its command does not fit with those that wait.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("no room for another command")]
pub struct QueueFull;

/// The cue is not one that was started and has not ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("the cue is not active")]
pub struct NotActive;

/// The device has no cue with that number, list and path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("the device has no such cue")]
pub struct NoSuchCue;

/// Why a cue was not added.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum AddCueError {
    /// There is no room for another cue.
    #[error("no room for another cue")]
    CuesFull,
    /// There is no room for another cue list.
    #[error("no room for another cue list")]
    ListsFull,
    /// The cue is in a list, and the device has none.
    #[error("the device has no cue lists")]
    NoCueLists,
    /// The cue is on a path, and the device has none.
    #[error("the device has no cue paths")]
    NoCuePaths,
    /// The Go Time is negative.
    #[error("a negative Go Time")]
    NegativeGoTime,
    /// A number of the cue has more subsections than the device takes.
    #[error("more subsections than the device takes")]
    TooManySubsections,
}

/// The place of a cue list on a path: which cue is in standby, the one the next GO starts.
#[derive(Clone, Copy, Debug)]
enum Standby {
    /// The first cue.
    Top,
    /// The first cue numbered this or higher.
    At(CueField),
    /// None: the last has gone.
    Past,
}

/// One cue list on one cue path, made when its first cue is added.
#[derive(Clone, Copy, Debug)]
struct List {
    path: Option<CueField>,
    list: Option<CueField>,
    standby: Standby,
    /// The number of the cue that was started last and has not been taken off.
    current: Option<CueField>,
}

/// A cue that was started, or is going off, and has not ended.
#[derive(Clone, Copy, Debug)]
struct Active {
    cue: Cue,
    stopped: bool,
}

/// Where a STANDBY or SEQUENCE command moves the standby of a list.
#[derive(Clone, Copy, Debug)]
enum Step {
    NextCue,
    PreviousCue,
    NextParent,
    PreviousParent,
}

impl Step {
    /// The cue of `cues` to move to from the one at `from`, `cues.len()` for past the last.
    fn target(self, cues: &[Entry], from: usize) -> Option<Cue> {
        let parent = |cue: &Cue| cue.number().parent().len();
        let parents = |one: &Cue, other: &Cue| {
            parent(one)
                .cmp(&parent(other))
                .then_with(|| one.number().parent().cmp(other.number().parent()))
        };
        match self {
            Self::NextCue => cues.get(from + 1).map(|entry| &entry.cue),
            Self::PreviousCue => cues.get(from.checked_sub(1)?).map(|entry| &entry.cue),
            Self::NextParent => {
                let at = &cues.get(from)?.cue;
                cues[from..]
                    .iter()
                    .map(|entry| &entry.cue)
                    .find(|cue| parents(cue, at) == Ordering::Greater)
            }
            Self::PreviousParent => {
                let before = match cues.get(from) {
                    Some(at) => cues[..from]
                        .iter()
                        .map(|entry| &entry.cue)
                        .rfind(|cue| parents(cue, &at.cue) == Ordering::Less)?,
                    None => &cues.last()?.cue,
                };
                cues.iter()
                    .map(|entry| &entry.cue)
                    .find(|cue| parents(cue, before) == Ordering::Equal)
            }
        }
        .copied()
    }

    /// Whether the move to `one` comes before the move to `other`, when the lists are not all at
    /// the same place: the closest one, in the direction of the step.
    fn closest(self, one: &Cue, other: &Cue) -> Ordering {
        let numbers = one.number().cmp_numbers(other.number());
        match self {
            Self::NextCue | Self::NextParent => numbers,
            Self::PreviousCue => numbers.reverse(),
            // The greatest parent, and in it the lowest cue.
            Self::PreviousParent => {
                let (one, other) = (one.number().parent(), other.number().parent());
                other
                    .len()
                    .cmp(&one.len())
                    .then_with(|| other.cmp(one))
                    .then(numbers)
            }
        }
    }
}

/// The cue, list and path a command names, as far as the device supports them.
#[derive(Clone, Copy, Debug)]
struct Named {
    number: CueField,
    list: Option<CueField>,
    /// The base path where the command names none.
    path: Option<CueField>,
}

/// Whether `cue` is one `named` means: its number, its list if one is named, and its path.
fn is_named(cue: &Cue, named: &Named) -> bool {
    cue.number().cmp_numbers(&named.number) == Ordering::Equal
        && named
            .list
            .as_ref()
            .is_none_or(|list| same(cue.list(), Some(list)))
        && same(cue.path(), named.path.as_ref())
}

/// Closes or opens `name` among the closed names, `has_cues` saying which names some cue is
/// under. Returns `false` if no cue is under `name` and it is not closed: there is no such one.
fn set_closed(
    names: &mut Table<CueField>,
    name: CueField,
    closed: bool,
    has_cues: impl Fn(&CueField) -> bool,
) -> bool {
    let at = names
        .iter()
        .position(|entry| same(Some(entry), Some(&name)));
    if at.is_none() && !has_cues(&name) {
        return false;
    }
    match (at, closed) {
        (Some(at), false) => names.remove(at),
        (None, true) => {
            // There is room for every name with a cue: a full table holds one without.
            if names.is_full()
                && let Some(stale) = names.iter().position(|entry| !has_cues(entry))
            {
                names.remove(stale);
            }
            // With no list capacity there is no list to close.
            let _ = names.push(name);
        }
        _ => {}
    }
    true
}

/// How long past the time a Full Message cued the start of its source may be: two frames of
/// the slowest rate, and a little more.
const CUED_START: Duration = Duration::from_millis(100);

/// What a clock command does.
#[derive(Clone, Copy, Debug)]
enum ClockCommand {
    Start,
    Stop,
    Set(Duration),
    ChaseOn,
    ChaseOff,
}

/// The order of two optional fields: none before any, then as cue numbers order.
fn compare(one: Option<&CueField>, other: Option<&CueField>) -> Ordering {
    match (one, other) {
        (Some(one), Some(other)) => one.cmp_numbers(other),
        (one, other) => one.is_some().cmp(&other.is_some()),
    }
}

fn same(one: Option<&CueField>, other: Option<&CueField>) -> bool {
    compare(one, other) == Ordering::Equal
}

/// The order of the cue table: by path, then list, then number.
fn order(one: &Cue, other: &Cue) -> Ordering {
    compare(one.path(), other.path())
        .then_with(|| compare(one.list(), other.list()))
        .then_with(|| one.number().cmp_numbers(other.number()))
}

fn is_same_cue(one: &Cue, other: &Cue) -> bool {
    order(one, other) == Ordering::Equal
}

fn subsections(field: &CueField) -> impl Iterator<Item = &str> {
    field.as_str().split('.').skip(1).filter(|s| !s.is_empty())
}

/// Returns `field` with at most `most` subsections, or `None` if nothing is left of it.
fn cut(field: &CueField, most: usize) -> Option<CueField> {
    if subsections(field).count() <= most {
        return Some(*field);
    }
    let parent = field.as_str().split('.').next().unwrap_or("");
    let mut text = [0; MAX_CUE_BYTES];
    let mut length = 0;
    for (at, part) in core::iter::once(parent)
        .chain(subsections(field).take(most))
        .enumerate()
    {
        if at > 0 {
            text[length] = b'.';
            length += 1;
        }
        text[length..length + part.len()].copy_from_slice(part.as_bytes());
        length += part.len();
    }
    CueField::new(core::str::from_utf8(&text[..length]).ok()?).ok()
}

/// The controlled device of MIDI Show Control: cue lists and the commands that run them.
///
/// It sends nothing: the commands it takes have no answer.
///
/// Commands wait in the order they arrive, and [`poll`](Self::poll) carries the next one out
/// when what the one before asked has been taken. After [`new`](Self::new), nothing it does
/// allocates.
///
/// # Examples
///
/// See the [crate documentation](crate#using-it).
#[derive(Debug)]
pub struct CueDevice {
    config: Config,
    cues: Table<Entry>,
    /// The clock of each cue list that has a cue.
    clocks: Table<Clock>,
    /// The latest instant given.
    now: Instant,
    /// Where a Full Message cued the time code, until its source starts.
    cued: Option<Duration>,
    lists: Table<List>,
    /// The cue lists and cue paths that are closed, kept when their last cue is removed.
    closed_lists: Table<CueField>,
    closed_paths: Table<CueField>,
    active: Table<Active>,
    /// An ALL_OFF has not been restored from.
    all_off: bool,
    commands: Queue<Command>,
    outputs: Queue<Output>,
    losses: Losses,
    ignored_commands: u64,
    cut_fields: u64,
}

impl CueDevice {
    /// Creates a device with no cues.
    ///
    /// See the [crate documentation](crate#using-it).
    #[must_use]
    pub fn new(config: Config) -> Self {
        // The most one command asks: something of every active cue and every list, and one more.
        let outputs = config
            .active_capacity
            .saturating_add(config.list_capacity)
            .saturating_add(1);
        Self {
            cues: Table::new(config.cue_capacity),
            clocks: Table::new(config.list_capacity),
            now: Instant::from_micros(0),
            cued: None,
            lists: Table::new(config.list_capacity),
            closed_lists: Table::new(config.list_capacity),
            closed_paths: Table::new(config.list_capacity),
            active: Table::new(config.active_capacity),
            all_off: false,
            commands: Queue::new(config.command_capacity),
            outputs: Queue::new(outputs),
            losses: Losses::ZERO,
            ignored_commands: 0,
            cut_fields: 0,
            config,
        }
    }

    /// Adds a cue the application has, one number on one list and path.
    ///
    /// The first cue of a list is the one in standby at first, the one a GO with no number
    /// starts. A cue already there takes the new `kind`. An Auto Follow cue whose Go Time the
    /// clock of its list is past waits for the clock to be moved back.
    ///
    /// # Errors
    ///
    /// [`AddCueError`] if there is no room, or the cue has what the device does not support.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::{Config, CueDevice, CueKind};
    /// use tutti_universal_sysex::DeviceId;
    /// use tutti_universal_sysex::show_control::{CommandFormat, Cue};
    ///
    /// let mut device = CueDevice::new(Config::new(DeviceId::DEFAULT, CommandFormat::Sound));
    /// device.add_cue(Cue::new("12.5")?.with_list("2")?, CueKind::Manual)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn add_cue(&mut self, cue: Cue, kind: CueKind) -> Result<(), AddCueError> {
        if cue.list().is_some() && !self.config.cue_lists {
            return Err(AddCueError::NoCueLists);
        }
        if cue.path().is_some() && self.config.paths == Paths::Unsupported {
            return Err(AddCueError::NoCuePaths);
        }
        let too_deep = [Some(cue.number()), cue.list(), cue.path()]
            .into_iter()
            .flatten()
            .any(|field| subsections(field).count() > self.config.max_subsections);
        if too_deep {
            return Err(AddCueError::TooManySubsections);
        }
        let go = match kind {
            CueKind::Manual => None,
            CueKind::AutoFollow(time) => Some(time.duration().ok_or(AddCueError::NegativeGoTime)?),
        };
        // Ahead of a clock that has not passed its Go Time.
        let follow = go.map(|go| {
            let time = self
                .clock_of(cue.list())
                .map_or(Duration::ZERO, |at| self.clocks[at].time_at(self.now));
            let arm = if go >= time { Arm::Ahead } else { Arm::Passed };
            Follow { go, arm }
        });
        let at = match self.cues.binary_search_by(|entry| order(&entry.cue, &cue)) {
            Ok(at) => {
                self.cues[at].follow = follow;
                return Ok(());
            }
            Err(at) => at,
        };
        if self.cues.is_full() {
            return Err(AddCueError::CuesFull);
        }
        if self.list_of(&cue).is_none() {
            let list = List {
                path: cue.path().copied(),
                list: cue.list().copied(),
                standby: Standby::Top,
                current: None,
            };
            self.lists.push(list).map_err(|_| AddCueError::ListsFull)?;
        }
        if self.clock_of(cue.list()).is_none() {
            // There are no more clocks than lists.
            self.clocks
                .push(Clock::new(cue.list().copied(), self.now))
                .map_err(|_| AddCueError::ListsFull)?;
        }
        self.cues
            .insert(at, Entry { cue, follow })
            .map_err(|_| AddCueError::CuesFull)
    }

    /// Removes a cue the application no longer has.
    ///
    /// A cue that is active stays so until it is [`completed`](Self::completed), and STOP,
    /// RESUME and a GO_OFF with no number still reach it. A standby on it moves to the next cue,
    /// and it is no longer the current cue of its list. A list with no cue left is gone, so a
    /// cue added to it later finds it new, with its first cue in standby.
    ///
    /// A closed list or path stays closed when its last cue is removed. As many such names are
    /// kept as the device has room for lists; the oldest is forgotten, and its list or path open
    /// again, only when that room is needed to close another.
    ///
    /// # Errors
    ///
    /// [`NoSuchCue`] if the device has no cue with that number, list and path.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::{Config, CueDevice, CueKind, NoSuchCue};
    /// use tutti_universal_sysex::DeviceId;
    /// use tutti_universal_sysex::show_control::{CommandFormat, Cue};
    ///
    /// let mut device = CueDevice::new(Config::new(DeviceId::DEFAULT, CommandFormat::Sound));
    /// let cue = Cue::new("1")?;
    /// device.add_cue(cue, CueKind::Manual)?;
    /// device.remove_cue(&cue)?;
    /// assert_eq!(device.remove_cue(&cue), Err(NoSuchCue));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn remove_cue(&mut self, cue: &Cue) -> Result<(), NoSuchCue> {
        let at = self
            .cues
            .binary_search_by(|entry| order(&entry.cue, cue))
            .map_err(|_| NoSuchCue)?;
        // `list_of` answers for every cue in the table.
        let list = self.list_of(cue).ok_or(NoSuchCue)?;
        let number = *self.cues[at].cue.number();
        let standby = self.standby_of(list);
        let was_standby = standby.is_some_and(|cue| cue.number().cmp_numbers(&number).is_eq());
        self.cues.remove(at);
        let range = self.cues_of(list);
        if range.is_empty() {
            self.lists.remove(list);
            if !self
                .lists
                .iter()
                .any(|entry| same(entry.list.as_ref(), cue.list()))
                && let Some(clock) = self.clock_of(cue.list())
            {
                self.clocks.remove(clock);
            }
            return Ok(());
        }
        if was_standby && !matches!(self.lists[list].standby, Standby::Top) {
            self.lists[list].standby = self.standby_after(list, &number);
        }
        if same(self.lists[list].current.as_ref(), Some(&number)) {
            self.lists[list].current = None;
        }
        Ok(())
    }

    /// The standby of the list at `list` once it is past the cue numbered `number`.
    fn standby_after(&self, list: usize, number: &CueField) -> Standby {
        let cues = &self.cues[self.cues_of(list)];
        let next = cues
            .partition_point(|entry| entry.cue.number().cmp_numbers(number) != Ordering::Greater);
        match cues.get(next) {
            Some(next) => Standby::At(*next.cue.number()),
            None => Standby::Past,
        }
    }

    /// Takes a message received at `now`. A message that is not for this device changes nothing,
    /// and nor does a command the device does not act on: those of the two-phase commit.
    ///
    /// # Errors
    ///
    /// [`QueueFull`] if the command does not fit with those waiting. It is counted in
    /// [`losses`](Self::losses), and was not acted on: a STOP, ALL_OFF or RESET refused this way
    /// has stopped nothing. An app that calls [`poll`](Self::poll) until `None` after each
    /// message never fills the queue.
    ///
    /// # Examples
    ///
    /// See the [crate documentation](crate#using-it).
    pub fn receive(&mut self, message: &Read, now: Instant) -> Result<(), QueueFull> {
        self.tick(now);
        let Read::Universal(Addressed {
            device_id,
            message: Universal::RealTime(RealTime::ShowControl(message)),
        }) = message
        else {
            return Ok(());
        };
        let format = message.format().get();
        let all_types = 0x7F;
        if !self.is_addressed(*device_id)
            || (format != all_types && !self.config.formats[usize::from(format)])
        {
            return Ok(());
        }
        let command = message.command();
        if !matches!(
            command,
            Command::Go(_)
                | Command::Stop(_)
                | Command::Resume(_)
                | Command::TimedGo { .. }
                | Command::Load(_)
                | Command::Set { .. }
                | Command::Fire(_)
                | Command::AllOff
                | Command::Restore
                | Command::Reset
                | Command::GoOff(_)
                | Command::StandbyPlus(_)
                | Command::StandbyMinus(_)
                | Command::SequencePlus(_)
                | Command::SequenceMinus(_)
                | Command::OpenCueList(_)
                | Command::CloseCueList(_)
                | Command::OpenCuePath(_)
                | Command::CloseCuePath(_)
                | Command::GoJamClock(_)
                | Command::StartClock(_)
                | Command::StopClock(_)
                | Command::ZeroClock(_)
                | Command::SetClock { .. }
                | Command::MtcChaseOn(_)
                | Command::MtcChaseOff(_)
        ) {
            return Ok(());
        }
        self.commands.push(command).map_err(|_| {
            self.losses += Losses::refused(1);
            QueueFull
        })
    }

    fn is_addressed(&self, to: Recipient) -> bool {
        match to {
            Recipient::AllCall => true,
            Recipient::Device(to) => {
                let group = to.get().checked_sub(0x70);
                to == self.config.id
                    || group.is_some_and(|group| self.config.groups[usize::from(group)])
            }
        }
    }

    /// Returns the next thing the application must do, or `None` when nothing waits.
    ///
    /// When what one command asked has all been taken, this carries out the next.
    ///
    /// # Examples
    ///
    /// See the [crate documentation](crate#using-it).
    pub fn poll(&mut self) -> Option<Output> {
        while self.outputs.is_empty() {
            if let Some(due) = self.next_due() {
                self.start_due(due);
            } else {
                let command = self.commands.pop()?;
                self.carry_out(command);
                // A clock that now runs may have a cue at the time it shows.
                self.tick(self.now);
            }
        }
        self.outputs.pop()
    }

    /// Returns the cue in standby in `list` on the base path, the one the next GO would start,
    /// or `None` if the last has gone or there is no such list.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::{Config, CueDevice, CueKind};
    /// use tutti_universal_sysex::DeviceId;
    /// use tutti_universal_sysex::show_control::{CommandFormat, Cue};
    ///
    /// let mut device = CueDevice::new(Config::new(DeviceId::DEFAULT, CommandFormat::Sound));
    /// device.add_cue(Cue::new("1")?, CueKind::Manual)?;
    /// assert_eq!(device.standby_cue(None), Some(Cue::new("1")?));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn standby_cue(&self, list: Option<&CueField>) -> Option<Cue> {
        let path = self.base_path();
        let at = self.lists.iter().position(|entry| {
            same(entry.path.as_ref(), path.as_ref()) && same(entry.list.as_ref(), list)
        })?;
        self.standby_of(at)
    }

    /// Says that the change of `cue` has ended: it can no longer be stopped. A cue that went to
    /// a state that is on is still the one a GO_OFF with no number takes off.
    ///
    /// # Errors
    ///
    /// [`NotActive`] if `cue` was not started or has ended already.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::{Config, CueDevice, NotActive};
    /// use tutti_universal_sysex::DeviceId;
    /// use tutti_universal_sysex::show_control::{CommandFormat, Cue};
    ///
    /// let mut device = CueDevice::new(Config::new(DeviceId::DEFAULT, CommandFormat::Sound));
    /// assert_eq!(device.completed(&Cue::new("1")?), Err(NotActive));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn completed(&mut self, cue: &Cue) -> Result<(), NotActive> {
        let at = self.active_at(cue).ok_or(NotActive)?;
        let done = self.active[at].cue;
        self.active.retain(|entry| !is_same_cue(&entry.cue, &done));
        Ok(())
    }

    /// Says that the time is `now`: the clocks count on to it. Then [`poll`](Self::poll).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::CueDevice;
    /// use tutti_ump::Instant;
    ///
    /// # fn wake(device: &mut CueDevice, now: Instant) {
    /// device.on_timeout(now);
    /// while let Some(output) = device.poll() {
    ///     // Start what a clock has reached.
    /// }
    /// # }
    /// ```
    pub fn on_timeout(&mut self, now: Instant) {
        self.tick(now);
    }

    /// Returns when to call [`on_timeout`](Self::on_timeout): the instant a counting clock
    /// next reaches a Go Time, or `None` while none will.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::{Config, CueDevice};
    /// use tutti_universal_sysex::DeviceId;
    /// use tutti_universal_sysex::show_control::CommandFormat;
    ///
    /// let device = CueDevice::new(Config::new(DeviceId::DEFAULT, CommandFormat::Sound));
    /// assert_eq!(device.deadline(), None);
    /// ```
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        if self.next_due().is_some() {
            return Some(self.now);
        }
        if self.all_off {
            return None;
        }
        self.cues
            .iter()
            .filter_map(|entry| {
                let follow = entry.follow.filter(|follow| follow.arm == Arm::Ahead)?;
                let clock = &self.clocks[self.clock_of(entry.cue.list())?];
                (clock.is_running() && self.is_name_open(entry.cue.list(), entry.cue.path()))
                    .then(|| clock.instant_of(follow.go))?
            })
            .min()
    }

    /// Takes what a [`mtc::Follower`] reports at `now`, for the clocks that chase MIDI Time
    /// Code. Give it every event, in order. Then [`poll`](Self::poll).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::CueDevice;
    /// use tutti_ump::Instant;
    /// use tutti_universal_sysex::mtc::Follower;
    /// use tutti_midi1::system::QuarterFrame;
    ///
    /// # fn hear(device: &mut CueDevice, follower: &mut Follower, piece: QuarterFrame) {
    /// # let now = Instant::from_micros(0);
    /// let mut events = Vec::new();
    /// follower.receive_quarter_frame(piece, now, &mut events);
    /// for event in &events {
    ///     device.follow_time_code(event, now);
    /// }
    /// # }
    /// ```
    pub fn follow_time_code(&mut self, event: &mtc::Event, now: Instant) {
        self.tick(now);
        // Whether the clocks go on from where they are to the time, or are moved there.
        let (time, goes_on) = match *event {
            mtc::Event::Reading { time, .. } => (time, true),
            mtc::Event::Stopped {
                time: Some(time), ..
            } => (time, true),
            mtc::Event::Cued { time } => {
                self.cued = Some(time.to_duration());
                (time, false)
            }
            mtc::Event::Located { time } => (time, false),
            mtc::Event::Started { time, .. } => {
                // A source that starts where a Full Message cued it runs from there.
                let from_cue = self.cued.take().is_some_and(|cued| {
                    time.to_duration()
                        .checked_sub(cued)
                        .is_some_and(|past| past <= CUED_START)
                });
                (time, from_cue)
            }
            mtc::Event::Stopped { time: None, .. } | mtc::Event::Lost { .. } => return,
        };
        let time = time.to_duration();
        for at in 0..self.clocks.len() {
            let Some(chase) = self.clocks[at].chase else {
                continue;
            };
            if goes_on && chase.following {
                self.clocks[at].set(time);
                self.reach(at);
            } else {
                self.move_clock(at, time);
                self.clocks[at].chase = Some(Chase {
                    following: true,
                    ..chase
                });
            }
        }
    }

    /// The time the clock of `list` shows at `now`, from `00:00:00:00`, or `None` if there is
    /// no such list.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::{Config, CueDevice, CueKind};
    /// use tutti_ump::Instant;
    /// use tutti_universal_sysex::DeviceId;
    /// use tutti_universal_sysex::show_control::{CommandFormat, Cue};
    ///
    /// let mut device = CueDevice::new(Config::new(DeviceId::DEFAULT, CommandFormat::Sound));
    /// device.add_cue(Cue::new("1")?, CueKind::Manual)?;
    /// let now = Instant::from_micros(0);
    /// assert_eq!(device.clock_time(None, now), Some(core::time::Duration::ZERO));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn clock_time(&self, list: Option<&CueField>, now: Instant) -> Option<Duration> {
        let at = self.clock_of(list)?;
        Some(self.clocks[at].time_at(now))
    }

    /// The commands refused because no more could wait, and the cues not started because no
    /// more could be active.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::{Config, CueDevice};
    /// use tutti_universal_sysex::DeviceId;
    /// use tutti_universal_sysex::show_control::CommandFormat;
    /// use tutti_units::Losses;
    ///
    /// let device = CueDevice::new(Config::new(DeviceId::DEFAULT, CommandFormat::Sound));
    /// assert_eq!(device.losses(), Losses::ZERO);
    /// ```
    #[must_use]
    pub const fn losses(&self) -> Losses {
        self.losses
    }

    /// How many commands for this device changed nothing because no cue they could mean is
    /// there: none by that number, or none that is stopped or running as the command needs.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::CueDevice;
    ///
    /// # fn report(device: &CueDevice) {
    /// if device.ignored_commands() > 0 {
    ///     // The controller's cue numbers and the app's do not agree.
    /// }
    /// # }
    /// ```
    #[must_use]
    pub const fn ignored_commands(&self) -> u64 {
        self.ignored_commands
    }

    /// How many numbers, lists and paths of commands had subsections cut off.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::CueDevice;
    ///
    /// # fn report(device: &CueDevice) {
    /// println!("{} fields cut", device.cut_fields());
    /// # }
    /// ```
    #[must_use]
    pub const fn cut_fields(&self) -> u64 {
        self.cut_fields
    }

    fn carry_out(&mut self, command: Command) {
        let done = match command {
            Command::Go(cue) => self.go(cue, None, false),
            Command::TimedGo { time, cue } => {
                let duration = self.duration(Some(time));
                self.go(cue, duration, false)
            }
            Command::Load(cue) => self.load(cue),
            Command::Stop(cue) => self.stop_or_resume(cue, true),
            Command::Resume(cue) => self.stop_or_resume(cue, false),
            Command::GoOff(cue) => self.go_off(cue),
            Command::StandbyPlus(list) => self.step(Step::NextCue, list),
            Command::StandbyMinus(list) => self.step(Step::PreviousCue, list),
            Command::SequencePlus(list) => self.step(Step::NextParent, list),
            Command::SequenceMinus(list) => self.step(Step::PreviousParent, list),
            Command::OpenCueList(list) => self.close_list(list, false),
            Command::CloseCueList(list) => self.close_list(list, true),
            Command::OpenCuePath(path) => self.close_path(path, false),
            Command::CloseCuePath(path) => self.close_path(path, true),
            Command::GoJamClock(cue) => self.go(cue, None, true),
            Command::StartClock(list) => self.clock_command(list, ClockCommand::Start),
            Command::StopClock(list) => self.clock_command(list, ClockCommand::Stop),
            Command::ZeroClock(list) => self.clock_command(list, ClockCommand::Set(Duration::ZERO)),
            Command::SetClock { time, list } => match time.duration() {
                Some(time) => self.clock_command(list, ClockCommand::Set(time)),
                // A clock shows no negative time.
                None => false,
            },
            Command::MtcChaseOn(list) => self.clock_command(list, ClockCommand::ChaseOn),
            Command::MtcChaseOff(list) => self.clock_command(list, ClockCommand::ChaseOff),
            Command::Set {
                control,
                value,
                time,
            } => {
                let duration = self.duration(time);
                self.ask(Output::Set {
                    control,
                    value,
                    duration,
                });
                true
            }
            Command::Fire(number) => {
                self.ask(Output::Fire(number));
                true
            }
            Command::AllOff => {
                self.all_off = true;
                self.ask(Output::AllOff);
                true
            }
            Command::Restore => {
                if core::mem::take(&mut self.all_off) {
                    self.ask(Output::Restore);
                }
                true
            }
            Command::Reset => {
                self.reset();
                true
            }
            _ => true,
        };
        if !done {
            self.ignored_commands = self.ignored_commands.saturating_add(1);
        }
    }

    /// The duration a command states, or `None` if it states none or the device takes none.
    fn duration(&self, time: Option<StandardTimeSpecification>) -> Option<Duration> {
        time.filter(|_| self.config.timed_commands)?.duration()
    }

    /// What `cue` names, without what the device does not support, or `None` if nothing is left
    /// of a field.
    fn named(&mut self, cue: &Cue) -> Option<Named> {
        let most = self.config.max_subsections;
        let mut shortened = 0;
        let mut field = |field: &CueField| {
            let short = cut(field, most);
            shortened += u64::from(short != Some(*field));
            short
        };
        let number = field(cue.number())?;
        let list = match cue.list().filter(|_| self.config.cue_lists) {
            Some(list) => Some(field(list)?),
            None => None,
        };
        let path = match self.config.paths {
            Paths::Base(base) if self.config.cue_lists => match cue.path() {
                Some(path) => Some(field(path)?),
                None => base,
            },
            _ => None,
        };
        self.cut_fields = self.cut_fields.saturating_add(shortened);
        Some(Named { number, list, path })
    }

    fn base_path(&self) -> Option<CueField> {
        match self.config.paths {
            Paths::Base(base) => base,
            Paths::Unsupported => None,
        }
    }

    fn list_of(&self, cue: &Cue) -> Option<usize> {
        self.lists.iter().position(|list| {
            same(list.path.as_ref(), cue.path()) && same(list.list.as_ref(), cue.list())
        })
    }

    /// Where in the cue table the cues of the list at `list` are.
    fn cues_of(&self, list: usize) -> core::ops::Range<usize> {
        let List { path, list, .. } = self.lists[list];
        let place = |cue: &Cue| {
            compare(cue.path(), path.as_ref()).then_with(|| compare(cue.list(), list.as_ref()))
        };
        let start = self
            .cues
            .partition_point(|entry| place(&entry.cue) == Ordering::Less);
        let end = self
            .cues
            .partition_point(|entry| place(&entry.cue) != Ordering::Greater);
        start..end
    }

    /// The cue numbered `number` in the list at `list`.
    fn find(&self, list: usize, number: &CueField) -> Option<Cue> {
        let cues = &self.cues[self.cues_of(list)];
        let at = cues.binary_search_by(|entry| entry.cue.number().cmp_numbers(number));
        at.ok().map(|at| cues[at].cue)
    }

    /// The cue in standby in the list at `list`.
    fn standby_of(&self, list: usize) -> Option<Cue> {
        let cues = &self.cues[self.cues_of(list)];
        cues.get(self.standby_at(list)).map(|entry| entry.cue)
    }

    /// Where the standby of the list at `list` is among its cues, their number for past them.
    fn standby_at(&self, list: usize) -> usize {
        let cues = &self.cues[self.cues_of(list)];
        match self.lists[list].standby {
            Standby::Top => 0,
            Standby::At(number) => cues
                .partition_point(|entry| entry.cue.number().cmp_numbers(&number) == Ordering::Less),
            Standby::Past => cues.len(),
        }
    }

    fn is_open(&self, list: usize) -> bool {
        let List { list, path, .. } = &self.lists[list];
        self.is_name_open(list.as_ref(), path.as_ref())
    }

    /// Whether neither the list nor the path is closed.
    fn is_name_open(&self, list: Option<&CueField>, path: Option<&CueField>) -> bool {
        let closed = |names: &[CueField], name: Option<&CueField>| {
            names.iter().any(|closed| same(Some(closed), name))
        };
        !closed(&self.closed_lists, list) && !closed(&self.closed_paths, path)
    }

    /// Whether the list at `list` is one a command meaning `path` and `list_named` reaches.
    fn reaches(&self, list: usize, path: Option<&CueField>, named: Option<&CueField>) -> bool {
        let entry = &self.lists[list];
        self.is_open(list)
            && same(entry.path.as_ref(), path)
            && named.is_none_or(|named| same(entry.list.as_ref(), Some(named)))
    }

    /// GO: the cue named, in every list that has it, or else the next cue.
    ///
    /// With `jam`, GO/JAM_CLOCK: the clock of each list is put at the Go Time of the cue it
    /// starts. With no number, a next cue that is Manual is left.
    fn go(&mut self, cue: Option<Cue>, duration: Option<Duration>, jam: bool) -> bool {
        let mut done = false;
        match cue {
            Some(cue) => {
                let Some(Named { number, list, path }) = self.named(&cue) else {
                    return false;
                };
                for at in 0..self.lists.len() {
                    if self.reaches(at, path.as_ref(), list.as_ref())
                        && let Some(cue) = self.find(at, &number)
                    {
                        self.start_and_jam(at, cue, duration, jam);
                        done = true;
                    }
                }
            }
            None => {
                // The lowest number in standby in any list goes, in every list where it is that.
                let path = self.base_path();
                let lowest = (0..self.lists.len())
                    .filter(|&at| self.reaches(at, path.as_ref(), None))
                    .filter_map(|at| self.standby_of(at))
                    .map(|cue| *cue.number())
                    .min_by(CueField::cmp_numbers);
                let Some(lowest) = lowest else {
                    return false;
                };
                for at in 0..self.lists.len() {
                    if self.reaches(at, path.as_ref(), None)
                        && let Some(cue) = self.standby_of(at)
                        && cue.number().cmp_numbers(&lowest) == Ordering::Equal
                    {
                        if !jam || self.go_time(&cue).is_some() {
                            self.start_and_jam(at, cue, duration, jam);
                        }
                        done = true;
                    }
                }
            }
        }
        done
    }

    fn active_at(&self, cue: &Cue) -> Option<usize> {
        self.active
            .iter()
            .position(|entry| is_same_cue(&entry.cue, cue))
    }

    /// Notes that `cue` is changing, or returns `false` if no more can be active.
    fn activate(&mut self, cue: Cue) -> bool {
        match self.active_at(&cue) {
            Some(at) => {
                self.active[at].stopped = false;
                true
            }
            None => self
                .active
                .push(Active {
                    cue,
                    stopped: false,
                })
                .is_ok(),
        }
    }

    /// Starts `cue` of the list at `list`, and moves the standby past it. With no room for
    /// another active cue it is not started, and counted.
    fn start(&mut self, list: usize, cue: Cue, duration: Option<Duration>) -> bool {
        if !self.activate(cue) {
            self.losses += Losses::refused(1);
            return false;
        }
        self.lists[list].current = Some(*cue.number());
        self.lists[list].standby = self.standby_after(list, cue.number());
        self.ask(Output::Start { cue, duration });
        true
    }

    /// Starts `cue`, and with `jam` puts the clock of its list at its Go Time if it has one.
    fn start_and_jam(&mut self, list: usize, cue: Cue, duration: Option<Duration>, jam: bool) {
        if !self.start(list, cue, duration) || !jam {
            return;
        }
        let Some(go) = self.go_time(&cue) else {
            return;
        };
        if let Some(clock) = self.clock_of(cue.list()) {
            self.move_clock(clock, go);
            // A clock that chases is moved again by the next time code.
            if let Some(chase) = &mut self.clocks[clock].chase {
                chase.following = false;
            }
        }
        // Started by this, it is not started by the clock as well.
        if let Ok(at) = self.cues.binary_search_by(|entry| order(&entry.cue, &cue))
            && let Some(follow) = &mut self.cues[at].follow
        {
            follow.arm = Arm::Passed;
        }
    }

    fn go_time(&self, cue: &Cue) -> Option<Duration> {
        let at = self.cues.binary_search_by(|entry| order(&entry.cue, cue));
        Some(self.cues[at.ok()?].follow?.go)
    }

    fn clock_of(&self, list: Option<&CueField>) -> Option<usize> {
        self.clocks
            .iter()
            .position(|clock| same(clock.list.as_ref(), list))
    }

    /// Counts the running clocks on to `now`, and finds the cues they reach.
    fn tick(&mut self, now: Instant) {
        self.now = self.now.max(now);
        for at in 0..self.clocks.len() {
            self.clocks[at].tick(self.now);
            if self.clocks[at].is_running() {
                self.reach(at);
            }
        }
    }

    /// The clock at `clock` has counted or chased to the time it shows: the cues whose Go Time
    /// that reaches are due. One in a closed list or path, or reached between ALL_OFF and
    /// RESTORE, is passed instead.
    fn reach(&mut self, clock: usize) {
        let Clock { list, .. } = self.clocks[clock];
        let time = self.clocks[clock].time_at(self.now);
        for at in 0..self.cues.len() {
            let Entry { cue, follow } = self.cues[at];
            let Some(follow) = follow else { continue };
            if follow.arm == Arm::Ahead && follow.go <= time && same(cue.list(), list.as_ref()) {
                let arm = if self.all_off || !self.is_name_open(cue.list(), cue.path()) {
                    Arm::Passed
                } else {
                    Arm::Due
                };
                self.cues[at].follow = Some(Follow { arm, ..follow });
            }
        }
    }

    /// Puts the clock at `clock` at `time`, which starts no cue it skips.
    fn move_clock(&mut self, clock: usize, time: Duration) {
        let from = self.clocks[clock].set(time);
        let list = self.clocks[clock].list;
        for entry in self.cues.iter_mut() {
            if same(entry.cue.list(), list.as_ref())
                && let Some(follow) = &mut entry.follow
            {
                follow.moved(from, time);
            }
        }
    }

    /// The due cue with the lowest Go Time.
    fn next_due(&self) -> Option<usize> {
        (0..self.cues.len())
            .filter(|&at| {
                self.cues[at]
                    .follow
                    .is_some_and(|follow| follow.arm == Arm::Due)
            })
            .min_by_key(|&at| self.cues[at].follow.map(|follow| follow.go))
    }

    fn start_due(&mut self, at: usize) {
        let Entry { cue, follow } = self.cues[at];
        self.cues[at].follow = follow.map(|follow| Follow {
            arm: Arm::Passed,
            ..follow
        });
        if let Some(list) = self.list_of(&cue) {
            self.start(list, cue, None);
        }
    }

    /// START_CLOCK and its kin: the clock of the list named, or of every open list.
    fn clock_command(&mut self, list: Option<CueField>, command: ClockCommand) -> bool {
        let list = match list.filter(|_| self.config.cue_lists) {
            Some(list) => match self.field(&list) {
                Some(list) => Some(list),
                None => return false,
            },
            None => None,
        };
        let mut done = false;
        for at in 0..self.clocks.len() {
            let clock = self.clocks[at];
            let meant = list
                .as_ref()
                .is_none_or(|list| same(clock.list.as_ref(), Some(list)));
            if !meant || !self.is_name_open(clock.list.as_ref(), None) {
                continue;
            }
            done = true;
            match command {
                ClockCommand::Start => self.clocks[at].counting = true,
                ClockCommand::Stop => self.clocks[at].counting = false,
                ClockCommand::Set(time) => {
                    self.move_clock(at, time);
                    if let Some(chase) = &mut self.clocks[at].chase {
                        chase.following = false;
                    }
                }
                ClockCommand::ChaseOn => {
                    if clock.chase.is_none() {
                        self.clocks[at].chase = Some(Chase {
                            was_counting: clock.counting,
                            following: false,
                        });
                    }
                }
                ClockCommand::ChaseOff => {
                    if let Some(chase) = clock.chase {
                        self.clocks[at].counting = chase.was_counting;
                        self.clocks[at].chase = None;
                    }
                }
            }
        }
        done
    }

    /// LOAD: the cue named becomes the one in standby, in every list that has it.
    fn load(&mut self, cue: Cue) -> bool {
        let Some(Named { number, list, path }) = self.named(&cue) else {
            return false;
        };
        let mut done = false;
        for at in 0..self.lists.len() {
            if self.reaches(at, path.as_ref(), list.as_ref())
                && let Some(cue) = self.find(at, &number)
            {
                self.lists[at].standby = Standby::At(*cue.number());
                self.ask(Output::Load { cue });
                done = true;
            }
        }
        done
    }

    /// STOP, or RESUME when `stop` is false: the active cues named, or with no number all of
    /// them.
    fn stop_or_resume(&mut self, cue: Option<Cue>, stop: bool) -> bool {
        let named = match cue {
            Some(cue) => match self.named(&cue) {
                Some(named) => Some(named),
                None => return false,
            },
            None => None,
        };
        let mut done = false;
        for at in 0..self.active.len() {
            let Active { cue, stopped } = self.active[at];
            // With no number every cue is meant, closed or not: what moves must stop.
            let meant = named.as_ref().is_none_or(|named| {
                self.is_name_open(cue.list(), cue.path()) && is_named(&cue, named)
            });
            if meant && stopped != stop {
                self.active[at].stopped = stop;
                self.ask(if stop {
                    Output::Stop { cue }
                } else {
                    Output::Resume { cue }
                });
                done = true;
            }
        }
        // With no number there is nothing it failed to find.
        done || named.is_none()
    }

    /// GO_OFF: the cue named, in every list that has it, or with no number every active and
    /// current cue.
    fn go_off(&mut self, cue: Option<Cue>) -> bool {
        match cue {
            Some(cue) => {
                let Some(Named { number, list, path }) = self.named(&cue) else {
                    return false;
                };
                let mut done = false;
                for at in 0..self.lists.len() {
                    if self.reaches(at, path.as_ref(), list.as_ref())
                        && let Some(cue) = self.find(at, &number)
                    {
                        self.take_off(Some(at), cue);
                        done = true;
                    }
                }
                done
            }
            None => {
                for at in 0..self.active.len() {
                    let cue = self.active[at].cue;
                    if self.is_name_open(cue.list(), cue.path()) {
                        self.take_off(self.list_of(&cue), cue);
                    }
                }
                for list in 0..self.lists.len() {
                    if self.is_open(list)
                        && let Some(current) = self.lists[list].current
                        && let Some(cue) = self.find(list, &current)
                    {
                        self.take_off(Some(list), cue);
                    }
                }
                true
            }
        }
    }

    /// Takes `cue` off, `list` being its list if it has one still. A cue with no room among the
    /// active ones is taken off all the same, as leaving it on would be worse, and counted.
    fn take_off(&mut self, list: Option<usize>, cue: Cue) {
        if !self.activate(cue) {
            self.losses += Losses::refused(1);
        }
        if let Some(list) = list
            && same(self.lists[list].current.as_ref(), Some(cue.number()))
        {
            self.lists[list].current = None;
        }
        self.ask(Output::GoOff {
            cue,
            duration: None,
        });
    }

    /// RESET: no cue is active, and the first of each list on the base path is in standby.
    fn reset(&mut self) {
        self.active.clear();
        self.all_off = false;
        self.ask(Output::Reset);
        // Each clock is as at power up: at zero and not counting, every cue ahead of it.
        for clock in self.clocks.iter_mut() {
            *clock = Clock::new(clock.list, self.now);
        }
        for entry in self.cues.iter_mut() {
            if let Some(follow) = &mut entry.follow {
                follow.arm = Arm::Ahead;
            }
        }
        let path = self.base_path();
        for at in 0..self.lists.len() {
            // A closed list keeps its place.
            if !self.is_open(at) {
                continue;
            }
            self.lists[at].current = None;
            self.lists[at].standby = Standby::Top;
            if self.reaches(at, path.as_ref(), None)
                && let Some(cue) = self.standby_of(at)
            {
                self.ask(Output::Load { cue });
            }
        }
    }

    /// STANDBY_+, STANDBY_-, SEQUENCE_+ and SEQUENCE_-: the standby moves in the list named, or
    /// in every list whose move is the closest one.
    fn step(&mut self, step: Step, list: Option<CueField>) -> bool {
        let list = match list.filter(|_| self.config.cue_lists) {
            Some(list) => match self.field(&list) {
                Some(list) => Some(list),
                None => return false,
            },
            None => None,
        };
        let path = self.base_path();
        let target = |device: &Self, at: usize| {
            if !device.reaches(at, path.as_ref(), list.as_ref()) {
                return None;
            }
            step.target(&device.cues[device.cues_of(at)], device.standby_at(at))
        };
        let Some(closest) = (0..self.lists.len())
            .filter_map(|at| target(self, at))
            .min_by(|one, other| step.closest(one, other))
        else {
            return false;
        };
        for at in 0..self.lists.len() {
            if let Some(cue) = target(self, at)
                && cue.number().cmp_numbers(closest.number()) == Ordering::Equal
            {
                self.lists[at].standby = Standby::At(*cue.number());
                self.ask(Output::Load { cue });
            }
        }
        true
    }

    /// OPEN_CUE_LIST, or CLOSE_CUE_LIST when `closed`: `false` if there is no such list.
    fn close_list(&mut self, list: CueField, closed: bool) -> bool {
        if !self.config.cue_lists {
            return false;
        }
        let Some(list) = self.field(&list) else {
            return false;
        };
        let lists = &self.lists;
        let has_cues = |name: &CueField| {
            lists
                .iter()
                .any(|entry| same(entry.list.as_ref(), Some(name)))
        };
        set_closed(&mut self.closed_lists, list, closed, has_cues)
    }

    /// OPEN_CUE_PATH, or CLOSE_CUE_PATH when `closed`: `false` if there is no such path.
    fn close_path(&mut self, path: CueField, closed: bool) -> bool {
        if !self.config.cue_lists || self.config.paths == Paths::Unsupported {
            return false;
        }
        let Some(path) = self.field(&path) else {
            return false;
        };
        let lists = &self.lists;
        let has_cues = |name: &CueField| {
            lists
                .iter()
                .any(|entry| same(entry.path.as_ref(), Some(name)))
        };
        set_closed(&mut self.closed_paths, path, closed, has_cues)
    }

    /// A list or path a command names, with the subsections the device takes.
    fn field(&mut self, field: &CueField) -> Option<CueField> {
        let short = cut(field, self.config.max_subsections);
        if short != Some(*field) {
            self.cut_fields = self.cut_fields.saturating_add(1);
        }
        short
    }

    /// Adds `output` to what the app is asked.
    fn ask(&mut self, output: Output) {
        // One command asks no more than the queue has room for.
        if self.outputs.push(output).is_err() {
            self.losses += Losses::refused(1);
        }
    }
}
