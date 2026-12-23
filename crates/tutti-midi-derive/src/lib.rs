//! Derive macros for enums and strings that have a fixed set of valid values: [`WireEnum`] for an
//! enum with one number for each variant, [`TextEnum`] for an enum with one text for each
//! variant, and [`CheckedText`] for a string type that checks its content.
//!
//! # Requirements
//!
//! The code `WireEnum` writes uses the `tutti-units` crate, so your crate must depend on it.
//! `CheckedText` writes code that names `alloc`'s `String`, so your crate must have
//! `extern crate alloc;` at its root.
#![forbid(unsafe_code)]

// The README's examples compile.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

use proc_macro::TokenStream;
use syn::{Data, DeriveInput, Fields};

mod checked_text;
mod misuse;
#[cfg(test)]
mod tests;
mod valued_enum;

use misuse::{refusal, reject_generics};

/// The variants of a fieldless, non-generic, non-empty enum, in declaration order; else an
/// error naming the type, `derive` and what `noun` the derive writes for it.
fn fieldless_variants<'a>(
    input: &'a DeriveInput,
    derive: &str,
    noun: &str,
) -> syn::Result<Vec<&'a syn::Variant>> {
    let ty = &input.ident;
    let Data::Enum(data) = &input.data else {
        return Err(refusal(
            ty,
            ty,
            derive,
            format!("only a fieldless enum has a {noun}"),
        ));
    };
    reject_generics(input, derive, "enum", &format!("{noun} encoding"))?;
    if data.variants.is_empty() {
        return Err(refusal(
            ty,
            ty,
            derive,
            format!("an enum with no variant has no {noun}"),
        ));
    }
    if let Some((_, discriminant)) = data.variants.iter().find_map(|v| v.discriminant.as_ref()) {
        return Err(refusal(
            discriminant,
            ty,
            derive,
            format!("a discriminant is not the {noun}: write it as an attribute"),
        ));
    }
    if let Some(variant) = data
        .variants
        .iter()
        .find(|v| !matches!(v.fields, Fields::Unit))
    {
        return Err(refusal(
            variant,
            ty,
            derive,
            format!("variant `{}` has fields", variant.ident),
        ));
    }
    Ok(data.variants.iter().collect())
}

/// Derives conversions between a fieldless enum and the number each variant stands for.
///
/// # Examples
///
/// ```
/// use tutti_midi_derive::WireEnum;
///
/// #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
/// enum Sign {
///     #[wire(0x00)]
///     Positive,
///     #[wire(0x01)]
///     Negative,
/// }
///
/// assert_eq!(Sign::new(1), Some(Sign::Negative));
/// assert_eq!(Sign::Positive.get(), 0);
/// assert_eq!(Sign::new(2), None);
/// ```
///
/// # Generated items
///
/// The derive writes the range-checked shape of a fieldless enum whose variants each stand for one
/// wire value: `ALL` (every variant, in declaration order), `new`, `get`, `From<Self> for u8` and `TryFrom<u8>`, with the
/// `tutti_units::RangeChecked` impl that names the refusal.
///
/// The value is a variant attribute, `#[wire(0x01)]`, an integer literal that fits the repr:
/// `u8`, or `u16` with `#[wire_enum(repr = u16)]` on the enum. `const fn new(raw) ->
/// Option<Self>` is `None` for a value no variant has, `const fn get(self)` is the
/// variant's value, `TryFrom` refuses with `tutti_units::OutOfRange<Self>` (its text lists
/// the defined values) and `From` goes to the raw. The code names `::tutti_units`, so the
/// user depends on it. Your enum must also derive `Clone`, `Copy`, `Debug`,
/// `PartialEq`, `Eq` and `Hash`.
///
/// A struct, a union, a generic enum, an empty enum, a variant with fields, a variant
/// without exactly one `#[wire(..)]`, a value that does not fit the repr and a value two
/// variants share are compile errors that name the type and the reason. [`TextEnum`] writes
/// the values over a string: a derive of its own, since the two write different methods.
///
/// An explicit discriminant (`A = 7`) is refused: the number is the attribute.
///
/// # Reserved values
///
/// Where a specification reserves the rest of the range, the `tutti-ump` crate has a wrapper,
/// `reserved::MaybeReserved`, that keeps a reserved number instead of refusing it. It needs only
/// `TryFrom<u8>` and `u8: From<Self>`, which this derive writes.
///
/// Two variants with one byte do not compile, and the error names the type and the variants:
///
/// ```compile_fail
/// use tutti_midi_derive::WireEnum;
///
/// #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
/// enum Sign {
///     #[wire(1)]
///     A,
///     #[wire(0x01)]
///     B,
/// }
/// ```
#[proc_macro_derive(WireEnum, attributes(wire, wire_enum))]
pub fn derive_wire_enum(input: TokenStream) -> TokenStream {
    valued_enum::expand_wire(input.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Derives conversions between a fieldless enum and the text each variant stands for.
///
/// # Examples
///
/// ```
/// use tutti_midi_derive::TextEnum;
///
/// #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
/// enum Kind {
///     #[text("cc")]
///     ControlChange,
///     #[text("pc")]
///     ProgramChange,
/// }
///
/// assert_eq!(Kind::new("cc"), Some(Kind::ControlChange));
/// assert_eq!(Kind::ProgramChange.to_string(), "pc");
/// assert_eq!(Kind::new("xx"), None);
/// ```
///
/// # Generated items
///
/// The derive writes `ALL`, `as_str`, `new`, `TryFrom<&str>`, `FromStr` and `Display` for a
/// fieldless enum whose variants each stand for one text.
///
/// The text is a variant attribute, `#[text("cc")]`, a string literal. A refused text is
/// answered with the enum's own error, a struct `<Name>Error` the derive writes (visible as
/// the enum is) with one field `allowed: &'static [&'static str]`, every text in declaration
/// order, and `Display` and `Error` impls. `#[text_enum(error = Shared)]` names an error
/// struct of that shape instead, for enums that share one. `ALL` is every variant in
/// declaration order, `const fn as_str(self) -> &'static str` is the variant's text,
/// `new(&str) -> Option<Self>`, `TryFrom<&str>` and `FromStr` read a text back, and `Display`
/// writes it. Your enum must also derive `Clone`, `Copy`, `Debug`, `PartialEq`, `Eq` and
/// `Hash`; without one the code does not compile, and the error names the enum and says what
/// it needs.
///
/// A struct, a union, a generic enum, an empty enum, a variant with fields, a variant
/// without exactly one `#[text(..)]`, a value that is no string and a text two variants
/// share are compile errors that name the type and the reason.
///
/// An enum that lacks one of the derives does not compile, and the error names the enum:
///
/// ```compile_fail
/// use tutti_midi_derive::TextEnum;
///
/// #[derive(Debug, TextEnum)]
/// enum Kind {
///     #[text("cc")]
///     ControlChange,
/// }
/// ```
#[proc_macro_derive(TextEnum, attributes(text, text_enum))]
pub fn derive_text_enum(input: TokenStream) -> TokenStream {
    valued_enum::expand_text(input.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Derives a string wrapper that checks its content when it is created.
///
/// # Examples
///
/// ```
/// use tutti_midi_derive::CheckedText;
///
/// // The derived impls name `::alloc`.
/// extern crate alloc;
///
/// #[derive(Clone, Debug, PartialEq, Eq, Hash)]
/// struct Empty;
///
/// // The inner type's own parse error (`Infallible` for a `String`) converts into the check's.
/// impl From<std::convert::Infallible> for Empty {
///     fn from(never: std::convert::Infallible) -> Self {
///         match never {}
///     }
/// }
///
/// #[derive(CheckedText, Clone, Debug, PartialEq, Eq, Hash)]
/// #[checked_text(error = Empty, check = |text| if text.is_empty() { Err(Empty) } else { Ok(()) })]
/// struct Name(String);
///
/// assert_eq!(Name::new("a").map(|name| name.to_string()), Some("a".to_owned()));
/// assert_eq!(Name::try_from(""), Err(Empty));
/// ```
///
/// # Generated items
///
/// The derive writes `new`, `as_str`, `TryFrom<&str>`, `TryFrom<String>`,
/// `From<Self> for String` and `Display`.
///
/// It is written on a tuple struct `Name(Store)` with one private field and no generics.
/// The type writes its own `derive` list (`Clone, Debug, PartialEq, Eq, Hash`) and, where it
/// is stored, `cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(try_from =
/// "String", into = "String"))`: a derive cannot add derives.
/// `#[checked_text(error = Err, check = ..)]` names the error type and the check: a closure
/// or fn path that is a `fn(&str) -> Result<(), Err>`. The store is made by its `FromStr` and read back through `AsRef<str>`, so it is
/// `FromStr + AsRef<str>`, and `Err` implements `From` of that impl's error (`Infallible` for a `String`). The check runs
/// first, so a character the type does not allow is named before a length, then the store
/// parses the text and refuses a length.
///
/// An enum, a union, a named-field, unit or multi-field struct, a generic type and a missing,
/// repeated or incomplete attribute are compile errors that name the type and the reason.
/// The code it writes names `::core`, and `::alloc`'s `String` and `ToOwned`: the crate that derives it has
/// `extern crate alloc;` at its root, with `std` or without.
#[proc_macro_derive(CheckedText, attributes(checked_text))]
pub fn derive_checked_text(input: TokenStream) -> TokenStream {
    checked_text::expand(input.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
