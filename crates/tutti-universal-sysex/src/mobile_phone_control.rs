//! Mobile Phone Control: messages that switch a phone's vibrator, lights, display and keypad in
//! time with its music.
//!
//! A ringtone file can buzz the vibrator on the beat or change the colour of an LED. The message
//! is MIDI System Exclusive (SysEx, MIDI's container for longer data), from RP-046 section 2,
//! "Technical Definitions". Each [`Message`] is one [`Command`] to one device or to every
//! device of a class.
//!
//! On the wire it is `F0 7F <phone ID> 0C 00 <deviceClassID> <deviceIndex> <cmdID> <dataBytes>
//! F7` (section 2.1), a Universal Real Time message with sub-ID#1 `0C`, sub-ID#2 `00`.
//! [`read()`](fn@crate::read) gives it as
//! [`MobilePhoneControl`](crate::universal::RealTime::MobilePhoneControl).
//!
//! The class is a standard [`DeviceClass`] (section 2.2) or a manufacturer's own. For the
//! latter, code `1` is followed by the manufacturer's SysEx ID and its class byte, in that
//! order, before the index. The index is `0` to `126`, or `127` for every instance (section
//! 2.3).
//!
//! Class codes `0` and `6` to `126`, and command codes that section 2.4 does not define, are
//! reserved. They are kept as read, not refused.

use crate::universal;
use tutti_midi_derive::WireEnum;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::{MidiChannel, U7};
use tutti_units::Unit;

use crate::grammar::Parsed;
use crate::inline_list::InlineList;
use crate::read::{ReadResult, field, manufacturer, u7};
use crate::universal::MalformedError;
use crate::universal::write::items_fitting;

/// The bytes before a command's data in the longest header: `0C 00`, a manufacturer class
/// (`01`, a three-byte manufacturer, the class), the index, and a manufacturer command (`01` and
/// a three-byte manufacturer).
const PHONE_HEADER: usize = 12;

/// The most [`FollowRange`]s one Follow MIDI Channels command can carry here.
///
/// The specification sets no limit. This is how many fit in
/// [`MAX_PAYLOAD`](crate::universal::MAX_PAYLOAD) after the longest header.
pub const MAX_FOLLOW_RANGES: usize = items_fitting(PHONE_HEADER, 3);

/// The most data bytes kept for a manufacturer's or reserved command.
///
/// The specification sets no limit. This is how many fit in
/// [`MAX_PAYLOAD`](crate::universal::MAX_PAYLOAD) after the longest header.
pub const MAX_DATA_BYTES: usize = items_fitting(PHONE_HEADER, 1);

/// A standard kind of output on a phone (RP-046 section 2.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum DeviceClass {
    /// `2`: Vibrator; index `0` is the one that rings the telephone.
    #[wire(0x02)]
    Vibrator,
    /// `3`: LED; index `0` is the primary LED, `100` to `111` the keypad's keys `1` to `9`, `*`,
    /// `0` and `#` where each has its own LED.
    #[wire(0x03)]
    Led,
    /// `4`: Display; index `0` is the primary display.
    #[wire(0x04)]
    Display,
    /// `5`: Keypad; index `0` is the primary keypad.
    #[wire(0x05)]
    Keypad,
    /// `127`: every device class present.
    #[wire(0x7F)]
    All,
}

/// A device class the specification reserves: `0`, or `6` to `126` (section 2.2).
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::mobile_phone_control::ReservedClass;
///
/// assert_eq!(ReservedClass::new(0x20).map(ReservedClass::get), Some(0x20));
/// assert_eq!(ReservedClass::new(1), None); // `1` begins a manufacturer's class.
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(
    what = "a reserved Mobile Phone Control device class (0, or 06 to 7E)",
    valid = |raw| raw == 0 || matches!(raw, 0x06..=0x7E)
))]
pub struct ReservedClass(u8);

/// Which kind of device a command is for: a standard class or a manufacturer's.
///
/// Specification: RP-046 section 2.2, "DeviceClassID Definitions" (`<deviceClassID>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DeviceClassId {
    /// A standard class.
    Standard(DeviceClass),
    /// A class code the specification reserves, kept as read.
    Reserved(ReservedClass),
    /// Code `1`: a manufacturer's class, by the manufacturer's SysEx id and its own class byte.
    Manufacturer {
        /// The manufacturer.
        manufacturer: ManufacturerId,
        /// The manufacturer's class byte.
        class: U7,
    },
}

/// The index that means every instance of the class (section 2.3).
pub const ALL_INSTANCES: U7 = U7::MAX;

/// A range of notes on one channel that switches a device on and off (section 2.4, "Follow MIDI
/// Channels").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FollowRange {
    /// The channel (`0` to `15`).
    pub channel: MidiChannel,
    /// The lowest note followed.
    pub low_note: NoteNumber,
    /// The highest note followed, inclusive.
    pub high_note: NoteNumber,
}

/// A colour of red, green and blue, each 0 to 127 (black `00 00 00`, white `7F 7F 7F`).
///
/// Specification: RP-046 section 2.4, "Set Color RGB".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgb {
    /// Red.
    pub red: U7,
    /// Green.
    pub green: U7,
    /// Blue.
    pub blue: U7,
}

/// The note ranges of a Follow MIDI Channels command, at most [`MAX_FOLLOW_RANGES`].
///
/// Specification: RP-046 section 2.4, "Follow MIDI Channels".
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::mobile_phone_control::{FollowRange, FollowRanges, MAX_FOLLOW_RANGES};
/// use tutti_midi1::MidiChannel;
/// use tutti_midi1::channel_voice::NoteNumber;
///
/// // The drums of channel 10, notes 35 to 38.
/// let kick_and_snare = FollowRange {
///     channel: MidiChannel::new(9).unwrap(),
///     low_note: NoteNumber::new(35).unwrap(),
///     high_note: NoteNumber::new(38).unwrap(),
/// };
/// let ranges = FollowRanges::new(&[kick_and_snare]).unwrap();
/// assert_eq!(ranges.as_slice(), [kick_and_snare]);
/// assert!(FollowRanges::new(&[kick_and_snare; MAX_FOLLOW_RANGES + 1]).is_none());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FollowRanges(InlineList<FollowRange, MAX_FOLLOW_RANGES>);

impl FollowRanges {
    /// Creates the list from `ranges`, or returns `None` if there are more than
    /// [`MAX_FOLLOW_RANGES`]. An empty list stops the following.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn new(ranges: &[FollowRange]) -> Option<Self> {
        let filler = FollowRange {
            channel: MidiChannel::MIN,
            low_note: NoteNumber::MIN,
            high_note: NoteNumber::MIN,
        };
        InlineList::from_slice_with(filler, ranges).map(Self)
    }

    /// Returns the ranges, in order.
    #[must_use]
    pub fn as_slice(&self) -> &[FollowRange] {
        self.0.as_slice()
    }
}

/// The raw bytes of a manufacturer's or reserved command, at most [`MAX_DATA_BYTES`].
///
/// Specification: RP-046 section 2.4, `<dataBytes>`.
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::mobile_phone_control::{DataBytes, MAX_DATA_BYTES};
/// use tutti_midi1::U7;
///
/// let data = DataBytes::new(&[U7::new(5).unwrap()]).unwrap();
/// assert_eq!(data.as_slice().len(), 1);
/// assert!(DataBytes::new(&[U7::MIN; MAX_DATA_BYTES + 1]).is_none());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DataBytes(InlineList<U7, MAX_DATA_BYTES>);

impl DataBytes {
    /// Creates the list from `data`, or returns `None` if there are more than
    /// [`MAX_DATA_BYTES`].
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn new(data: &[U7]) -> Option<Self> {
        InlineList::from_slice_with(U7::MIN, data).map(Self)
    }

    /// The bytes.
    #[must_use]
    pub fn as_slice(&self) -> &[U7] {
        self.0.as_slice()
    }
}

/// A command code the specification reserves: `0`, or `8` to `127` (section 2.4).
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::mobile_phone_control::ReservedCommand;
///
/// assert_eq!(ReservedCommand::new(8).map(ReservedCommand::get), Some(8));
/// assert_eq!(ReservedCommand::new(3), None); // `3` is On.
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(
    what = "a reserved Mobile Phone Control command (0, or 08 to 7F)",
    valid = |raw| raw == 0 || matches!(raw, 0x08..=0x7F)
))]
pub struct ReservedCommand(u8);

/// What to do with the device (section 2.4).
///
/// `Reserved` is for codes the specification does not define.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    /// `2`: Reset. A vibrator or LED goes off and back to its default frequency or colour; a
    /// display or keypad goes back to its default.
    Reset,
    /// `3`: On (for a display or keypad, its background or border light).
    On,
    /// `4`: Off.
    Off,
    /// `5`: Follow MIDI Channels. A Note On in a range switches the device on and a Note Off
    /// off. An empty list cancels this.
    FollowMidiChannels(FollowRanges),
    /// `6`: Set Color RGB (an LED's colour, a display's or keypad's background or border).
    SetColorRgb(Rgb),
    /// `7`: Set Level, `00` off to `7F` full (an LED's brightness, a vibrator's level).
    SetLevel(U7),
    /// `1`: a manufacturer's command: its SysEx id and its own bytes.
    Manufacturer {
        /// The manufacturer.
        manufacturer: ManufacturerId,
        /// The command's bytes after the id.
        data: DataBytes,
    },
    /// A command code the specification reserves (`0` and `8` to `127`), kept with its bytes.
    Reserved {
        /// The code.
        code: ReservedCommand,
        /// The bytes after it.
        data: DataBytes,
    },
}

/// A Mobile Phone Control message: one command to one device, or to all of a class.
///
/// Specification: RP-046 section 2.1, "Message Format".
///
/// # Examples
///
/// Switching the ring vibrator on:
///
/// ```
/// use tutti_universal_sysex::mobile_phone_control::{Command, DeviceClass, DeviceClassId, Message};
/// use tutti_midi1::U7;
/// use tutti_universal_sysex::universal::RealTime;
/// use tutti_universal_sysex::{Addressed, Recipient, Universal};
///
/// let message = Message {
///     class: DeviceClassId::Standard(DeviceClass::Vibrator),
///     index: U7::MIN, // the telephone ring vibrator
///     command: Command::On,
/// };
/// let addressed = Addressed {
///     device_id: Recipient::AllCall,
///     message: Universal::RealTime(RealTime::MobilePhoneControl(message)),
/// };
/// let bytes: Vec<u8> = addressed.payload().as_slice().iter().map(|b| b.get()).collect();
/// // Real Time, all phones, `0C 00`, vibrator, index 0, On.
/// assert_eq!(bytes, [0x7F, 0x7F, 0x0C, 0x00, 0x02, 0x00, 0x03]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Message {
    /// `deviceClassID`: the kind of device.
    pub class: DeviceClassId,
    /// `deviceIndex`: the instance, [`ALL_INSTANCES`] for all of them.
    pub index: U7,
    /// `cmdID` and its data.
    pub command: Command,
}

/// The rest of the message as a command's own bytes.
fn data_bytes(input: &mut &[u8]) -> ReadResult<DataBytes> {
    let mut list = InlineList::with_filler(U7::MIN);
    while !input.is_empty() {
        list.push_within_capacity(u7(input)?)
            .map_err(|_| MalformedError::Field)?;
    }
    Ok(DataBytes(list))
}

/// `channel low_note high_note`.
fn follow_range(input: &mut &[u8]) -> ReadResult<FollowRange> {
    Ok(FollowRange {
        channel: field(input, MidiChannel::new)?,
        low_note: NoteNumber::from(u7(input)?),
        high_note: NoteNumber::from(u7(input)?),
    })
}

/// The rest of the message as the ranges of Follow MIDI Channels.
fn follow_ranges(input: &mut &[u8]) -> ReadResult<FollowRanges> {
    let mut ranges = InlineList::with_filler(FollowRange {
        channel: MidiChannel::MIN,
        low_note: NoteNumber::MIN,
        high_note: NoteNumber::MIN,
    });
    while !input.is_empty() {
        ranges
            .push_within_capacity(follow_range(input)?)
            .map_err(|_| MalformedError::Field)?;
    }
    Ok(FollowRanges(ranges))
}

fn rgb(input: &mut &[u8]) -> ReadResult<Rgb> {
    Ok(Rgb {
        red: u7(input)?,
        green: u7(input)?,
        blue: u7(input)?,
    })
}

fn command(input: &mut &[u8]) -> ReadResult<Command> {
    let code = u7(input)?;
    Ok(match code.get() {
        2 => Command::Reset,
        3 => Command::On,
        4 => Command::Off,
        5 => Command::FollowMidiChannels(follow_ranges(input)?),
        6 => Command::SetColorRgb(rgb(input)?),
        7 => Command::SetLevel(u7(input)?),
        1 => Command::Manufacturer {
            manufacturer: manufacturer(input)?,
            data: data_bytes(input)?,
        },
        // Every other code is one `ReservedCommand` takes.
        other => Command::Reserved {
            code: ReservedCommand::new(other).ok_or(MalformedError::Field)?,
            data: data_bytes(input)?,
        },
    })
}

/// `01` and a manufacturer's id and class, or a class the specification numbers.
fn device_class(input: &mut &[u8]) -> ReadResult<DeviceClassId> {
    let class = u7(input)?.get();
    if class == 1 {
        return Ok(DeviceClassId::Manufacturer {
            manufacturer: manufacturer(input)?,
            class: u7(input)?,
        });
    }
    // A code with no class of its own is one `ReservedClass` takes.
    DeviceClass::try_from(class)
        .ok()
        .map(DeviceClassId::Standard)
        .or_else(|| ReservedClass::new(class).map(DeviceClassId::Reserved))
        .ok_or(MalformedError::Field)
}

/// After `0C`: `00 <deviceClassID> <deviceIndex> <cmdID> <dataBytes>`.
pub(crate) fn parse(input: &mut &[u8]) -> ReadResult<Option<Parsed<Message>>> {
    if u7(input)?.get() != 0x00 {
        return Ok(None);
    }
    Ok(Some(Parsed::unchecked(Message {
        class: device_class(input)?,
        index: u7(input)?,
        command: command(input)?,
    })))
}

impl universal::Payload {
    /// `0C 00 <deviceClassID> <deviceIndex> <cmdID> <dataBytes>`.
    pub(crate) fn put_mobile_phone(&mut self, message: &Message) {
        self.put_all([0x0C, 0x00]);
        match message.class {
            DeviceClassId::Standard(class) => self.put_u7(U7::masked(u8::from(class))),
            DeviceClassId::Reserved(class) => self.put_u7(U7::masked(class.get())),
            DeviceClassId::Manufacturer {
                manufacturer,
                class,
            } => {
                self.put_all([0x01]);
                self.put_u7s(manufacturer.wire_bytes().iter().copied());
                self.put_u7(class);
            }
        }
        self.put_u7(message.index);
        match &message.command {
            Command::Reset => self.put_all([0x02]),
            Command::On => self.put_all([0x03]),
            Command::Off => self.put_all([0x04]),
            Command::FollowMidiChannels(ranges) => {
                self.put_all([0x05]);
                for range in ranges.as_slice() {
                    self.put_u7s([
                        U7::masked(range.channel.get()),
                        U7::from(range.low_note),
                        U7::from(range.high_note),
                    ]);
                }
            }
            Command::SetColorRgb(rgb) => {
                self.put_all([0x06]);
                self.put_u7s([rgb.red, rgb.green, rgb.blue]);
            }
            Command::SetLevel(level) => {
                self.put_all([0x07]);
                self.put_u7(*level);
            }
            Command::Manufacturer { manufacturer, data } => {
                self.put_all([0x01]);
                self.put_u7s(manufacturer.wire_bytes().iter().copied());
                self.put_u7s(data.as_slice().iter().copied());
            }
            Command::Reserved { code, data } => {
                self.put_u7(U7::masked(code.get()));
                self.put_u7s(data.as_slice().iter().copied());
            }
        }
    }
}
