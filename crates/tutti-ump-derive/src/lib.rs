//! `#[derive(RawEnum)]`, re-exported by [`tutti-ump`](https://docs.rs/tutti-ump).
//!
//! Derive it through `tutti-ump` and do not depend on this crate directly. The code it
//! writes names `::core` and the user's own types only, so the deriving type's raw type
//! (a range-checked type with a const `new` and a const `get`, as `#[derive(Unit)]`
//! writes) is all it needs in scope.
#![forbid(unsafe_code)]

use proc_macro::TokenStream;

mod raw_enum;

/// Writes `const ALL: &'static [Self]` and two named const methods for a fieldless enum whose
/// variants each stand for one value of a range-checked type.
///
/// The value is a variant attribute, `#[wire(0x1)]`, an integer literal that fits a `u8`.
/// `#[raw_enum(raw = Raw, to = name, from = name)]` on the enum names the type (`Raw::new(u8)`,
/// `Raw::get() -> u8`, both `const`) and the methods: `const fn name(self) -> Raw` and `const fn
/// name(Raw) -> Option<Self>`. `ALL` lists the variants in declaration order. A value
/// `Raw::new` refuses is a compile error (a failed constant evaluation). The enum writes its
/// own `derive` list.
///
/// A struct, a union, a generic enum, an empty enum, a variant with fields, a variant without
/// exactly one `#[wire(..)]`, a value that is no byte, a byte two variants share and a missing,
/// incomplete or repeated `#[raw_enum(..)]` are compile errors that name the type and the
/// reason.
#[proc_macro_derive(RawEnum, attributes(wire, raw_enum))]
pub fn derive_raw_enum(input: TokenStream) -> TokenStream {
    raw_enum::expand(input.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

#[cfg(test)]
mod tests;
