//! What one channel's MIDI 1.0 Control Changes have selected among SoundFont's generators
//! (SoundFont 2.04 section 9.6).

use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::{U7, U14};
use tutti_ump::midi2::ControlValue;
use tutti_ump::soundfont_nrpn::BANK;

/// The Data Entry value that adds nothing, `0x2000`, as 32 bits.
pub(crate) const UNMOVED: ControlValue = ControlValue::CENTER;

/// What one channel's MIDI 1.0 Control Changes have selected.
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

impl Selector {
    /// Nothing selected.
    pub(crate) const NONE: Self = Self {
        ours: false,
        hundreds: false,
        generator: None,
        registered: false,
        data_lsb: U7::MIN,
    };

    /// The Data Entry LSB the next Data Entry MSB takes, where a generator is selected.
    pub(crate) fn next_data_lsb(&self) -> Option<U7> {
        (self.ours && !self.registered && self.generator.is_some()).then_some(self.data_lsb)
    }

    /// Reads one Control Change. A Data Entry MSB for a selected generator returns its number
    /// and the 14-bit value.
    pub(crate) fn receive_control_change(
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
