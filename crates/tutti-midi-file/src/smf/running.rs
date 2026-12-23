//! Running status in a track chunk (SMF 1.0 section 3), one rule for the reader
//! and the writer.
//!
//! A channel message may leave out its status byte when it equals the previous
//! event's; a sysex or meta event cancels the running status. The rule is a
//! file's own: `tutti_midi1::data_format::Parser` reads a stream, in which the
//! status survives real-time bytes, and a track chunk has none (`F1` to `F6` and
//! `F8` to `FE` are undefined there).

/// The status byte a channel message may be left out for: that of the last
/// event when it was a channel message.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct RunningStatus(Option<u8>);

impl RunningStatus {
    /// The running status after a channel event of `status`.
    pub(crate) const fn after_channel(status: u8) -> Self {
        Self(Some(status))
    }

    /// The running status after any other event: none.
    pub(crate) const CANCELLED: Self = Self(None);

    /// Whether `byte` is a status byte: its top bit is set.
    pub(crate) const fn is_status(byte: u8) -> bool {
        byte & 0x80 != 0
    }

    /// The status of the event whose first byte after its delta is `first`: the
    /// byte itself when it is a status, else the running status, `None` when
    /// none runs.
    pub(crate) fn status_of(self, first: u8) -> Option<u8> {
        if Self::is_status(first) {
            Some(first)
        } else {
            self.0
        }
    }

    /// The bytes of a channel message `bytes` (status first) a file holds
    /// after this status, which it leaves out when it is the running one, and
    /// the status after them.
    pub(crate) fn elide(self, bytes: &[u8]) -> (&[u8], Self) {
        let status = bytes.first().copied();
        let elided = usize::from(status.is_some() && status == self.0);
        (&bytes[elided..], Self(status))
    }
}

#[cfg(test)]
mod tests;
