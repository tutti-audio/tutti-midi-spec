//! The NRPN messages of SoundFont 2.04 section 9.6, which move a synthesis parameter of a
//! sounding instrument, a generator: how a channel's messages select one, and what the Data
//! Entry says.
//!
//! What a generator is, which of them answer in real time and how far each may move are the
//! SoundFont synthesizer's. This module reads the selection and the value.
//!
//! # Selecting (sections 9.6.1 and 9.6.2)
//!
//! NRPN MSB (CC 99) 120 ([`BANK`]) says that the messages are SoundFont's, and an NRPN LSB
//! (CC 98) below 100 then selects the generator of that number. Each goes by the last one sent,
//! so an LSB is read under the MSB sent most recently (section 9.6.1). An LSB of 100, 101 or
//! 102 adds 100, 1000 or 10000 to the number the next LSB below 100 completes, and 103 to 127
//! are ignored (section 9.6.2). No generator of the specification has a number of 100 or more,
//! so such a selection is one of an unrecognized parameter. Section 9.6.2 has that selection
//! ignored: the generator selected before stays.
//!
//! # Data Entry (section 9.6.3)
//!
//! Data Entry is SoundFont's while the last NRPN selected a generator and no RPN was selected
//! since. The value is 14 bits and applies when its MSB arrives, with the LSB (CC 38) sent most
//! recently before it, so the LSB goes first. A later LSB waits for the next MSB. [`offset`] is
//! what the value adds to the generator: nothing at `0x2000`, and one of the generator's own
//! units a step.
//!
//! Where a generator's useful range (section 8.1.3) is more than 8192 units, section 9.6.3
//! halves the range that the NRPN controls until it is 8192 units or less. This is read as a
//! smaller reach for Data Entry with a step still one unit, and not as a larger step:
//! [`control_range`] gives the reach. Below 8192 units the range is left as it is, and section
//! 9.6.3 leaves it to the synthesizer whether the value may go past it.
//!
//! # Where they are kept
//!
//! A channel keeps the value each generator below 100 was last given as an Assignable Controller
//! of bank 120, in MIDI 2.0 as in MIDI 1.0
//! ([`ControllerState::assignable`](crate::controller_state::ControllerState::assignable)).
//! The selection over MIDI 1.0 Control Changes is read by
//! `receiver::Receiver::translate` (the `receiver` feature).
//! [`Translator`](crate::translation::Translator) alone is the Default Translation of M2-104,
//! which knows none of this: it sends a value at each Data Entry pair and takes an LSB of 100 or
//! more as a parameter's index.
//!
//! Section 9.2 makes Reset All Controllers the MIDI specification's message, which RP-015
//! details: the selection goes to none and the values of the parameters stay.

use tutti_midi1::U7;
#[cfg(feature = "receiver")]
use tutti_midi1::U14;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::DataEntry;

use crate::midi2::ControlValue;

/// The NRPN MSB, and so the bank of the Assignable Controller, of a SoundFont message.
pub const BANK: U7 = U7::new(120).unwrap();

/// How many generators a channel keeps a value of: those an NRPN LSB selects by itself.
pub const GENERATORS: usize = 100;

/// The Data Entry value that adds nothing, `0x2000`, as the 32-bit word.
pub(crate) const UNMOVED: ControlValue = ControlValue::CENTER;

/// The MIDI 1.0 Control Changes that give generator `index` the value `value`, or `None` for an
/// index of no generator ([`GENERATORS`] or more): what an Assignable Controller of [`BANK`] is in
/// the MIDI 1.0 Protocol to a SoundFont synthesizer, for a sender that would translate it.
///
/// NRPN MSB, then the NRPN LSB, then Data Entry with its LSB first, since the value applies when
/// the MSB arrives (section 9.6.3). M2-104's Default Translation sends the MSB first, which gives
/// the generator the LSB sent before. The NRPN LSB goes twice: a receiver that was left waiting
/// for the second LSB of a number of 100 or more (section 9.6.2) takes the first for it.
///
/// ```
/// use tutti_midi1::U7;
/// use tutti_ump::midi2::ControlValue;
/// use tutti_ump::soundfont_nrpn::control_changes;
///
/// let sent = control_changes(U7::new(8).unwrap(), ControlValue::CENTER).unwrap();
/// assert_eq!(sent.map(|(number, value)| (number.get(), value.get())),
///            [(99, 120), (98, 8), (98, 8), (38, 0), (6, 64)]);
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

/// What a Data Entry of `value` adds to its generator, in the generator's units: its top 14
/// bits from their centre, `0x2000`, so `-8192..=8191`. A synthesizer limits it to the
/// generator's [`control_range`].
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

/// The range NRPN control has of a generator whose useful range is `useful` units wide: halved
/// until it is 8192 or less (section 9.6.3).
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
