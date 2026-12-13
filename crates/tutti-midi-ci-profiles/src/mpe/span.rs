//! The Profile's Number of Channels (M2-120 §3.1, Appendix A.3) and the rules over a zone's
//! channels.
//!
//! A zone's channels are [`tutti_mpe::profile::Zone`], counted in Member Channels. The Profile's
//! Number of Channels counts the Manager Channel too, so a Member count is the Number of Channels
//! less one and the conversion is made here, at the wire edge.

use crate::ModeMessage;
use tutti_midi_ci::profile::Channels;
use tutti_midi1::{MidiChannel, U14};
use tutti_mpe::{profile, zone::MemberCount};

/// Returns the zone that spans `channels` Channels up from `manager`, where `channels` is the
/// Number of Channels of a Set Profile On or an Enabled Report. It is `None` when the count is
/// below two (a Manager and one Member at least) or the zone runs past Channel 16.
#[must_use]
pub fn from_number_of_channels(manager: MidiChannel, channels: Channels) -> Option<profile::Zone> {
    let members = u8::try_from(channels.get().checked_sub(1)?).ok()?;
    profile::Zone::new(manager, MemberCount::new(members)?)
}

/// Returns the Number of Channels of `span`: its Member Channels and the Manager Channel.
#[must_use]
pub fn number_of_channels(span: profile::Zone) -> Channels {
    // At most 16 channels: within the 14 bits of the field.
    Channels::from(U14::masked(u16::from(span.member_count().get()) + 1))
}

/// Returns the Member Channel a sender gives a new note: the one with the fewest active notes, the
/// lowest on a tie. It calls `active` once for each Member Channel of `span` to count the notes
/// that Channel has active. A note takes a Channel of its own
/// while one is unoccupied, and shares one when none is (M2-120 §3.6.1, Appendix B).
#[must_use]
pub fn assign_member(span: profile::Zone, active: impl Fn(MidiChannel) -> usize) -> MidiChannel {
    span.member_channels()
        .min_by_key(|channel| active(*channel))
        .unwrap_or(span.manager_channel())
}

/// Returns what a receiver does on every Channel of `span` when the Profile is enabled or
/// disabled: the notes stop (as All Sound Off does) and the controls return to reasonable
/// defaults (as Reset All Controllers does) (M2-120 §3.3). The Mode messages name the two
/// effects; a receiver applies them itself and no message is sent.
pub fn reset_on_enter_or_leave(
    span: profile::Zone,
) -> impl Iterator<Item = (MidiChannel, ModeMessage)> {
    core::iter::once(span.manager_channel())
        .chain(span.member_channels())
        .flat_map(|channel| {
            [ModeMessage::AllSoundOff, ModeMessage::ResetAllControllers]
                .map(|effect| (channel, effect))
        })
}
