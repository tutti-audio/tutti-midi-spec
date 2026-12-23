//! MPE 1.1's rules over [`Zones`] (M1-100 section 2 and Appendix E).

use tutti_midi1::parameter_number::{PitchBendSensitivity, Rpn};
use tutti_midi1::{MidiChannel, control_change::ControllerNumber};
use tutti_ump::midi2::ChannelVoice;

use super::Layout;
use crate::{Zone, Zones, mcm};

/// Whether `voice` is one of the messages of the whole zone, which section 2.3.1 has a receiver
/// ignore on a Member Channel: the pedals (CC 64, 66 to 69) and the Channel Tunings.
fn is_zone_message(voice: ChannelVoice) -> bool {
    match voice {
        ChannelVoice::ControlChange { controller, .. } => [
            ControllerNumber::DAMPER_PEDAL,
            ControllerNumber::SOSTENUTO,
            ControllerNumber::SOFT_PEDAL,
            ControllerNumber::LEGATO_FOOTSWITCH,
            ControllerNumber::HOLD_2,
        ]
        .contains(&controller),
        ChannelVoice::RegisteredController { controller, .. }
        | ChannelVoice::RelativeRegisteredController { controller, .. } => {
            [Rpn::CHANNEL_FINE_TUNING, Rpn::CHANNEL_COARSE_TUNING].contains(&controller)
        }
        _ => false,
    }
}

impl Layout for Zones {
    fn manager_of(&self, channel: MidiChannel) -> Option<MidiChannel> {
        self.zone_of(channel)
            .map(|zone| zone.configuration().manager_channel())
    }

    fn pitch_bend_sensitivity(&self, channel: MidiChannel) -> Option<PitchBendSensitivity> {
        self.zone_of(channel)
            .map(|zone| zone.pitch_bend_sensitivity(channel))
    }

    /// The Manager Channel's is its own; one received on any Member Channel is every Member
    /// Channel's (section 2.2.5).
    fn set_pitch_bend_sensitivity(
        &mut self,
        channel: MidiChannel,
        sensitivity: PitchBendSensitivity,
    ) {
        let Some(&zone) = self.zone_of(channel) else {
            return;
        };
        let zone: Zone = if zone.configuration().is_manager_channel(channel) {
            zone.with_manager_channel_pitch_bend_sensitivity(sensitivity)
        } else {
            zone.with_member_channel_pitch_bend_sensitivity(sensitivity)
        };
        // The same channels as before, so the set takes it.
        *self = self.with(zone).unwrap_or(*self);
    }

    /// MIDI Mode 3 is the default (section 2.2.4).
    fn is_monophonic(&self, _manager: MidiChannel) -> bool {
        false
    }

    /// Mono Mode On and Poly Mode On on the lowest numbered Member Channel (section 2.2.4.3).
    fn mode_switch(&self, channel: MidiChannel, controller: ControllerNumber) -> Option<bool> {
        let zone = self.zone_of(channel)?.configuration();
        (channel == zone.lowest_member_channel()).then_some(())?;
        match controller {
            ControllerNumber::MONO_MODE_ON => Some(true),
            ControllerNumber::POLY_MODE_ON => Some(false),
            _ => None,
        }
    }

    /// Table 5 of Appendix E, the receive columns, with sections 2.3.1 and 2.3.3.
    fn filter_received(
        &self,
        channel: MidiChannel,
        monophonic: bool,
        voice: ChannelVoice,
    ) -> Option<ChannelVoice> {
        let manager = self.manager_of(channel)? == channel;
        let ignored = match voice {
            ChannelVoice::ControlChange { controller, .. }
                if controller == ControllerNumber::OMNI_MODE_ON =>
            {
                true
            }
            ChannelVoice::ControlChange { controller, .. } if manager => [
                ControllerNumber::ALL_SOUND_OFF,
                ControllerNumber::MONO_MODE_ON,
                ControllerNumber::POLY_MODE_ON,
            ]
            .contains(&controller),
            _ if manager => false,
            // Section 2.2.7: not used on Member Channels.
            ChannelVoice::PolyPressure { .. } => true,
            // Section 2.3.3 and the table: Mode 4 alone takes them on a Member Channel.
            ChannelVoice::ProgramChange { .. } => !monophonic,
            ChannelVoice::ControlChange { controller, .. }
                if [
                    ControllerNumber::BANK_SELECT,
                    ControllerNumber::BANK_SELECT_LSB,
                ]
                .contains(&controller) =>
            {
                !monophonic
            }
            // The MPE Configuration Message is prohibited on a Member Channel.
            ChannelVoice::RegisteredController { controller, .. }
                if controller == Rpn::MPE_CONFIGURATION_MESSAGE =>
            {
                true
            }
            voice => is_zone_message(voice),
        };
        (!ignored).then_some(voice)
    }

    /// The application's zones are the configuration, sensitivities included.
    fn take_over(&mut self, _before: Option<&Self>) {}

    fn apply_configuration(current: Option<Self>, message: mcm::Message) -> Option<Option<Self>> {
        Some(Self::apply(current, message))
    }

    /// One for each zone there is (section 2.2.1).
    fn configuration_messages(&self) -> [Option<mcm::Message>; 2] {
        let mut zones = self
            .zones()
            .map(|zone| mcm::Message::Configure(zone.configuration()));
        [zones.next(), zones.next()]
    }

    /// Table 5 of Appendix E, the transmit columns (page 27): the Manager Channel is sent no
    /// All Sound Off, Omni On, Mono Mode On or Poly Mode On, and a Member Channel no Omni On,
    /// Polyphonic Key Pressure or MPE Configuration Message.
    fn filter_transmitted(
        &self,
        channel: MidiChannel,
        voice: ChannelVoice,
    ) -> Option<ChannelVoice> {
        let manager = self.manager_of(channel)? == channel;
        let prohibited = match voice {
            ChannelVoice::ControlChange { controller, .. }
                if controller == ControllerNumber::OMNI_MODE_ON =>
            {
                true
            }
            ChannelVoice::ControlChange { controller, .. } => {
                manager
                    && [
                        ControllerNumber::ALL_SOUND_OFF,
                        ControllerNumber::MONO_MODE_ON,
                        ControllerNumber::POLY_MODE_ON,
                    ]
                    .contains(&controller)
            }
            ChannelVoice::PolyPressure { .. } => !manager,
            ChannelVoice::RegisteredController { controller, .. } => {
                !manager && controller == Rpn::MPE_CONFIGURATION_MESSAGE
            }
            _ => false,
        };
        (!prohibited).then_some(voice)
    }
}
