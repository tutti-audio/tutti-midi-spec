//! What keeps a note sounding after its key is released: the sustain pedal and sostenuto.
//!
//! The *sustain* (damper) pedal keeps every note, and the *sostenuto* pedal keeps only those whose
//! keys are down when it is pressed. [`Holds`] follows this for one note (MIDI 1.0 Detailed
//! Specification, Damper Pedal and Sostenuto; General MIDI 2 sections 3.3.7 and 3.3.9).
//!
//! You keep the pedal positions, which belong to the channel. Whether sostenuto is used at all is
//! up to you: an instrument without it never calls [`Holds::sostenuto_down`].

/// Whether a note should be released now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[must_use = "a note that is `Now` released must be released"]
pub enum Release {
    /// Nothing keeps the note any more: release it now.
    Now,
    /// Something still keeps it, or what came up was not keeping it.
    Kept,
}

impl Release {
    /// `Now` when `released`, else `Kept`.
    const fn from_released(released: bool) -> Self {
        if released { Self::Now } else { Self::Kept }
    }

    /// Returns `true` if the note should be released now.
    ///
    /// See [`Holds::redamp`](Holds::redamp) for an example.
    #[must_use]
    pub const fn is_now(self) -> bool {
        matches!(self, Self::Now)
    }
}

/// What keeps one sounding note open: its key, the sustain pedal and sostenuto.
///
/// Each call reports whether the note is released now. A note is released the moment the last of
/// these lets go, never before. You keep the pedal positions and the voice.
///
/// # Examples
///
/// The pedal keeps a note whose key is released:
///
/// ```
/// use tutti_midi1::holds::{Holds, Release};
///
/// let mut note = Holds::struck();
/// assert_eq!(note.key_up(true), Release::Kept);
/// assert!(note.is_kept_by_pedal() && note.is_sustained());
/// assert_eq!(note.sustain_up(), Release::Now);
///
/// // Without the pedal, releasing the key releases the note.
/// assert_eq!(Holds::struck().key_up(false), Release::Now);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Holds {
    key: bool,
    sustain: bool,
    sostenuto: bool,
}

impl Holds {
    /// Creates a note that has just been played: only its key keeps it.
    ///
    /// # Examples
    ///
    /// See [`Holds`].
    #[must_use]
    pub const fn struck() -> Self {
        Self {
            key: true,
            sustain: false,
            sostenuto: false,
        }
    }

    /// Reports that the key was released while the sustain pedal is `pedal_down`.
    ///
    /// Returns whether the note is released now.
    ///
    /// # Examples
    ///
    /// See [`Holds`](Holds#examples) for an example.
    pub fn key_up(&mut self, pedal_down: bool) -> Release {
        self.key = false;
        if pedal_down {
            self.sustain = true;
            Release::Kept
        } else {
            Release::from_released(!self.sostenuto)
        }
    }

    /// Reports that the sustain pedal was released.
    ///
    /// The note is released now only if the pedal was keeping it and nothing else does.
    ///
    /// # Examples
    ///
    /// A pedal coming up does not release a key that is down:
    ///
    /// ```
    /// use tutti_midi1::holds::{Holds, Release};
    ///
    /// let mut note = Holds::struck();
    /// assert_eq!(note.sustain_up(), Release::Kept);
    /// assert!(note.is_key_down());
    /// ```
    pub fn sustain_up(&mut self) -> Release {
        Release::from_released(
            self.sustain && {
                self.sustain = false;
                !self.sostenuto && !self.key
            },
        )
    }

    /// Lets the sustain pedal catch a note that is already fading, and returns whether it did.
    ///
    /// Some instruments, pianos among them, do this when the pedal is pressed just after the keys
    /// are released (GM2 section 3.3.7, the re-damper). The pedal takes a note whose key is up and
    /// that nothing keeps. Return such a voice to its decay or sustain stage only while its level
    /// is above the sustain level.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::holds::Holds;
    ///
    /// let mut note = Holds::struck();
    /// assert!(!note.redamp(), "the key keeps it");
    /// assert!(note.key_up(false).is_now());
    /// assert!(note.redamp());
    /// assert!(note.is_sustained());
    /// ```
    #[must_use]
    pub fn redamp(&mut self) -> bool {
        let free = !self.key && !self.sustain && !self.sostenuto;
        self.sustain |= free;
        free
    }

    /// Reports that the sostenuto pedal was pressed: it keeps the note if the key is down.
    ///
    /// A note already released, whether the sustain pedal keeps it or it is fading, is not caught
    /// (GM2 section 3.3.9). Use [`SostenutoPedal::set_down`] to tell when the pedal moves.
    ///
    /// # Examples
    ///
    /// A note caught by sostenuto outlasts the sustain pedal:
    ///
    /// ```
    /// use tutti_midi1::holds::{Holds, Release};
    ///
    /// let mut note = Holds::struck();
    /// note.sostenuto_down();
    /// assert!(note.is_caught_by_sostenuto());
    /// assert_eq!(note.key_up(true), Release::Kept);
    /// assert_eq!(note.sustain_up(), Release::Kept);
    /// assert_eq!(note.sostenuto_up(), Release::Now);
    /// ```
    pub fn sostenuto_down(&mut self) {
        self.sostenuto |= self.key;
    }

    /// Reports that the sostenuto pedal was released.
    ///
    /// The note is released now only if sostenuto was keeping it and nothing else does. See
    /// [`sostenuto_down`](Self::sostenuto_down) for an example.
    pub fn sostenuto_up(&mut self) -> Release {
        Release::from_released(
            self.sostenuto && {
                self.sostenuto = false;
                !self.sustain && !self.key
            },
        )
    }

    /// Returns `true` if the key is down.
    ///
    /// See [`Holds::sustain_up`](Holds::sustain_up) for an example.
    #[must_use]
    pub const fn is_key_down(self) -> bool {
        self.key
    }

    /// Returns `true` if a pedal keeps the note, whether or not the key does.
    ///
    /// See [`Holds`](Holds#examples) for an example.
    #[must_use]
    pub const fn is_kept_by_pedal(self) -> bool {
        self.sustain || self.sostenuto
    }

    /// Returns `true` if the sustain pedal keeps the note.
    ///
    /// See [`Holds`](Holds#examples) for an example.
    #[must_use]
    pub const fn is_sustained(self) -> bool {
        self.sustain
    }

    /// Returns `true` if sostenuto keeps the note.
    ///
    /// See [`Holds::sostenuto_down`](Holds::sostenuto_down) for an example.
    #[must_use]
    pub const fn is_caught_by_sostenuto(self) -> bool {
        self.sostenuto
    }
}

/// The position of one channel's sostenuto pedal (controller 66).
///
/// The pedal acts when it moves, from off to on or back (GM2 section 3.3.9). A repeated value
/// catches no further note. When [`set_down`](Self::set_down) returns `true`, tell every sounding
/// note of the channel [`Holds::sostenuto_down`] or [`Holds::sostenuto_up`].
///
/// # Examples
///
/// ```
/// use tutti_midi1::holds::SostenutoPedal;
///
/// let mut pedal = SostenutoPedal::default();
/// assert!(pedal.set_down(true));
/// assert!(!pedal.set_down(true), "a repeated value moves nothing");
/// assert!(pedal.is_down());
/// assert!(pedal.set_down(false));
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct SostenutoPedal {
    down: bool,
}

impl SostenutoPedal {
    /// Records the pedal position, and returns whether that moved it.
    ///
    /// # Examples
    ///
    /// See [`SostenutoPedal`](SostenutoPedal#examples) for an example.
    #[must_use]
    pub fn set_down(&mut self, down: bool) -> bool {
        core::mem::replace(&mut self.down, down) != down
    }

    /// Returns `true` if the pedal is down.
    ///
    /// See [`SostenutoPedal`](SostenutoPedal#examples) for an example.
    #[must_use]
    pub const fn is_down(self) -> bool {
        self.down
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Spec: m1/rx/damper-pedal
    #[test]
    fn the_pedal_holds_a_released_key() {
        let mut h = Holds::struck();
        assert_eq!(h.key_up(true), Release::Kept);
        assert!(h.is_kept_by_pedal() && !h.is_key_down());
        assert_eq!(h.sustain_up(), Release::Now);
    }

    /// GM2 section 3.3.7: the damper pressed after a key is released takes the releasing
    /// note again; it does not take a note its key or a pedal already keeps.
    ///
    /// Spec: gm2/rx/re-damper
    #[test]
    fn a_damper_pressed_after_the_release_takes_the_note_again() {
        let mut h = Holds::struck();
        assert!(!h.redamp(), "the key keeps it");
        assert_eq!(h.key_up(false), Release::Now);
        assert!(h.redamp());
        assert!(h.is_sustained());
        assert!(!h.redamp(), "the pedal already has it");
        assert_eq!(h.sustain_up(), Release::Now);
    }

    /// Spec: m1/rx/damper-pedal
    #[test]
    fn no_pedal_releases_at_key_up() {
        assert_eq!(Holds::struck().key_up(false), Release::Now);
    }

    /// M1 Sostenuto and GM2 section 3.3.9: the pedal keeps only the notes with no Note Off
    /// when it goes from off to on; a note the damper keeps, and one struck while it stays
    /// down, are not its.
    ///
    /// Spec: m1/rx/sostenuto, gm2/rx/sostenuto
    #[test]
    fn sostenuto_keeps_only_the_keys_down_when_it_goes_down() {
        let mut pedal = SostenutoPedal::default();
        let mut down = Holds::struck();
        let mut damped = Holds::struck();
        assert_eq!(damped.key_up(true), Release::Kept);
        assert!(pedal.set_down(true));
        down.sostenuto_down();
        damped.sostenuto_down();
        assert!(down.is_caught_by_sostenuto() && !damped.is_caught_by_sostenuto());
        assert_eq!(damped.sustain_up(), Release::Now);
        assert!(!pedal.set_down(true), "a repeated value moves nothing");
        assert!(pedal.is_down());
        assert!(pedal.set_down(false));
        assert!(!pedal.set_down(false));
    }

    /// Spec: m1/rx/damper-pedal
    #[test]
    fn sostenuto_keeps_what_the_sustain_pedal_lets_go() {
        let mut h = Holds::struck();
        h.sostenuto_down();
        assert_eq!(h.key_up(true), Release::Kept);
        assert_eq!(h.sustain_up(), Release::Kept);
        assert_eq!(h.sostenuto_up(), Release::Now);
    }

    /// Spec: m1/rx/damper-pedal
    #[test]
    fn a_pedal_up_does_not_release_a_key_that_is_down() {
        let mut h = Holds::struck();
        assert_eq!(h.sustain_up(), Release::Kept);
        h.sostenuto_down();
        assert_eq!(h.sostenuto_up(), Release::Kept);
        assert!(h.is_key_down());
    }

    /// A pedal that never caught the note releases nothing.
    /// Spec: m1/rx/damper-pedal
    #[test]
    fn an_idle_pedal_up_is_inert() {
        let mut h = Holds::struck();
        assert_eq!(h.key_up(false), Release::Now);
        assert_eq!(h.sustain_up(), Release::Kept);
        assert_eq!(h.sostenuto_up(), Release::Kept);
    }
}
