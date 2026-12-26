//! Which commands and fields a device supports, and its SIGNATURE.

use tutti_midi1::U7;
use tutti_universal_sysex::machine_control::{
    CommandName, InformationFieldName, Signature, SupportBitmap,
};

/// The bitmap of the fields `names`.
pub(crate) fn fields(names: impl IntoIterator<Item = InformationFieldName>) -> SupportBitmap {
    names
        .into_iter()
        .fold(SupportBitmap::NONE, SupportBitmap::with)
}

/// The bitmap of the commands `names`, and of `00`, the extension: it is no name, and is always
/// reported supported, since an extended command is parsed whether or not any is supported
/// (RP-013 p.49).
pub(crate) fn commands(names: &[CommandName]) -> SupportBitmap {
    let extension = SupportBitmap::new(&[U7::masked(1)]).unwrap_or(SupportBitmap::NONE);
    names
        .iter()
        .fold(extension, |bitmap, &name| bitmap.with_command(name))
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
