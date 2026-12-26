//! What a device is made with: [`Config`].

use tutti_midi1::device_inquiry::IdentityReply;
use tutti_universal_sysex::DeviceId;
use tutti_universal_sysex::mtc::Rate;

/// What a [`ControlledDevice`](crate::ControlledDevice) is made with.
///
/// What it supports follows from this, and so do the SIGNATURE it reports and the errors it
/// raises for what it does not support.
///
/// # Examples
///
/// ```
/// use tutti_machine_control::Config;
/// use tutti_universal_sysex::DeviceId;
///
/// let config = Config::new(DeviceId::new(5).unwrap()).with_groups(4);
/// assert_eq!(config.id().get(), 5);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Config {
    pub(crate) id: DeviceId,
    pub(crate) groups: usize,
    pub(crate) command_capacity: usize,
    pub(crate) identity: Option<IdentityReply>,
    pub(crate) time_standard: Rate,
    pub(crate) time_code: bool,
    pub(crate) vitc: bool,
    pub(crate) slower_speeds: u8,
    pub(crate) faster_speeds: u8,
}

impl Config {
    /// Creates the configuration of the device with the ID `id`: room for 16 groups (the number
    /// RP-013 p.39 recommends) and 256 waiting commands, and no Identity Reply.
    ///
    /// See [`Config`] for an example.
    #[must_use]
    pub const fn new(id: DeviceId) -> Self {
        Self {
            id,
            groups: 16,
            command_capacity: 256,
            identity: None,
            time_standard: Rate::Fps30,
            time_code: false,
            vitc: false,
            slower_speeds: 0,
            faster_speeds: 0,
        }
    }

    /// Sets the device's nominal time code type, TIME STANDARD at power up. It is 30 frame
    /// non-drop otherwise.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::Config;
    /// use tutti_universal_sysex::DeviceId;
    /// use tutti_universal_sysex::mtc::Rate;
    ///
    /// let config = Config::new(DeviceId::new(1).unwrap()).with_time_standard(Rate::Fps25);
    /// ```
    #[must_use]
    pub const fn with_time_standard(mut self, rate: Rate) -> Self {
        self.time_standard = rate;
        self
    }

    /// Says that the device's positions are time code. Without this they are a tape counter,
    /// and SELECTED TIME CODE says that no time code was read.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::Config;
    /// use tutti_universal_sysex::DeviceId;
    ///
    /// let config = Config::new(DeviceId::new(1).unwrap()).with_time_code();
    /// ```
    #[must_use]
    pub const fn with_time_code(mut self) -> Self {
        self.time_code = true;
        self
    }

    /// Says that the device can take its time code from the picture (VITC).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::Config;
    /// use tutti_universal_sysex::DeviceId;
    ///
    /// let config = Config::new(DeviceId::new(1).unwrap()).with_time_code().with_vitc();
    /// ```
    #[must_use]
    pub const fn with_vitc(mut self) -> Self {
        self.vitc = true;
        self
    }

    /// Says how many fixed play speeds the device has below and above the standard one. A WRITE
    /// of FIXED SPEED past them takes the nearest.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::Config;
    /// use tutti_universal_sysex::DeviceId;
    ///
    /// // Half speed, standard and double.
    /// let config = Config::new(DeviceId::new(1).unwrap()).with_fixed_speeds(1, 1);
    /// ```
    #[must_use]
    pub const fn with_fixed_speeds(mut self, slower: u8, faster: u8) -> Self {
        self.slower_speeds = slower;
        self.faster_speeds = faster;
        self
    }

    /// Returns the device's ID.
    #[must_use]
    pub const fn id(&self) -> DeviceId {
        self.id
    }

    /// Sets how many groups the device can be in at once.
    ///
    /// See [`Config`] for an example.
    #[must_use]
    pub const fn with_groups(mut self, groups: usize) -> Self {
        self.groups = groups;
        self
    }

    /// Sets how many commands can wait to be carried out.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::Config;
    /// use tutti_universal_sysex::DeviceId;
    ///
    /// let config = Config::new(DeviceId::new(1).unwrap()).with_command_capacity(64);
    /// ```
    #[must_use]
    pub const fn with_command_capacity(mut self, commands: usize) -> Self {
        self.command_capacity = commands;
        self
    }

    /// Makes the device answer an Identity Request with `reply`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::Config;
    /// use tutti_midi1::device_inquiry::IdentityReply;
    /// use tutti_universal_sysex::DeviceId;
    ///
    /// # fn configure(reply: IdentityReply) -> Config {
    /// Config::new(DeviceId::new(1).unwrap()).with_identity(reply)
    /// # }
    /// ```
    #[must_use]
    pub const fn with_identity(mut self, reply: IdentityReply) -> Self {
        self.identity = Some(reply);
        self
    }
}
