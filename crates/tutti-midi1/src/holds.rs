//! What keeps a released key's note sounding: the Damper (sustain) pedal and Sostenuto, as one
//! state machine for each note (MIDI 1.0 Detailed Specification, Damper Pedal and Sostenuto;
//! General MIDI 2 sections 3.3.7 and 3.3.9).
//!
//! [`Holds`] is one note's. The pedals' positions are the channel's, which the caller keeps,
//! and whether Sostenuto is read at all is the caller's: an instrument without it never tells a
//! note [`Holds::sostenuto_down`].

/// Whether a hold coming up lets the note go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[must_use = "a note that is `Now` released must be released"]
pub enum Release {
    /// Nothing holds the note any more: release it now.
    Now,
    /// Something still holds it (or the hold that came up was not holding it).
    Kept,
}

impl Release {
    /// `Now` when `released`, else `Kept`.
    const fn from_released(released: bool) -> Self {
        if released { Self::Now } else { Self::Kept }
    }

    /// Whether the note is released now.
    #[must_use]
    pub const fn is_now(self) -> bool {
        matches!(self, Self::Now)
    }
}

/// What keeps a sounding note open: the key, the sustain pedal, sostenuto.
///
/// A pure state machine. Each input says whether the note is released *now*;
/// the caller owns the pedal positions (they are per channel) and the voice.
/// A note is released the moment its last hold goes, never before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Holds {
    key: bool,
    sustain: bool,
    sostenuto: bool,
}

impl Holds {
    /// A note just struck: the key holds it, nothing else.
    #[must_use]
    pub const fn struck() -> Self {
        Self {
            key: true,
            sustain: false,
            sostenuto: false,
        }
    }

    /// The key came up while the sustain pedal is `pedal_down`. Returns
    /// whether the note is released now.
    pub fn key_up(&mut self, pedal_down: bool) -> Release {
        self.key = false;
        if pedal_down {
            self.sustain = true;
            Release::Kept
        } else {
            Release::from_released(!self.sostenuto)
        }
    }

    /// The sustain pedal came up. Returns whether the note is released now:
    /// only a note the pedal holds, with no other hold left.
    pub fn sustain_up(&mut self) -> Release {
        Release::from_released(
            self.sustain && {
                self.sustain = false;
                !self.sostenuto && !self.key
            },
        )
    }

    /// The sustain pedal went from up to down on a note that may already be releasing: GM2
    /// section 3.3.7's re-damper, which pianos and related timbres respond to. The pedal
    /// takes a note whose key is up and that nothing keeps; whether it did. The receiver
    /// returns such a voice to its envelope's decay or sustain only while its level is above
    /// the sustain level.
    #[must_use]
    pub fn redamp(&mut self) -> bool {
        let free = !self.key && !self.sustain && !self.sostenuto;
        self.sustain |= free;
        free
    }

    /// The sostenuto pedal went down ([`SostenutoPedal::set_down`]): it holds the note if its key
    /// is down. A note that has had its Note Off, kept by the sustain pedal or releasing, is
    /// not latched (GM2 section 3.3.9).
    pub fn sostenuto_down(&mut self) {
        self.sostenuto |= self.key;
    }

    /// The sostenuto pedal came up. Returns whether the note is released now:
    /// only a note it holds, with no other hold left.
    pub fn sostenuto_up(&mut self) -> Release {
        Release::from_released(
            self.sostenuto && {
                self.sostenuto = false;
                !self.sustain && !self.key
            },
        )
    }

    /// Whether the key is down.
    #[must_use]
    pub const fn is_key_down(self) -> bool {
        self.key
    }

    /// Whether a pedal, and not the key, holds the note.
    #[must_use]
    pub const fn is_kept_by_pedal(self) -> bool {
        self.sustain || self.sostenuto
    }

    /// Whether the sustain pedal holds the note.
    #[must_use]
    pub const fn is_sustained(self) -> bool {
        self.sustain
    }

    /// Whether sostenuto holds the note.
    #[must_use]
    pub const fn is_caught_by_sostenuto(self) -> bool {
        self.sostenuto
    }
}

/// A channel's Sostenuto pedal (CC 66). It acts on the change from off to on and back (GM2
/// section 3.3.9), so a value that repeats the position latches no further note.
///
/// On [`turn`](Self::set_down) answering `true`, tell every sounding note of the channel
/// [`Holds::sostenuto_down`] or [`Holds::sostenuto_up`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct SostenutoPedal {
    down: bool,
}

impl SostenutoPedal {
    /// The pedal reads `down`: whether that moved it.
    #[must_use]
    pub fn set_down(&mut self, down: bool) -> bool {
        core::mem::replace(&mut self.down, down) != down
    }

    /// Whether it is down.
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
