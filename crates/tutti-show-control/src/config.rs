//! What a device is made with: [`Config`].

use core::time::Duration;
use tutti_units::Unit;

use tutti_universal_sysex::show_control::{CommandFormat, CueField};
use tutti_universal_sysex::{DeviceId, Recipient};

/// The number of a group of devices, `0x70` to `0x7E`, which a message can be sent to as it is
/// to one device (RP-002 section 2.2).
///
/// # Examples
///
/// ```
/// use tutti_show_control::GroupId;
///
/// assert!(GroupId::new(0x70).is_some());
/// assert!(GroupId::new(0x6F).is_none());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(
    what = "a group's number (70 to 7E)",
    valid = |raw| raw >= 0x70 && raw <= 0x7E
))]
pub struct GroupId(u8);

/// Which cue paths a device has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Paths {
    /// None: the path of a command is dropped.
    Unsupported,
    /// Cue paths, with the path a command that names none means.
    Base(Option<CueField>),
}

/// What a [`CueDevice`](crate::CueDevice) is made with.
///
/// # Examples
///
/// A sound desk that also takes commands for all machinery sent to group `70`:
///
/// ```
/// use tutti_show_control::{Config, GroupId};
/// use tutti_universal_sysex::{DeviceId, Recipient};
/// use tutti_universal_sysex::show_control::CommandFormat;
///
/// let config = Config::new(DeviceId::new(3).unwrap(), CommandFormat::Sound)
///     .with_group(GroupId::new(0x70).unwrap())
///     .with_format(CommandFormat::Machinery)
///     .with_cue_capacity(1000);
/// assert_eq!(config.id().get(), 3);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Config {
    pub(crate) id: DeviceId,
    /// Whether the device is in the group `70 + n`, for each `n`.
    pub(crate) groups: [bool; 15],
    /// Whether it takes the command format `n`, for each `n`.
    pub(crate) formats: [bool; 128],
    pub(crate) cue_capacity: usize,
    pub(crate) list_capacity: usize,
    pub(crate) active_capacity: usize,
    pub(crate) command_capacity: usize,
    pub(crate) cue_lists: bool,
    pub(crate) paths: Paths,
    pub(crate) max_subsections: usize,
    pub(crate) timed_commands: bool,
    pub(crate) exchange_capacity: usize,
    pub(crate) controller: Recipient,
    pub(crate) answer_margin: Duration,
}

impl Config {
    /// Creates the configuration of the device with the ID `id` that takes commands of `format`:
    /// room for 256 cues in 16 lists, 32 of them active at once, and 16 waiting commands, with cue
    /// lists, cue paths and cue numbers of any depth.
    ///
    /// `id` is the device's own number; a number from `70` to `7E` is a group's by the
    /// specification (see [`GroupId`]).
    ///
    /// See [`Config`] for an example.
    #[must_use]
    pub const fn new(id: DeviceId, format: CommandFormat) -> Self {
        let mut formats = [false; 128];
        formats[format.get() as usize] = true;
        Self {
            id,
            groups: [false; 15],
            formats,
            cue_capacity: 256,
            list_capacity: 16,
            active_capacity: 32,
            command_capacity: 16,
            cue_lists: true,
            paths: Paths::Base(None),
            max_subsections: usize::MAX,
            timed_commands: true,
            exchange_capacity: 64,
            controller: Recipient::AllCall,
            answer_margin: Duration::from_millis(100),
        }
    }

    /// The device's own ID.
    ///
    /// See [`Config`] for an example.
    #[must_use]
    pub const fn id(&self) -> DeviceId {
        self.id
    }

    /// Whether `to` is this end: its ID, one of its groups or all (section 2.2).
    pub(crate) fn is_addressed(&self, to: Recipient) -> bool {
        match to {
            Recipient::AllCall => true,
            Recipient::Device(to) => {
                let group = to.get().checked_sub(0x70);
                to == self.id || group.is_some_and(|group| self.groups[usize::from(group)])
            }
        }
    }

    /// Whether a message of `format` sent to `to` is for this device (sections 4.1 and 4.3).
    pub(crate) fn accepts(&self, to: Recipient, format: CommandFormat) -> bool {
        const ALL_TYPES: u8 = 0x7F;
        let format = format.get();
        self.is_addressed(to) && (format == ALL_TYPES || self.formats[usize::from(format)])
    }

    /// Puts the device in `group` as well.
    ///
    /// See [`Config`] for an example.
    #[must_use]
    pub fn with_group(mut self, group: GroupId) -> Self {
        self.groups[usize::from(group.get() - 0x70)] = true;
        self
    }

    /// Takes commands of `format` as well.
    ///
    /// See [`Config`] for an example.
    #[must_use]
    pub const fn with_format(mut self, format: CommandFormat) -> Self {
        self.formats[format.get() as usize] = true;
        self
    }

    /// Keeps at most `capacity` two-phase commit exchanges, 64 unless said. A STANDBY with no
    /// room is answered ABORT "too many cues active"; none that was answered STANDING_BY is
    /// forgotten for it. This is the number section 5 (GO_2PC) asks a maker to publish.
    ///
    /// See [`Config`] for an example.
    #[must_use]
    pub const fn with_exchange_capacity(mut self, capacity: usize) -> Self {
        self.exchange_capacity = capacity;
        self
    }

    /// Sends a [`CommitDevice`](crate::CommitDevice)'s responses to `controller`, all-call
    /// unless said: a response names its destination (section 2.2), and no request says who
    /// sent it.
    ///
    /// See [`Config`] for an example.
    #[must_use]
    pub const fn with_controller(mut self, controller: Recipient) -> Self {
        self.controller = controller;
        self
    }

    /// Makes a [`CommitDevice`](crate::CommitDevice) give up on an answer of the application
    /// `margin` before the two seconds of section 6.4.2 are over, so that its ABORT arrives
    /// in time. 100 ms unless said.
    ///
    /// See [`Config`] for an example.
    #[must_use]
    pub const fn with_answer_margin(mut self, margin: Duration) -> Self {
        self.answer_margin = margin;
        self
    }

    /// Keeps room for `capacity` cues.
    ///
    /// See [`Config`] for an example.
    #[must_use]
    pub const fn with_cue_capacity(mut self, capacity: usize) -> Self {
        self.cue_capacity = capacity;
        self
    }

    /// Keeps room for `capacity` cue lists, a list on two paths counting as two.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::{AddCueError, Config, CueDevice, CueKind};
    /// use tutti_universal_sysex::{DeviceId, Recipient};
    /// use tutti_universal_sysex::show_control::{CommandFormat, Cue};
    ///
    /// let config = Config::new(DeviceId::DEFAULT, CommandFormat::Sound).with_list_capacity(1);
    /// let mut device = CueDevice::new(config);
    /// device.add_cue(Cue::new("1")?, CueKind::Manual)?;
    /// assert_eq!(device.add_cue(Cue::new("1")?.with_list("2")?, CueKind::Manual), Err(AddCueError::ListsFull));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn with_list_capacity(mut self, capacity: usize) -> Self {
        self.list_capacity = capacity;
        self
    }

    /// Keeps room for `capacity` cues that have been started and have not ended.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::Config;
    /// use tutti_universal_sysex::{DeviceId, Recipient};
    /// use tutti_universal_sysex::show_control::CommandFormat;
    ///
    /// let config = Config::new(DeviceId::DEFAULT, CommandFormat::Pyro).with_active_capacity(8);
    /// # let _ = config;
    /// ```
    #[must_use]
    pub const fn with_active_capacity(mut self, capacity: usize) -> Self {
        self.active_capacity = capacity;
        self
    }

    /// Keeps room for `capacity` commands that wait while the app takes the outputs of one
    /// before.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::{Config, CueDevice, QueueFull};
    /// use tutti_ump::{Instant, sysex7};
    /// use tutti_universal_sysex::show_control::CommandFormat;
    /// use tutti_universal_sysex::{DeviceId, read};
    ///
    /// let config = Config::new(DeviceId::DEFAULT, CommandFormat::Sound).with_command_capacity(1);
    /// let mut device = CueDevice::new(config);
    /// let go = read(sysex7::Message::try_from(&[0xF0, 0x7F, 0, 2, 0x10, 1, 0xF7][..])?);
    /// let now = Instant::from_micros(0);
    /// device.receive(&go, now)?;
    /// assert_eq!(device.receive(&go, now), Err(QueueFull));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn with_command_capacity(mut self, capacity: usize) -> Self {
        self.command_capacity = capacity;
        self
    }

    /// Makes `path` the base path: the one a command that names no path means. The device has
    /// cue paths.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::Config;
    /// use tutti_universal_sysex::{DeviceId, Recipient};
    /// use tutti_universal_sysex::show_control::{CommandFormat, CueField};
    ///
    /// let config = Config::new(DeviceId::DEFAULT, CommandFormat::Sound)
    ///     .with_base_path(CueField::new("2")?);
    /// # let _ = config;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn with_base_path(mut self, path: CueField) -> Self {
        self.paths = Paths::Base(Some(path));
        self
    }

    /// Makes the device one without cue lists, and so without cue paths.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::{AddCueError, Config, CueDevice, CueKind};
    /// use tutti_universal_sysex::{DeviceId, Recipient};
    /// use tutti_universal_sysex::show_control::{CommandFormat, Cue};
    ///
    /// let config = Config::new(DeviceId::DEFAULT, CommandFormat::Sound).without_cue_lists();
    /// let mut device = CueDevice::new(config);
    /// assert_eq!(device.add_cue(Cue::new("1")?.with_list("2")?, CueKind::Manual), Err(AddCueError::NoCueLists));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn without_cue_lists(mut self) -> Self {
        self.cue_lists = false;
        self
    }

    /// Makes the device one without cue paths.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::{AddCueError, Config, CueDevice, CueKind};
    /// use tutti_universal_sysex::{DeviceId, Recipient};
    /// use tutti_universal_sysex::show_control::{CommandFormat, Cue};
    ///
    /// let config = Config::new(DeviceId::DEFAULT, CommandFormat::Sound).without_cue_paths();
    /// let mut device = CueDevice::new(config);
    /// let cue = Cue::new("1")?.with_list("2")?.with_path("3")?;
    /// assert_eq!(device.add_cue(cue, CueKind::Manual), Err(AddCueError::NoCuePaths));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn without_cue_paths(mut self) -> Self {
        self.paths = Paths::Unsupported;
        self
    }

    /// Makes the device one that takes no times: a TIMED_GO is a GO, and a SET changes its
    /// control at once (RP-002 section 5, TIMED_GO and SET).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::Config;
    /// use tutti_universal_sysex::{DeviceId, Recipient};
    /// use tutti_universal_sysex::show_control::CommandFormat;
    ///
    /// let config = Config::new(DeviceId::DEFAULT, CommandFormat::Sound).without_timed_commands();
    /// # let _ = config;
    /// ```
    #[must_use]
    pub const fn without_timed_commands(mut self) -> Self {
        self.timed_commands = false;
        self
    }

    /// Takes cue numbers, lists and paths of at most `subsections` parts after the first: with
    /// `1`, `235.32.7` is `235.32`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_show_control::{AddCueError, Config, CueDevice, CueKind};
    /// use tutti_universal_sysex::{DeviceId, Recipient};
    /// use tutti_universal_sysex::show_control::{CommandFormat, Cue};
    ///
    /// let config = Config::new(DeviceId::DEFAULT, CommandFormat::Sound).with_max_subsections(0);
    /// let mut device = CueDevice::new(config);
    /// assert_eq!(device.add_cue(Cue::new("1.5")?, CueKind::Manual), Err(AddCueError::TooManySubsections));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn with_max_subsections(mut self, subsections: usize) -> Self {
        self.max_subsections = subsections;
        self
    }
}
