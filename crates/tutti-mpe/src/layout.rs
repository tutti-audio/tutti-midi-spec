//! The zones a receiver or a sender applies: [`Layout`].

use tutti_midi1::parameter_number::PitchBendSensitivity;
use tutti_midi1::{MidiChannel, control_change::ControllerNumber};
use tutti_ump::midi2::ChannelVoice;

use crate::mcm;

mod mpe11;

/// The zones of an MPE instrument and the rules of the specification they are of: what a receiver
/// of them takes (`receiver::Receiver`) and what a sender to them sends (`sender::Sender`).
///
/// [`Zones`](crate::Zones) implements it for MPE 1.1 (M1-100). The MIDI-CI MPE Profile (M2-120) is
/// implemented on its zone set by the `tutti-midi-ci-profiles` crate.
pub trait Layout: Copy {
    /// Returns the Manager Channel of the zone `channel` is in, as its Manager or a Member, or
    /// `None` when it is in no zone.
    fn manager_of(&self, channel: MidiChannel) -> Option<MidiChannel>;

    /// Returns the Pitch Bend Sensitivity of `channel`, or `None` when it is in no zone.
    fn pitch_bend_sensitivity(&self, channel: MidiChannel) -> Option<PitchBendSensitivity>;

    /// Takes a Pitch Bend Sensitivity that [`received`](Self::filter_received) accepted on `channel`,
    /// for every Channel the specification has it set.
    fn set_pitch_bend_sensitivity(
        &mut self,
        channel: MidiChannel,
        sensitivity: PitchBendSensitivity,
    );

    /// Whether the Member Channels of the zone of `manager` are configured to play one note
    /// each.
    fn is_monophonic(&self, manager: MidiChannel) -> bool;

    /// Returns what a Control Change `controller` on `channel` switches the zone to (`true` for
    /// one note on each Member Channel), or `None` when it switches nothing.
    fn mode_switch(&self, channel: MidiChannel, controller: ControllerNumber) -> Option<bool>;

    /// Returns `voice`, received on `channel` of a zone, as the zone takes it, or `None` when a
    /// receiver ignores it there. `monophonic` is the zone's current mode. A controller that
    /// stands for another message (M2-120 section 4.8) comes back as that message.
    fn filter_received(
        &self,
        channel: MidiChannel,
        monophonic: bool,
        voice: ChannelVoice,
    ) -> Option<ChannelVoice>;

    /// Takes over from `before`, the zones in force (`None` for none), when the application
    /// sets these: what of a zone is the receiver's to keep or to start anew, the
    /// application's value set aside.
    fn take_over(&mut self, before: Option<&Self>);

    /// Returns the zones an MPE Configuration Message makes of the zones `current` (`None` is no
    /// zone, before or after), or `None` when these rules have no such message.
    fn apply_configuration(current: Option<Self>, message: mcm::Message) -> Option<Option<Self>>;

    /// Returns the MPE Configuration Messages that give a receiver these zones, for a chase:
    /// none for rules whose zones no such message configures.
    #[must_use]
    fn configuration_messages(&self) -> [Option<mcm::Message>; 2] {
        [None, None]
    }

    /// Returns `voice` as a sender transmits it on `channel` of a zone, or `None` when it does
    /// not send it there: what the specification forbids a sender on that Channel, or a form the
    /// zone's receiver does not use. A receiver that takes one of Channel Pressure or Control
    /// Change 74 in another form (M2-120 section 4.8) is given that form.
    fn filter_transmitted(&self, channel: MidiChannel, voice: ChannelVoice)
    -> Option<ChannelVoice>;

    /// Returns `voice`, a message of a sender's source, as the message it stands for: a
    /// controller that replaces Channel Pressure or Control Change 74 (M2-120 section 4.8)
    /// comes back as that message. These rules replace none unless they say so.
    #[must_use]
    fn control_change_form(voice: ChannelVoice) -> ChannelVoice {
        voice
    }
}
