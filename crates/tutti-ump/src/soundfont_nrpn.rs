//! SoundFont's way to change an instrument's sound while it plays (SoundFont 2.04 section 9.6).
//!
//! A *SoundFont* is a file of recorded instrument sounds with settings, called *generators*, such
//! as the filter's cutoff. A message can move one while it plays: an *NRPN*, a setting chosen by
//! two numbers, then its value (*Data Entry*). This module reads which generator was chosen and
//! what the value says.
//!
//! Which generators react in real time, and how far each may move, is the synthesizer's job.
//!
//! Changing generator 8, the filter cutoff, over MIDI 1.0:
//!
//! ```
//! use tutti_ump::midi1::U7;
//! use tutti_ump::midi2::ControlValue;
//! use tutti_ump::soundfont_nrpn::{control_changes, offset};
//!
//! let sent = control_changes(U7::new(8).unwrap(), ControlValue::MAX).unwrap();
//! assert_eq!(sent[0].1.get(), 120); // the SoundFont bank
//! // The value adds up to 8191 units.
//! assert_eq!(offset(ControlValue::MAX), 8191);
//! ```
//!
//! # Choosing a generator
//!
//! NRPN MSB (CC 99) 120 ([`BANK`]) says the messages are SoundFont's. An NRPN LSB (CC 98) below
//! 100 then chooses that generator. An LSB is read under the MSB sent most recently (section
//! 9.6.1).
//!
//! An LSB of 100, 101 or 102 adds 100, 1000 or 10000 to the number the next LSB below 100
//! completes, and 103 to 127 are ignored (section 9.6.2). No generator has a number of 100 or
//! more. Such a choice is ignored, and the one before stays.
//!
//! # The value
//!
//! Data Entry is SoundFont's while the last NRPN chose a generator and no RPN was chosen since.
//! The value is 14 bits and applies when its MSB arrives, using the LSB (CC 38) sent before. So
//! the LSB goes first, and a later LSB waits for the next MSB (section 9.6.3).
//!
//! [`offset`] is what it adds: nothing at `0x2000`, and one of the generator's own units a step.
//!
//! Where a generator's useful range (section 8.1.3) is more than 8192 units, section 9.6.3 halves
//! the range the NRPN controls until it fits. This is read as a smaller reach, with a step still
//! one unit. [`control_range`] gives the reach. A smaller range stays as it is, and the
//! synthesizer chooses whether a value may pass it.
//!
//! # Where the values are kept
//!
//! A channel keeps the value of each generator below 100 as an Assignable Controller of bank 120
//! ([`ControllerState::assignable`](crate::controller_state::ControllerState::assignable)), in
//! MIDI 2.0 as in MIDI 1.0. The MIDI 1.0 choosing is read by `receiver::Receiver::translate`
//! (the `receiver` feature).
//!
//! [`Translator`](crate::translation::Translator) alone does the Default Translation of M2-104,
//! which knows none of this. It sends a value at each Data Entry pair and takes an LSB of 100 or
//! more as a setting's index.
//!
//! Reset All Controllers is the MIDI message (section 9.2, detailed by RP-015). The choice goes
//! to none and the values stay.

use tutti_midi1::U7;
#[cfg(feature = "receiver")]
use tutti_midi1::U14;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::DataEntry;

use crate::midi2::ControlValue;

/// The NRPN MSB, and so the bank, of a SoundFont message: 120.
pub const BANK: U7 = U7::new(120).unwrap();

/// The number of generators a channel keeps a value for: those one NRPN LSB chooses.
pub const GENERATORS: usize = 100;

/// The Data Entry value that adds nothing, `0x2000`, as 32 bits.
pub(crate) const UNMOVED: ControlValue = ControlValue::CENTER;

/// Returns the MIDI 1.0 Control Changes that give generator `index` the value `value`.
///
/// Use it to send a SoundFont setting from MIDI 2.0 to a MIDI 1.0 synthesizer. Returns `None`
/// for an index of [`GENERATORS`] or more.
///
/// The order is NRPN MSB, NRPN LSB twice, then Data Entry with its LSB first, since the value
/// applies at the MSB (section 9.6.3). M2-104's Default Translation sends the MSB first, which
/// would pair the generator with an old LSB. The NRPN LSB goes twice because a receiver left
/// waiting after a number of 100 or more (section 9.6.2) takes the first one for it.
///
/// # Examples
///
/// ```
/// use tutti_ump::midi1::U7;
/// use tutti_ump::midi2::ControlValue;
/// use tutti_ump::soundfont_nrpn::control_changes;
///
/// let sent = control_changes(U7::new(8).unwrap(), ControlValue::CENTER).unwrap();
/// assert_eq!(sent.map(|(number, value)| (number.get(), value.get())),
///            [(99, 120), (98, 8), (98, 8), (38, 0), (6, 64)]);
/// assert!(control_changes(U7::new(100).unwrap(), ControlValue::CENTER).is_none());
/// ```
#[must_use]
pub fn control_changes(index: U7, value: ControlValue) -> Option<[(ControllerNumber, U7); 5]> {
    if usize::from(index.get()) >= GENERATORS {
        return None;
    }
    let data = DataEntry::from(value);
    Some([
        (ControllerNumber::NRPN_MSB, BANK),
        (ControllerNumber::NRPN_LSB, index),
        (ControllerNumber::NRPN_LSB, index),
        (ControllerNumber::DATA_ENTRY_LSB, data.lsb()),
        (ControllerNumber::DATA_ENTRY_MSB, data.msb()),
    ])
}

/// Returns what a Data Entry of `value` adds to its generator, `-8192..=8191`.
///
/// It is the top 14 bits, counted from their centre `0x2000`. Limit it to the generator's
/// [`control_range`].
///
/// # Examples
///
/// ```
/// use tutti_ump::midi2::ControlValue;
/// use tutti_ump::soundfont_nrpn::offset;
///
/// assert_eq!(offset(ControlValue::CENTER), 0);
/// assert_eq!(offset(ControlValue::MIN), -8192);
/// assert_eq!(offset(ControlValue::MAX), 8191);
/// ```
#[must_use]
pub fn offset(value: ControlValue) -> i16 {
    // 14 bits fit an `i16`, and so does their distance from the centre.
    DataEntry::from(value).to_u14().get() as i16 - 0x2000
}

/// Returns how far an NRPN can move a generator whose useful range is `useful` units wide.
///
/// The range is halved until it is 8192 or less (section 9.6.3).
///
/// # Examples
///
/// ```
/// use tutti_ump::soundfont_nrpn::control_range;
///
/// // The filter cutoff, 1500 to 13500 cents.
/// assert_eq!(control_range(12_000), 6000);
/// assert_eq!(control_range(960), 960);
/// ```
#[must_use]
pub const fn control_range(useful: u32) -> u32 {
    let mut range = useful;
    while range > 8192 {
        range /= 2;
    }
    range
}

/// What one channel's MIDI 1.0 Control Changes have selected.
#[cfg(feature = "receiver")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Selector {
    /// The last NRPN MSB was [`BANK`].
    ours: bool,
    /// An LSB of 100 to 102 waits for the LSB that completes its number.
    hundreds: bool,
    /// The generator the last NRPN LSB selected.
    generator: Option<U7>,
    /// An RPN was selected since the last NRPN.
    registered: bool,
    /// The last Data Entry LSB.
    data_lsb: U7,
}

#[cfg(feature = "receiver")]
impl Selector {
    /// Nothing selected.
    pub(crate) const NONE: Self = Self {
        ours: false,
        hundreds: false,
        generator: None,
        registered: false,
        data_lsb: U7::MIN,
    };

    /// Reads one Control Change. A Data Entry MSB for a selected generator returns its number
    /// and the 14-bit value.
    pub(crate) fn control_change(
        &mut self,
        controller: ControllerNumber,
        value: U7,
    ) -> Option<(U7, U14)> {
        match controller {
            ControllerNumber::NRPN_MSB => {
                self.registered = false;
                self.ours = value == BANK;
                if !self.ours {
                    self.hundreds = false;
                }
            }
            ControllerNumber::NRPN_LSB => match value.get() {
                0..=99 => {
                    self.registered = false;
                    if !self.ours {
                        self.generator = None;
                    } else if !self.hundreds {
                        self.generator = Some(value);
                    }
                    self.hundreds = false;
                }
                100..=102 => {
                    self.registered = false;
                    self.hundreds = self.ours;
                }
                _ => {}
            },
            ControllerNumber::RPN_MSB | ControllerNumber::RPN_LSB => self.registered = true,
            ControllerNumber::DATA_ENTRY_LSB => self.data_lsb = value,
            ControllerNumber::DATA_ENTRY_MSB if self.ours && !self.registered => {
                return self
                    .generator
                    .map(|generator| (generator, U14::from_msb_lsb(value, self.data_lsb)));
            }
            // RP-015 selects the null parameter.
            ControllerNumber::RESET_ALL_CONTROLLERS => *self = Self::NONE,
            _ => {}
        }
        None
    }
}
