//! Key-Based Instrument Control (CA-023): Universal Real Time System Exclusive sub-ID#1 `0A`,
//! sub-ID#2 `01`, the performance controllers of a Channel for one key of it, as a drum set or a
//! sound-effects set has.
//!
//! `F0 7F <device ID> 0A 01 0n kk [nn vv] ... F7`: the Channel, the key, and pairs of a
//! controller number and its value. The value `40` selects the factory default and the others
//! adjust relative to the preset (absolute for Pan, Reverb Send and Chorus Send); what a unit
//! means is for the recommended practice that uses the message (General MIDI Level 2).
//! [`read()`](fn@crate::read) turns it into [`KeyBasedControl`](crate::RealTime::KeyBasedControl).

use crate::universal;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::{MidiChannel, U7};
use tutti_units::Unit;

use crate::cursor::run;
use crate::grammar::{Parsed, family};
use crate::inline_list::InlineList;
use crate::read::Res;
use crate::universal::write::items_fitting;
use winnow::Parser;

/// The most controller and value pairs this crate holds in one message. The specification sets no
/// limit, so this is the number of pairs that fit in
/// [`UNIVERSAL_MAX_PAYLOAD`](crate::universal::UNIVERSAL_MAX_PAYLOAD) after `0A 01 0n kk`.
pub const MAX_KEY_CONTROLS: usize = items_fitting(4, 2);

/// A controller number a Key-Based Instrument Control message may use (CA-023): any but Bank
/// Select MSB and LSB (`00`, `20`), Data Entry MSB and LSB (`06`, `26`), RPN and NRPN (`60` to
/// `65`) and the Mode Change messages `7A` to `7F`; `78` and `79` are redefined as Fine Tuning
/// and Coarse Tuning.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(
    what = "a Key-Based Instrument Control controller (not 00, 06, 20, 26, 60 to 65, 7A to 7F)",
    valid = |raw| raw < 0x80
        && !matches!(raw, 0x00 | 0x06 | 0x20 | 0x26 | 0x60..=0x65 | 0x7A..=0x7F)
))]
pub struct KeyController(u8);

impl KeyController {
    /// `07`, Note Volume.
    pub const VOLUME: Self = Self(0x07);
    /// `0A`, Pan, absolute.
    pub const PAN: Self = Self(0x0A);
    /// `5B`, Reverb Send, absolute.
    pub const REVERB_SEND: Self = Self(0x5B);
    /// `5D`, Chorus Send, absolute.
    pub const CHORUS_SEND: Self = Self(0x5D);
    /// `78`, Fine Tuning (not the Control Change's Mode Change use).
    pub const FINE_TUNING: Self = Self(0x78);
    /// `79`, Coarse Tuning.
    pub const COARSE_TUNING: Self = Self(0x79);
}

/// One `nn vv` pair: a controller and its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeyControl {
    /// `nn`: the controller.
    pub controller: KeyController,
    /// `vv`: its value; `40` is the factory default where the controller is relative.
    pub value: U7,
}

/// A Key-Based Instrument Control message (CA-023): the controllers of one key of one Channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeyBasedControl {
    /// `0n`: the Channel.
    pub channel: MidiChannel,
    /// `kk`: the key.
    pub key: NoteNumber,
    controls: InlineList<KeyControl, MAX_KEY_CONTROLS>,
}

impl KeyBasedControl {
    /// A message for `key` of `channel` with no controller yet.
    #[must_use]
    pub fn new(channel: MidiChannel, key: NoteNumber) -> Self {
        Self {
            channel,
            key,
            controls: InlineList::with_filler(KeyControl {
                controller: KeyController::VOLUME,
                value: U7::MIN,
            }),
        }
    }

    /// This message with `control` added; `None` past [`MAX_KEY_CONTROLS`].
    #[must_use]
    pub fn control(mut self, control: KeyControl) -> Option<Self> {
        self.controls
            .push_within_capacity(control)
            .ok()
            .map(|()| self)
    }

    /// The pairs, in order.
    #[must_use]
    pub fn controls(&self) -> &[KeyControl] {
        self.controls.as_slice()
    }
}

/// `0A 01 0n kk [nn vv] ...`.
pub(crate) fn parse(input: &mut &[u8]) -> Res<Parsed<KeyBasedControl>> {
    family(0x0A, |input, sub| {
        if sub != 0x01 {
            return Ok(None);
        }
        let message = run(input, |c| {
            let channel = MidiChannel::new(c.u7()?.get())?;
            let key = NoteNumber::new(c.u7()?.get())?;
            let mut message = KeyBasedControl::new(channel, key);
            while !c.is_empty() {
                let controller = KeyController::new(c.u7()?.get())?;
                let value = c.u7()?;
                message = message.control(KeyControl { controller, value })?;
            }
            Some(message)
        })?;
        Ok(Some(Parsed::unchecked(message)))
    })
    .parse_next(input)
}

impl universal::Payload {
    /// `0A 01 0n kk [nn vv] ...`.
    pub(crate) fn put_key_based(&mut self, message: &KeyBasedControl) {
        self.put_all([0x0A, 0x01]);
        self.put_u7(U7::masked(message.channel.get()));
        self.put_u7(U7::masked(message.key.get()));
        for control in message.controls() {
            self.put_u7(U7::masked(control.controller.get()));
            self.put_u7(control.value);
        }
    }
}
