//! What a MIDI Message Report can cover: features, kinds of message, amount and address (M2-101 §9,
//! Tables 40 to 46).

// The three bitmaps hold no reserved bit: `from_bits` refuses one, and a message read from the
// wire drops any bit a later revision may define. System Messages may be requested of the
// Function Block alone (M2-101 §9.5), so the Device ID and the bitmaps are one value,
// `ReportScope`. A message that breaks the rule decodes as NotUnderstood, so it can be NAK'd.

use bitflags::bitflags;
use tutti_midi_derive::WireEnum;
use tutti_midi1::MidiChannel;

use crate::header::DeviceId;

bitflags! {
    /// The parts of Process Inquiry a device supports (M2-101 Table 42). Bits D1 to D6 are
    /// reserved.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::process_inquiry::SupportedFeatures;
    ///
    /// let features = SupportedFeatures::MIDI_MESSAGE_REPORT;
    /// assert!(features.contains(SupportedFeatures::MIDI_MESSAGE_REPORT));
    /// assert!(!SupportedFeatures::default().contains(features));
    /// ```
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
    pub struct SupportedFeatures: u8 {
        /// MIDI Message Report (§9.4 to §9.8).
        const MIDI_MESSAGE_REPORT = 1 << 0;
    }
}

bitflags! {
    /// Which System Messages (those not on any Channel) a report covers (M2-101 §9.5, Table 43).
    /// Bits D3 to D7 and the byte after the bitmap are reserved.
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
    /// Which controllers of a Channel a report covers (M2-101 §9.5, Table 43). Bits D6 and D7 are
    /// reserved.
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
    pub struct ChannelControllerMessages: u8 {
        /// Pitch Bend.
        const PITCHBEND = 1 << 0;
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
    /// Which note messages a report covers. Bits D5 to D7 are reserved. Asking for the notes that
    /// are playing is for compliance testing only (§9.5).
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
    pub struct NoteDataMessages: u8 {
        /// Notes: Note On and Note Off.
        const NOTES = 1 << 0;
        /// Poly Pressure.
        const POLY_PRESSURE = 1 << 1;
        /// Per-Note Pitch Bend.
        const PER_NOTE_PITCHBEND = 1 << 2;
        /// Registered Per-Note Controller.
        const REGISTERED_PER_NOTE_CONTROLLER = 1 << 3;
        /// Assignable Per-Note Controller.
        const ASSIGNABLE_PER_NOTE_CONTROLLER = 1 << 4;
    }
}

/// How much a device reports (M2-101 §9.5.1, Table 44). `0x02` to `0x7E` are reserved, and a
/// message carrying one is not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, WireEnum)]
pub enum MessageDataControl {
    /// Report no data: only the reply and the end, which show what the device can report.
    #[wire(0x00)]
    NoData,
    /// What differs from rest: controllers off their defaults, notes that sound and per-note
    /// controllers that have moved.
    #[wire(0x01)]
    NonDefault,
    /// Everything asked for that is supported.
    #[wire(0x7F)]
    Full,
}

/// Where a report looks, and which kinds of message it covers (M2-101 §9.5, §9.6).
///
/// Only the Function Block can be asked for System Messages, so only that variant has them.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::header::DeviceId;
/// use tutti_midi_ci::process_inquiry::{ReportScope, SystemMessages};
///
/// let scope = ReportScope::empty(DeviceId::Group);
/// assert!(scope.is_empty());
/// assert_eq!(scope.device_id(), DeviceId::Group);
/// assert_eq!(scope.system(), SystemMessages::empty());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReportScope {
    /// The Function Block (`0x7F`): every Group and Channel of it.
    FunctionBlock {
        /// The System Messages.
        system: SystemMessages,
        /// Controllers of every Channel.
        controllers: ChannelControllerMessages,
        /// Note messages of every Channel.
        notes: NoteDataMessages,
    },
    /// The Group (`0x7E`): every Channel of it.
    Group {
        /// Controllers of every Channel of the Group.
        controllers: ChannelControllerMessages,
        /// Note messages of every Channel of the Group.
        notes: NoteDataMessages,
    },
    /// One Channel (`0x00` to `0x0F`).
    Channel {
        /// The Channel.
        channel: MidiChannel,
        /// Its controllers.
        controllers: ChannelControllerMessages,
        /// Its note messages.
        notes: NoteDataMessages,
    },
}

impl ReportScope {
    /// Returns a scope at `address` covering nothing. A device with nothing to report answers with
    /// it.
    ///
    /// See the [`ReportScope`] example.
    #[must_use]
    pub const fn empty(address: DeviceId) -> Self {
        let (controllers, notes) = (
            ChannelControllerMessages::empty(),
            NoteDataMessages::empty(),
        );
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

    /// Creates the scope from a message's Device ID and three bitmap bytes.
    ///
    /// Returns `None` for System Messages at a Device ID other than the Function Block's. A
    /// reserved bit is dropped (M2-101 §5.3).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::header::DeviceId;
    /// use tutti_midi_ci::process_inquiry::ReportScope;
    ///
    /// // Song Position (bit 1) is a System Message: only the Function Block may ask.
    /// assert!(ReportScope::from_wire(DeviceId::FunctionBlock, 0b10, 0, 0).is_some());
    /// assert!(ReportScope::from_wire(DeviceId::Group, 0b10, 0, 0).is_none());
    /// ```
    #[must_use]
    pub const fn from_wire(
        address: DeviceId,
        system: u8,
        controllers: u8,
        notes: u8,
    ) -> Option<Self> {
        let system = SystemMessages::from_bits_truncate(system);
        let controllers = ChannelControllerMessages::from_bits_truncate(controllers);
        let notes = NoteDataMessages::from_bits_truncate(notes);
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

    /// Returns the Device ID of the scope.
    #[must_use]
    pub const fn device_id(&self) -> DeviceId {
        match self {
            Self::FunctionBlock { .. } => DeviceId::FunctionBlock,
            Self::Group { .. } => DeviceId::Group,
            Self::Channel { channel, .. } => DeviceId::Channel(*channel),
        }
    }

    /// Returns the System Messages, empty away from the Function Block.
    #[must_use]
    pub const fn system(&self) -> SystemMessages {
        match self {
            Self::FunctionBlock { system, .. } => *system,
            _ => SystemMessages::empty(),
        }
    }

    /// Returns the controller kinds.
    #[must_use]
    pub const fn controllers(&self) -> ChannelControllerMessages {
        match self {
            Self::FunctionBlock { controllers, .. }
            | Self::Group { controllers, .. }
            | Self::Channel { controllers, .. } => *controllers,
        }
    }

    /// Returns the note message kinds.
    #[must_use]
    pub const fn notes(&self) -> NoteDataMessages {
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

    /// Returns this scope cut down to the kinds `requested` also asks for. A reply may not report
    /// kinds the question did not ask for (M2-101 §9.6).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::process_inquiry::{
    ///     ChannelControllerMessages as C, NoteDataMessages, ReportScope,
    /// };
    ///
    /// let group = |controllers| ReportScope::Group { controllers, notes: NoteDataMessages::empty() };
    /// let can = group(C::CONTROL_CHANGE | C::PITCHBEND);
    /// let asked = group(C::CONTROL_CHANGE);
    /// assert_eq!(can.intersection(&asked), asked);
    /// ```
    #[must_use]
    pub fn intersection(&self, requested: &Self) -> Self {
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
