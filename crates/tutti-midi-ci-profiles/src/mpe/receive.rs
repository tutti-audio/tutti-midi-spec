//! The MPE Profile's receive rules (M2-120) over its zone set, for
//! [`tutti_mpe::receiver::Receiver`].

use tutti_midi1::parameter_number::PitchBendSensitivity;
use tutti_midi1::{MidiChannel, control_change::ControllerNumber};
use tutti_mpe::mcm;
use tutti_mpe::receiver::Layout;
use tutti_ump::midi2::ChannelVoice;

use crate::mpe::{
    ChannelResponse, Direction, ExpressionController, Message, Requirement, Zone, ZoneSet,
};

/// Gives each zone of `zones` the bend range `range` answers for it.
fn set_ranges(zones: &mut ZoneSet<Zone>, range: impl Fn(Zone) -> PitchBendSensitivity) {
    let before = *zones;
    let mut ranged = before.zones().map(|zone| {
        Zone::new(zone.span(), range(zone))
            .with_response(zone.response())
            .with_features(zone.features())
    });
    // The same channels as before, so the set takes them.
    if let Some(first) = ranged.next()
        && let Ok(set) = ranged.try_fold(ZoneSet::single(first), ZoneSet::with)
    {
        *zones = set;
    }
}

/// The zones the Profile enabled, as a receiver applies them: give them to
/// [`Receiver::set_layout`](tutti_mpe::receiver::Receiver::set_layout) each time a Profile is
/// enabled or disabled, and `None` when none is left. The bend range of a zone is the
/// receiver's: a zone that turns on starts at [`Zone::DEFAULT_RANGE`], the Manager Channel
/// changes it, and it stays while the zone does, whatever range the given [`Zone`] carries.
///
/// What a receiver takes on each Channel is Table 15 ([`MessagesUsed`](crate::mpe::MessagesUsed)):
/// what the Profile prohibits or advises against there is ignored, as are the notes, Polyphonic
/// Key Pressure and per-note messages it leaves undefined. A bipolar Registered Controller is
/// read as the Channel Pressure or Control Change 74 it replaces (section 4.8). The Profile has
/// no MPE Configuration Message and no mode message.
///
/// ```
/// use core::num::NonZeroUsize;
/// use tutti_midi_ci_profiles::mpe::{Zone, ZoneSet};
/// use tutti_midi1::MidiChannel;
/// use tutti_mpe::profile;
/// use tutti_mpe::receiver::Receiver;
/// use tutti_mpe::zone::MemberCount;
/// use tutti_ump::Group;
///
/// let manager = MidiChannel::new(0).unwrap();
/// let span = profile::Zone::new(manager, MemberCount::new(7).unwrap()).unwrap();
/// let mut receiver = Receiver::<u32, ZoneSet<Zone>>::new(Group::MIN, NonZeroUsize::new(16).unwrap());
/// receiver.set_layout(Some(ZoneSet::single(Zone::new(span, Zone::DEFAULT_RANGE))));
/// assert!(receiver.layout().is_some());
/// ```
impl Layout for ZoneSet<Zone> {
    fn manager_of(&self, channel: MidiChannel) -> Option<MidiChannel> {
        self.zone_of(channel).map(|zone| zone.manager())
    }

    fn pitch_bend_sensitivity(&self, channel: MidiChannel) -> Option<PitchBendSensitivity> {
        self.zone_of(channel).map(|zone| zone.range())
    }

    /// The Manager Channel's is the one range of the zone (M2-120 section 3.5).
    fn set_pitch_bend_sensitivity(
        &mut self,
        channel: MidiChannel,
        sensitivity: PitchBendSensitivity,
    ) {
        let Some(manager) = self.manager_of(channel) else {
            return;
        };
        set_ranges(self, |zone| {
            if zone.manager() == manager {
                sensitivity
            } else {
                zone.range()
            }
        });
    }

    /// A zone that turns on starts at [`Zone::DEFAULT_RANGE`] (M2-120 section 3.5). One that
    /// stays, over the same Channels, keeps the range it has.
    fn take_over(&mut self, before: Option<&Self>) {
        set_ranges(self, |zone| {
            before
                .and_then(|before| before.zones().find(|old| old.span() == zone.span()))
                .map_or(Zone::DEFAULT_RANGE, |old| old.range())
        });
    }

    fn is_monophonic(&self, manager: MidiChannel) -> bool {
        self.zone_of(manager)
            .is_some_and(|zone| zone.response() == ChannelResponse::Monophonic)
    }

    fn mode_switch(&self, _channel: MidiChannel, _controller: ControllerNumber) -> Option<bool> {
        None
    }

    fn received(
        &self,
        channel: MidiChannel,
        _monophonic: bool,
        voice: ChannelVoice,
    ) -> Option<ChannelVoice> {
        let routing = self.zone_of(channel)?.routing();
        let message = Message::from(voice);
        let taken = match routing.requirement(routing.role(channel)?, Direction::Receive, message) {
            Requirement::Prohibited | Requirement::Discouraged => false,
            // The Profile says nothing of the messages it does not name; what it names and
            // leaves undefined, a receiver of it does not use.
            Requirement::Undefined => message == Message::Other,
            _ => true,
        };
        taken.then(|| ExpressionController::control_change_form(voice))
    }

    fn configured(_current: Option<Self>, _message: mcm::Message) -> Option<Option<Self>> {
        None
    }
}
