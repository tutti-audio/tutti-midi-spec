//! The Number of Channels of a zone, and what happens when a zone turns on or off (M2-120 section
//! 3.1, Appendix A.3).
//!
//! The Profile's Number of Channels counts the Manager Channel as well as the Members, while
//! [`tutti_mpe::profile::Zone`] counts only the Members. These functions convert between the two.

use crate::channel_mode;
use tutti_midi_ci::profile_configuration::NumberOfChannels;
use tutti_midi1::{MidiChannel, U14};
use tutti_mpe::{profile, zone::MemberCount};

/// Returns the zone that covers `channels` Channels from `manager` upward.
///
/// `channels` is the Number of Channels of a Set Profile On or an Enabled Report. Returns `None` if
/// it is below two (a Manager and one Member at least) or if the zone would run past Channel 16.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::profile_configuration::NumberOfChannels;
/// use tutti_midi_ci_profiles::mpe::zone_from_number_of_channels;
/// use tutti_midi1::MidiChannel;
///
/// let manager = MidiChannel::new(0).unwrap();
/// let eight = NumberOfChannels::new(8).unwrap();
/// let zone = zone_from_number_of_channels(manager, eight).unwrap();
/// assert_eq!(zone.member_count().get(), 7);
/// assert!(zone_from_number_of_channels(manager, NumberOfChannels::new(1).unwrap()).is_none());
/// ```
#[must_use]
pub fn zone_from_number_of_channels(
    manager: MidiChannel,
    channels: NumberOfChannels,
) -> Option<profile::Zone> {
    let members = u8::try_from(channels.get().checked_sub(1)?).ok()?;
    profile::Zone::new(manager, MemberCount::new(members)?)
}

/// Returns the Number of Channels of `span`: its Members and the Manager.
///
/// # Examples
///
/// ```
/// # use tutti_midi1::MidiChannel;
/// # use tutti_mpe::profile;
/// # use tutti_mpe::zone::MemberCount;
/// # let span = profile::Zone::new(MidiChannel::new(0).unwrap(), MemberCount::new(7).unwrap()).unwrap();
/// use tutti_midi_ci_profiles::mpe::number_of_channels;
///
/// // Seven Member Channels and the Manager.
/// assert_eq!(number_of_channels(span).get(), 8);
/// ```
#[must_use]
pub fn number_of_channels(span: profile::Zone) -> NumberOfChannels {
    // At most 16 channels: within the 14 bits of the field.
    NumberOfChannels::from(U14::masked(u16::from(span.member_count().get()) + 1))
}

/// Returns what a receiver does on each Channel of `span` when the Profile turns on or off.
///
/// Notes stop, as with All Sound Off, and controls go back to reasonable defaults, as with Reset
/// All Controllers (M2-120 section 3.3). The two Channel Mode messages name the effects. A receiver
/// applies them itself, and no message is sent.
///
/// # Examples
///
/// ```
/// # use tutti_midi1::MidiChannel;
/// # use tutti_mpe::profile;
/// # use tutti_mpe::zone::MemberCount;
/// # let span = profile::Zone::new(MidiChannel::new(0).unwrap(), MemberCount::new(7).unwrap()).unwrap();
/// use tutti_midi_ci_profiles::mpe::reset_on_enter_or_leave;
///
/// // Two effects on each of the eight Channels.
/// assert_eq!(reset_on_enter_or_leave(span).count(), 16);
/// ```
pub fn reset_on_enter_or_leave(
    span: profile::Zone,
) -> impl Iterator<Item = (MidiChannel, channel_mode::Message)> {
    core::iter::once(span.manager_channel())
        .chain(span.member_channels())
        .flat_map(|channel| {
            [
                channel_mode::Message::AllSoundOff,
                channel_mode::Message::ResetAllControllers,
            ]
            .map(|effect| (channel, effect))
        })
}
