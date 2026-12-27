//! [`Master`], what a receiver remembers of the master volume, balance and tuning messages.

use tutti_midi1::{U7, U14};
use tutti_units::Semitones;

use super::Message;
use crate::{Addressed, DeviceId, Recipient, Universal, universal};

/// The centre of Master Coarse Tuning's MSB (`0x40`).
const COARSE_CENTRE: U7 = U7::new(0x40).unwrap();

/// Which of the Master settings: the volume and balance of each ID, `[all-call, own]`, and the
/// two tunings.
///
/// # Examples
///
/// See the example on [`Master::messages`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct MasterSettings {
    /// The volume sent to all devices, and to this one.
    pub volume: [bool; 2],
    /// The balance sent to all devices, and to this one.
    pub balance: [bool; 2],
    /// Master Fine Tuning.
    pub fine: bool,
    /// Master Coarse Tuning.
    pub coarse: bool,
}

impl MasterSettings {
    /// Returns those of `master` that are not at their defaults.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_universal_sysex::device_control::master::{Master, MasterSettings};
    ///
    /// let mut master = Master::new();
    /// assert_eq!(MasterSettings::changed(&master), MasterSettings::default());
    /// master.set_coarse_tuning(U7::new(65).unwrap());
    /// assert!(MasterSettings::changed(&master).coarse);
    /// ```
    #[must_use]
    pub fn changed(master: &Master) -> Self {
        let start = Master::new();
        Self {
            volume: [0, 1].map(|slot| master.volumes()[slot] != start.volumes()[slot]),
            balance: [0, 1].map(|slot| master.balances()[slot] != start.balances()[slot]),
            fine: master.fine_tuning() != start.fine_tuning(),
            coarse: master.coarse_tuning() != start.coarse_tuning(),
        }
    }
}

/// The master volume, balance and tuning of a device, apart from every channel's.
///
/// Feed it what the [device control messages](crate::device_control::Message) say, and read it back
/// when you render sound.
///
/// # Examples
///
/// Volume is kept separately for "all devices" and for this device, and the output is their
/// product. Turning all devices down does not forget this device's own level:
///
/// ```
/// use tutti_midi1::{U7, U14};
/// use tutti_universal_sysex::{DeviceId, Recipient};
/// use tutti_universal_sysex::device_control::master::Master;
///
/// let mut master = Master::new();
/// master.set_volume(Recipient::Device(DeviceId::DEFAULT), U14::CENTER);
/// master.set_volume(Recipient::AllCall, U14::MIN);
/// assert_eq!(master.volumes(), [U14::MIN, U14::CENTER]); // [all devices, this device]
///
/// master.set_balance(Recipient::AllCall, U14::MIN);
/// assert_eq!(master.balances()[0], U14::MIN);
/// // Coarse tuning is in semitones around 64; fine tuning is centred at `U14::CENTER`.
/// master.set_coarse_tuning(U7::new(65).unwrap());
/// master.set_fine_tuning(U14::CENTER);
/// assert_eq!(master.tuning().get(), 1.0);
/// ```
///
/// # No volume curve
///
/// The specification names the effect (that of a stereo amplifier's volume and balance controls)
/// but gives no formula, so [`volumes`](Self::volumes) and [`balances`](Self::balances) hand the
/// values as received. General MIDI 2 section 4.1 gives the volume's formula:
/// `tutti-general-midi`'s `master::gain`. No specification gives the balance's; that crate's
/// `master::side_gains` chooses one.
///
/// # Power-up
///
/// A new device is at full volume, with balance centred, at standard pitch (GM2 section 4.1,
/// default 7F/7F).
///
/// Specification: M1 p.57 (the three volume and two balance scalars; the channels' own volume, CC 7
/// and 11, is the third); CA-025 (tuning).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Master {
    /// Volume, `[all-call, own]`.
    volume: [U14; 2],
    /// Balance, `[all-call, own]`.
    balance: [U14; 2],
    fine: U14,
    coarse: U7,
}

/// The all-call scalar is slot 0, the device's own slot 1: a
/// [`Reader`](crate::universal::Reader) delivers a message to one device only when the device
/// is the reader's.
const fn slot(to: Recipient) -> usize {
    match to {
        Recipient::AllCall => 0,
        Recipient::Device(_) => 1,
    }
}

impl Default for Master {
    fn default() -> Self {
        Self::new()
    }
}

impl Master {
    /// Creates the power-up state: full volume, centred balance, standard pitch (A at 440 Hz).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            volume: [U14::MAX; 2],
            balance: [U14::CENTER; 2],
            fine: U14::CENTER,
            coarse: COARSE_CENTRE,
        }
    }

    /// Stores a Master Volume addressed to `to`.
    ///
    /// See [the type's example](Self#examples).
    pub fn set_volume(&mut self, to: Recipient, value: U14) {
        self.volume[slot(to)] = value;
    }

    /// Stores a Master Balance addressed to `to`.
    ///
    /// See [the type's example](Self#examples).
    pub fn set_balance(&mut self, to: Recipient, value: U14) {
        self.balance[slot(to)] = value;
    }

    /// Stores a Master Fine Tuning.
    ///
    /// See [the type's example](Self#examples).
    pub fn set_fine_tuning(&mut self, value: U14) {
        self.fine = value;
    }

    /// Stores a Master Coarse Tuning.
    ///
    /// See [the type's example](Self#examples).
    pub fn set_coarse_tuning(&mut self, value: U7) {
        self.coarse = value;
    }

    /// Returns the volumes as received, `[all devices, this device]`: `0` is off and `0x3FFF` full.
    #[must_use]
    pub fn volumes(&self) -> [U14; 2] {
        self.volume
    }

    /// Returns the balances as received, `[all devices, this device]`.
    ///
    /// `0` is fully left, `0x2000` the centre and `0x3FFF` fully right.
    #[must_use]
    pub fn balances(&self) -> [U14; 2] {
        self.balance
    }

    /// Returns the Master Fine Tuning as received: `0x2000` is the centre.
    #[must_use]
    pub fn fine_tuning(&self) -> U14 {
        self.fine
    }

    /// Returns the Master Coarse Tuning's upper byte as received: `0x40` is the centre.
    #[must_use]
    pub fn coarse_tuning(&self) -> U7 {
        self.coarse
    }

    /// Returns the Device Control messages that set each of `settings` to its value here, on
    /// the device `own`. The tunings are one for both IDs, so they go to all devices.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U14;
    /// use tutti_universal_sysex::{DeviceId, Recipient};
    /// use tutti_universal_sysex::device_control::master::{Master, MasterSettings};
    ///
    /// let mut master = Master::new();
    /// master.set_volume(Recipient::Device(DeviceId::DEFAULT), U14::CENTER);
    /// let changed = MasterSettings::changed(&master);
    /// let messages: Vec<_> = master.messages(changed, DeviceId::DEFAULT).collect();
    /// assert_eq!(messages.len(), 1);
    /// assert_eq!(messages[0].device_id, Recipient::Device(DeviceId::DEFAULT));
    /// ```
    pub fn messages(
        &self,
        settings: MasterSettings,
        own: DeviceId,
    ) -> impl Iterator<Item = Addressed> + use<> {
        let ids = [Recipient::AllCall, Recipient::Device(own)];
        let levels = [0, 1].map(|slot| {
            [
                settings.volume[slot]
                    .then(|| (ids[slot], Message::MasterVolume(self.volume[slot]))),
                settings.balance[slot]
                    .then(|| (ids[slot], Message::MasterBalance(self.balance[slot]))),
            ]
        });
        let tunings = [
            settings
                .fine
                .then_some((Recipient::AllCall, Message::MasterFineTuning(self.fine))),
            settings
                .coarse
                .then_some((Recipient::AllCall, Message::MasterCoarseTuning(self.coarse))),
        ];
        levels
            .into_iter()
            .flatten()
            .chain(tunings)
            .flatten()
            .map(|(device_id, message)| Addressed {
                device_id,
                message: Universal::RealTime(universal::RealTime::DeviceControl(message)),
            })
    }

    /// Returns how far the device is from standard pitch: the coarse and fine tuning together.
    ///
    /// CA-025 adds this to each channel's own fine tuning (RPN).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_universal_sysex::device_control::master::Master;
    ///
    /// let mut master = Master::new();
    /// assert_eq!(master.tuning().get(), 0.0);
    /// master.set_coarse_tuning(U7::new(0x42).unwrap()); // two steps above the centre, 0x40
    /// assert_eq!(master.tuning().get(), 2.0);
    /// ```
    #[must_use]
    pub fn tuning(&self) -> Semitones {
        let centre = f64::from(U14::CENTER.get());
        let fine = (f64::from(self.fine.get()) - centre) / centre;
        Semitones::new(f64::from(self.coarse.get()) - f64::from(COARSE_CENTRE.get()) + fine)
    }
}

#[cfg(test)]
mod tests;
