//! Ending a data set before its end, and writing one whose length is not known (M2-104
//! sections 7.9 and 7.9.1).

use tutti_midi1::data_types::U4;

use super::Packets;
use crate::Group;
use crate::mixed_data_set::{ChunkUmps, MfrId};

/// The longest chunk: 4094 payload packets, the most a 16-bit byte count declares.
const LONGEST: ChunkUmps = ChunkUmps::new(4094).unwrap();

/// Whether the data already sent of a set is good, for a set that ends early.
///
/// The receiver is told by the number on the last chunk (M2-104 section 7.9.1). See
/// [`Packets::end_early`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Validity {
    /// What was sent is good: the set ends with a count, and the receiver keeps the data.
    Known,
    /// It may not be: the last chunk is numbered zero, and the receiver drops the data.
    Unknown,
}

/// What names a data set: where it goes, and the fields every chunk header repeats.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Identity {
    /// The Group.
    pub group: Group,
    /// Which of the sixteen sets open at once on the Group this is.
    pub mds_id: U4,
    /// Whose data it is.
    pub manufacturer_id: MfrId,
    /// The device meant, `0xFFFF` for all.
    pub device_id: u16,
    /// The first sub-id.
    pub sub_id_1: u16,
    /// The second sub-id.
    pub sub_id_2: u16,
}

/// A chunk cannot be written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum WriterError {
    /// The data is longer than one chunk holds, 57 316 bytes.
    #[error("the data is longer than a chunk can carry")]
    TooLong,
    /// Only the number of the last chunk is left: end the set with [`Writer::finish`].
    #[error("only the last chunk number is left")]
    OutOfNumbers,
}

impl Packets<'_> {
    /// Ends this data set now, returning the packets that close it (M2-104 section 7.9.1).
    ///
    /// Call it in place of the rest of the iteration when the data cannot be completed. With
    /// [`Validity::Known`] the chunk already begun is finished, since its header gave its
    /// size, and one header-only chunk carries the new count. With [`Validity::Unknown`] a
    /// header-only chunk numbered zero goes out at once.
    ///
    /// A set of which nothing was written, or all of it, closes with no packets.
    ///
    /// # Examples
    ///
    /// A source fails after the first of two chunks:
    ///
    /// ```
    /// use tutti_ump::Group;
    /// use tutti_ump::midi1::data_types::U4;
    /// use tutti_ump::midi1::sysex::ManufacturerId;
    /// use tutti_ump::mixed_data_set::{ChunkUmps, Message, MfrId, Validity};
    ///
    /// let set = Message {
    ///     group: Group::MIN,
    ///     mds_id: U4::MIN,
    ///     manufacturer_id: MfrId::from(ManufacturerId::NON_COMMERCIAL),
    ///     device_id: 0xFFFF,
    ///     sub_id_1: 0,
    ///     sub_id_2: 0,
    ///     data: &[7; 28],
    /// };
    /// let mut packets = set.packets(ChunkUmps::new(1).unwrap()).unwrap();
    /// // The first chunk is a header and one payload packet.
    /// assert_eq!(packets.by_ref().take(2).count(), 2);
    /// assert_eq!(packets.end_early(Validity::Known).count(), 1);
    /// ```
    #[must_use = "the closing packets are the ones returned"]
    pub fn end_early(mut self, validity: Validity) -> Self {
        let begun = self.chunk != 0;
        let finished = self.header_due && self.chunk == self.last;
        self.rest = &[];
        if !begun || finished {
            self.pending = &[];
            self.header_due = true;
            self.last = self.chunk;
            return self;
        }
        match validity {
            // The chunk under way is the last, or one header-only chunk follows it.
            Validity::Known if self.chunk < self.last => {
                self.last = self.chunk + 1;
                self.total = self.last;
            }
            Validity::Known => {}
            Validity::Unknown => set_chunk_number_zero(&mut self),
        }
        self
    }
}

/// Makes `packets` write one header-only chunk numbered zero and nothing else.
fn set_chunk_number_zero(packets: &mut Packets<'_>) {
    packets.pending = &[];
    packets.rest = &[];
    packets.header_due = true;
    // The header's number is `chunk + 1`, which wraps to 0, the absent number.
    packets.chunk = u16::MAX;
    packets.last = 0;
}

/// Writes a data set whose length is not known, one chunk at a time (M2-104 section 7.9).
///
/// Its chunks state a count of zero, and the one [`finish`](Self::finish) writes states the
/// real one. Send all the packets of a chunk before asking for the next. It allocates nothing.
///
/// For data you have whole, use [`Message::packets`](super::Message::packets).
///
/// # Examples
///
/// Two chunks of a stream:
///
/// ```
/// use tutti_ump::Group;
/// use tutti_ump::midi1::data_types::U4;
/// use tutti_ump::midi1::sysex::ManufacturerId;
/// use tutti_ump::mixed_data_set::{Identity, MfrId, Writer};
///
/// let identity = Identity {
///     group: Group::MIN,
///     mds_id: U4::MIN,
///     manufacturer_id: MfrId::from(ManufacturerId::NON_COMMERCIAL),
///     device_id: 0xFFFF,
///     sub_id_1: 0,
///     sub_id_2: 0,
/// };
/// let mut writer = Writer::new(identity);
/// assert_eq!(writer.chunk(&[1; 14]).unwrap().count(), 2);
/// assert_eq!(writer.finish(&[2; 14]).unwrap().count(), 2);
/// ```
#[derive(Debug)]
pub struct Writer {
    identity: Identity,
    /// The chunks written.
    written: u16,
}

impl Writer {
    /// Creates the writer of the set `identity` names. See [`Writer`] for an example.
    #[must_use]
    pub const fn new(identity: Identity) -> Self {
        Self {
            identity,
            written: 0,
        }
    }

    /// Returns the packets of the next chunk, carrying `data`. See [`Writer`] for an example.
    ///
    /// # Errors
    ///
    /// Returns [`WriterError`] if `data` does not fit one chunk, or if only the number of the
    /// last chunk is left. Nothing is written then.
    pub fn chunk<'a>(&mut self, data: &'a [u8]) -> Result<Packets<'a>, WriterError> {
        if self.written >= u16::MAX - 1 {
            return Err(WriterError::OutOfNumbers);
        }
        fits(data)?;
        let packets = self.packets(data, 0);
        self.written += 1;
        Ok(packets)
    }

    /// Returns the packets of the last chunk, carrying `data`, which may be empty. It states
    /// the count. See [`Writer`] for an example.
    ///
    /// # Errors
    ///
    /// Returns [`WriterError::TooLong`] with the writer if `data` does not fit one chunk, so
    /// that the set can still be closed.
    pub fn finish(self, data: &[u8]) -> Result<Packets<'_>, (Self, WriterError)> {
        if let Err(error) = fits(data) {
            return Err((self, error));
        }
        // `chunk` leaves this number free.
        Ok(self.packets(data, self.written + 1))
    }

    /// Returns the packets that close the set when its data cannot be completed (M2-104
    /// section 7.9.1): none if no chunk was written, else one header-only chunk.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Group;
    /// use tutti_ump::midi1::data_types::U4;
    /// use tutti_ump::midi1::sysex::ManufacturerId;
    /// use tutti_ump::mixed_data_set::{Identity, MfrId, Validity, Writer};
    ///
    /// let identity = Identity {
    ///     group: Group::MIN,
    ///     mds_id: U4::MIN,
    ///     manufacturer_id: MfrId::from(ManufacturerId::NON_COMMERCIAL),
    ///     device_id: 0xFFFF,
    ///     sub_id_1: 0,
    ///     sub_id_2: 0,
    /// };
    /// let mut writer = Writer::new(identity);
    /// writer.chunk(&[1; 14]).unwrap().for_each(drop);
    /// assert_eq!(writer.end_early(Validity::Known).count(), 1);
    /// ```
    #[must_use = "the closing packets are the ones returned"]
    pub fn end_early(self, validity: Validity) -> Packets<'static> {
        let number = self.written + 1;
        let mut packets = self.packets(&[], 0);
        match validity {
            _ if self.written == 0 => packets.last = packets.chunk,
            Validity::Known => packets.total = number,
            Validity::Unknown => set_chunk_number_zero(&mut packets),
        }
        packets
    }

    /// The one chunk after those written, stating a count of `total` (0: unknown).
    fn packets<'a>(&self, data: &'a [u8], total: u16) -> Packets<'a> {
        let Identity {
            group,
            mds_id,
            manufacturer_id,
            device_id,
            sub_id_1,
            sub_id_2,
        } = self.identity;
        Packets {
            set: super::Message {
                group,
                mds_id,
                manufacturer_id,
                device_id,
                sub_id_1,
                sub_id_2,
                data,
            },
            chunk_umps: LONGEST,
            total,
            last: self.written + 1,
            chunk: self.written,
            pending: &[],
            rest: data,
            header_due: true,
        }
    }
}

fn fits(data: &[u8]) -> Result<(), WriterError> {
    if data.len() > LONGEST.data_len() {
        return Err(WriterError::TooLong);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
