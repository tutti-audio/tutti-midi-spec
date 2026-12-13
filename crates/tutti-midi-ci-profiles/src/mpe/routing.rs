//! How the MPE Profile (M2-120 §4, Appendix E) reads a message by the Channel it arrives on: a
//! Channel of the zone is the Manager or a Member ([`MpeRole`]), a message is one of the rows of
//! Table 15 ([`MpeMessage`]), and what the Profile asks of a sender or a receiver for the pair is
//! a [`Requirement`]. [`MpeRouting`] is the zone's table of them, and [`MpeReach`] is which notes
//! a message a receiver answers affects.

use tutti_midi1::{MidiChannel, U7};
use tutti_midi1::{channel_voice::ControllerNumber, channel_voice::Rpn};
use tutti_ump::midi2;

use crate::{ChannelResponse, ModeMessage, MpeExpression, MpeZoneSpan};

/// What a Channel of an MPE Profile zone is (M2-120 §2.1): the Manager Channel, or a Member
/// Channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MpeRole {
    /// The zone's lowest Channel, whose messages affect every Sounding Note (§4.1).
    Manager,
    /// A Channel above the Manager, which carries the notes assigned to it (§3.6).
    Member,
}

/// Which way a message goes (M2-120 Table 15's Tx and Rx columns).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MpeDirection {
    /// The sender transmits it.
    Send,
    /// The receiver answers it.
    Receive,
}

/// A row of M2-120 Table 15 and the messages §4.1 names as Manager Channel messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MpeMessage {
    /// Registered Controller `0x00/0x00`, Pitch Bend Sensitivity (§3.5).
    PitchBendSensitivity,
    /// Pitch Bend (§4.3).
    PitchBend,
    /// Channel Pressure or Control Change 74, or the bipolar Registered Controller that replaces
    /// it (§4.4, §4.5, §4.8).
    Expression(MpeExpression),
    /// A Channel Mode message (§4.7).
    Mode(ModeMessage),
    /// Program Change (§4.6), with or without a bank.
    ProgramChange,
    /// Bank Select, Control Change 0 or 32 (§4.6).
    BankSelect,
    /// Note On or Note Off (§5).
    Note,
    /// Damper Pedal, Control Change 64: a message that affects every Sounding Note (§4.1).
    DamperPedal,
    /// Fine Tuning, Registered Controller `0x00/0x01` (§4.1).
    FineTuning,
    /// Coarse Tuning, Registered Controller `0x00/0x02` (§4.1).
    CoarseTuning,
    /// Polyphonic Key Pressure, whose response the Profile does not define (§4.10).
    PolyKeyPressure,
    /// A MIDI 2 Per-Note Controller or Per-Note message, whose response the Profile does not
    /// define (§4.11).
    PerNote,
    /// Any other message: the Profile defines nothing for it.
    Other,
}

impl MpeMessage {
    /// The row of the Table `voice` is.
    #[must_use]
    pub fn of(voice: midi2::ChannelVoice) -> Self {
        if let Some((expression, _)) = MpeExpression::read(voice) {
            return Self::Expression(expression);
        }
        match voice {
            midi2::ChannelVoice::PitchBend(_) => Self::PitchBend,
            midi2::ChannelVoice::Registered { controller, .. } => Self::of_registered(controller),
            midi2::ChannelVoice::ControlChange { controller, .. } => {
                Self::of_control_change(controller)
            }
            midi2::ChannelVoice::ProgramChange { .. } => Self::ProgramChange,
            midi2::ChannelVoice::NoteOn { .. } | midi2::ChannelVoice::NoteOff { .. } => Self::Note,
            midi2::ChannelVoice::PolyPressure { .. } => Self::PolyKeyPressure,
            midi2::ChannelVoice::RegisteredPerNote { .. }
            | midi2::ChannelVoice::AssignablePerNote { .. }
            | midi2::ChannelVoice::PerNotePitchBend { .. }
            | midi2::ChannelVoice::PerNoteManagement { .. } => Self::PerNote,
            _ => Self::Other,
        }
    }

    fn of_registered(controller: Rpn) -> Self {
        if controller.bank() != U7::MIN {
            return Self::Other;
        }
        match controller.index().get() {
            0 => Self::PitchBendSensitivity,
            1 => Self::FineTuning,
            2 => Self::CoarseTuning,
            _ => Self::Other,
        }
    }

    fn of_control_change(controller: ControllerNumber) -> Self {
        if let Some(mode) = ModeMessage::of_controller(controller) {
            return Self::Mode(mode);
        }
        match controller {
            ControllerNumber::BANK_SELECT | ControllerNumber::BANK_SELECT_LSB => Self::BankSelect,
            ControllerNumber::SUSTAIN => Self::DamperPedal,
            _ => Self::Other,
        }
    }
}

/// What the Profile asks of a sender or a receiver for a message on a Channel (M2-120 Table 15,
/// with the conformance words of §4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Requirement {
    /// Shall (Table 15: M).
    Mandatory,
    /// Should.
    Recommended,
    /// May (Table 15: O).
    Optional,
    /// Should not.
    Discouraged,
    /// Shall not (Table 15: P).
    Prohibited,
    /// The Profile does not use it (Table 15: U, §4.10, §4.11).
    Undefined,
}

impl Requirement {
    /// Whether a receiver answers a message with this requirement: it does for a message it shall,
    /// should or may answer, and does not for one it should not answer, shall not answer, or the
    /// Profile does not define.
    #[must_use]
    pub const fn answers(self) -> bool {
        matches!(self, Self::Mandatory | Self::Recommended | Self::Optional)
    }
}

/// Which notes a message a receiver answers affects (M2-120 §4.1 to §4.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MpeReach {
    /// A message on the Manager Channel: every Sounding Note of the zone, also after its Note
    /// Off.
    AllNotes,
    /// A message on a Member Channel: the notes of that Channel, until each one's Note Off.
    MemberNotes(MidiChannel),
}

impl MpeReach {
    /// Whether a note that has had its Note Off, and still sounds, is affected: it is by a
    /// Manager Channel message and is not by a Member Channel one (§4.3, §4.4, §4.5).
    #[must_use]
    pub const fn affects_released_notes(self) -> bool {
        matches!(self, Self::AllNotes)
    }
}

/// The routing of one MPE Profile zone: its Channels and Channel Response, the two things Table 15
/// depends on besides the message and the Channel's role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MpeRouting {
    span: MpeZoneSpan,
    response: ChannelResponse,
}

impl MpeRouting {
    /// The routing of a zone over `span` with `response`.
    #[must_use]
    pub const fn new(span: MpeZoneSpan, response: ChannelResponse) -> Self {
        Self { span, response }
    }

    /// What `channel` is in the zone, or `None` for a Channel outside it.
    #[must_use]
    pub fn role(&self, channel: MidiChannel) -> Option<MpeRole> {
        if !self.span.contains(channel) {
            None
        } else if channel == self.span.manager() {
            Some(MpeRole::Manager)
        } else {
            Some(MpeRole::Member)
        }
    }

    /// What the Profile asks of `direction` for `message` on a Channel of role `role` (Table 15,
    /// §4.1 to §4.11).
    ///
    /// Program Change and Bank Select on a Member Channel depend on the Channel Response: they
    /// are prohibited with a polyphonic one and optional with a monophonic one (§4.6).
    #[must_use]
    pub const fn requirement(
        &self,
        role: MpeRole,
        direction: MpeDirection,
        message: MpeMessage,
    ) -> Requirement {
        use MpeDirection::{Receive, Send};
        use MpeRole::{Manager, Member};
        use Requirement::{Discouraged, Mandatory, Optional, Prohibited, Recommended, Undefined};
        match (message, role, direction) {
            (MpeMessage::PitchBendSensitivity, Manager, Send) => Optional,
            (MpeMessage::PitchBendSensitivity, Manager, Receive) => Mandatory,
            (MpeMessage::PitchBendSensitivity, Member, _) => Prohibited,
            (MpeMessage::PitchBend | MpeMessage::Expression(_), _, Send) => Optional,
            (MpeMessage::PitchBend | MpeMessage::Expression(_), _, Receive) => Mandatory,
            (MpeMessage::Mode(ModeMessage::AllSoundOff), _, Send) => Optional,
            (MpeMessage::Mode(ModeMessage::AllSoundOff), _, Receive) => Recommended,
            (
                MpeMessage::Mode(ModeMessage::ResetAllControllers | ModeMessage::AllNotesOff),
                Manager,
                Send,
            ) => Optional,
            (
                MpeMessage::Mode(ModeMessage::ResetAllControllers | ModeMessage::AllNotesOff),
                Manager,
                Receive,
            ) => Mandatory,
            (
                MpeMessage::Mode(ModeMessage::ResetAllControllers | ModeMessage::AllNotesOff),
                Member,
                _,
            ) => Prohibited,
            (MpeMessage::Mode(_), _, _) => Prohibited,
            (MpeMessage::ProgramChange | MpeMessage::BankSelect, Manager, Send) => Optional,
            (MpeMessage::ProgramChange | MpeMessage::BankSelect, Manager, Receive) => Mandatory,
            (MpeMessage::ProgramChange | MpeMessage::BankSelect, Member, _) => {
                match self.response {
                    ChannelResponse::Polyphonic => Prohibited,
                    ChannelResponse::Monophonic => Optional,
                }
            }
            (MpeMessage::Note, Manager, _) => Undefined,
            (MpeMessage::Note, Member, _) => Mandatory,
            (
                MpeMessage::DamperPedal | MpeMessage::FineTuning | MpeMessage::CoarseTuning,
                Manager,
                Send,
            ) => Recommended,
            (
                MpeMessage::DamperPedal | MpeMessage::FineTuning | MpeMessage::CoarseTuning,
                Manager,
                Receive,
            ) => Optional,
            (
                MpeMessage::DamperPedal | MpeMessage::FineTuning | MpeMessage::CoarseTuning,
                Member,
                _,
            ) => Discouraged,
            (MpeMessage::PolyKeyPressure | MpeMessage::PerNote | MpeMessage::Other, _, _) => {
                Undefined
            }
        }
    }

    /// What the Profile asks of a sender that transmits `voice` on `channel`, or `None` for a
    /// Channel outside the zone.
    #[must_use]
    pub fn sending(&self, channel: MidiChannel, voice: midi2::ChannelVoice) -> Option<Requirement> {
        self.role(channel)
            .map(|role| self.requirement(role, MpeDirection::Send, MpeMessage::of(voice)))
    }

    /// The notes a receiver is to apply `voice` to when it arrives on `channel`, or `None` when
    /// the receiver does not answer it: the Channel is outside the zone, or the Profile makes the
    /// message one a receiver should not, shall not or need not answer ([`Requirement::answers`]).
    #[must_use]
    pub fn receive(&self, channel: MidiChannel, voice: midi2::ChannelVoice) -> Option<MpeReach> {
        let role = self.role(channel)?;
        self.requirement(role, MpeDirection::Receive, MpeMessage::of(voice))
            .answers()
            .then_some(match role {
                MpeRole::Manager => MpeReach::AllNotes,
                MpeRole::Member => MpeReach::MemberNotes(channel),
            })
    }
}

#[cfg(test)]
mod tests;
