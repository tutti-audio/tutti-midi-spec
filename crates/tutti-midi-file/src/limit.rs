//! The size limit both file kinds can pass when writing.

/// A value is too large to write: an SMF event past 2^28 bytes (the
/// variable-length quantity's largest number, `0FFFFFFF`, SMF 1.0 section 1.1)
/// or a chunk past 4 GiB (its 32-bit length), and a Clip File gap that would
/// need more than 4 GiB of padding messages (M2-116 section 3.2.2 sets no such
/// limit).
#[derive(Clone, Copy, Debug)]
pub(crate) struct TooLarge;
