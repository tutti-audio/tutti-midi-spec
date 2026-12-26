//! [`CueDevice`]: the cues it keeps, and what each command does to them.

use core::cmp::Ordering;
use core::time::Duration;

use tutti_units::Losses;
use tutti_universal_sysex::show_control::{Command, Cue, CueField, MAX_CUE_BYTES};
use tutti_universal_sysex::universal::RealTime;
use tutti_universal_sysex::{Addressed, Read, Recipient, Universal};

use crate::bounded::{Queue, Table};
use crate::config::{Config, Paths};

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
}

/// A message refused because its command does not fit with those that wait.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("no room for another command")]
pub struct QueueFull;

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
}

/// The cue, list and path a command names, as far as the device supports them.
#[derive(Clone, Copy, Debug)]
struct Named {
    number: CueField,
    list: Option<CueField>,
    /// The base path where the command names none.
    path: Option<CueField>,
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
    cues: Table<Cue>,
    lists: Table<List>,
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
            lists: Table::new(config.list_capacity),
            commands: Queue::new(config.command_capacity),
            outputs: Queue::new(outputs),
            losses: Losses::ZERO,
            ignored_commands: 0,
            cut_fields: 0,
            config,
        }
    }

    /// Adds a cue the application has. A cue already there, with the same number, list and path,
    /// is left as it is.
    ///
    /// The first cue of a list is the one in standby at first, the one a GO with no number
    /// starts.
    ///
    /// # Errors
    ///
    /// [`AddCueError`] if there is no room, or the cue has what the device does not support.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::{Config, CueDevice};
    /// use tutti_universal_sysex::DeviceId;
    /// use tutti_universal_sysex::show_control::{CommandFormat, Cue};
    ///
    /// let mut device = CueDevice::new(Config::new(DeviceId::DEFAULT, CommandFormat::Sound));
    /// device.add_cue(Cue::new("12.5")?.with_list("2")?)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn add_cue(&mut self, cue: Cue) -> Result<(), AddCueError> {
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
        let Err(at) = self.cues.binary_search_by(|held| order(held, &cue)) else {
            return Ok(());
        };
        if self.cues.is_full() {
            return Err(AddCueError::CuesFull);
        }
        if self.list_of(&cue).is_none() {
            let list = List {
                path: cue.path().copied(),
                list: cue.list().copied(),
                standby: Standby::Top,
            };
            self.lists.push(list).map_err(|_| AddCueError::ListsFull)?;
        }
        self.cues.insert(at, cue).map_err(|_| AddCueError::CuesFull)
    }

    /// Takes a received message. A message that is not for this device changes nothing, and nor
    /// does a command the device does not act on: those of the clocks and of the two-phase
    /// commit.
    ///
    /// # Errors
    ///
    /// [`QueueFull`] if the command does not fit with those waiting. It is counted in
    /// [`losses`](Self::losses).
    ///
    /// # Examples
    ///
    /// See the [crate documentation](crate#using-it).
    pub fn receive(&mut self, message: &Read) -> Result<(), QueueFull> {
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
        if !matches!(command, Command::Go(_)) {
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
            let command = self.commands.pop()?;
            self.carry_out(command);
        }
        self.outputs.pop()
    }

    /// The commands refused because no more could wait.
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
    /// there and open.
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
            Command::Go(cue) => self.go(cue, None),
            _ => true,
        };
        if !done {
            self.ignored_commands = self.ignored_commands.saturating_add(1);
        }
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
            .partition_point(|cue| place(cue) == Ordering::Less);
        let end = self
            .cues
            .partition_point(|cue| place(cue) != Ordering::Greater);
        start..end
    }

    /// The cue numbered `number` in the list at `list`.
    fn find(&self, list: usize, number: &CueField) -> Option<Cue> {
        let cues = &self.cues[self.cues_of(list)];
        let at = cues.binary_search_by(|cue| cue.number().cmp_numbers(number));
        at.ok().map(|at| cues[at])
    }

    /// The cue in standby in the list at `list`.
    fn standby_of(&self, list: usize) -> Option<Cue> {
        let cues = &self.cues[self.cues_of(list)];
        let at = match self.lists[list].standby {
            Standby::Top => 0,
            Standby::At(number) => {
                cues.partition_point(|cue| cue.number().cmp_numbers(&number) == Ordering::Less)
            }
            Standby::Past => cues.len(),
        };
        cues.get(at).copied()
    }

    /// Whether the list at `list` is one a command meaning `path` and `list_named` reaches.
    fn reaches(&self, list: usize, path: Option<&CueField>, named: Option<&CueField>) -> bool {
        let held = &self.lists[list];
        same(held.path.as_ref(), path)
            && named.is_none_or(|named| same(held.list.as_ref(), Some(named)))
    }

    /// GO: the cue named, in every list that has it, or else the next cue.
    fn go(&mut self, cue: Option<Cue>, duration: Option<Duration>) -> bool {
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
                        self.start(at, cue, duration);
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
                        self.start(at, cue, duration);
                        done = true;
                    }
                }
            }
        }
        done
    }

    /// Starts `cue` of the list at `list`, and moves the standby past it.
    fn start(&mut self, list: usize, cue: Cue, duration: Option<Duration>) {
        let cues = &self.cues[self.cues_of(list)];
        let next = cues
            .partition_point(|held| held.number().cmp_numbers(cue.number()) != Ordering::Greater);
        self.lists[list].standby = match cues.get(next) {
            Some(next) => Standby::At(*next.number()),
            None => Standby::Past,
        };
        self.ask(Output::Start { cue, duration });
    }

    /// Adds `output` to what the app is asked.
    fn ask(&mut self, output: Output) {
        // One command asks no more than the queue has room for.
        if self.outputs.push(output).is_err() {
            self.losses += Losses::refused(1);
        }
    }
}
