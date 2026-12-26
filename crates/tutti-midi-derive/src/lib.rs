//! Write an enum or a string type with a fixed set of valid values once, and get the conversions.
//!
//! MIDI messages are full of fields where only some numbers or texts mean something. Three derives
//! cover them:
//!
//! - [`WireEnum`]: an enum where each variant stands for a number.
//! - [`TextEnum`]: an enum where each variant stands for a text.
//! - [`CheckedText`]: a string type that checks its content.
//!
//! # Quick start
//!
//! A sign stored as 0 or 1:
//!
//! ```
//! use tutti_midi_derive::WireEnum;
//!
//! #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
//! enum Sign {
//!     #[wire(0x00)]
//!     Positive,
//!     #[wire(0x01)]
//!     Negative,
//! }
//!
//! assert_eq!(Sign::new(1), Some(Sign::Negative));
//! assert_eq!(Sign::Positive.get(), 0);
//! assert_eq!(Sign::new(2), None);
//! ```
//!
//! # What your crate needs
//!
//! The code [`WireEnum`] writes names the `tutti-units` crate, so your crate must depend on it.
//!
//! The code [`CheckedText`] writes names `alloc`'s `String`, so put `extern crate alloc;` at your
//! crate root.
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
/// Give each variant its number with `#[wire(..)]`, an integer literal. The number is a `u8`, or a
/// `u16` with `#[wire_enum(repr = u16)]` on the enum.
///
/// # Examples
///
/// Reading a number, writing it back, and refusing an unknown one:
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
/// assert_eq!(u8::from(Sign::Negative), 1);
/// assert!(Sign::try_from(2).is_err());
/// ```
///
/// A two-byte number:
///
/// ```
/// use tutti_midi_derive::WireEnum;
///
/// #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
/// #[wire_enum(repr = u16)]
/// enum Code {
///     #[wire(0x0100)]
///     First,
/// }
///
/// assert_eq!(Code::First.get(), 256);
/// ```
///
/// # Generated items
///
/// - `ALL`: every variant, in declaration order.
/// - `const fn new(raw) -> Option<Self>`: `None` for a number no variant has.
/// - `const fn get(self)`: the variant's number.
/// - `TryFrom` of the number, whose error is `tutti_units::OutOfRange<Self>` and lists the defined
///   values.
/// - `From<Self>` for the number.
/// - `tutti_units::RangeChecked`, which names the refusal.
///
/// The generated code names `::tutti_units`, so your crate depends on it. Your enum must also
/// derive `Clone`, `Copy`, `Debug`, `PartialEq`, `Eq` and `Hash`.
///
/// For an enum over text use [`TextEnum`], which writes different methods.
///
/// # Errors at compile time
///
/// These are compile errors that name the type and the reason:
///
/// - a struct, a union, a generic enum or an empty enum;
/// - a variant with fields;
/// - a variant without exactly one `#[wire(..)]`;
/// - a value that does not fit the repr, or one two variants share;
/// - an explicit discriminant (`A = 7`): the number is the attribute.
///
/// Two variants with one number do not compile:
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
///
/// # Reserved values
///
/// Some specifications reserve the unused numbers. The `tutti-ump` crate's
/// `reserved::MaybeReserved` keeps a reserved number instead of refusing it. It needs only
/// `TryFrom<u8>` and `u8: From<Self>`, which this derive writes.
#[proc_macro_derive(WireEnum, attributes(wire, wire_enum))]
pub fn derive_wire_enum(input: TokenStream) -> TokenStream {
    valued_enum::expand_wire(input.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Derives conversions between a fieldless enum and the text each variant stands for.
///
/// Give each variant its text with `#[text(..)]`, a string literal.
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
///
/// // An unknown text lists the ones it would take.
/// let error = Kind::try_from("xx").unwrap_err();
/// assert_eq!(error.allowed, ["cc", "pc"]);
/// ```
///
/// # Generated items
///
/// - `ALL`: every variant, in declaration order.
/// - `const fn as_str(self) -> &'static str`: the variant's text.
/// - `new(&str) -> Option<Self>`, `TryFrom<&str>` and `FromStr`, which read a text back.
/// - `Display`, which writes it.
///
/// The error of a refused text is a struct `<Name>Error` the derive writes, visible as the enum is.
/// Its field `allowed: &'static [&'static str]` lists every text in declaration order, and it
/// implements `Display` and `Error`.
///
/// To share one error between enums, name a struct of that shape with
/// `#[text_enum(error = Shared)]`.
///
/// # Errors at compile time
///
/// Your enum must also derive `Clone`, `Copy`, `Debug`, `PartialEq`, `Eq` and `Hash`. Without one
/// the error names the enum and says what it needs:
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
///
/// A struct, a union, a generic enum, an empty enum or a variant with fields is refused. So is a
/// variant without exactly one `#[text(..)]`, a value that is no string, and a text two variants
/// share.
#[proc_macro_derive(TextEnum, attributes(text, text_enum))]
pub fn derive_text_enum(input: TokenStream) -> TokenStream {
    valued_enum::expand_text(input.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Derives a string type that checks its content when it is created.
///
/// Write it on a tuple struct `Name(Store)` with one private field. `Store` is any type that parses
/// a string and lends it back (`FromStr + AsRef<str>`), such as `String`.
///
/// # Examples
///
/// A name that may not be empty:
///
/// ```
/// use tutti_midi_derive::CheckedText;
///
/// // The derived code names `::alloc`.
/// extern crate alloc;
///
/// #[derive(Clone, Debug, PartialEq, Eq, Hash)]
/// struct Empty;
///
/// // The store's own parse error (`Infallible` for a `String`) converts into yours.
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
/// # The check
///
/// `#[checked_text(error = Err, check = ..)]` names the error type and the check, a closure or a
/// function path of type `fn(&str) -> Result<(), Err>`.
///
/// The check runs first, so a character the type does not allow is reported before a length. Then
/// the store parses the text and can refuse a length. `Err` must implement `From` of that parse
/// error.
///
/// # Generated items
///
/// The derive writes `new`, `as_str`, `TryFrom<&str>`, `TryFrom<String>`, `From<Self> for String`
/// and `Display`.
///
/// It cannot add derives, so write your own `derive` list (`Clone, Debug, PartialEq, Eq, Hash`). To
/// save the type with `serde`, add `serde(try_from = "String", into = "String")` next to the
/// `serde` derives.
///
/// The generated code names `::core`, and `::alloc`'s `String` and `ToOwned`.
///
/// # Errors at compile time
///
/// An enum, a union, any struct other than a one-field tuple struct, a generic type, a public
/// field, and a missing, repeated or incomplete attribute are compile errors that name the type and
/// the reason.
#[proc_macro_derive(CheckedText, attributes(checked_text))]
pub fn derive_checked_text(input: TokenStream) -> TokenStream {
    checked_text::expand(input.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
