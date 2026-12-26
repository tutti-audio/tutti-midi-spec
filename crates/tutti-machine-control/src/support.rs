//! Which commands and fields a device supports, and its SIGNATURE.

use tutti_midi1::U7;
use tutti_universal_sysex::machine_control::{
    InformationFieldName, Item, Sequence, Signature, SupportBitmap,
};

/// The base-set names with the codes `codes`.
pub(crate) fn names(codes: &[u8]) -> SupportBitmap {
    with(SupportBitmap::NONE, codes)
}

/// The commands with the codes `codes`, and `00`, the extension: it is no name, and is always
/// reported supported, since an extended command is parsed whether or not any is supported
/// (RP-013 p.49).
pub(crate) fn commands(codes: &[u8]) -> SupportBitmap {
    let extension = SupportBitmap::new(&[U7::masked(1)]).unwrap_or(SupportBitmap::NONE);
    with(extension, codes)
}

fn with(bitmap: SupportBitmap, codes: &[u8]) -> SupportBitmap {
    codes
        .iter()
        .filter_map(|&code| base(code))
        .fold(bitmap, SupportBitmap::with)
}

/// Whether `codes` has the name whose first byte is `code`. A name in an extension set, which
/// begins with `00`, is not supported.
pub(crate) fn supports(codes: SupportBitmap, code: u8) -> bool {
    base(code).is_some_and(|name| codes.supports(name))
}

fn base(code: u8) -> Option<InformationFieldName> {
    U7::new(code).and_then(InformationFieldName::base)
}

/// The SIGNATURE of version 1.00 (RP-013 p.48).
pub(crate) fn signature(commands: SupportBitmap, fields: SupportBitmap) -> Signature {
    Signature {
        major: U7::masked(1),
        minor: U7::MIN,
        commands,
        fields,
    }
}

/// The first byte `item` is written as: its name's code, or `00` for a name in an extension set.
pub(crate) fn code<T: Item>(item: &T) -> u8 {
    let mut written = Sequence::<T>::new();
    match written.push(item) {
        Ok(()) => written.as_slice().first().map_or(0, |byte| byte.get()),
        Err(_) => 0,
    }
}
