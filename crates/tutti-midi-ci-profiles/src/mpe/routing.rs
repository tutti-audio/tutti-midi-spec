//! What the MPE Profile asks for each message on each Channel (M2-120 section 4, Appendix E).
//!
//! A Channel of a zone is the Manager or a Member ([`Role`]). A message is one of the rows of Table
//! 15 ([`Message`]), and what is asked of a sender or receiver for the pair is a [`Requirement`].
//! [`MessagesUsed`] is the zone's table of them, and [`Reach`] says which notes a received message
//! applies to.

use tutti_midi1::MidiChannel;
use tutti_midi1::{control_change::ControllerNumber, parameter_number::Rpn};
use tutti_mpe::profile;
use tutti_ump::midi2;

use crate::channel_mode;
use crate::mpe::{ChannelResponse, ExpressionController};

/// What a Channel of an MPE Profile zone is (M2-120 §2.1): the Manager Channel, or a Member
/// Channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    /// The zone's lowest Channel, whose messages affect every Sounding Note (§4.1).
    Manager,
    /// A Channel above the Manager, which carries the notes assigned to it (§3.6).
    Member,
}

/// Which way a message goes (M2-120 Table 15's Tx and Rx columns).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    /// The sender transmits it.
    Transmit,
    /// The receiver answers it.
    Receive,
}

/// A kind of message of the MPE Profile: a row of M2-120 Table 15 or one of the messages §4.1
/// names as Manager Channel messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// Registered Controller `0x00/0x00`, Pitch Bend Sensitivity (§3.5).
    PitchBendSensitivity,
    /// Pitch Bend (§4.3).
    PitchBend,
    /// Channel Pressure or Control Change 74, or the bipolar Registered Controller that replaces
    /// it (§4.4, §4.5, §4.8).
    Expression(ExpressionController),
    /// A Channel Mode message (§4.7).
    Mode(channel_mode::Message),
    /// Program Change (§4.6), with or without a bank.
    ProgramChange,
    /// Bank Select, Control Change 0 or 32 (§4.6).
    BankSelect,
    /// Note On or Note Off (§5).
    NoteOnOff,
    /// Damper Pedal, Control Change 64: a message that affects every Sounding Note (§4.1).
    DamperPedal,
    /// Fine Tuning, Registered Controller `0x00/0x01` (§4.1).
    FineTuning,
    /// Coarse Tuning, Registered Controller `0x00/0x02` (§4.1).
    CoarseTuning,
    /// Polyphonic Key Pressure, whose response the Profile does not define (§4.10).
    PolyphonicKeyPressure,
    /// A MIDI 2 Per-Note Controller or Per-Note message, whose response the Profile does not
    /// define (§4.11).
    PerNoteController,
    /// Any other message: the Profile defines nothing for it.
    Other,
}

impl From<midi2::ChannelVoice> for Message {
    /// The row of the Table `voice` is.
    fn from(voice: midi2::ChannelVoice) -> Self {
        if let Some((expression, _)) = ExpressionController::read(voice) {
            return Self::Expression(expression);
        }
        match voice {
            midi2::ChannelVoice::PitchBend(_) => Self::PitchBend,
            midi2::ChannelVoice::RegisteredController { controller, .. }
            | midi2::ChannelVoice::RelativeRegisteredController { controller, .. } => {
                Self::from(controller)
            }
            midi2::ChannelVoice::ControlChange { controller, .. } => Self::from(controller),
            midi2::ChannelVoice::ProgramChange { .. } => Self::ProgramChange,
            midi2::ChannelVoice::NoteOn { .. } | midi2::ChannelVoice::NoteOff { .. } => {
                Self::NoteOnOff
            }
            midi2::ChannelVoice::PolyPressure { .. } => Self::PolyphonicKeyPressure,
            midi2::ChannelVoice::RegisteredPerNoteController { .. }
            | midi2::ChannelVoice::AssignablePerNoteController { .. }
            | midi2::ChannelVoice::PerNotePitchBend { .. }
            | midi2::ChannelVoice::PerNoteManagement { .. } => Self::PerNoteController,
            _ => Self::Other,
        }
    }
}

impl From<Rpn> for Message {
    /// The row of the Table the Registered Controller `controller` is.
    fn from(controller: Rpn) -> Self {
        match controller {
            Rpn::PITCH_BEND_SENSITIVITY => Self::PitchBendSensitivity,
            Rpn::CHANNEL_FINE_TUNING => Self::FineTuning,
            Rpn::CHANNEL_COARSE_TUNING => Self::CoarseTuning,
            _ => Self::Other,
        }
    }
}

impl From<ControllerNumber> for Message {
    /// The row of the Table the Control Change `controller` is.
    fn from(controller: ControllerNumber) -> Self {
        if let Some(mode) = channel_mode::Message::from_controller(controller) {
            return Self::Mode(mode);
        }
        match controller {
            ControllerNumber::BANK_SELECT | ControllerNumber::BANK_SELECT_LSB => Self::BankSelect,
            ControllerNumber::DAMPER_PEDAL => Self::DamperPedal,
            _ => Self::Other,
        }
    }
}

/// What the MPE Profile asks of a sender or a receiver for a message on a Channel: required,
/// recommended, optional, advised against, forbidden or not used (M2-120 Table 15, with the
/// conformance words of §4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Requirement {
    /// The Profile requires this ("shall", Table 15: M).
    Mandatory,
    /// The Profile recommends this ("should").
    Recommended,
    /// This is optional ("may", Table 15: O).
    Optional,
    /// The Profile advises against this ("should not").
    Discouraged,
    /// The Profile forbids this ("shall not", Table 15: P).
    Prohibited,
    /// The Profile does not use it (Table 15: U, §4.10, §4.11).
    Undefined,
}

impl Requirement {
    /// Returns `true` if a receiver answers a message with this requirement: it does for a message
    /// it shall, should or may answer, and does not for one it should not answer, shall not answer,
    /// or the Profile does not define.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::mpe::Requirement;
    ///
    /// assert!(Requirement::Mandatory.responds());
    /// assert!(!Requirement::Prohibited.responds());
    /// ```
    #[must_use]
    pub const fn responds(self) -> bool {
        matches!(self, Self::Mandatory | Self::Recommended | Self::Optional)
    }
}

/// Which notes a message applies to when it arrives at a receiver (M2-120 §4.1 to §4.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reach {
    /// A message on the Manager Channel: every Sounding Note of the zone, also after its Note
    /// Off.
    AllNotes,
    /// A message on a Member Channel: the notes of that Channel, until each one's Note Off.
    MemberNotes(MidiChannel),
}

impl Reach {
    /// Returns `true` if a note that has had its Note Off, and still sounds, is affected: it is by
    /// a Manager Channel message and is not by a Member Channel one (§4.3, §4.4, §4.5).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::mpe::Reach;
    ///
    /// assert!(Reach::AllNotes.affects_released_notes());
    /// ```
    #[must_use]
    pub const fn affects_released_notes(self) -> bool {
        matches!(self, Self::AllNotes)
    }
}

/// The table of what a zone asks for each message on each of its Channels.
///
/// It depends on the zone's Channels and on its [`ChannelResponse`] (M2-120 Table 15).
///
/// # Examples
///
/// See [`MessagesUsed::new`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MessagesUsed {
    span: profile::Zone,
    response: ChannelResponse,
}

impl MessagesUsed {
    /// The routing of a zone over `span` with `response`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_mpe::profile;
    /// # use tutti_mpe::zone::MemberCount;
    /// # let span = profile::Zone::new(MidiChannel::new(0).unwrap(), MemberCount::new(7).unwrap()).unwrap();
    /// use tutti_midi_ci_profiles::mpe::{ChannelResponse, MessagesUsed, Role};
    ///
    /// let used = MessagesUsed::new(span, ChannelResponse::Polyphonic);
    /// assert_eq!(used.role(MidiChannel::new(0).unwrap()), Some(Role::Manager));
    /// assert_eq!(used.role(MidiChannel::new(1).unwrap()), Some(Role::Member));
    /// assert_eq!(used.role(MidiChannel::new(8).unwrap()), None);
    /// ```
    #[must_use]
    pub const fn new(span: profile::Zone, response: ChannelResponse) -> Self {
        Self { span, response }
    }

    /// Returns what `channel` is in the zone, or `None` for a Channel outside it.
    ///
    /// # Examples
    ///
    /// See the example on [`new`](Self::new).
    #[must_use]
    pub fn role(&self, channel: MidiChannel) -> Option<Role> {
        if !self.span.contains(channel) {
            None
        } else if channel == self.span.manager_channel() {
            Some(Role::Manager)
        } else {
            Some(Role::Member)
        }
    }

    /// Returns what the Profile asks of `direction` for `message` on a Channel of role `role`
    /// (Table 15, §4.1 to §4.11).
    ///
    /// Program Change and Bank Select on a Member Channel depend on the Channel Response: they
    /// are prohibited with a polyphonic one and optional with a monophonic one (§4.6).
    #[must_use]
    pub const fn requirement(
        &self,
        role: Role,
        direction: Direction,
        message: Message,
    ) -> Requirement {
        match (message, role) {
            // The one row the response type decides.
            (Message::ProgramChange | Message::BankSelect, Role::Member) => match self.response {
                ChannelResponse::Polyphonic => Requirement::Prohibited,
                ChannelResponse::Monophonic => Requirement::Optional,
            },
            _ => requirement(role, direction, message),
        }
    }

    /// Returns what the Profile asks of a sender that transmits `voice` on `channel`, or `None`
    /// for a Channel outside the zone.
    #[must_use]
    pub fn sender_requirement(
        &self,
        channel: MidiChannel,
        voice: midi2::ChannelVoice,
    ) -> Option<Requirement> {
        self.role(channel)
            .map(|role| self.requirement(role, Direction::Transmit, Message::from(voice)))
    }

    /// Returns the notes a receiver is to apply `voice` to when it arrives on `channel`, or `None`
    /// when the receiver does not answer it: the Channel is outside the zone, or the Profile makes
    /// the message one a receiver should not, shall not or need not answer
    /// ([`Requirement::responds`]).
    #[must_use]
    pub fn receiver_reach(
        &self,
        channel: MidiChannel,
        voice: midi2::ChannelVoice,
    ) -> Option<Reach> {
        let role = self.role(channel)?;
        self.requirement(role, Direction::Receive, Message::from(voice))
            .responds()
            .then_some(match role {
                Role::Manager => Reach::AllNotes,
                Role::Member => Reach::MemberNotes(channel),
            })
    }
}

#[cfg(test)]
mod tests;

/// Table 15's requirement of `message` on a Channel of `role`, for the rows no response type
/// changes (a Polyphonic zone's for the one that one does).
const fn requirement(role: Role, direction: Direction, message: Message) -> Requirement {
    use Direction::{Receive, Transmit};
    use Requirement::{Discouraged, Mandatory, Optional, Prohibited, Recommended, Undefined};
    use Role::{Manager, Member};
    match (message, role, direction) {
        (Message::PitchBendSensitivity, Manager, Transmit) => Optional,
        (Message::PitchBendSensitivity, Manager, Receive) => Mandatory,
        (Message::PitchBendSensitivity, Member, _) => Prohibited,
        (Message::PitchBend | Message::Expression(_), _, Transmit) => Optional,
        (Message::PitchBend | Message::Expression(_), _, Receive) => Mandatory,
        (Message::Mode(channel_mode::Message::AllSoundOff), _, Transmit) => Optional,
        (Message::Mode(channel_mode::Message::AllSoundOff), _, Receive) => Recommended,
        (
            Message::Mode(
                channel_mode::Message::ResetAllControllers | channel_mode::Message::AllNotesOff,
            ),
            Manager,
            Transmit,
        ) => Optional,
        (
            Message::Mode(
                channel_mode::Message::ResetAllControllers | channel_mode::Message::AllNotesOff,
            ),
            Manager,
            Receive,
        ) => Mandatory,
        (
            Message::Mode(
                channel_mode::Message::ResetAllControllers | channel_mode::Message::AllNotesOff,
            ),
            Member,
            _,
        ) => Prohibited,
        (Message::Mode(_), _, _) => Prohibited,
        (Message::ProgramChange | Message::BankSelect, Manager, Transmit) => Optional,
        (Message::ProgramChange | Message::BankSelect, Manager, Receive) => Mandatory,
        // A Polyphonic zone's: [`MessagesUsed::requirement`] answers for a
        // Monophonic one.
        (Message::ProgramChange | Message::BankSelect, Member, _) => Prohibited,
        (Message::NoteOnOff, Manager, _) => Undefined,
        (Message::NoteOnOff, Member, _) => Mandatory,
        (Message::DamperPedal | Message::FineTuning | Message::CoarseTuning, Manager, Transmit) => {
            Recommended
        }
        (Message::DamperPedal | Message::FineTuning | Message::CoarseTuning, Manager, Receive) => {
            Optional
        }
        (Message::DamperPedal | Message::FineTuning | Message::CoarseTuning, Member, _) => {
            Discouraged
        }
        (Message::PolyphonicKeyPressure | Message::PerNoteController | Message::Other, _, _) => {
            Undefined
        }
    }
}
