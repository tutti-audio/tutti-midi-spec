//! Switching a zone's Member Channels between MIDI Mode 3 and Mode 4 (M1-100 section 2.2.4).

use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::midi2::{ChannelVoice, ControlValue};
use tutti_ump::{Group, Ump};

use super::{MemberChoice, Sender, note_off, send_on_group};
use crate::Layout;
use crate::zone::MemberCount;

/// How the Member Channels of a zone play.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MemberMode {
    /// MIDI Mode 3, Omni Off and Poly: a channel plays as many notes as it can. Every zone
    /// starts here.
    Poly,
    /// MIDI Mode 4, Omni Off and Mono: a channel plays one note, and a new one takes it over,
    /// as on a string.
    Mono,
}

/// The mode of a zone cannot be switched.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum ModeError {
    /// The channel is not the Manager Channel of a zone on the Group.
    #[error("the channel is no zone's Manager Channel")]
    NoZone,
    /// The layout sends no such message, as the MPE Profile's does not (M2-120 section 4.7).
    #[error("the layout sends no Mode message")]
    Forbidden,
}

impl<L: Layout, C: MemberChoice> Sender<L, C> {
    /// Tells the synthesizer to play the Member Channels of the zone of `manager` in `mode`.
    ///
    /// The zone's notes end first, with their Note Offs. Then Poly Mode On, or Mono Mode On
    /// for the zone's Member Channels, goes to its lowest numbered Member Channel (M1-100
    /// section 2.2.4.3). Configuring the zone again puts a synthesizer back in
    /// [`MemberMode::Poly`].
    ///
    /// # Errors
    ///
    /// Returns [`ModeError`] if there is no such zone or its layout sends no Mode message.
    /// Nothing is written then, unless the zone itself had not been sent yet.
    ///
    /// # Examples
    ///
    /// A zone of seven Member Channels in Mono Mode:
    ///
    /// ```
    /// use tutti_mpe::sender::{MemberMode, ModeError, Sender};
    /// use tutti_mpe::zone::{Configuration, Kind, MemberCount};
    /// use tutti_mpe::Zones;
    /// use tutti_ump::midi1::MidiChannel;
    /// use tutti_ump::Group;
    ///
    /// let lower = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
    /// let mut sender: Sender = Sender::new();
    /// sender.configure(Group::MIN, Some(Zones::from_zone(lower.into())), |_| {});
    /// let mut out = Vec::new();
    /// sender
    ///     .switch_mode(Group::MIN, MidiChannel::MIN, MemberMode::Mono, |ump| out.push(ump))
    ///     .unwrap();
    /// // Mono Mode On (126) with 7, on channel 2.
    /// assert_eq!(out[0].words(), [0x40B1_7E00, 0x0E00_0000]);
    /// ```
    pub fn switch_mode(
        &mut self,
        group: Group,
        manager: MidiChannel,
        mode: MemberMode,
        mut out: impl FnMut(Ump),
    ) -> Result<(), ModeError> {
        self.send_configuration(group, &mut out);
        let playing = self.groups[group.index()]
            .playing
            .as_mut()
            .ok_or(ModeError::NoZone)?;
        let zone = playing
            .zone_of(manager)
            .filter(|zone| zone.manager == manager)
            .ok_or(ModeError::NoZone)?;
        let lowest = zone.members.into_iter().next().ok_or(ModeError::NoZone)?;
        let (controller, value) = match mode {
            MemberMode::Poly => (ControllerNumber::POLY_MODE_ON, U7::MIN),
            MemberMode::Mono => {
                let members = u8::try_from(zone.members.into_iter().count()).ok();
                let members = members
                    .and_then(MemberCount::new)
                    .ok_or(ModeError::NoZone)?;
                (ControllerNumber::MONO_MODE_ON, U7::from(members))
            }
        };
        let message = ChannelVoice::control_change(controller, ControlValue::from(value));
        let message = playing
            .active
            .filter_transmitted(lowest, message)
            .ok_or(ModeError::Forbidden)?;
        let mut send = send_on_group(group, &mut out);
        let zones = playing.zones;
        while let Some(note) = playing.end(|n| zones.zone_of(n.source) == Some(&zone)) {
            send(note.member, note_off(note.key));
        }
        send(lowest, message);
        Ok(())
    }
}
