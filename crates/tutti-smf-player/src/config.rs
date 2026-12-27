use tutti_ump::Group;
use tutti_universal_sysex::scalable_polyphony::MipValue;

/// What a [`Player`](crate::Player) is made with.
///
/// [`new`](Self::new) plays a file once, as it is, to the first Group.
///
/// # Examples
///
/// ```
/// use tutti_smf_player::Config;
/// use tutti_smf_player::tutti_universal_sysex::scalable_polyphony::MipValue;
/// use tutti_smf_player::tutti_ump::Group;
///
/// let config = Config::new()
///     .with_repeat(true)
///     .with_system_on(true)
///     .with_polyphony(MipValue::new(16).unwrap())
///     .with_group(Group::new(1).unwrap());
/// assert_ne!(config, Config::default());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Config {
    pub(crate) repeat: bool,
    pub(crate) system_on: bool,
    pub(crate) polyphony: Option<MipValue>,
    pub(crate) group: Group,
}

impl Config {
    /// Once through, no General MIDI System On, no channel muted, the first Group.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            repeat: false,
            system_on: false,
            polyphony: None,
            group: Group::MIN,
        }
    }

    /// Returns the configuration that starts over at the End of Track, until
    /// [`stop`](crate::Player::stop).
    ///
    /// A repeat sends no System On and leaves no gap: the values the file had moved are put back,
    /// and the music goes on. Music of no length is not repeated.
    #[must_use]
    pub const fn with_repeat(mut self, repeat: bool) -> Self {
        self.repeat = repeat;
        self
    }

    /// Returns the configuration that begins each performance with General MIDI 1 System On and
    /// waits 125 ms after it (RP-033 section 5.3.3). A System On the file has at its first tick
    /// is that one, not a second.
    ///
    /// System On resets the whole device that reads it, all sixteen channels and its master
    /// settings. On a device you share with something else, such as another player or a
    /// keyboard's own settings, it stops and resets theirs too, at every
    /// [`start`](crate::Player::start) and [`start_at`](crate::Player::start_at). It is off
    /// unless asked for. [`Player::from_gm_lite`](crate::Player::from_gm_lite) always sends it.
    #[must_use]
    pub const fn with_system_on(mut self, system_on: bool) -> Self {
        self.system_on = system_on;
        self
    }

    /// Returns the configuration for an instrument that sounds `polyphony` notes at once, which
    /// mutes the channels a Maximum Instantaneous Polyphony message leaves no voices for.
    #[must_use]
    pub const fn with_polyphony(mut self, polyphony: MipValue) -> Self {
        self.polyphony = Some(polyphony);
        self
    }

    /// Returns the configuration that writes every packet to `group`.
    #[must_use]
    pub const fn with_group(mut self, group: Group) -> Self {
        self.group = group;
        self
    }
}

impl Default for Config {
    fn default() -> Self {
        Self::new()
    }
}
