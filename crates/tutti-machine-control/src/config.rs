//! What a device is made with: [`Config`].

use tutti_midi1::device_inquiry::IdentityReply;
use tutti_ump::Group;
use tutti_universal_sysex::DeviceId;
use tutti_universal_sysex::machine_control::StandardTrackBitmap;
use tutti_universal_sysex::mtc::Rate;

/// The time code a device can read from what it plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TimeCodeReader {
    /// Longitudinal time code (LTC), from an audio track.
    Ltc,
    /// LTC, and vertical interval time code (VITC) from the picture.
    LtcAndVitc,
}

/// What a device does with the record commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Record {
    /// It has no record.
    None,
    /// The application has its own rules: each command is handed to it.
    Commands,
    /// The device keeps the rules for these tracks.
    Tracks(StandardTrackBitmap),
}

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
    pub(crate) time_code: Option<TimeCodeReader>,
    pub(crate) slower_speeds: u8,
    pub(crate) faster_speeds: u8,
    pub(crate) record: Record,
    pub(crate) repro_playback: bool,
    pub(crate) procedures: usize,
    pub(crate) events: usize,
    pub(crate) generator: bool,
    pub(crate) time_code_output: Option<Group>,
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
            time_code: None,
            slower_speeds: 0,
            faster_speeds: 0,
            record: Record::None,
            repro_playback: false,
            procedures: 0,
            events: 0,
            generator: false,
            time_code_output: None,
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

    /// Says that the device's positions are time code, which it reads with `reader`. Without
    /// this they are a tape counter, and SELECTED TIME CODE says that no time code was read.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::{Config, TimeCodeReader};
    /// use tutti_universal_sysex::DeviceId;
    ///
    /// let config = Config::new(DeviceId::new(1).unwrap()).with_time_code(TimeCodeReader::Ltc);
    /// ```
    #[must_use]
    pub const fn with_time_code(mut self, reader: TimeCodeReader) -> Self {
        self.time_code = Some(reader);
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

    /// Gives the device the tracks of `tracks` to record on. It then keeps the record rules of
    /// RP-013 and the record and monitor fields, and says what records with
    /// [`Output::Record`](crate::Output::Record). This takes the place of
    /// [`with_record_commands`](Self::with_record_commands).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::Config;
    /// use tutti_universal_sysex::DeviceId;
    /// use tutti_universal_sysex::machine_control::{AudioTrack, StandardTrackBitmap, Track};
    ///
    /// let stereo = [1, 2].into_iter().filter_map(AudioTrack::new).map(Track::Audio);
    /// let tracks = stereo.fold(StandardTrackBitmap::NONE, StandardTrackBitmap::with);
    /// let config = Config::new(DeviceId::new(1).unwrap()).with_tracks(tracks);
    /// ```
    #[must_use]
    pub const fn with_tracks(mut self, tracks: StandardTrackBitmap) -> Self {
        self.record = Record::Tracks(tracks);
        self
    }

    /// Says that the application records by its own rules: the device has RECORD STROBE, RECORD
    /// EXIT and RECORD PAUSE, and hands each to it as
    /// [`Output::RecordCommand`](crate::Output::RecordCommand). It keeps no track or record
    /// field. This takes the place of [`with_tracks`](Self::with_tracks).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::Config;
    /// use tutti_universal_sysex::DeviceId;
    ///
    /// let config = Config::new(DeviceId::new(1).unwrap()).with_record_commands();
    /// ```
    #[must_use]
    pub const fn with_record_commands(mut self) -> Self {
        self.record = Record::Commands;
        self
    }

    /// Says that a device with tracks can play back from a separate repro head. Without this a
    /// GLOBAL MONITOR of repro is taken as synchronous playback.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::Config;
    /// use tutti_universal_sysex::DeviceId;
    ///
    /// let config = Config::new(DeviceId::new(1).unwrap()).with_repro_playback();
    /// ```
    #[must_use]
    pub const fn with_repro_playback(mut self) -> Self {
        self.repro_playback = true;
        self
    }

    /// Lets the controller store `procedures` of its own: strings of commands it runs by name
    /// with PROCEDURE. With none the device does not support the command.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::Config;
    /// use tutti_universal_sysex::DeviceId;
    ///
    /// let config = Config::new(DeviceId::new(1).unwrap()).with_procedures(8);
    /// ```
    #[must_use]
    pub const fn with_procedures(mut self, procedures: usize) -> Self {
        self.procedures = procedures;
        self
    }

    /// Lets the controller define `events`: commands the device runs when its time code reaches
    /// a time, with EVENT. With none the device does not support the command.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::Config;
    /// use tutti_universal_sysex::DeviceId;
    ///
    /// let config = Config::new(DeviceId::new(1).unwrap()).with_events(8);
    /// ```
    #[must_use]
    pub const fn with_events(mut self, events: usize) -> Self {
        self.events = events;
        self
    }

    /// Gives the device a time code generator: GENERATOR COMMAND and the generator's fields.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::Config;
    /// use tutti_universal_sysex::DeviceId;
    ///
    /// let config = Config::new(DeviceId::new(1).unwrap()).with_generator();
    /// ```
    #[must_use]
    pub const fn with_generator(mut self) -> Self {
        self.generator = true;
        self
    }

    /// Lets the controller turn on MIDI Time Code, which the device then asks to send on `group`
    /// with [`Output::TimeCode`](crate::Output::TimeCode).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::Config;
    /// use tutti_ump::Group;
    /// use tutti_universal_sysex::DeviceId;
    ///
    /// let config = Config::new(DeviceId::new(1).unwrap()).with_time_code_output(Group::MIN);
    /// ```
    #[must_use]
    pub const fn with_time_code_output(mut self, group: Group) -> Self {
        self.time_code_output = Some(group);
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
