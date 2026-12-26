//! The UPDATE list: what is sent again when it changes (RP-013 p.27).

use core::time::Duration;

use arrayvec::ArrayVec;
use tutti_midi1::U7;
use tutti_ump::Instant;
use tutti_universal_sysex::machine_control::{
    ErrorFlags, InformationField, InformationFieldName, TimeTail,
};
use tutti_universal_sysex::mtc::Rate;

/// The fields one list can hold: every field a device supports.
const LISTED: usize = 64;

#[derive(Clone, Copy, Debug)]
struct Listed {
    /// The standard name of the field.
    name: InformationFieldName,
    /// What was last sent of it for this list, `None` until it has been.
    sent: Option<InformationField>,
}

#[derive(Clone, Debug)]
pub(crate) struct Updates {
    list: ArrayVec<Listed, LISTED>,
    /// UPDATE RATE: the frames from one transmission to the next.
    pub(crate) rate: U7,
    /// When the next may go.
    after: Option<Instant>,
}

impl Updates {
    pub(crate) fn new() -> Self {
        Self {
            list: ArrayVec::new(),
            rate: U7::masked(1),
            after: None,
        }
    }

    pub(crate) fn add(&mut self, name: InformationFieldName) {
        if !self.list.iter().any(|listed| listed.name == name) {
            // Every supported field has a place.
            let added = self.list.try_push(Listed { name, sent: None });
            debug_assert!(added.is_ok());
        }
    }

    pub(crate) fn remove(&mut self, name: InformationFieldName) {
        self.list.retain(|listed| listed.name != name);
    }

    pub(crate) fn clear(&mut self) {
        self.list.clear();
    }

    /// Records that `field`, the field `name`, was sent.
    pub(crate) fn record(&mut self, name: InformationFieldName, field: InformationField) {
        if let Some(listed) = self.list.iter_mut().find(|listed| listed.name == name) {
            listed.sent = Some(field);
        }
    }

    /// The name listed at `place`.
    pub(crate) fn name(&self, place: usize) -> Option<InformationFieldName> {
        self.list.get(place).map(|listed| listed.name)
    }

    /// The places of the list.
    pub(crate) fn len(&self) -> usize {
        self.list.len()
    }

    /// The name at `place` and, if `current` is not what was last sent of it, the field to send.
    pub(crate) fn changed(
        &self,
        place: usize,
        current: impl FnOnce(InformationFieldName) -> Option<InformationField>,
    ) -> Option<(InformationFieldName, InformationField, InformationField)> {
        let listed = self.list.get(place)?;
        let sent = listed.sent?;
        let current = current(listed.name)?;
        (comparable(current) != comparable(sent))
            .then(|| (listed.name, current, shortest(current, sent)))
    }

    /// Whether a transmission may go at `now`.
    pub(crate) fn is_due(&self, now: Instant) -> bool {
        self.after.is_none_or(|after| now >= after)
    }

    pub(crate) const fn due_at(&self) -> Option<Instant> {
        self.after
    }

    /// Holds the next transmission back by the UPDATE RATE, in frames of `rate`.
    pub(crate) fn wait(&mut self, now: Instant, rate: Rate) {
        // A day of microseconds over the frames of a day: 30 drop frame is 29.97 a second.
        let frame = 86_400_000_000 / u64::from(rate.frames_per_day());
        let frames = u64::from(self.rate.get().max(1));
        self.after = now.checked_add(Duration::from_micros(frame * frames));
    }
}

/// `field` without the flags that say how it was sent, which are no change to it.
fn comparable(field: InformationField) -> InformationField {
    match field {
        InformationField::CommandError(mut report) => {
            report.flags = ErrorFlags {
                sent_before: false,
                unsolicited: false,
                ..report.flags
            };
            InformationField::CommandError(report)
        }
        other => other,
    }
}

/// The short form of a time code, where only what it carries differs from what was `sent`.
fn shortest(current: InformationField, sent: InformationField) -> InformationField {
    let (InformationField::TimeCode(name, now), InformationField::TimeCode(_, then)) =
        (current, sent)
    else {
        return current;
    };
    let (new, old) = (now.label.time_code(), then.label.time_code());
    let (mut labels, earlier) = (new.labels(), old.labels());
    labels.frames = earlier.frames;
    let same = labels == earlier
        && new.rate() == old.rate()
        && now.label.is_color_frame() == then.label.is_color_frame()
        && now.label.is_blank() == then.label.is_blank()
        && matches!(now.tail, TimeTail::Status(_)) == matches!(then.tail, TimeTail::Status(_));
    if same {
        InformationField::ShortTimeCode(name, now.into())
    } else {
        current
    }
}
