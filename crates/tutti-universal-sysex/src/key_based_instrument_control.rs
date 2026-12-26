//! Key-Based Instrument Control: messages that change the sound of one key, such as one drum of
//! a drum kit.
//!
//! A drum set gives each key its own instrument, so an ordinary volume or pan control would
//! change them all. This message changes just one: make the snare louder, or pan the cymbal
//! left. The specification is CA-023, "Key-Based Instrument Control".
//!
//! It is MIDI System Exclusive (SysEx, MIDI's container for longer data), Universal Real Time
//! with sub-ID#1 `0A`, sub-ID#2 `01`: `F0 7F <device ID> 0A 01 0n kk [nn vv] ... F7`, the
//! channel, the key, and pairs of a controller number and its value.
//!
//! The value `40` selects the factory default and others adjust relative to the preset (for Pan,
//! Reverb Send and Chorus Send, the value is absolute). What one step means is up to the
//! recommended practice that uses the message (General MIDI Level 2).
//! [`read()`](fn@crate::read) gives it as
//! [`KeyBasedInstrumentControl`](crate::universal::RealTime::KeyBasedInstrumentControl).

use crate::universal;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::{MidiChannel, U7};
use tutti_units::Unit;

use crate::grammar::Parsed;
use crate::inline_list::InlineList;
use crate::read::{ReadResult, field, u7};
use crate::universal::MalformedError;
use crate::universal::write::items_fitting;

/// The most controller and value pairs one message can carry here.
///
/// The specification sets no limit. This is how many fit in
/// [`MAX_PAYLOAD`](crate::universal::MAX_PAYLOAD) after `0A 01 0n kk`.
pub const MAX_CONTROLS: usize = items_fitting(4, 2);

/// A controller number that this message may use.
///
/// Any number but Bank Select (`00`, `20`), Data Entry (`06`, `26`), RPN and NRPN (`60` to `65`)
/// and the Mode Change messages `7A` to `7F`. `78` and `79` mean Fine and Coarse Tuning here.
/// Specification: CA-023, section "Key-Based Instrument Control", `[nn,vv]` "Controller Number
/// and Value".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(
    what = "a Key-Based Instrument Control controller (not 00, 06, 20, 26, 60 to 65, 7A to 7F)",
    valid = |raw| raw < 0x80
        && !matches!(raw, 0x00 | 0x06 | 0x20 | 0x26 | 0x60..=0x65 | 0x7A..=0x7F)
))]
pub struct ControllerNumber(u8);

impl ControllerNumber {
    /// `07`, the volume of the note.
    pub const NOTE_VOLUME: Self = Self(0x07);
    /// `0A`, Pan (left to right position), absolute.
    pub const PAN: Self = Self(0x0A);
    /// `5B`, Reverb Send (how much goes to the reverb), absolute.
    pub const REVERB_SEND: Self = Self(0x5B);
    /// `5D`, Chorus Send (how much goes to the chorus), absolute.
    pub const CHORUS_SEND: Self = Self(0x5D);
    /// `78`, Fine Tuning (not the Control Change's Mode Change use).
    pub const FINE_TUNING: Self = Self(0x78);
    /// `79`, Coarse Tuning.
    pub const COARSE_TUNING: Self = Self(0x79);
}

/// One `nn vv` pair: a controller and its value.
///
/// Specification: CA-023, section "Key-Based Instrument Control", `[nn,vv]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Control {
    /// `nn`: the controller.
    pub controller: ControllerNumber,
    /// `vv`: its value; `40` is the factory default where the controller is relative.
    pub value: U7,
}

/// The controllers for one key of one channel.
///
/// Specification: CA-023, section "Key-Based Instrument Control".
///
/// # Examples
///
/// Putting the pan of the kick drum (key 36 on channel 10) back to the centre value:
///
/// ```
/// use tutti_midi1::{MidiChannel, U7};
/// use tutti_midi1::channel_voice::NoteNumber;
/// use tutti_universal_sysex::key_based_instrument_control::{Control, ControllerNumber, Message};
/// use tutti_universal_sysex::universal::RealTime;
/// use tutti_universal_sysex::{Addressed, Recipient, Universal};
///
/// let channel = MidiChannel::new(9).unwrap();
/// let kick = NoteNumber::new(36).unwrap();
/// let pan = Control { controller: ControllerNumber::PAN, value: U7::new(0x40).unwrap() };
/// let message = Message::new(channel, kick).with_control(pan).unwrap();
/// let addressed = Addressed {
///     device_id: Recipient::AllCall,
///     message: Universal::RealTime(RealTime::KeyBasedInstrumentControl(message)),
/// };
/// let bytes: Vec<u8> = addressed.payload().as_slice().iter().map(|b| b.get()).collect();
/// // Real Time, all devices, `0A 01`, channel, key, controller, value.
/// assert_eq!(bytes, [0x7F, 0x7F, 0x0A, 0x01, 0x09, 36, 0x0A, 0x40]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Message {
    /// `0n`: the channel.
    pub channel: MidiChannel,
    /// `kk`: the key.
    pub key: NoteNumber,
    controls: InlineList<Control, MAX_CONTROLS>,
}

impl Message {
    /// Creates a message for `key` of `channel` with no controller yet. The
    /// [type's example](Self) adds one.
    #[must_use]
    pub fn new(channel: MidiChannel, key: NoteNumber) -> Self {
        Self {
            channel,
            key,
            controls: InlineList::with_filler(Control {
                controller: ControllerNumber::NOTE_VOLUME,
                value: U7::MIN,
            }),
        }
    }

    /// Returns this message with `control` added, or `None` if it already has
    /// [`MAX_CONTROLS`]. A controller given twice is not refused.
    /// The [type's example](Self) shows it.
    #[must_use]
    pub fn with_control(mut self, control: Control) -> Option<Self> {
        self.controls
            .push_within_capacity(control)
            .ok()
            .map(|()| self)
    }

    /// Returns the pairs, in order.
    #[must_use]
    pub fn controls(&self) -> &[Control] {
        self.controls.as_slice()
    }
}

/// `nn vv`.
fn control(input: &mut &[u8]) -> ReadResult<Control> {
    Ok(Control {
        controller: field(input, ControllerNumber::new)?,
        value: u7(input)?,
    })
}

/// After `0A`: `01 0n kk [nn vv] ...`.
pub(crate) fn parse(input: &mut &[u8]) -> ReadResult<Option<Parsed<Message>>> {
    if u7(input)?.get() != 0x01 {
        return Ok(None);
    }
    let channel = field(input, MidiChannel::new)?;
    let key = NoteNumber::from(u7(input)?);
    let mut message = Message::new(channel, key);
    while !input.is_empty() {
        message = message
            .with_control(control(input)?)
            .ok_or(MalformedError::Field)?;
    }
    Ok(Some(Parsed::unchecked(message)))
}

impl universal::Payload {
    /// `0A 01 0n kk [nn vv] ...`.
    pub(crate) fn put_key_based(&mut self, message: &Message) {
        self.put_all([0x0A, 0x01]);
        self.put_u7(U7::masked(message.channel.get()));
        self.put_u7(U7::from(message.key));
        for control in message.controls() {
            self.put_u7(U7::masked(control.controller.get()));
            self.put_u7(control.value);
        }
    }
}
