//! `#[derive(WireEnum)]` and `#[derive(TextEnum)]`: a fieldless enum
//! with one value per variant, written as a variant attribute.

use std::fmt::Display;

use proc_macro2::TokenStream as TokenStream2;
use quote::{quote, quote_spanned};
use syn::{DeriveInput, Ident, Lit, LitInt, LitStr, Path, Variant};

use crate::fieldless_variants;
use crate::misuse::{one_attr, refusal};

/// The literal of a variant's one `#[attr(..)]`.
fn literal_of(variant: &Variant, derive: &str, ty: &Ident, attr: &str) -> syn::Result<Lit> {
    let name = &variant.ident;
    let found = one_attr(&variant.attrs, attr, || {
        refusal(
            variant,
            ty,
            derive,
            format!("variant `{name}` needs exactly one `#[{attr}(..)]`"),
        )
    })?;
    found.parse_args::<Lit>().map_err(|e| {
        refusal(
            e.span(),
            ty,
            derive,
            format!("variant `{name}` needs a literal in `#[{attr}(..)]`: {e}"),
        )
    })
}

/// Each variant's name and value, in declaration order. `read` turns the attribute's literal
/// into the value; two variants may not share one.
fn values<T: PartialEq + Display>(
    ty: &Ident,
    variants: &[&Variant],
    derive: &str,
    attr: &str,
    read: impl Fn(Lit, &Ident) -> syn::Result<T>,
) -> syn::Result<Vec<(Ident, T)>> {
    let mut out: Vec<(Ident, T)> = Vec::new();
    for variant in variants {
        let name = &variant.ident;
        let value = read(literal_of(variant, derive, ty, attr)?, name)?;
        if let Some((first, _)) = out.iter().find(|(_, v)| *v == value) {
            return Err(refusal(
                variant,
                ty,
                derive,
                format!("variants `{first}` and `{name}` both have the value {value}"),
            ));
        }
        out.push((name.clone(), value));
    }
    Ok(out)
}

/// The integer a wire enum's values are: `u8` by default, `u16` from `#[wire_enum(repr = u16)]`.
#[derive(Clone, Copy)]
enum Repr {
    U8,
    U16,
}

/// The `repr` a `#[wire_enum]` attribute names, `u8` without one.
impl TryFrom<&DeriveInput> for Repr {
    type Error = syn::Error;

    fn try_from(input: &DeriveInput) -> syn::Result<Self> {
        let ty = &input.ident;
        let mut repr = Self::U8;
        for attr in input
            .attrs
            .iter()
            .filter(|a| a.path().is_ident("wire_enum"))
        {
            attr.parse_nested_meta(|meta| {
                if !meta.path.is_ident("repr") {
                    return Err(meta.error("its only argument is `repr = u8` or `repr = u16`"));
                }
                let name: Ident = meta.value()?.parse()?;
                repr = if name == "u8" {
                    Self::U8
                } else if name == "u16" {
                    Self::U16
                } else {
                    return Err(syn::Error::new(name.span(), "the repr is `u8` or `u16`"));
                };
                Ok(())
            })
            .map_err(|e| refusal(e.span(), ty, "WireEnum", &e))?;
        }
        Ok(repr)
    }
}

impl Repr {
    fn ident(self) -> Ident {
        Ident::new(
            match self {
                Self::U8 => "u8",
                Self::U16 => "u16",
            },
            proc_macro2::Span::call_site(),
        )
    }

    /// `value` as the hex text the range message lists.
    fn hex(self, value: u16) -> String {
        match self {
            Self::U8 => format!("{value:#04x}"),
            Self::U16 => format!("{value:#06x}"),
        }
    }
}

/// A wire value as the attribute wrote it, and what it is.
struct Wire {
    lit: LitInt,
    value: u16,
}

impl PartialEq for Wire {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}

impl Display for Wire {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.value.fmt(f)
    }
}

/// Each variant's name and value, in declaration order.
fn wire_rows(
    ty: &Ident,
    variants: &[&Variant],
    derive: &str,
    repr: Repr,
) -> syn::Result<Vec<(Ident, Wire)>> {
    let noun = match repr {
        Repr::U8 => "byte",
        Repr::U16 => "16-bit value",
    };
    values(ty, variants, derive, "wire", |lit, name| {
        let refused = |span: proc_macro2::Span| {
            refusal(
                span,
                ty,
                derive,
                format!("variant `{name}` has a value that is no {noun}"),
            )
        };
        let Lit::Int(lit) = lit else {
            return Err(refused(lit.span()));
        };
        if !lit.suffix().is_empty() && repr.ident() != lit.suffix() {
            return Err(refusal(
                lit.span(),
                ty,
                derive,
                format!(
                    "variant `{name}` has a value suffixed `{}`, and the repr is `{}`",
                    lit.suffix(),
                    repr.ident()
                ),
            ));
        }
        let value = match repr {
            Repr::U8 => lit.base10_parse::<u8>().map(u16::from),
            Repr::U16 => lit.base10_parse::<u16>(),
        }
        .map_err(|_| refused(lit.span()))?;
        Ok(Wire { lit, value })
    })
}

pub(crate) fn expand_wire(input: TokenStream2) -> syn::Result<TokenStream2> {
    let input: DeriveInput = syn::parse2(input)?;
    let ty = &input.ident;
    let repr = Repr::try_from(&input)?;
    let raw = repr.ident();
    let variants = fieldless_variants(&input, "WireEnum", "value")?;
    let rows = wire_rows(ty, &variants, "WireEnum", repr)?;
    let names: Vec<&Ident> = rows.iter().map(|(name, _)| name).collect();
    let values: Vec<&LitInt> = rows.iter().map(|(_, wire)| &wire.lit).collect();
    let mut sorted: Vec<u16> = rows.iter().map(|(_, wire)| wire.value).collect();
    sorted.sort_unstable();
    let listed: Vec<String> = sorted.into_iter().map(|v| repr.hex(v)).collect();
    let range = format!("one of {}", listed.join(", "));
    let count = names.len();
    Ok(quote! {
        #[automatically_derived]
        impl ::tutti_units::RangeChecked for #ty {
            type Raw = #raw;
            const NAME: &'static str = ::core::stringify!(#ty);
            const RANGE: &'static str = #range;
        }

        impl #ty {
            /// All the variants, in declaration order.
            pub const ALL: [Self; #count] = [#(Self::#names),*];

            /// Returns the variant that has the number `raw`, or `None` if no variant has it. To
            /// find out which numbers are accepted, use `TryFrom`.
            #[must_use]
            pub const fn new(raw: #raw) -> ::core::option::Option<Self> {
                match raw {
                    #(#values => ::core::option::Option::Some(Self::#names),)*
                    _ => ::core::option::Option::None,
                }
            }

            /// Returns the number this variant stands for.
            #[must_use]
            pub const fn get(self) -> #raw {
                match self {
                    #(Self::#names => #values,)*
                }
            }
        }

        #[automatically_derived]
        impl ::core::convert::TryFrom<#raw> for #ty {
            type Error = ::tutti_units::OutOfRange<Self>;

            fn try_from(raw: #raw) -> ::core::result::Result<Self, Self::Error> {
                Self::new(raw).ok_or(::tutti_units::OutOfRange(raw))
            }
        }

        #[automatically_derived]
        impl ::core::convert::From<#ty> for #raw {
            fn from(value: #ty) -> #raw {
                value.get()
            }
        }
    })
}

/// `#[text_enum(error = Path)]`: the struct `Path { allowed: &'static [&'static str] }` a
/// refused text is answered with, when the enum shares one; `None` when the derive writes
/// the enum's own `<Name>Error`.
fn error_of(input: &DeriveInput) -> syn::Result<Option<Path>> {
    let ty = &input.ident;
    let Some(attr) = input.attrs.iter().find(|a| a.path().is_ident("text_enum")) else {
        return Ok(None);
    };
    let mut error = None;
    attr.parse_nested_meta(|meta| {
        if meta.path.is_ident("error") && error.is_none() {
            error = Some(meta.value()?.parse::<Path>()?);
            Ok(())
        } else {
            Err(meta.error("its only argument is `error = Name`, given once"))
        }
    })
    .map_err(|e| refusal(e.span(), ty, "TextEnum", &e))?;
    error
        .map(Some)
        .ok_or_else(|| refusal(attr, ty, "TextEnum", "it needs `error = Name`"))
}

/// A check the written code makes first: the enum derives what it needs. A derive macro
/// never sees the enum's other `#[derive]`s, so the check is a bound that fails on the enum's
/// own name, under a name that says which derives are missing.
fn needs_derives(ty: &Ident) -> TokenStream2 {
    quote_spanned! { ty.span() =>
        const _: () = {
            fn the_enum_needs_derive_clone_copy_debug_partial_eq_eq_hash<
                T: ::core::clone::Clone
                    + ::core::marker::Copy
                    + ::core::fmt::Debug
                    + ::core::cmp::PartialEq
                    + ::core::cmp::Eq
                    + ::core::hash::Hash,
            >() {}
            let _ = the_enum_needs_derive_clone_copy_debug_partial_eq_eq_hash::<#ty>;
        };
    }
}

/// A text as the attribute wrote it.
struct Text(LitStr);

impl PartialEq for Text {
    fn eq(&self, other: &Self) -> bool {
        self.0.value() == other.0.value()
    }
}

impl Display for Text {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.0.value())
    }
}

pub(crate) fn expand_text(input: TokenStream2) -> syn::Result<TokenStream2> {
    let input: DeriveInput = syn::parse2(input)?;
    let ty = &input.ident;
    let variants = fieldless_variants(&input, "TextEnum", "value")?;
    let shared_error = error_of(&input)?;
    let rows = values(ty, &variants, "TextEnum", "text", |lit, name| match lit {
        Lit::Str(text) => Ok(Text(text)),
        other => Err(refusal(
            other.span(),
            ty,
            "TextEnum",
            format!("variant `{name}` has a value that is no string"),
        )),
    })?;
    let names: Vec<&Ident> = rows.iter().map(|(name, _)| name).collect();
    let texts: Vec<&LitStr> = rows.iter().map(|(_, text)| &text.0).collect();
    let count = names.len();
    let needs = needs_derives(ty);
    let (error, error_type) = match shared_error {
        Some(path) => (quote!(#path), quote!()),
        None => {
            let name = Ident::new(&format!("{ty}Error"), ty.span());
            let vis = &input.vis;
            let doc = format!(
                "The error for a text that is not one of the texts of [`{ty}`]: it lists the texts that would have been accepted."
            );
            (
                quote!(#name),
                quote! {
                    #[doc = #doc]
                    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
                    #vis struct #name {
                        /// The texts that would have been accepted, in declaration order.
                        pub allowed: &'static [&'static str],
                    }

                    #[automatically_derived]
                    impl ::core::fmt::Display for #name {
                        fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                            f.write_str("not one of ")?;
                            for (i, text) in self.allowed.iter().enumerate() {
                                if i > 0 {
                                    f.write_str(", ")?;
                                }
                                f.write_str(text)?;
                            }
                            ::core::result::Result::Ok(())
                        }
                    }

                    #[automatically_derived]
                    impl ::core::error::Error for #name {}
                },
            )
        }
    };
    Ok(quote! {
        #needs

        #error_type

        #[automatically_derived]
        impl ::core::fmt::Display for #ty {
            fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        #[automatically_derived]
        impl ::core::str::FromStr for #ty {
            type Err = #error;

            fn from_str(text: &str) -> ::core::result::Result<Self, #error> {
                <Self as ::core::convert::TryFrom<&str>>::try_from(text)
            }
        }

        impl #ty {
            /// All the variants, in declaration order.
            pub const ALL: [Self; #count] = [#(Self::#names),*];

            /// Returns the text this variant stands for.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    #(Self::#names => #texts,)*
                }
            }

            /// Returns the variant that stands for `text`, or `None` if there is none. To get the
            /// accepted texts, use `TryFrom`, whose error lists them.
            #[must_use]
            pub fn new(text: &str) -> ::core::option::Option<Self> {
                ::core::result::Result::ok(<Self as ::core::convert::TryFrom<&str>>::try_from(text))
            }
        }

        #[automatically_derived]
        impl ::core::convert::TryFrom<&str> for #ty {
            type Error = #error;

            fn try_from(text: &str) -> ::core::result::Result<Self, #error> {
                match text {
                    #(#texts => ::core::result::Result::Ok(Self::#names),)*
                    _ => ::core::result::Result::Err(#error { allowed: &[#(#texts),*] }),
                }
            }
        }
    })
}
