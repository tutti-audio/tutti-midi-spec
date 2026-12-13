//! The Mobile Phone Control message (RP-046 section 2, "Technical Definitions"): Universal Real Time System Exclusive sub-ID#1
//! `0C`, sub-ID#2 `00`, one command to one non-musical output of a phone-oriented player: a
//! vibrator, an LED, a display or a keypad.
//!
//! `F0 7F <phone ID> 0C 00 <deviceClassID> <deviceIndex> <cmdID> <dataBytes> F7` (section 2.1).
//! The device class is one of [`DeviceClass`] (section 2.2: the codes `0`, `6` to `126` are
//! reserved and kept as a [`MaybeReserved`]'s reserved value) or a manufacturer's class: code `1`, then
//! the manufacturer's SysEx id and its own class byte, which this crate reads in that order
//! before the device index. The index is `0` to `126` or `127` for every instance of the class
//! (section 2.3). The command is one of [`Command`] (section 2.4); a reserved command code
//! keeps its data bytes as read. [`read()`](fn@crate::read) turns it into
//! [`MobilePhoneControl`](crate::universal::RealTime::MobilePhoneControl) of a [`Message`].

use crate::universal;
use tutti_midi_derive::WireEnum;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::reserved::MaybeReserved;

use crate::cursor::{Cursor, run};
use crate::grammar::{Parsed, family};
use crate::inline_list::InlineList;
use crate::read::Res;
use crate::universal::write::items_fitting;
use winnow::Parser;

/// The bytes before a command's data in the longest header: `0C 00`, a manufacturer class
/// (`01`, a three-byte manufacturer, the class), the index, and a manufacturer command (`01` and
/// a three-byte manufacturer).
const PHONE_HEADER: usize = 12;

/// The most `Channel, LowNote, HighNote` triples this crate holds in a Follow MIDI Channels
/// command. The specification sets no limit, so this is the number of triples that fit in
/// [`MAX_PAYLOAD`](crate::universal::MAX_PAYLOAD) after the longest header.
pub const MAX_FOLLOW_RANGES: usize = items_fitting(PHONE_HEADER, 3);

/// The most data bytes this crate keeps of a manufacturer-specific or reserved command. The
/// specification sets no limit, so this is the number of bytes that fit in
/// [`MAX_PAYLOAD`](crate::universal::MAX_PAYLOAD) after the longest header.
pub const MAX_DATA_BYTES: usize = items_fitting(PHONE_HEADER, 1);

/// A standard device class (RP-046 section 2.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum DeviceClass {
    /// `2`: Vibrator; index `0` is the telephone ring vibrator.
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

/// The destination class of a command: a standard class or a manufacturer's.
///
/// Specification: RP-046 section 2.2, "DeviceClassID Definitions" (`<deviceClassID>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DeviceClassId {
    /// A standard class, or a reserved code kept as read.
    Standard(MaybeReserved<DeviceClass>),
    /// Code `1`: a manufacturer's class, by the manufacturer's SysEx id and its own class byte.
    Manufacturer {
        /// The manufacturer.
        manufacturer: ManufacturerId,
        /// The manufacturer's class byte.
        class: U7,
    },
}

/// The index meaning every instance of the class (section 2.3).
pub const ALL_INSTANCES: U7 = U7::MAX;

/// One `Channel, LowNote, HighNote` triple of Follow MIDI Channels (section 2.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FollowRange {
    /// The Channel (`0` to `15`).
    pub channel: MidiChannel,
    /// The lowest note followed.
    pub low_note: NoteNumber,
    /// The highest note followed, inclusive.
    pub high_note: NoteNumber,
}

/// An RGB colour, 7 bits a channel (black `00 00 00`, white `7F 7F 7F`).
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

/// The `Channel, LowNote, HighNote` triples of a Follow MIDI Channels command, at most
/// [`MAX_FOLLOW_RANGES`].
///
/// Specification: RP-046 section 2.4, "Follow MIDI Channels".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FollowRanges(InlineList<FollowRange, MAX_FOLLOW_RANGES>);

impl FollowRanges {
    /// The triples `ranges`; `None` past [`MAX_FOLLOW_RANGES`]. None cancels what was followed.
    #[must_use]
    pub fn new(ranges: &[FollowRange]) -> Option<Self> {
        let filler = FollowRange {
            channel: MidiChannel::MIN,
            low_note: NoteNumber::MIN,
            high_note: NoteNumber::MIN,
        };
        InlineList::from_slice_with(filler, ranges).map(Self)
    }

    /// The triples, in order.
    #[must_use]
    pub fn as_slice(&self) -> &[FollowRange] {
        self.0.as_slice()
    }
}

/// The bytes of a manufacturer-specific or reserved command, at most [`MAX_DATA_BYTES`].
///
/// Specification: RP-046 section 2.4, `<dataBytes>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DataBytes(InlineList<U7, MAX_DATA_BYTES>);

impl DataBytes {
    /// The bytes `data`; `None` past [`MAX_DATA_BYTES`].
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

/// A command of the Mobile Phone Control message (section 2.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    /// `2`: Reset, no data: a vibrator or LED goes off with its default frequency or colour, a
    /// display or keypad to its default.
    Reset,
    /// `3`: On, no data (a display's or keypad's background or border light).
    On,
    /// `4`: Off, no data.
    Off,
    /// `5`: Follow MIDI Channels: a Note On in a range acts as On and a Note Off as Off; the
    /// empty list cancels.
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
        code: U7,
        /// The bytes after it.
        data: DataBytes,
    },
}

/// A Mobile Phone Control message: one command to one device or all of a class.
///
/// Specification: RP-046 section 2.1, "Message Format".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Message {
    /// `deviceClassID`: the class addressed.
    pub class: DeviceClassId,
    /// `deviceIndex`: the instance, [`ALL_INSTANCES`] for all of them.
    pub index: U7,
    /// `cmdID` and its data.
    pub command: Command,
}

fn manufacturer(c: &mut Cursor<'_>) -> Option<ManufacturerId> {
    let first = c.u7()?;
    if first.get() == 0 {
        ManufacturerId::try_from([first, c.u7()?, c.u7()?]).ok()
    } else {
        ManufacturerId::one_byte(first)
    }
}

fn bytes(c: &mut Cursor<'_>) -> Option<DataBytes> {
    let mut list = InlineList::with_filler(U7::MIN);
    while !c.is_empty() {
        list.push_within_capacity(c.u7()?).ok()?;
    }
    Some(DataBytes(list))
}

fn command(c: &mut Cursor<'_>) -> Option<Command> {
    let code = c.u7()?;
    Some(match code.get() {
        2 => Command::Reset,
        3 => Command::On,
        4 => Command::Off,
        5 => {
            let mut ranges = InlineList::with_filler(FollowRange {
                channel: MidiChannel::MIN,
                low_note: NoteNumber::MIN,
                high_note: NoteNumber::MIN,
            });
            while !c.is_empty() {
                let range = FollowRange {
                    channel: MidiChannel::new(c.u7()?.get())?,
                    low_note: NoteNumber::new(c.u7()?.get())?,
                    high_note: NoteNumber::new(c.u7()?.get())?,
                };
                ranges.push_within_capacity(range).ok()?;
            }
            Command::FollowMidiChannels(FollowRanges(ranges))
        }
        6 => Command::SetColorRgb(Rgb {
            red: c.u7()?,
            green: c.u7()?,
            blue: c.u7()?,
        }),
        7 => Command::SetLevel(c.u7()?),
        1 => Command::Manufacturer {
            manufacturer: manufacturer(c)?,
            data: bytes(c)?,
        },
        _ => Command::Reserved {
            code,
            data: bytes(c)?,
        },
    })
}

/// `0C 00 <deviceClassID> <deviceIndex> <cmdID> <dataBytes>`.
pub(crate) fn parse(input: &mut &[u8]) -> Res<Parsed<Message>> {
    family(0x0C, |input, sub| {
        if sub != 0x00 {
            return Ok(None);
        }
        let message = run(input, |c| {
            let class = c.u7()?;
            let class = if class.get() == 1 {
                DeviceClassId::Manufacturer {
                    manufacturer: manufacturer(c)?,
                    class: c.u7()?,
                }
            } else {
                DeviceClassId::Standard(MaybeReserved::from_raw(class.get()))
            };
            let index = c.u7()?;
            Some(Message {
                class,
                index,
                command: command(c)?,
            })
        })?;
        Ok(Some(Parsed::unchecked(message)))
    })
    .parse_next(input)
}

impl universal::Payload {
    fn put_manufacturer(&mut self, manufacturer: ManufacturerId) {
        let [a, b, c] = manufacturer.sysex_bytes();
        if manufacturer.is_extended() {
            self.put_u7s([a, b, c]);
        } else {
            self.put_u7(a);
        }
    }

    /// `0C 00 <deviceClassID> <deviceIndex> <cmdID> <dataBytes>`.
    pub(crate) fn put_mobile_phone(&mut self, message: &Message) {
        self.put_all([0x0C, 0x00]);
        match message.class {
            DeviceClassId::Standard(class) => self.put_u7(U7::masked(class.to_raw())),
            DeviceClassId::Manufacturer {
                manufacturer,
                class,
            } => {
                self.put_all([0x01]);
                self.put_manufacturer(manufacturer);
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
                        U7::masked(range.low_note.get()),
                        U7::masked(range.high_note.get()),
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
                self.put_manufacturer(*manufacturer);
                self.put_u7s(data.as_slice().iter().copied());
            }
            Command::Reserved { code, data } => {
                self.put_u7(*code);
                self.put_u7s(data.as_slice().iter().copied());
            }
        }
    }
}
