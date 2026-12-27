//! [`Layout`], the zones a receiver or a sender works with.

use tutti_midi1::parameter_number::PitchBendSensitivity;
use tutti_midi1::{MidiChannel, control_change::ControllerNumber};
use tutti_ump::midi2::ChannelVoice;

use crate::mcm;

mod mpe11;

/// A set of MPE zones together with the rules that go with them.
///
/// A receiver (`tutti_general_midi::mpe::Receiver`) asks it what to accept, and `sender::Sender`
/// what it may send. You do not
/// implement it for ordinary MPE: [`Zones`](crate::Zones) does, for MPE 1.1 (M1-100). The MIDI-CI
/// MPE Profile (M2-120) has its own rules, implemented in the `tutti-midi-ci-profiles` crate.
pub trait Layout: Copy {
    /// Returns the Manager Channel of the zone `channel` is in, as its Manager or a Member.
    ///
    /// Returns `None` when `channel` is in no zone.
    fn manager_of(&self, channel: MidiChannel) -> Option<MidiChannel>;

    /// Returns the pitch bend range of `channel`, or `None` when it is in no zone.
    fn pitch_bend_sensitivity(&self, channel: MidiChannel) -> Option<PitchBendSensitivity>;

    /// Stores a pitch bend range that was received on `channel`.
    ///
    /// It is called for a range that [`filter_received`](Self::filter_received) accepted, and
    /// stores it for every channel the specification says it applies to.
    fn set_pitch_bend_sensitivity(
        &mut self,
        channel: MidiChannel,
        sensitivity: PitchBendSensitivity,
    );

    /// Returns whether each Member Channel of `manager`'s zone plays one note at a time.
    fn is_monophonic(&self, manager: MidiChannel) -> bool;

    /// Returns what a Control Change `controller` on `channel` switches the zone to.
    ///
    /// `true` is one note on each Member Channel, `false` is many, and `None` means the message
    /// switches nothing.
    fn mode_switch(&self, channel: MidiChannel, controller: ControllerNumber) -> Option<bool>;

    /// Returns `voice`, received on `channel` of a zone, as the zone takes it.
    ///
    /// Returns `None` when a receiver ignores it there. `monophonic` is the zone's current mode. A
    /// controller that stands for another message (M2-120 section 4.8) comes back as that message.
    fn filter_received(
        &self,
        channel: MidiChannel,
        monophonic: bool,
        voice: ChannelVoice,
    ) -> Option<ChannelVoice>;

    /// Prepares these zones to replace `before`, the zones in force (`None` for none).
    ///
    /// It is called when the application sets new zones. It decides which state of the old zones
    /// the receiver keeps. What the application set in the new ones is left as it is.
    fn take_over(&mut self, before: Option<&Self>);

    /// Returns the zones that result when an MPE Configuration Message reaches `current`.
    ///
    /// `None` inside means no zone, before or after. The outer `None` means these rules have no
    /// such message.
    fn apply_configuration(current: Option<Self>, message: mcm::Message) -> Option<Option<Self>>;

    /// Returns the MPE Configuration Messages that give a receiver these zones.
    ///
    /// A *chase* uses them: it brings a freshly started receiver to the present state. The default
    /// is none, for rules whose zones are not set by this message.
    #[must_use]
    fn configuration_messages(&self) -> [Option<mcm::Message>; 2] {
        [None, None]
    }

    /// Returns `voice` as a sender sends it on `channel` of a zone.
    ///
    /// Returns `None` when it is not sent there: the specification forbids it on that channel, or
    /// the zone's receiver does not use that form. A receiver that takes Channel Pressure or
    /// Control Change 74 in another form (M2-120 section 4.8) is given that form.
    fn filter_transmitted(&self, channel: MidiChannel, voice: ChannelVoice)
    -> Option<ChannelVoice>;

    /// Returns a message from a sender's input as the message it stands for.
    ///
    /// A controller that replaces Channel Pressure or Control Change 74 (M2-120 section 4.8) comes
    /// back as that message. The default returns `voice` unchanged.
    #[must_use]
    fn control_change_form(voice: ChannelVoice) -> ChannelVoice {
        voice
    }
}
