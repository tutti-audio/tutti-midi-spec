//! The flag bytes of Machine Control (RP-013): each field kind's byte as its flags and fields,
//! written once here for the reader and the writer. A reserved bit set is no byte of the kind.

use tutti_midi1::U7;

use super::field::{
    ErrorFlags, EventFlags, McpSuccess, McsSuccess, MotionControlTally, RecordStatus, Segment,
};
use super::field::{EventDirection, RecordActivity, SegmentCount, SegmentPlace};
use super::values::{SegmentBytes, UserBitFlags};
use crate::bits::Bits;

impl EventFlags {
    /// `0k0a00dd`.
    pub(super) fn wire(self) -> U7 {
        Bits::zero()
            .with_flag(6, self.keep)
            .with_flag(4, self.all_speeds)
            .with_field(0, 2, self.direction.get())
            .byte()
    }

    pub(super) fn from_wire(byte: U7) -> Option<Self> {
        let bits = Bits::new(byte);
        if bits.any(2, 2) || bits.is_set(5) {
            return None;
        }
        Some(Self {
            direction: EventDirection::new(bits.field(0, 2))?,
            all_speeds: bits.is_set(4),
            keep: bits.is_set(6),
        })
    }
}

impl ErrorFlags {
    /// `0fe0cbah` order: `halted` is bit 0 up to `sent_before` in bit 5.
    pub(super) fn wire(self) -> U7 {
        Bits::zero()
            .with_flag(5, self.sent_before)
            .with_flag(4, self.unsolicited)
            .with_flag(2, self.event_error)
            .with_flag(1, self.procedure_error)
            .with_flag(0, self.halted)
            .byte()
    }

    pub(super) fn from_wire(byte: U7) -> Option<Self> {
        let bits = Bits::new(byte);
        if bits.is_set(3) || bits.is_set(6) {
            return None;
        }
        Some(Self {
            halted: bits.is_set(0),
            procedure_error: bits.is_set(1),
            event_error: bits.is_set(2),
            unsolicited: bits.is_set(4),
            sent_before: bits.is_set(5),
        })
    }
}

impl MotionControlTally {
    /// The status byte: the process success in bits 4 to 6, the state success in bits 0 to 2.
    pub(super) fn status(self) -> U7 {
        Bits::zero()
            .with_field(4, 3, self.process_success.get())
            .with_field(0, 3, self.state_success.get())
            .byte()
    }

    /// The successes of a status byte, `None` when a reserved bit is set or one is undefined.
    pub(super) fn successes(byte: U7) -> Option<(McsSuccess, McpSuccess)> {
        let bits = Bits::new(byte);
        if bits.is_set(3) || bits.is_set(7) {
            return None;
        }
        Some((
            McsSuccess::new(bits.field(0, 3))?,
            McpSuccess::new(bits.field(4, 3))?,
        ))
    }
}

impl RecordStatus {
    /// `0dcbaaaa`.
    pub(super) fn wire(self) -> U7 {
        Bits::zero()
            .with_flag(6, self.no_tracks_active)
            .with_flag(5, self.rehearse_inhibited)
            .with_flag(4, self.record_inhibited)
            .with_field(0, 4, self.activity.get())
            .byte()
    }

    pub(super) fn from_wire(byte: U7) -> Option<Self> {
        let bits = Bits::new(byte);
        Some(Self {
            activity: RecordActivity::new(bits.field(0, 4))?,
            record_inhibited: bits.is_set(4),
            rehearse_inhibited: bits.is_set(5),
            no_tracks_active: bits.is_set(6),
        })
    }
}

impl UserBitFlags {
    /// `00000tji`.
    pub(super) fn wire(self) -> U7 {
        Bits::zero()
            .with_flag(2, self.secondary_time_code)
            .with_flag(1, self.group_flag_1)
            .with_flag(0, self.group_flag_0)
            .byte()
    }

    pub(super) fn from_wire(byte: U7) -> Option<Self> {
        let bits = Bits::new(byte);
        if bits.any(3, 4) {
            return None;
        }
        Some(Self {
            secondary_time_code: bits.is_set(2),
            group_flag_1: bits.is_set(1),
            group_flag_0: bits.is_set(0),
        })
    }
}

impl Segment {
    /// The id byte: `0fcccccc`, `f` for the first segment and the count still to come.
    pub(super) fn id(&self) -> U7 {
        Bits::zero()
            .with_flag(6, self.place() == SegmentPlace::First)
            .with_field(0, 6, self.remaining().get())
            .byte()
    }

    pub(super) fn from_id(id: U7, bytes: SegmentBytes) -> Self {
        let bits = Bits::new(id);
        let place = if bits.is_set(6) {
            SegmentPlace::First
        } else {
            SegmentPlace::Later
        };
        Self::new(place, SegmentCount::masked(bits.field(0, 6)), bytes)
    }
}
