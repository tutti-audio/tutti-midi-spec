//! The Notation Information writer: a [`Message`] as the bytes after the Real Time header,
//! the inverse of the reader field for field.

use super::{Message, TimeSignature};
use crate::bits::count_byte;
use crate::universal;

impl universal::Payload {
    /// `03 <sub-ID#2> ...`.
    pub(crate) fn put_notation(&mut self, message: &Message) {
        self.put_all([0x03]);
        match message {
            Message::BarNumber(bar) => {
                self.put_all([0x01]);
                self.put_u14_lsb_first(bar.raw());
            }
            Message::TimeSignatureImmediate(signature) => self.put_signature(0x02, signature),
            Message::TimeSignatureDelayed(signature) => self.put_signature(0x42, signature),
        }
    }

    fn put_signature(&mut self, sub_id: u8, signature: &TimeSignature) {
        self.put_all([sub_id]);
        // `ln`: four bytes and two a further pair, at most 126.
        self.put_u7(count_byte(4 + 2 * signature.additional().len()));
        self.put_u7s([signature.meter.numerator, signature.meter.denominator]);
        self.put_u7s([
            signature.clocks_per_click,
            signature.thirty_seconds_per_quarter,
        ]);
        for pair in signature.additional() {
            self.put_u7s([pair.numerator, pair.denominator]);
        }
    }
}
