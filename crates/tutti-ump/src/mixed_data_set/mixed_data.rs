//! Mixed Data Sets (M2-104 section 7.9): a checked complete set, [`Packets`] that writes it as
//! chunks, and [`Assembler`] that reads chunks back into it.

mod end;

pub use end::{Identity, Validity, Writer, WriterError};

use core::iter::FusedIterator;
use core::num::NonZeroU16;

use super::MfrId;
use super::chunk::PAYLOAD_BYTES;
use super::chunk::{ChunkUmps, Header, Packet, Payload};
use crate::assembler::{CapacityError, Entry, RegionPool, Slot, Step};
use crate::{Group, Ump};
use tutti_midi1::data_types::U4;
use tutti_units::Losses;

/// A whole Mixed Data Set: who it is for, and its data.
///
/// To send one, build it and call [`packets`](Self::packets). An [`Assembler`] gives one back,
/// borrowing its buffer.
///
/// M2-104 section 7.9.
///
/// # Examples
///
/// See the example on [`Packets`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Message<'a> {
    /// The Group it travels on: one of 16 separate streams on a connection.
    pub group: Group,
    /// Which of the Group's 16 sets sent at the same time it is.
    pub mds_id: U4,
    /// Whose set it is (M2-104 section 7.10).
    pub manufacturer_id: MfrId,
    /// Which device it is for; `0xFFFF` calls every device.
    pub device_id: u16,
    /// Sub ID #1.
    pub sub_id_1: u16,
    /// Sub ID #2.
    pub sub_id_2: u16,
    /// The data of every chunk, joined, without padding.
    pub data: &'a [u8],
}

impl<'a> Message<'a> {
    /// Returns the packets of this set, cut into chunks of at most `chunk` payload packets.
    ///
    /// Returns `None` if that takes more than 65535 chunks, the most the chunk count can say.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Group;
    /// use tutti_ump::midi1::data_types::U4;
    /// use tutti_ump::midi1::sysex::ManufacturerId;
    /// use tutti_ump::mixed_data_set::{ChunkUmps, Message, MfrId};
    ///
    /// let data = [0; 1_000_000];
    /// let set = Message {
    ///     group: Group::MIN,
    ///     mds_id: U4::MIN,
    ///     manufacturer_id: MfrId::from(ManufacturerId::NON_COMMERCIAL),
    ///     device_id: 0xFFFF,
    ///     sub_id_1: 0,
    ///     sub_id_2: 0,
    ///     data: &data,
    /// };
    /// // 14 bytes a chunk would take 71 429 chunks: too many.
    /// assert!(set.packets(ChunkUmps::new(1).unwrap()).is_none());
    /// assert!(set.packets(ChunkUmps::new(2).unwrap()).is_some());
    /// ```
    #[must_use]
    pub fn packets(self, chunk: ChunkUmps) -> Option<Packets<'a>> {
        let total = u16::try_from(self.data.len().div_ceil(chunk.data_len()).max(1)).ok()?;
        Some(Packets {
            set: self,
            chunk_umps: chunk,
            total,
            last: total,
            chunk: 0,
            pending: &[],
            rest: self.data,
            header_due: true,
        })
    }
}

/// The packets that send one [`Message`], as an iterator of [`Ump`]s.
///
/// For each chunk it gives a header and then its payload packets. Every chunk but the last is
/// full. Chunks are numbered from 1, every header states the total, and the last chunk's number
/// equals it. An empty set is one header. Nothing is allocated. [`Assembler`] does the reverse.
///
/// M2-104 section 7.9.
///
/// # Examples
///
/// ```
/// use tutti_ump::Group;
/// use tutti_ump::midi1::data_types::U4;
/// use tutti_ump::midi1::sysex::ManufacturerId;
/// use tutti_ump::mixed_data_set::{ChunkUmps, Message, MfrId};
///
/// let set = Message {
///     group: Group::MIN,
///     mds_id: U4::new(3).unwrap(),
///     manufacturer_id: MfrId::from(ManufacturerId::NON_COMMERCIAL),
///     device_id: 0xFFFF,
///     sub_id_1: 0,
///     sub_id_2: 0,
///     data: &[7; 30],
/// };
/// // 14 bytes to a payload packet: a header and three packets, in one chunk.
/// assert_eq!(set.packets(ChunkUmps::new(8).unwrap()).unwrap().len(), 4);
/// // Two packets to a chunk: two chunks, five packets.
/// assert_eq!(set.packets(ChunkUmps::new(2).unwrap()).unwrap().len(), 5);
/// ```
#[derive(Clone, Debug)]
pub struct Packets<'a> {
    set: Message<'a>,
    /// The most payload UMPs of a chunk.
    chunk_umps: ChunkUmps,
    total: u16,
    /// The number of the last chunk this writes.
    last: u16,
    /// The number of the chunk whose header was last written; 0 before any.
    chunk: u16,
    /// The data of the current chunk not yet written.
    pending: &'a [u8],
    /// The data of the chunks after the current one.
    rest: &'a [u8],
    header_due: bool,
}

impl Iterator for Packets<'_> {
    type Item = Ump;

    fn next(&mut self) -> Option<Ump> {
        if self.header_due {
            if self.chunk == self.last {
                return None;
            }
            self.chunk = self.chunk.wrapping_add(1);
            let (this, number_of_valid_bytes, rest) = self.chunk_umps.take(self.rest);
            self.pending = this;
            self.rest = rest;
            self.header_due = this.is_empty();
            return Some(Ump::from(crate::Message::MixedDataSet(
                self.set.group,
                Packet::Header(Header {
                    mds_id: self.set.mds_id,
                    number_of_valid_bytes,
                    chunks: NonZeroU16::new(self.total),
                    number_of_this_chunk: NonZeroU16::new(self.chunk),
                    manufacturer_id: self.set.manufacturer_id,
                    device_id: self.set.device_id,
                    sub_id_1: self.set.sub_id_1,
                    sub_id_2: self.set.sub_id_2,
                }),
            )));
        }
        let (bytes, rest) = self.pending.split_at(self.pending.len().min(PAYLOAD_BYTES));
        self.pending = rest;
        self.header_due = rest.is_empty();
        let mut padded = [0u8; PAYLOAD_BYTES];
        padded[..bytes.len()].copy_from_slice(bytes);
        Some(Ump::from(crate::Message::MixedDataSet(
            self.set.group,
            Packet::Payload(Payload {
                mds_id: self.set.mds_id,
                bytes: padded,
            }),
        )))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let headers = usize::from(self.last - self.chunk);
        let n = headers
            + self.pending.len().div_ceil(PAYLOAD_BYTES)
            + self.rest.len().div_ceil(PAYLOAD_BYTES);
        (n, Some(n))
    }
}

impl ExactSizeIterator for Packets<'_> {}
impl FusedIterator for Packets<'_> {}

/// A set that is being collected, its data in the entry's region.
#[derive(Clone, Copy, Debug)]
struct Open {
    manufacturer_id: MfrId,
    device_id: u16,
    sub_id_1: u16,
    sub_id_2: u16,
    /// The number of the chunk last accepted.
    chunk: u16,
    /// Data bytes kept in the region.
    len: usize,
    /// Payload UMPs of the current chunk still to come.
    umps: u16,
    /// Data bytes of the current chunk still to come.
    data_left: u16,
    /// Whether the current chunk is the set's last.
    ends: bool,
}

/// What is left of a set that was dropped and counted: its remaining UMPs are
/// skipped.
#[derive(Clone, Copy, Debug)]
struct Skip {
    /// Payload UMPs of the current chunk still to come.
    skip: u16,
    /// Whether the current chunk is the set's last.
    ends: bool,
}

/// Joins arriving Mixed Data Set packets back into whole sets.
///
/// Give [`push`](Self::push) every packet of the stream. A completed [`Message`] borrows the
/// assembler until the next `push`. The assembler works in a buffer you provide, and never grows
/// it or allocates.
///
/// # Examples
///
/// ```
/// use tutti_ump::Group;
/// use tutti_ump::assembler::Step;
/// use tutti_ump::midi1::data_types::U4;
/// use tutti_ump::midi1::sysex::ManufacturerId;
/// use tutti_ump::mixed_data_set::{Assembler, ChunkUmps, Message, MfrId};
///
/// let set = Message {
///     group: Group::MIN,
///     mds_id: U4::new(1).unwrap(),
///     manufacturer_id: MfrId::from(ManufacturerId::NON_COMMERCIAL),
///     device_id: 0xFFFF,
///     sub_id_1: 1,
///     sub_id_2: 2,
///     data: b"a mixed data set of 33 bytes....!",
/// };
/// let mut assembler = Assembler::new([0u8; 64], 64, 1).unwrap();
/// let mut done = 0;
/// for ump in set.packets(ChunkUmps::new(1).unwrap()).unwrap() {
///     if let Step::Complete(whole) = assembler.push(ump) {
///         assert_eq!(whole, set);
///         done += 1;
///     }
/// }
/// assert_eq!(done, 1);
/// ```
///
/// # Which packets make a set
///
/// A set is told apart by its MDS ID and Group. Other packets between its own end nothing
/// (M2-104 section 7.9.1).
///
/// Its chunks are numbered 1, 2, 3 and so on. Each is a header and then the number of payload
/// packets its size says
/// ([`ValidBytes::payload_umps`](crate::mixed_data_set::ValidBytes::payload_umps)).
///
/// The set ends at the chunk whose number equals the chunk count in its header. While headers
/// give no count (`None`), it goes on until one states a count equal to its own number.
///
/// The delivered ids are those of the first chunk. The specification does not say a later header
/// repeats them, so a different one is not an error.
///
/// # Lost sets
///
/// Each lost set is counted once in [`losses`](Self::losses), and is never delivered cut short.
/// A set is dropped when:
///
/// - a chunk number is not the next one, or is above the count the header gives;
/// - the next header comes before a chunk's packets are all in, or a payload packet comes
///   after them;
/// - a header numbered 1 begins a new set under the same ID;
/// - a chunk is numbered zero, which says the data is unverified;
/// - the data is over `max_payload` bytes, or there is no free slot.
///
/// A payload packet, or a header not numbered 1, with no open set is also a lost set. What
/// follows is skipped until a header numbered 1, or one that ends the set.
///
/// At most `simultaneous` sets are open at once. A lost set still being skipped also takes a
/// slot, until a new set needs it. With every slot holding an open set, each packet of a further
/// set is counted, so `losses` can exceed the number of sets lost.
#[derive(Debug)]
pub struct Assembler<B> {
    /// One region per open set, the region's slot naming the set.
    pool: RegionPool<B, Entry<U4, Slot<Open, Skip>>>,
}

impl<B: AsRef<[u8]> + AsMut<[u8]>> Assembler<B> {
    /// Creates an assembler over your `buffer`.
    ///
    /// It takes sets of up to `max_payload` data bytes, with up to `simultaneous` open at once.
    ///
    /// # Errors
    ///
    /// Returns a [`CapacityError`] if `simultaneous` is more than 16, or if `buffer` is shorter
    /// than `simultaneous * max_payload` bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::mixed_data_set::Assembler;
    ///
    /// assert!(Assembler::new([0; 64], 32, 2).is_ok());
    /// assert!(Assembler::new([0; 64], 32, 3).is_err());
    /// ```
    pub fn new(buffer: B, max_payload: usize, simultaneous: usize) -> Result<Self, CapacityError> {
        let pool = RegionPool::new(
            buffer,
            max_payload,
            simultaneous,
            |e: &Entry<U4, Slot<Open, Skip>>| {
                e.lost(|open| Skip {
                    skip: open.umps,
                    ends: open.ends,
                })
            },
        )?;
        Ok(Self { pool })
    }

    /// Returns the buffer size, in bytes, for `simultaneous` open sets of `max_payload` bytes.
    ///
    /// # Panics
    ///
    /// Panics if the product overflows `usize` and overflow checks are on.
    ///
    /// # Examples
    ///
    /// Sizing the buffer for two sets of 1024 bytes:
    ///
    /// ```
    /// use tutti_ump::mixed_data_set::Assembler;
    ///
    /// let room = Assembler::<Vec<u8>>::buffer_len(1024, 2);
    /// assert_eq!(room, 2048);
    /// assert!(Assembler::new(vec![0; room], 1024, 2).is_ok());
    /// ```
    ///
    /// # Examples
    ///
    /// Sizing the buffer for two sets of 1024 bytes:
    ///
    /// ```
    /// use tutti_ump::mixed_data_set::Assembler;
    ///
    /// let room = Assembler::<Vec<u8>>::buffer_len(1024, 2);
    /// assert_eq!(room, 2048);
    /// assert!(Assembler::new(vec![0; room], 1024, 2).is_ok());
    /// ```
    #[must_use]
    pub const fn buffer_len(max_payload: usize, simultaneous: usize) -> usize {
        max_payload * simultaneous
    }

    /// Returns how many sets have been lost since this assembler was made.
    ///
    /// See [Lost sets](Self#lost-sets) and [the rules every assembler follows](crate::assembler).
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.pool.losses()
    }

    /// Drops every open set and counts each one. The rest of each is skipped.
    ///
    /// Call it when packets were lost before reaching you, or when whatever reads the sets was
    /// reset.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Group;
    /// use tutti_ump::midi1::data_types::U4;
    /// use tutti_ump::midi1::sysex::ManufacturerId;
    /// use tutti_ump::mixed_data_set::{Assembler, ChunkUmps, Message, MfrId};
    ///
    /// let set = Message {
    ///     group: Group::MIN,
    ///     mds_id: U4::MIN,
    ///     manufacturer_id: MfrId::from(ManufacturerId::NON_COMMERCIAL),
    ///     device_id: 0xFFFF,
    ///     sub_id_1: 0,
    ///     sub_id_2: 0,
    ///     data: &[1; 20],
    /// };
    /// let mut assembler = Assembler::new([0; 64], 64, 1).unwrap();
    /// let header = set.packets(ChunkUmps::new(4).unwrap()).unwrap().next().unwrap();
    /// assembler.push(header);
    /// assembler.reset();
    /// assert_eq!(assembler.losses(), tutti_units::Losses::lost(1));
    /// ```
    pub fn reset(&mut self) {
        self.pool.reset();
    }

    /// Takes the next packet of the stream, of any kind. Never allocates.
    ///
    /// It answers [`Step::Ignored`] to anything but a Mixed Data Set, including SysEx 8.
    ///
    /// # Examples
    ///
    /// See the example on [`Assembler`].
    pub fn push(&mut self, ump: Ump) -> Step<Message<'_>> {
        match ump.decode() {
            Ok(crate::Message::MixedDataSet(group, Packet::Header(h))) => self.header(group, h),
            Ok(crate::Message::MixedDataSet(group, Packet::Payload(Payload { mds_id, bytes }))) => {
                self.payload(group, mds_id, &bytes)
            }
            _ => Step::Ignored,
        }
    }

    fn find(&self, group: Group, mds_id: U4) -> Option<usize> {
        self.pool.find_key(group, mds_id)
    }

    /// Set `i` is dropped: counted if it was being collected, then skipped.
    fn discard(&mut self, i: usize, group: Group, h: &Header, count: bool) {
        if count {
            self.pool.count_drop();
        }
        self.skip(
            i,
            group,
            h.mds_id,
            h.number_of_valid_bytes.payload_umps(),
            ends(h),
        );
    }

    /// Set `i` skips the next `skip` payload UMPs, and its `ends` says whether
    /// the chunk is the set's last: with none to skip and the set ended, the
    /// region is free.
    fn skip(&mut self, i: usize, group: Group, mds_id: U4, skip: u16, ends: bool) {
        if skip == 0 && ends {
            self.pool.clear(i);
        } else {
            self.pool
                .set_key(i, group, mds_id, Slot::Discarding(Skip { skip, ends }));
        }
    }

    fn header(&mut self, group: Group, h: Header) -> Step<Message<'_>> {
        let first = h.number_of_this_chunk == Some(NonZeroU16::MIN);
        let Some(i) = self.find(group, h.mds_id) else {
            // No open set: only chunk 1 begins one.
            if first {
                if let Some(i) = self.pool.reclaimable() {
                    return self.begin(i, group, &h);
                }
                self.pool.count_drop();
            } else if let Some(i) = self.pool.free() {
                self.discard(i, group, &h, h.number_of_this_chunk.is_some());
            } else if h.number_of_this_chunk.is_some() {
                self.pool.count_drop();
            }
            return Step::Consumed;
        };
        let Some(Entry { slot, .. }) = self.pool.slot(i) else {
            return Step::Consumed;
        };
        match slot {
            Slot::Discarding(_) if first => self.begin(i, group, &h),
            Slot::Discarding(_) => {
                self.discard(i, group, &h, false);
                Step::Consumed
            }
            Slot::Assembling(_) if first => {
                self.pool.count_drop();
                self.begin(i, group, &h)
            }
            Slot::Assembling(open) => {
                let in_order = h
                    .number_of_this_chunk
                    .filter(|n| open.umps == 0 && n.get() == open.chunk.wrapping_add(1));
                let past_end = matches!(
                    (h.chunks, h.number_of_this_chunk),
                    (Some(total), Some(n)) if n > total
                );
                match in_order {
                    Some(n) if !past_end => self.accept(i, group, &h, open, n),
                    _ => {
                        self.discard(i, group, &h, true);
                        Step::Consumed
                    }
                }
            }
        }
    }

    /// A set begins with chunk 1 in free entry `i`.
    fn begin(&mut self, i: usize, group: Group, h: &Header) -> Step<Message<'_>> {
        let open = Open {
            manufacturer_id: h.manufacturer_id,
            device_id: h.device_id,
            sub_id_1: h.sub_id_1,
            sub_id_2: h.sub_id_2,
            chunk: 0,
            len: 0,
            umps: 0,
            data_left: 0,
            ends: false,
        };
        self.accept(i, group, h, open, NonZeroU16::MIN)
    }

    /// Chunk `h`, numbered `n`, follows `open`'s: take its header in.
    fn accept(
        &mut self,
        i: usize,
        group: Group,
        h: &Header,
        mut open: Open,
        n: NonZeroU16,
    ) -> Step<Message<'_>> {
        open.chunk = n.get();
        open.umps = h.number_of_valid_bytes.payload_umps();
        open.data_left = h.number_of_valid_bytes.data_len();
        open.ends = ends(h);
        self.pool
            .set_key(i, group, h.mds_id, Slot::Assembling(open));
        if open.umps == 0 && open.ends {
            return self.deliver(i);
        }
        Step::Consumed
    }

    fn payload(&mut self, group: Group, mds_id: U4, bytes: &[u8; 14]) -> Step<Message<'_>> {
        let Some(i) = self.find(group, mds_id) else {
            // A payload UMP with no header before it.
            self.pool.count_drop();
            if let Some(i) = self.pool.free() {
                self.pool.set_key(
                    i,
                    group,
                    mds_id,
                    Slot::Discarding(Skip {
                        skip: 0,
                        ends: false,
                    }),
                );
            }
            return Step::Consumed;
        };
        let Some(Entry { slot, .. }) = self.pool.slot(i) else {
            return Step::Consumed;
        };
        match slot {
            Slot::Discarding(Skip { skip, ends }) => {
                self.skip(i, group, mds_id, skip.saturating_sub(1), ends);
                Step::Consumed
            }
            Slot::Assembling(mut open) => {
                let take = usize::from(open.data_left).min(PAYLOAD_BYTES);
                if open.umps == 0 || open.len + take > self.pool.region_len() {
                    // Past the chunk's payload, or past the buffer.
                    self.pool.count_drop();
                    let skip = open.umps.saturating_sub(1);
                    self.skip(i, group, mds_id, skip, open.ends && open.umps != 0);
                    return Step::Consumed;
                }
                let len = open.len;
                self.pool.region_mut(i)[len..len + take].copy_from_slice(&bytes[..take]);
                open.len += take;
                open.umps -= 1;
                open.data_left -= take as u16;
                self.pool.set_key(i, group, mds_id, Slot::Assembling(open));
                if open.umps == 0 && open.ends {
                    return self.deliver(i);
                }
                Step::Consumed
            }
        }
    }

    /// Entry `i`'s set is whole: free it and hand it on.
    fn deliver(&mut self, i: usize) -> Step<Message<'_>> {
        let Some(Entry {
            group,
            key: mds_id,
            slot: Slot::Assembling(open),
        }) = self.pool.take(i)
        else {
            return Step::Consumed;
        };
        let data = &self.pool.region(i)[..open.len];
        Step::Complete(Message {
            group,
            mds_id,
            manufacturer_id: open.manufacturer_id,
            device_id: open.device_id,
            sub_id_1: open.sub_id_1,
            sub_id_2: open.sub_id_2,
            data,
        })
    }
}

/// Whether chunk `h` is the set's last: its number equals the chunk count it
/// declares (section 7.9), or it is numbered zero (section 7.9.1).
fn ends(h: &Header) -> bool {
    match (h.number_of_this_chunk, h.chunks) {
        (None, _) => true,
        (Some(n), Some(total)) => n == total,
        (Some(_), None) => false,
    }
}
