//! The Property Exchange transactions and the six chunked messages of them (M2-101
//! §8, Appendix E).

use tutti_midi_derive::WireEnum;
use tutti_midi1::U7;

/// A Property Exchange transaction, by the sub-ID#2 of its inquiry (M2-101 §8).
///
/// An ACK or a NAK names its transaction by that sub-ID#2, whichever side of the
/// transaction sends it (M2-103 §12.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum Transaction {
    /// Get Property Data, `0x34`.
    #[wire(0x34)]
    Get,
    /// Set Property Data, `0x36`.
    #[wire(0x36)]
    Set,
    /// Subscription, `0x38`.
    #[wire(0x38)]
    Subscription,
}

/// A message that carries Header Data and Property Data in chunks: an inquiry
/// of an Initiator or the reply of a Responder, of one [`Transaction`].
///
/// A Capabilities message has no header and a Notify message has no Property
/// Data, so neither is chunked (M2-101 §8.3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MessageKind {
    /// The transaction it belongs to.
    pub transaction: Transaction,
    /// Whether it is the Responder's reply and not the Initiator's inquiry.
    pub reply: bool,
}

impl MessageKind {
    /// Inquiry: Get Property Data, `0x34`.
    pub const GET_INQUIRY: Self = Self::new(Transaction::Get, false);
    /// Reply to Get Property Data, `0x35`.
    pub const GET_REPLY: Self = Self::new(Transaction::Get, true);
    /// Inquiry: Set Property Data, `0x36`.
    pub const SET_INQUIRY: Self = Self::new(Transaction::Set, false);
    /// Reply to Set Property Data, `0x37`.
    pub const SET_REPLY: Self = Self::new(Transaction::Set, true);
    /// Subscription, `0x38`.
    pub const SUBSCRIPTION_INQUIRY: Self = Self::new(Transaction::Subscription, false);
    /// Reply to Subscription, `0x39`.
    pub const SUBSCRIPTION_REPLY: Self = Self::new(Transaction::Subscription, true);

    /// The inquiry of `transaction`, or with `reply` its reply.
    #[must_use]
    pub const fn new(transaction: Transaction, reply: bool) -> Self {
        Self { transaction, reply }
    }

    /// The kind a sub-ID#2 names, or `None` for any other.
    #[must_use]
    pub const fn from_sub_id2(sub_id2: U7) -> Option<Self> {
        match sub_id2.get() {
            0x34 => Some(Self::GET_INQUIRY),
            0x35 => Some(Self::GET_REPLY),
            0x36 => Some(Self::SET_INQUIRY),
            0x37 => Some(Self::SET_REPLY),
            0x38 => Some(Self::SUBSCRIPTION_INQUIRY),
            0x39 => Some(Self::SUBSCRIPTION_REPLY),
            _ => None,
        }
    }

    /// The sub-ID#2.
    #[must_use]
    pub const fn sub_id2(self) -> U7 {
        // A reply is the inquiry's number plus one (Appendix E).
        U7::masked(self.transaction.get() + self.reply as u8)
    }
}

#[cfg(test)]
mod tests;
