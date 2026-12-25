//! What a receiver keeps of the Master Volume, Balance and Tuning messages: the device's own,
//! apart from every channel's.
//!
//! # Volume and balance
//!
//! M1 p.57: a device internally tracks three volume and two balance scalars: the volume
//! received on its own ID, the one received on the All Call ID, and the channels' (CC 7 and
//! 11), and for balance the first two. So each is kept separately and what reaches the output
//! is their product, so all devices can be brought down together without forgetting their
//! individual levels. The own-ID scalars start at full volume and centre (the power-up
//! default is full volume), and so do the all-call ones (GM2 section 4.1, default 7F/7F).
//!
//! **Neither curve is here.** M1 names the effect (that of the volume and balance controls on a
//! stereo amplifier) and gives no curve, so [`Master::volumes`] and [`Master::balances`] hand
//! the values as received. General MIDI 2 section 4.1 gives the volume's:
//! `tutti-general-midi`'s `master::gain`. No specification gives the balance's; that crate's
//! `master::side_gains` chooses one.
//!
//! # Tuning
//!
//! CA-025: Master Fine Tuning is 100/8192 cents a step with `0x2000` the centre, and Master
//! Coarse Tuning a semitone a step with `0x40` the centre; the total displacement in cents
//! from A440 for each MIDI channel is the sum of the Master Tuning displacement and that of
//! Fine Tuning using RPN.

use tutti_midi1::{U7, U14};
use tutti_units::Semitones;

use crate::Recipient;

/// The centre of Master Coarse Tuning's MSB (`0x40`).
const COARSE_CENTRE: U7 = U7::new(0x40).unwrap();

/// The device's Master Volume, Balance and Tuning. See the module docs.
///
/// ```
/// use tutti_midi1::U14;
/// use tutti_universal_sysex::Recipient;
/// use tutti_universal_sysex::device_control::master::Master;
///
/// let mut master = Master::new();
/// master.set_volume(Recipient::AllCall, U14::MIN);
/// assert_eq!(master.volumes(), [U14::MIN, U14::MAX]);
/// ```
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
    /// The power-up state: full volume, centred balance, A440.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            volume: [U14::MAX; 2],
            balance: [U14::CENTER; 2],
            fine: U14::CENTER,
            coarse: COARSE_CENTRE,
        }
    }

    /// Master Volume addressed to `to`.
    pub fn set_volume(&mut self, to: Recipient, value: U14) {
        self.volume[slot(to)] = value;
    }

    /// Master Balance addressed to `to`.
    pub fn set_balance(&mut self, to: Recipient, value: U14) {
        self.balance[slot(to)] = value;
    }

    /// Master Fine Tuning.
    pub fn set_fine_tuning(&mut self, value: U14) {
        self.fine = value;
    }

    /// Master Coarse Tuning.
    pub fn set_coarse_tuning(&mut self, value: U7) {
        self.coarse = value;
    }

    /// The volumes as received, `[all-call, own]`: `0` is off and `0x3FFF` full.
    #[must_use]
    pub fn volumes(&self) -> [U14; 2] {
        self.volume
    }

    /// The balances as received, `[all-call, own]`: `0` is hard left, `0x2000` the centre and
    /// `0x3FFF` hard right.
    #[must_use]
    pub fn balances(&self) -> [U14; 2] {
        self.balance
    }

    /// The Master Fine Tuning as received: `0x2000` is the centre.
    #[must_use]
    pub fn fine_tuning(&self) -> U14 {
        self.fine
    }

    /// The Master Coarse Tuning's MSB as received: `0x40` is the centre.
    #[must_use]
    pub fn coarse_tuning(&self) -> U7 {
        self.coarse
    }

    /// The displacement from A440: the coarse and the fine tuning.
    #[must_use]
    pub fn tuning(&self) -> Semitones {
        let centre = f64::from(U14::CENTER.get());
        let fine = (f64::from(self.fine.get()) - centre) / centre;
        Semitones::new(f64::from(self.coarse.get()) - f64::from(COARSE_CENTRE.get()) + fine)
    }
}

#[cfg(test)]
mod tests;
