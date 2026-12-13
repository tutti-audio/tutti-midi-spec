//! The Profile's Number of Channels (M2-120 §3.1, Appendix A.3) and the rules over a zone's
//! channels.
//!
//! A zone's channels are [`tutti_mpe::zone::Span`], counted in Member Channels. The Profile's
//! Number of Channels counts the Manager Channel too, so a Member count is the Number of Channels
//! less one and the conversion is made here, at the wire edge.

use crate::ModeMessage;
use tutti_midi_ci::profile::Channels;
use tutti_midi1::{MidiChannel, U14};
use tutti_mpe::{MemberCount, zone::Span};

/// The zone `channels`, the Number of Channels of a Set Profile On or an Enabled Report, spans from
/// `manager` up: `None` when the count is below two (a Manager and one Member at least) or the zone
/// runs past channel 16.
#[must_use]
pub fn from_number_of_channels(manager: MidiChannel, channels: Channels) -> Option<Span> {
    let members = u8::try_from(channels.get().checked_sub(1)?).ok()?;
    Span::new(manager, MemberCount::new(members)?)
}

/// The Number of Channels of `span`: its Member Channels and the Manager Channel.
#[must_use]
pub fn number_of_channels(span: Span) -> Channels {
    // At most 16 channels: within the 14 bits of the field.
    Channels::from(U14::masked(u16::from(span.members().get()) + 1))
}

/// The Member Channel a sender gives a new note, given how many notes each Member Channel of `span`
/// has active: the one with the fewest, the lowest on a tie. A note takes a Channel of its own
/// while one is unoccupied, and shares one when none is (M2-120 §3.6.1, Appendix B).
#[must_use]
pub fn assign_member(span: Span, active: impl Fn(MidiChannel) -> usize) -> MidiChannel {
    span.member_channels()
        .min_by_key(|channel| active(*channel))
        .unwrap_or(span.manager())
}

/// What a receiver does on every Channel of `span` when the Profile is enabled or disabled: the
/// notes stop (as All Sound Off does) and the controls return to reasonable defaults (as Reset All
/// Controllers does) (M2-120 §3.3). The Mode messages name the two effects; a receiver applies
/// them itself and no message is sent.
pub fn entry_reset(span: Span) -> impl Iterator<Item = (MidiChannel, ModeMessage)> {
    core::iter::once(span.manager())
        .chain(span.member_channels())
        .flat_map(|channel| {
            [ModeMessage::AllSoundOff, ModeMessage::ResetAllControllers]
                .map(|effect| (channel, effect))
        })
}
