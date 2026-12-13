//! `#[derive(WireEnum)]` and `#[derive(TextEnum)]`: a fieldless enum
//! with one value per variant, written as a variant attribute.

use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::{DeriveInput, Ident, Lit, LitInt, LitStr, Path, spanned::Spanned};

use crate::fieldless_variants;

/// The literal of a variant's one `#[attr(..)]`.
fn literal_of(variant: &syn::Variant, derive: &str, ty: &Ident, attr: &str) -> syn::Result<Lit> {
    let name = &variant.ident;
    let mut attrs = variant.attrs.iter().filter(|a| a.path().is_ident(attr));
    let (Some(found), None) = (attrs.next(), attrs.next()) else {
        return Err(syn::Error::new(
            variant.span(),
            format!(
                "`{ty}` cannot derive {derive}: variant `{name}` needs exactly one `#[{attr}(..)]`"
            ),
        ));
    };
    found.parse_args::<Lit>()
}

/// Each variant's name and value, in declaration order. `read` turns the attribute's literal
/// into the value to write and the key two variants may not share.
fn values<T>(
    input: &DeriveInput,
    derive: &str,
    attr: &str,
    read: impl Fn(Lit, &Ident, &Ident) -> syn::Result<(T, String)>,
) -> syn::Result<Vec<(Ident, T)>> {
    let ty = &input.ident;
    let mut keys: Vec<(String, &Ident)> = Vec::new();
    let mut out = Vec::new();
    for variant in fieldless_variants(input, derive, "value")? {
        let name = &variant.ident;
        let lit = literal_of(variant, derive, ty, attr)?;
        let (value, key) = read(lit, ty, name)?;
        if let Some((_, first)) = keys.iter().find(|(k, _)| *k == key) {
            return Err(syn::Error::new(
                variant.span(),
                format!(
                    "`{ty}` cannot derive {derive}: variants `{first}` and `{name}` both have the value {key}"
                ),
            ));
        }
        keys.push((key, name));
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

impl Repr {
    fn of(input: &DeriveInput) -> syn::Result<Self> {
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
            .map_err(|e| {
                syn::Error::new(e.span(), format!("`{ty}` cannot derive WireEnum: {e}"))
            })?;
        }
        Ok(repr)
    }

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

/// Each variant's name and value, in declaration order.
fn wire_rows(
    input: &DeriveInput,
    derive: &str,
    repr: Repr,
) -> syn::Result<Vec<(Ident, LitInt, u16)>> {
    let noun = match repr {
        Repr::U8 => "byte",
        Repr::U16 => "16-bit value",
    };
    let rows = values(input, derive, "wire", |lit, ty, name| {
        let refused = |span: proc_macro2::Span| {
            syn::Error::new(
                span,
                format!(
                    "`{ty}` cannot derive {derive}: variant `{name}` has a value that is no {noun}"
                ),
            )
        };
        let Lit::Int(int) = lit else {
            return Err(refused(lit.span()));
        };
        let value = match repr {
            Repr::U8 => int.base10_parse::<u8>().map(u16::from),
            Repr::U16 => int.base10_parse::<u16>(),
        }
        .map_err(|_| refused(int.span()))?;
        Ok(((int, value), value.to_string()))
    })?;
    Ok(rows
        .into_iter()
        .map(|(name, (lit, value))| (name, lit, value))
        .collect())
}

pub(crate) fn expand_wire(input: TokenStream2) -> syn::Result<TokenStream2> {
    let input: DeriveInput = syn::parse2(input)?;
    let ty = &input.ident;
    let repr = Repr::of(&input)?;
    let raw = repr.ident();
    let rows = wire_rows(&input, "WireEnum", repr)?;
    let names: Vec<&Ident> = rows.iter().map(|(name, ..)| name).collect();
    let values: Vec<&LitInt> = rows.iter().map(|(_, value, _)| value).collect();
    let mut sorted: Vec<u16> = rows.iter().map(|(.., value)| *value).collect();
    sorted.sort_unstable();
    let listed: Vec<String> = sorted.into_iter().map(|v| repr.hex(v)).collect();
    let range = format!("one of {}", listed.join(", "));
    let count = names.len();
    Ok(quote! {
        impl ::tutti_units::RangeChecked for #ty {
            type Raw = #raw;
            const NAME: &'static str = ::core::stringify!(#ty);
            const RANGE: &'static str = #range;
        }

        impl #ty {
            /// Every variant, in declaration order.
            pub const ALL: [Self; #count] = [#(Self::#names),*];

            /// The variant a wire value names, or `None` for a value the
            /// specification leaves undefined.
            #[must_use]
            pub const fn new(raw: #raw) -> ::core::option::Option<Self> {
                match raw {
                    #(#values => ::core::option::Option::Some(Self::#names),)*
                    _ => ::core::option::Option::None,
                }
            }

            /// The wire value of the variant.
            #[must_use]
            pub const fn get(self) -> #raw {
                match self {
                    #(Self::#names => #values,)*
                }
            }
        }

        impl ::core::convert::TryFrom<#raw> for #ty {
            type Error = ::tutti_units::OutOfRange<Self>;

            fn try_from(raw: #raw) -> ::core::result::Result<Self, Self::Error> {
                Self::new(raw).ok_or(::tutti_units::OutOfRange(raw))
            }
        }

        impl ::core::convert::From<#ty> for #raw {
            fn from(value: #ty) -> #raw {
                value.get()
            }
        }
    })
}

/// `#[text_enum(error = Path)]`: the struct `Path { allowed: &'static [&'static str] }` a
/// refused text is answered with.
fn error_of(input: &DeriveInput) -> syn::Result<Path> {
    let ty = &input.ident;
    let mut attrs = input
        .attrs
        .iter()
        .filter(|a| a.path().is_ident("text_enum"));
    let (Some(attr), None) = (attrs.next(), attrs.next()) else {
        return Err(syn::Error::new(
            ty.span(),
            format!(
                "`{ty}` cannot derive TextEnum: it needs exactly one `#[text_enum(error = Name)]`"
            ),
        ));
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
    .map_err(|e| syn::Error::new(e.span(), format!("`{ty}` cannot derive TextEnum: {e}")))?;
    error.ok_or_else(|| {
        syn::Error::new(
            attr.span(),
            format!("`{ty}` cannot derive TextEnum: it needs `error = Name`"),
        )
    })
}

pub(crate) fn expand_text(input: TokenStream2) -> syn::Result<TokenStream2> {
    let input: DeriveInput = syn::parse2(input)?;
    let ty = &input.ident;
    fieldless_variants(&input, "TextEnum", "value")?;
    let error = error_of(&input)?;
    let rows = values(&input, "TextEnum", "text", |lit, ty, name| match lit {
        Lit::Str(text) => {
            let key = format!("{:?}", text.value());
            Ok((text, key))
        }
        other => Err(syn::Error::new(
            other.span(),
            format!(
                "`{ty}` cannot derive TextEnum: variant `{name}` has a value that is no string"
            ),
        )),
    })?;
    let names: Vec<&Ident> = rows.iter().map(|(name, _)| name).collect();
    let texts: Vec<&LitStr> = rows.iter().map(|(_, text)| text).collect();
    Ok(quote! {
        impl #ty {
            /// The text of the variant.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    #(Self::#names => #texts,)*
                }
            }

            /// The variant a text names, or `None` for other text.
            #[must_use]
            pub fn new(text: &str) -> ::core::option::Option<Self> {
                ::core::result::Result::ok(<Self as ::core::convert::TryFrom<&str>>::try_from(text))
            }
        }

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
