//! The flag bytes of Machine Control (RP-013): each field kind's byte as its flags and fields,
//! written once here for the reader and the writer. A reserved bit set is no byte of the kind.

use tutti_midi1::U7;

use super::field::{
    GeneratorSetUp, GeneratorTally, McpSuccess, McsSuccess, MmcErrorFlags, MmcEventFlags,
    MmcRecordStatus, MmcSegment, MotionControlTally, MtcFlags,
};
use super::field::{
    JamReference, MmcCommandSuccess, MmcEventDirection, MmcRecordActivity, MmcSegmentCount,
    MmcSegmentPlace, RunReference,
};
use super::values::{MmcSegmentBytes, MmcUserBitFlags};
use crate::bits::Bits;

impl MmcEventFlags {
    /// `0k0a00dd`.
    pub(super) fn wire(self) -> U7 {
        Bits::zero()
            .with_flag(6, self.keep)
            .with_flag(4, self.all_speeds)
            .with_field(0, 2, self.direction.get())
            .byte()
    }

    pub(super) fn from_wire(byte: U7) -> Option<Self> {
        let bits = Bits::of(byte);
        if bits.any(2, 2) || bits.flag(5) {
            return None;
        }
        Some(Self {
            direction: MmcEventDirection::new(bits.field(0, 2))?,
            all_speeds: bits.flag(4),
            keep: bits.flag(6),
        })
    }
}

impl MmcErrorFlags {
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
        let bits = Bits::of(byte);
        if bits.flag(3) || bits.flag(6) {
            return None;
        }
        Some(Self {
            halted: bits.flag(0),
            procedure_error: bits.flag(1),
            event_error: bits.flag(2),
            unsolicited: bits.flag(4),
            sent_before: bits.flag(5),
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
        let bits = Bits::of(byte);
        if bits.flag(3) || bits.flag(7) {
            return None;
        }
        Some((
            McsSuccess::new(bits.field(0, 3))?,
            McpSuccess::new(bits.field(4, 3))?,
        ))
    }
}

impl MmcRecordStatus {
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
        let bits = Bits::of(byte);
        Some(Self {
            activity: MmcRecordActivity::new(bits.field(0, 4))?,
            record_inhibited: bits.flag(4),
            rehearse_inhibited: bits.flag(5),
            no_tracks_active: bits.flag(6),
        })
    }
}

impl GeneratorTally {
    /// The status byte: `0 0 c b 0 sss` with the sync flag in bit 5 and the source flag in bit 4.
    pub(super) fn status(self) -> U7 {
        Bits::zero()
            .with_flag(5, self.frame_sync_lost)
            .with_flag(4, self.source_lost)
            .with_field(0, 3, self.success.get())
            .byte()
    }

    /// The flags and success of a status byte, `None` when a reserved bit is set.
    pub(super) fn flags(byte: U7) -> Option<(bool, bool, MmcCommandSuccess)> {
        let bits = Bits::of(byte);
        if bits.flag(3) || bits.flag(6) {
            return None;
        }
        Some((
            bits.flag(5),
            bits.flag(4),
            MmcCommandSuccess::new(bits.field(0, 3))?,
        ))
    }
}

impl GeneratorSetUp {
    /// The reference byte: the jam reference in bits 4 to 6, the run reference in bits 0 to 2.
    pub(super) fn reference(self) -> U7 {
        Bits::zero()
            .with_field(4, 3, self.jam.get())
            .with_field(0, 3, self.run.get())
            .byte()
    }

    /// The run and jam references of a byte, `None` when a reserved bit is set or one is undefined.
    pub(super) fn references(byte: U7) -> Option<(RunReference, JamReference)> {
        let bits = Bits::of(byte);
        if bits.flag(3) || bits.flag(7) {
            return None;
        }
        Some((
            RunReference::new(bits.field(0, 3))?,
            JamReference::new(bits.field(4, 3))?,
        ))
    }
}

impl MtcFlags {
    /// `00fedcba`.
    pub(super) fn wire(self) -> U7 {
        Bits::zero()
            .with_flag(5, self.mute_response_cable)
            .with_flag(4, self.send_user_bits)
            .with_flag(3, self.full_messages_fast)
            .with_flag(2, self.send_while_fast)
            .with_flag(1, self.full_messages_stopped)
            .with_flag(0, self.send_while_stopped)
            .byte()
    }

    pub(super) fn from_wire(byte: U7) -> Option<Self> {
        let bits = Bits::of(byte);
        if bits.flag(6) {
            return None;
        }
        Some(Self {
            send_while_stopped: bits.flag(0),
            full_messages_stopped: bits.flag(1),
            send_while_fast: bits.flag(2),
            full_messages_fast: bits.flag(3),
            send_user_bits: bits.flag(4),
            mute_response_cable: bits.flag(5),
        })
    }
}

impl MmcUserBitFlags {
    /// `00000tji`.
    pub(super) fn wire(self) -> U7 {
        Bits::zero()
            .with_flag(2, self.secondary_time_code)
            .with_flag(1, self.group_flag_1)
            .with_flag(0, self.group_flag_0)
            .byte()
    }

    pub(super) fn from_wire(byte: U7) -> Option<Self> {
        let bits = Bits::of(byte);
        if bits.any(3, 4) {
            return None;
        }
        Some(Self {
            secondary_time_code: bits.flag(2),
            group_flag_1: bits.flag(1),
            group_flag_0: bits.flag(0),
        })
    }
}

impl MmcSegment {
    /// The id byte: `0fcccccc`, `f` for the first segment and the count still to come.
    pub(super) fn id(&self) -> U7 {
        Bits::zero()
            .with_flag(6, self.place() == MmcSegmentPlace::First)
            .with_field(0, 6, self.remaining().get())
            .byte()
    }

    pub(super) fn from_id(id: U7, bytes: MmcSegmentBytes) -> Self {
        let bits = Bits::of(id);
        let place = if bits.flag(6) {
            MmcSegmentPlace::First
        } else {
            MmcSegmentPlace::Later
        };
        Self::new(place, MmcSegmentCount::masked(bits.field(0, 6)), bytes)
    }
}
