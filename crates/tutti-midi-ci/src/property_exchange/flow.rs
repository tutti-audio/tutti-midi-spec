//! The kinds of exchange and the six messages that carry chunks (M2-101 §8, Appendix E).

use tutti_midi_derive::WireEnum;
use tutti_midi1::U7;

/// The kind of exchange, named by the sub-ID#2 of its question (M2-101 §8).
///
/// A "yes" or "no" names the exchange by that number, whichever side sends it (M2-103 §12.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum Transaction {
    /// Read a setting (`0x34`).
    #[wire(0x34)]
    Get,
    /// Change a setting (`0x36`).
    #[wire(0x36)]
    Set,
    /// Ask to be told of changes (`0x38`).
    #[wire(0x38)]
    Subscription,
}

/// One of the six messages that carry chunks: a question or its answer, of one [`Transaction`].
///
/// Capabilities and Notify messages are not cut into chunks (M2-101 §8.3.2).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::property_exchange::{MessageKind, Transaction};
///
/// let reply = MessageKind::new(Transaction::Get, true);
/// assert_eq!(reply, MessageKind::GET_REPLY);
/// assert_eq!(reply.sub_id2().get(), 0x35);
/// assert_eq!(MessageKind::from_sub_id2(reply.sub_id2()), Some(reply));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MessageKind {
    /// The exchange.
    pub transaction: Transaction,
    /// Whether it is the answer, not the question.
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

    /// Creates the question of `transaction`, or its answer if `reply`.
    ///
    /// See the [`MessageKind`] example.
    #[must_use]
    pub const fn new(transaction: Transaction, reply: bool) -> Self {
        Self { transaction, reply }
    }

    /// Returns the kind a sub-ID#2 names, or `None`.
    ///
    /// See the [`MessageKind`] example.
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

    /// Returns the sub-ID#2.
    ///
    /// See the [`MessageKind`] example.
    #[must_use]
    pub const fn sub_id2(self) -> U7 {
        // A reply is the inquiry's number plus one (Appendix E).
        U7::masked(self.transaction.get() + self.reply as u8)
    }
}

#[cfg(test)]
mod tests;
