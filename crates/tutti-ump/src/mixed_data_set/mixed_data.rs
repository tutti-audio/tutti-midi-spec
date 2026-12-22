//! Mixed Data Sets (M2-104 section 7.9): the fields of a chunk header as
//! types, a checked complete set, [`Packets`] that writes it as
//! chunks, and [`Assembler`] that reads chunks back into it.

use core::iter::FusedIterator;
use core::num::NonZeroU16;

use super::MfrId;
use super::chunk::PAYLOAD_BYTES;
use super::chunk::{ChunkUmps, Header, Packet, Payload};
use crate::assembler::{CapacityError, Entry, RegionPool, Slot, Step};
use crate::{Group, Ump};
use tutti_midi1::data_types::U4;
use tutti_units::Losses;

/// A complete Mixed Data Set Message (section 7.9): its Group, MDS ID, Manufacturer ID, Device ID,
/// Sub IDs and data bytes.
///
/// A sender builds one and writes it with [`packets`](Self::packets); the
/// [`Assembler`] hands one back, borrowing its buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Message<'a> {
    /// The Group it travels on.
    pub group: Group,
    /// Which of the Group's 16 simultaneous sets it is.
    pub mds_id: U4,
    /// The 16-bit Manufacturer ID (section 7.10).
    pub manufacturer_id: MfrId,
    /// The Device ID; `0xFFFF` calls every device.
    pub device_id: u16,
    /// Sub ID #1.
    pub sub_id_1: u16,
    /// Sub ID #2.
    pub sub_id_2: u16,
    /// The data: the payload of every chunk, joined, without padding.
    pub data: &'a [u8],
}

impl<'a> Message<'a> {
    /// Returns an iterator over the packets of this set, cut into chunks of at most `chunk`
    /// payload packets: see [`Packets`]. Returns `None` if that would need more than 65535
    /// chunks, the most a 16-bit chunk count names.
    #[must_use]
    pub fn packets(self, chunk: ChunkUmps) -> Option<Packets<'a>> {
        let total = u16::try_from(self.data.len().div_ceil(chunk.data_len()).max(1)).ok()?;
        Some(Packets {
            set: self,
            chunk_umps: chunk,
            total,
            chunk: 0,
            pending: &[],
            rest: self.data,
            header_due: true,
        })
    }
}

/// The UMPs of a [`Message`] (section 7.9): for each chunk a header and
/// its payload UMPs, built by [`Message::packets`].
///
/// Every chunk but the last carries the full payload of its UMPs. The chunks
/// are numbered from 1, each header states the set's chunk count (never
/// unknown), and the last chunk's number equals it, which ends the set. An
/// empty set is one header-only chunk. Nothing is allocated.
/// [`Assembler`] is the inverse.
///
/// ```
/// use tutti_ump::Group;
/// use tutti_ump::midi1::data_types::U4;
/// use tutti_ump::midi1::sysex::ManufacturerId;
/// use tutti_ump::mixed_data_set::{ChunkUmps, MfrId, Message};
///
/// let set = Message {
///     group: Group::new(0).unwrap(),
///     mds_id: U4::new(3).unwrap(),
///     manufacturer_id: MfrId::from(ManufacturerId::NON_COMMERCIAL),
///     device_id: 0xFFFF,
///     sub_id_1: 0,
///     sub_id_2: 0,
///     data: &[7; 30],
/// };
/// // Fourteen bytes to a payload UMP: three UMPs and a header, in one chunk.
/// assert_eq!(set.packets(ChunkUmps::new(8).unwrap()).unwrap().len(), 4);
/// // Two payload UMPs to a chunk: two chunks, five UMPs.
/// assert_eq!(set.packets(ChunkUmps::new(2).unwrap()).unwrap().len(), 5);
/// ```
#[derive(Clone, Debug)]
pub struct Packets<'a> {
    set: Message<'a>,
    /// The most payload UMPs of a chunk.
    chunk_umps: ChunkUmps,
    total: u16,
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
            if self.chunk == self.total {
                return None;
            }
            self.chunk += 1;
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
        let headers = usize::from(self.total - self.chunk);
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

/// Reassembles Mixed Data Sets (section 7.9) that [`Packets`] writes
/// into whole sets, in a buffer the caller owns and that is never grown. It
/// allocates nothing.
///
/// A consumer feeds every UMP of its stream to [`push`](Self::push). The
/// assembler reads the Mixed Data Set UMPs of message type `0x5` and
/// answers [`Step::Ignored`] to the rest (a System Exclusive 8
/// packet included). A completed set borrows the assembler until the next
/// `push`.
///
/// # Rules (section 7.9 and 7.9.1)
///
/// - **A set is one MDS id on one Group:** sixteen sets are open at once on a
///   Group, and Groups are independent. Other UMPs between a set's UMPs end
///   nothing (section 7.9.1 allows them).
/// - **A set is chunks numbered 1, 2, 3, ...** in order. A header whose number
///   is not the next one drops the set, counted. A header numbered 1 begins a
///   set, and drops an open one.
/// - **A chunk is its header and then as many payload UMPs as its size says**
///   ([`ValidBytes::payload_umps`](crate::mixed_data_set::ValidBytes::payload_umps)). The next header before they are all in,
///   or a payload UMP past them, drops the set, counted.
/// - **The set ends** at the chunk whose number equals the chunk count its
///   header gives. A chunk count of zero (`None`) lets the set go on
///   until a chunk declares a count equal to its own number. A chunk number
///   above the declared count drops the set.
/// - **A chunk numbered zero (`None`) ends the set with its data
///   not vouched for:** the set is dropped, counted if one was open.
/// - The Manufacturer ID, Device ID and Sub IDs delivered are the first chunk's: the section does not say
///   a later header repeats it, so a differing one is not an error.
/// - **Over capacity the whole set is dropped,** never cut: more data than
///   `max_payload` bytes, or no free region. Its remaining UMPs are skipped.
/// - A payload UMP, or a header that is not numbered 1, with no open set is
///   a lost set, counted once: the UMPs after it are skipped, uncounted, until
///   a header numbered 1 or one that ends the set.
///
/// At most `simultaneous` sets are open at once (at most sixteen); a lost set that
/// is still being skipped holds one of them too, which a new set takes when
/// no region is free. When every region holds an open set, a UMP of a set with
/// no region is counted on its own, so [`dropped`](Self::dropped) can exceed
/// the sets lost.
///
/// ```
/// use tutti_ump::{Group};
/// use tutti_ump::assembler::Step;
/// use tutti_ump::midi1::data_types::U4;
/// use tutti_ump::midi1::sysex::ManufacturerId;
/// use tutti_ump::mixed_data_set::{ChunkUmps, Assembler, MfrId, Message};
///
/// let set = Message {
///     group: Group::new(0).unwrap(),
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
#[derive(Debug)]
pub struct Assembler<B> {
    /// One region per open set, the region's slot naming the set.
    pool: RegionPool<B, Entry<U4, Slot<Open, Skip>>>,
}

impl<B: AsRef<[u8]> + AsMut<[u8]>> Assembler<B> {
    /// An assembler over `buffer` for sets of up to `max_payload` data bytes, with up
    /// to `simultaneous` open at once (at most sixteen). It needs `simultaneous * max_payload`
    /// bytes.
    ///
    /// # Errors
    ///
    /// [`CapacityError`] for more than sixteen regions, or a buffer shorter than
    /// `simultaneous * max_payload`.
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

    /// The buffer length that holds `simultaneous` open sets of `max_payload` bytes.
    #[must_use]
    pub const fn buffer_len(max_payload: usize, simultaneous: usize) -> usize {
        max_payload * simultaneous
    }

    /// Sets lost since this assembler was made, each counted once, when it is
    /// lost, however it broke (see [the rules every assembler
    /// follows](crate#assemblers)): over capacity, out of order, cut short or
    /// over long in a chunk, ended unverified, open at a
    /// [`reset`](Self::reset), missing its first chunk, or found no
    /// region.
    #[must_use]
    pub fn dropped(&self) -> Losses {
        self.pool.dropped()
    }

    /// An upstream queue dropped UMPs after the ones just pushed, or the
    /// consumer was reset: drop every open set, counted once each; the rest of
    /// each is skipped uncounted.
    pub fn reset(&mut self) {
        self.pool.reset();
    }

    /// Take in one UMP of the stream, whatever it is. Never allocates.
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
