//! The Process Inquiry messages, which ask a device for the MIDI state it is holding
//! (M2-101 §9, Tables 40 to 46): the capabilities inquiry and its reply, and the three
//! messages of a MIDI Message Report.
//!
//! The three bitmaps that choose which messages to report are flag sets
//! ([`SystemMessages`], [`ChannelControllers`], [`NoteData`]). They hold no reserved bit:
//! `from_bits` refuses one, and a message read from the wire drops any bit a later revision
//! may define. [`DataControl`] is how much to report. System Messages may be requested of
//! the Function Block alone (M2-101 §9.5), so the Device ID and the bitmaps are one value,
//! [`ReportScope`], and a System Messages bitmap on a Channel or a Group cannot be built.
//! A message that breaks the rule is decoded as an [`Unread`](super::Unread), so it can be
//! answered with a NAK.

use bitflags::bitflags;
use tutti_midi_derive::WireEnum;
use tutti_midi1::{MidiChannel, U7};

use crate::header::DeviceId;

/// The sub-ID#2 byte of the Inquiry: Process Inquiry Capabilities message, `0x40` (M2-101 §9.2). It names the message type inside a MIDI-CI payload.
pub const SUB_ID2_PROCESS_CAPABILITIES_INQUIRY: U7 = U7::new(0x40).unwrap();
/// The sub-ID#2 byte of the Reply to Process Inquiry Capabilities message, `0x41` (M2-101 §9.3). It names the message type inside a MIDI-CI payload.
pub const SUB_ID2_PROCESS_CAPABILITIES_REPLY: U7 = U7::new(0x41).unwrap();
/// The sub-ID#2 byte of the Inquiry: MIDI Message Report message, `0x42` (M2-101 §9.5). It names the message type inside a MIDI-CI payload.
pub const SUB_ID2_MESSAGE_REPORT_INQUIRY: U7 = U7::new(0x42).unwrap();
/// The sub-ID#2 byte of the Reply to MIDI Message Report message, `0x43` (M2-101 §9.6). It names the message type inside a MIDI-CI payload.
pub const SUB_ID2_MESSAGE_REPORT_REPLY: U7 = U7::new(0x43).unwrap();
/// The sub-ID#2 byte of the End of MIDI Message Report message, `0x44` (M2-101 §9.8). It names the message type inside a MIDI-CI payload.
pub const SUB_ID2_MESSAGE_REPORT_END: U7 = U7::new(0x44).unwrap();

bitflags! {
    /// The Process Inquiry features a Responder supports (Table 42, the Supported
    /// Features bitmap of the reply to the capabilities inquiry).
    ///
    /// Bits D1 to D6 are reserved.
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
    pub struct ProcessFeatures: u8 {
        /// MIDI Message Report (§9.4 to §9.8).
        const MIDI_MESSAGE_REPORT = 1 << 0;
    }
}

bitflags! {
    /// The System Messages of a MIDI Message Report (Tables 43 and 45, the first
    /// bitmap).
    ///
    /// Bits D3 to D7 are reserved, and so is the byte after the bitmap, which
    /// is always 0.
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
    pub struct SystemMessages: u8 {
        /// MTC Quarter Frame.
        const MTC_QUARTER_FRAME = 1 << 0;
        /// Song Position.
        const SONG_POSITION = 1 << 1;
        /// Song Select.
        const SONG_SELECT = 1 << 2;
    }
}

bitflags! {
    /// The Channel Controller Messages of a MIDI Message Report (the second
    /// bitmap).
    ///
    /// Bits D6 and D7 are reserved.
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
    pub struct ChannelControllers: u8 {
        /// Pitch Bend.
        const PITCH_BEND = 1 << 0;
        /// Control Change.
        const CONTROL_CHANGE = 1 << 1;
        /// Registered Controller (RPN).
        const REGISTERED_CONTROLLER = 1 << 2;
        /// Assignable Controller (NRPN).
        const ASSIGNABLE_CONTROLLER = 1 << 3;
        /// Program Change.
        const PROGRAM_CHANGE = 1 << 4;
        /// Channel Pressure.
        const CHANNEL_PRESSURE = 1 << 5;
    }
}

bitflags! {
    /// The Note Data Messages of a MIDI Message Report (the third bitmap).
    ///
    /// Bits D5 to D7 are reserved. Asking for the notes that are playing is for
    /// compliance testing only (§9.5).
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
    pub struct NoteData: u8 {
        /// Notes: Note On and Note Off.
        const NOTES = 1 << 0;
        /// Poly Pressure.
        const POLY_PRESSURE = 1 << 1;
        /// Per-Note Pitch Bend.
        const PER_NOTE_PITCH_BEND = 1 << 2;
        /// Registered Per-Note Controller.
        const REGISTERED_PER_NOTE_CONTROLLER = 1 << 3;
        /// Assignable Per-Note Controller.
        const ASSIGNABLE_PER_NOTE_CONTROLLER = 1 << 4;
    }
}

/// How much a Responder reports: the Message Data Control of an Inquiry: MIDI Message Report
/// (M2-101 §9.5.1, Table 44).
///
/// `0x02` to `0x7E` are reserved and a message carrying one is not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, WireEnum)]
pub enum DataControl {
    /// `0x00`: report no data. Only the Reply and the End are sent, which shows which
    /// messages the Responder can report.
    #[wire(0x00)]
    Capabilities,
    /// `0x01`: only the controllers with non-default values, the notes that are
    /// active and the per-note controllers with non-default values.
    #[wire(0x01)]
    NonDefault,
    /// `0x7F`: everything requested and supported.
    #[wire(0x7F)]
    Full,
}

/// The address a MIDI Message Report is about, and which kinds of message it covers: the
/// Device ID and the three bitmaps of an Inquiry: MIDI Message Report or of its Reply
/// (M2-101 §9.5, §9.6).
///
/// System Messages are requested of the Function Block alone: only that variant
/// has the bitmap. Asked of the Function Block, the channelized bitmaps cover
/// every Group and Channel of it; asked of a Group, every Channel of the Group;
/// asked of a Channel, that Channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReportScope {
    /// The Function Block (`0x7F`).
    FunctionBlock {
        /// The System Messages.
        system: SystemMessages,
        /// The Channel Controller Messages of every Channel.
        controllers: ChannelControllers,
        /// The Note Data Messages of every Channel.
        notes: NoteData,
    },
    /// The Group (`0x7E`).
    Group {
        /// The Channel Controller Messages of every Channel of the Group.
        controllers: ChannelControllers,
        /// The Note Data Messages of every Channel of the Group.
        notes: NoteData,
    },
    /// One Channel (`0x00` to `0x0F`).
    Channel {
        /// The Channel.
        channel: MidiChannel,
        /// Its Channel Controller Messages.
        controllers: ChannelControllers,
        /// Its Note Data Messages.
        notes: NoteData,
    },
}

impl ReportScope {
    /// Creates a scope at `address` that covers no kind of message. A Responder with nothing
    /// to report declares it.
    #[must_use]
    pub const fn none(address: DeviceId) -> Self {
        let (controllers, notes) = (ChannelControllers::empty(), NoteData::empty());
        match address {
            DeviceId::FunctionBlock => Self::FunctionBlock {
                system: SystemMessages::empty(),
                controllers,
                notes,
            },
            DeviceId::Group => Self::Group { controllers, notes },
            DeviceId::Channel(channel) => Self::Channel {
                channel,
                controllers,
                notes,
            },
        }
    }

    /// Creates the scope that a message's Device ID and three bitmap bytes describe.
    ///
    /// Returns `None` if System Messages are set at a Device ID other than the Function
    /// Block's. A bit this revision reserves is dropped (M2-101 §5.3).
    #[must_use]
    pub const fn from_wire(
        address: DeviceId,
        system: u8,
        controllers: u8,
        notes: u8,
    ) -> Option<Self> {
        let system = SystemMessages::from_bits_truncate(system);
        let controllers = ChannelControllers::from_bits_truncate(controllers);
        let notes = NoteData::from_bits_truncate(notes);
        match address {
            DeviceId::FunctionBlock => Some(Self::FunctionBlock {
                system,
                controllers,
                notes,
            }),
            _ if !system.is_empty() => None,
            DeviceId::Group => Some(Self::Group { controllers, notes }),
            DeviceId::Channel(channel) => Some(Self::Channel {
                channel,
                controllers,
                notes,
            }),
        }
    }

    /// The Device ID of the scope: the Function Block, the Group or one Channel.
    #[must_use]
    pub const fn address(&self) -> DeviceId {
        match self {
            Self::FunctionBlock { .. } => DeviceId::FunctionBlock,
            Self::Group { .. } => DeviceId::Group,
            Self::Channel { channel, .. } => DeviceId::Channel(*channel),
        }
    }

    /// The System Messages; empty away from the Function Block.
    #[must_use]
    pub const fn system(&self) -> SystemMessages {
        match self {
            Self::FunctionBlock { system, .. } => *system,
            _ => SystemMessages::empty(),
        }
    }

    /// The Channel Controller Messages.
    #[must_use]
    pub const fn controllers(&self) -> ChannelControllers {
        match self {
            Self::FunctionBlock { controllers, .. }
            | Self::Group { controllers, .. }
            | Self::Channel { controllers, .. } => *controllers,
        }
    }

    /// The Note Data Messages.
    #[must_use]
    pub const fn notes(&self) -> NoteData {
        match self {
            Self::FunctionBlock { notes, .. }
            | Self::Group { notes, .. }
            | Self::Channel { notes, .. } => *notes,
        }
    }

    /// Returns `true` if no kind of message is covered.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.system().is_empty() && self.controllers().is_empty() && self.notes().is_empty()
    }

    /// Returns this scope reduced to the kinds of message that `requested` also asks for.
    /// A Reply to a MIDI Message Report may not report kinds the Inquiry did not ask for
    /// (M2-101 §9.6).
    #[must_use]
    pub fn within(&self, requested: &Self) -> Self {
        let (system, controllers, notes) = (
            self.system() & requested.system(),
            self.controllers() & requested.controllers(),
            self.notes() & requested.notes(),
        );
        match *self {
            Self::FunctionBlock { .. } => Self::FunctionBlock {
                system,
                controllers,
                notes,
            },
            Self::Group { .. } => Self::Group { controllers, notes },
            Self::Channel { channel, .. } => Self::Channel {
                channel,
                controllers,
                notes,
            },
        }
    }

    /// The three bitmap bytes and the reserved byte as they go on the wire
    /// (Tables 43 and 45): system, reserved `0x00`, controllers, notes.
    pub(crate) fn bitmap_bytes(&self) -> [u8; 4] {
        [
            self.system().bits(),
            0x00,
            self.controllers().bits(),
            self.notes().bits(),
        ]
    }
}

#[cfg(test)]
mod tests;
