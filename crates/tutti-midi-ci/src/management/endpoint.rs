//! Asking a device about its MIDI 2.0 port, and the answer (M2-101 §5.7 and §5.8, Tables 9 to 11).
//!
//! The only thing to ask for today is the port's Product Instance Id, a text such as a serial
//! number.

use tutti_midi_derive::WireEnum;
use tutti_midi1::U14;

use tutti_ump::stream::ProductInstanceId;

/// What an Inquiry: Endpoint asks for (M2-101 §5.7.1, Table 10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum Status {
    /// The Product Instance Id of the UMP Endpoint the device belongs to (`0x00`).
    #[wire(0x00)]
    ProductInstanceId,
}

/// The answer to an Inquiry: Endpoint: the data is the kind the question asked for (M2-101 §5.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Information {
    /// The Product Instance Id (§5.8.3.1): ASCII text of at most 42 bytes.
    ProductInstanceId(ProductInstanceId),
}

impl Information {
    /// Returns the question this answers.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::management::endpoint::{Information, Status};
    /// use tutti_ump::stream::ProductInstanceId;
    ///
    /// let id = ProductInstanceId::new("SN-0042").unwrap();
    /// assert_eq!(Information::ProductInstanceId(id).status(), Status::ProductInstanceId);
    /// ```
    #[must_use]
    pub fn status(&self) -> Status {
        match self {
            Self::ProductInstanceId(_) => Status::ProductInstanceId,
        }
    }

    /// Appends Status, Length of Following Information Data (14 bits, LSB
    /// first) and the data.
    pub(crate) fn encode_body(&self, out: &mut impl Extend<u8>) {
        out.extend([self.status().get()]);
        match self {
            Self::ProductInstanceId(id) => {
                let text = id.as_str().as_bytes();
                // An Instance Id is 42 bytes at most.
                out.extend(U14::from_len(text.len()).unwrap_or(U14::MAX).to_le_bytes());
                out.extend(text.iter().copied());
            }
        }
    }
}

#[cfg(test)]
mod tests;
