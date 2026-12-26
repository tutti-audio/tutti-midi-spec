//! MTC Cueing: asking a machine to do something at a time, such as start recording at
//! 00:10:00:00 (the MIDI Time Code specification, MIDI Cueing; M1 Table VIIa).
//!
//! A *Set-Up* message ([`SetUp`], Universal Non-Real Time `04`) gives the event and its time ahead.
//! A Real Time message ([`Message`], `05`) has no time: it acts on arrival.
//!
//! [`read()`](fn@crate::read) returns them as
//! [`MidiTimeCode`](crate::universal::NonRealTime::MidiTimeCode) or
//! [`MidiCueing`](crate::universal::RealTime::MidiCueing), and
//! [`payload`](crate::Addressed::payload) writes them.
//!
//! # The message
//!
//! It names an event type (sub-ID#2, `00` to `0E`) and an event number (`sl sm`, 14 bits, low byte
//! first: the track for a punch, otherwise the event or cue). Some types add information. The Real
//! Time form has no Delete types and one Special, System Stop (`04 00`), every other code being
//! reserved: reserved types and codes are
//! [`Read::Unrecognized`](crate::universal::Read::Unrecognized).
//!
//! The time of a Set-Up is `hr mn sc fr ff` (`hr` is `0yyzzzzz`, the frame rate code over the
//! hours). `ff` is a fraction of a frame in hundredths, `00` to `99`. The Special set-ups `01 00`
//! to `04 00` ignore the event time field: a valid time there is kept, and anything else reads
//! as `00:00:00:00` at the rate its hours byte names.
//!
//! # Additional information
//!
//! It is "a nibblized MIDI data stream, LS nibble first": each byte is sent as two bytes of four
//! bits, lower half first. An event name is sent this way in ASCII. [`AdditionalInformation`] holds
//! at most [`MAX_ADDITIONAL_INFORMATION_NIBBLES`] of these halves. The specification sets no limit;
//! this crate does.

mod read;
mod write;

use crate::machine_control;
use tutti_midi_derive::WireEnum;

use tutti_midi1::U14;
use tutti_midi1::data_types::U4;

use crate::inline_list::InlineList;
use crate::mtc::TimeCode;

pub(crate) use read::{parse_cueing, parse_set_up};

/// The most half-bytes (*nibbles*) of additional information kept: 128, which is 64 bytes. A
/// message with more is [`Read::Malformed`](crate::universal::Read::Malformed). The MTC text
/// sets no maximum.
pub const MAX_ADDITIONAL_INFORMATION_NIBBLES: usize = 128;

/// Extra data of a cue, such as an event's name, as half-bytes with the lower half first.
///
/// # Examples
///
/// The bytes of a Note On, `91 46 7F`, become six halves:
///
/// ```
/// use tutti_universal_sysex::mtc::cueing::AdditionalInformation;
///
/// let info = AdditionalInformation::from_data(&[0x91, 0x46, 0x7F]).unwrap();
/// let halves: Vec<u8> = info.nibbles().iter().map(|half| half.get()).collect();
/// assert_eq!(halves, [1, 9, 6, 4, 0xF, 7]);
/// assert!(info.data().eq([0x91, 0x46, 0x7F]));
/// assert_eq!(AdditionalInformation::from_nibbles(info.nibbles()), Some(info));
/// ```
///
/// Specification: RP-004, section "MIDI Cueing Set-Up Messages", `<add. info.>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AdditionalInformation(InlineList<U4, MAX_ADDITIONAL_INFORMATION_NIBBLES>);

impl AdditionalInformation {
    /// Returns no information.
    #[must_use]
    pub fn empty() -> Self {
        Self(InlineList::with_filler(U4::MIN))
    }

    /// Returns the information made of these nibbles, or `None` for more than
    /// [`MAX_ADDITIONAL_INFORMATION_NIBBLES`].
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn from_nibbles(nibbles: &[U4]) -> Option<Self> {
        InlineList::from_slice_with(U4::MIN, nibbles).map(Self)
    }

    /// Returns the information that carries `data`, or `None` for more than
    /// [`MAX_ADDITIONAL_INFORMATION_NIBBLES`] / 2 bytes. See [the type's example](Self#examples).
    #[must_use]
    pub fn from_data(data: &[u8]) -> Option<Self> {
        let mut list = InlineList::with_filler(U4::MIN);
        for byte in data {
            for nibble in U4::split_byte(*byte) {
                list.push_within_capacity(nibble).ok()?;
            }
        }
        Some(Self(list))
    }

    /// Returns the nibbles.
    #[must_use]
    pub fn nibbles(&self) -> &[U4] {
        self.0.as_slice()
    }

    /// Returns the bytes the nibbles make, lower half first. A last odd nibble makes no byte.
    pub fn data(&self) -> impl Iterator<Item = u8> + '_ {
        self.nibbles()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[low, high]| U4::join_byte(*low, *high))
    }

    /// Adds a nibble, or gives it back when the list is full.
    pub(crate) fn push(&mut self, nibble: U4) -> Result<(), U4> {
        self.0.push_within_capacity(nibble)
    }
}

/// The Set-Up types of the Special event, which affect a whole unit (`00 sl`, event number
/// `sl 00`).
///
/// Specification: RP-004, section "Description Of MTC Cueing Set-Up Types", type `00` Special.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum Special {
    /// `00 00`: Time Code Offset: how far this unit is from the master time code.
    #[wire(0x00)]
    TimeCodeOffset,
    /// `01 00`: carry out the listed events at their times.
    #[wire(0x01)]
    EnableEventList,
    /// `02 00`: stop carrying them out, without erasing them.
    #[wire(0x02)]
    DisableEventList,
    /// `03 00`: erase the whole event list.
    #[wire(0x03)]
    ClearEventList,
    /// `04 00`: System Stop, the point where a unit is free to switch itself off.
    #[wire(0x04)]
    SystemStop,
    /// `05 00`: send back the event list from this time on.
    #[wire(0x05)]
    EventListRequest,
}

/// When a cue happens: `hr mn sc fr ff`.
///
/// Specification: RP-004, section "MIDI Cueing Set-Up Messages".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SetUpTime {
    /// The position and frame rate.
    pub time_code: TimeCode,
    /// The fraction of a frame (`ff`), in hundredths.
    pub fractional_frames: machine_control::Subframes,
}

/// What a cue does, with the number it applies to (14 bits).
///
/// Specification: RP-004, section "Description Of MTC Cueing Set-Up Types".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    /// `01` Punch In: start recording on this track.
    PunchIn(U14),
    /// `02` Punch Out: stop recording.
    PunchOut(U14),
    /// `05` Event Start: start playing an event, such as a sound effect.
    EventStart(U14),
    /// `06` Event Stop: stop it.
    EventStop(U14),
    /// `07` Event Start with extra data.
    EventStartWithAdditionalInformation(U14, AdditionalInformation),
    /// `08` Event Stop with extra data.
    EventStopWithAdditionalInformation(U14, AdditionalInformation),
    /// `0B` Cue Point: a single moment to mark, a "hit" point.
    CuePoint(U14),
    /// `0C` Cue Point with extra data.
    CuePointWithAdditionalInformation(U14, AdditionalInformation),
    /// `0E` Event Name: a name, as ASCII in the extra data, for the event number.
    EventName(U14, AdditionalInformation),
}

/// What a Set-Up message asks (sub-ID#2 `00` to `0E`).
///
/// Specification: RP-004, `<sub-ID 2>` "Set-Up Type" in section "MIDI Cueing Set-Up Messages".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SetUpType {
    /// `00` Special: a unit-wide action, the [`Special`] code.
    Special(Special),
    /// Add an event.
    Event(Event),
    /// `03`: delete the punch in at this time and track.
    DeletePunchIn(U14),
    /// `04`: delete a punch out.
    DeletePunchOut(U14),
    /// `09`: delete the matching event start, with or without extra data.
    DeleteEventStart(U14),
    /// `0A`: delete an event stop.
    DeleteEventStop(U14),
    /// `0D`: delete a cue point.
    DeleteCuePoint(U14),
}

/// A cue set up ahead of time (`04`): what to do, and when.
///
/// # Examples
///
/// Start recording track 3 at 00:01:00:00:
///
/// ```
/// use tutti_midi1::U14;
/// use tutti_universal_sysex::machine_control::Subframes;
/// use tutti_universal_sysex::mtc::cueing::{Event, SetUp, SetUpTime, SetUpType};
/// use tutti_universal_sysex::mtc::{Labels, Rate, TimeCode};
/// use tutti_universal_sysex::universal::NonRealTime;
/// use tutti_universal_sysex::{Addressed, Read, Recipient, Universal, read};
///
/// let at = Labels { hours: 0, minutes: 1, seconds: 0, frames: 0 };
/// let time_code = TimeCode::new(Rate::Fps25, at).unwrap();
/// let cue = SetUp {
///     time: SetUpTime { time_code, fractional_frames: Subframes::new(0).unwrap() },
///     action: SetUpType::Event(Event::PunchIn(U14::new(3).unwrap())),
/// };
/// let message = Addressed {
///     device_id: Recipient::AllCall,
///     message: Universal::NonRealTime(NonRealTime::MidiTimeCode(cue)),
/// };
/// let mut wire = vec![0xF0];
/// wire.extend(message.payload().as_slice().iter().map(|byte| byte.get()));
/// wire.push(0xF7);
/// let sysex = tutti_ump::sysex7::Message::try_from(&wire[..]).unwrap();
/// assert_eq!(read(sysex), Read::Universal(message));
/// ```
///
/// Specification: RP-004, section "MIDI Cueing Set-Up Messages" (Non-Real Time `04`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SetUp {
    /// When the event happens.
    pub time: SetUpTime,
    /// What to do then.
    pub action: SetUpType,
}

/// A cue to act on at once (`05`).
///
/// Specification: RP-004, section "Real Time MIDI Cueing Set-Up Messages" (Real Time `05`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// System Stop (`00` Special, `04 00`).
    SystemStop,
    /// An event, now.
    Event(Event),
}

impl Default for AdditionalInformation {
    fn default() -> Self {
        Self::empty()
    }
}
