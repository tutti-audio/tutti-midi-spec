use tutti_music::{MeterChange, MeterMap, TimeSignature};
use tutti_ump::flex::SetTimeSignature;
use tutti_units::Beat;

#[cfg(doc)]
use super::Metrical;
use crate::smf::meta;
use crate::smf::track::Event;

/// A Time Signature event that cannot be used for the meter: its numerator is
/// 0, its denominator is 2^32 or more, or it is a Clip File Set Time Signature
/// whose denominator field is 0, which M2-104 section 7.5.4 calls non-standard
/// (an SMF's power 0 is a whole note and is accepted).
///
/// Listed by [`Metrical::invalid_time_signatures`] and
/// [`Clip::invalid_time_signatures`](crate::Clip::invalid_time_signatures).
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct InvalidTimeSignature {
    /// Where the event lands.
    pub beat: Beat,
    /// The numerator, as the wire states it.
    pub numerator: u8,
    /// The denominator as a power of two, as the wire states it.
    pub denominator_power: u8,
}

/// A time signature as an event states it: the numerator and the denominator
/// power of two as the wire has them, and the denominator they name where the
/// form allows it.
pub(crate) struct Stated {
    numerator: u8,
    denominator_power: u8,
    denominator: Option<u32>,
}

impl Stated {
    /// What a Time Signature meta event states (SMF 1.0 section 3.3): the
    /// denominator `2^power`, a whole note at power 0.
    fn meta(numerator: u8, denominator_power: u8) -> Self {
        Self {
            numerator,
            denominator_power,
            denominator: 1u32.checked_shl(u32::from(denominator_power)),
        }
    }

    /// What a Flex Data Set Time Signature states (M2-104 section 7.5.4): the
    /// same power in its denominator field, but 0 is non-standard, so it names
    /// no denominator there (as `to_clip` refuses a whole-note denominator).
    pub(crate) fn flex(field: &SetTimeSignature) -> Self {
        Self {
            numerator: field.numerator,
            denominator_power: field.denominator,
            denominator: (field.denominator != 0)
                .then(|| 1u32.checked_shl(u32::from(field.denominator)))
                .flatten(),
        }
    }
}

/// The time signatures `events` state, with the beats they land on.
pub(crate) fn stated_of<'a>(
    events: impl Iterator<Item = (Beat, &'a Event)>,
) -> impl Iterator<Item = (Beat, Stated)> {
    events.filter_map(|(beat, event)| match event {
        Event::Meta(meta::Event::TimeSignature(crate::smf::meta::TimeSignature {
            numerator,
            denominator_power,
            ..
        })) => Some((beat, Stated::meta(*numerator, *denominator_power))),
        _ => None,
    })
}

/// The meter change a time signature stated at `beat` makes, or the refusal
/// when no [`TimeSignature`] holds it.
pub(crate) fn meter_change_at(
    beat: Beat,
    stated: Stated,
) -> Result<MeterChange, InvalidTimeSignature> {
    stated
        .denominator
        .and_then(|denominator| {
            TimeSignature::from_numbers(u32::from(stated.numerator), denominator)
        })
        .map(|signature| MeterChange::new(beat, signature))
        .ok_or(InvalidTimeSignature {
            beat,
            numerator: stated.numerator,
            denominator_power: stated.denominator_power,
        })
}

/// The meter the time signatures declare, and the ones no [`TimeSignature`]
/// holds.
pub(crate) fn meter_of(
    stated: impl Iterator<Item = (Beat, Stated)>,
) -> (MeterMap, Vec<InvalidTimeSignature>) {
    let (mut changes, mut refused) = (Vec::new(), Vec::new());
    for (beat, stated) in stated {
        match meter_change_at(beat, stated) {
            Ok(change) => changes.push(change),
            Err(refusal) => refused.push(refusal),
        }
    }
    // Later changes win at one beat, and the map starts at beat 0 in 4/4
    // where the file declares nothing there.
    changes.sort_by(|a, b| a.beat.get().total_cmp(&b.beat.get()));
    changes.reverse();
    changes.dedup_by(|a, b| a.beat == b.beat);
    changes.reverse();
    if changes
        .first()
        .is_none_or(|first| first.beat != Beat::new(0.0))
    {
        changes.insert(
            0,
            MeterChange::new(Beat::new(0.0), TimeSignature::default()),
        );
    }
    let meter = MeterMap::new(changes)
        .expect("beats come from ticks: finite, sorted, distinct, and the first is at beat 0");
    (meter, refused)
}
