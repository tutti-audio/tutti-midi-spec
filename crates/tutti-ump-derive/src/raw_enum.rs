//! `#[derive(RawEnum)]`: a fieldless enum with one value of a range-checked type per variant,
//! written as a variant attribute.

use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::{Data, DeriveInput, Fields, Ident, Lit, LitInt, Type, spanned::Spanned};

/// The variants of a fieldless, non-generic, non-empty enum, in declaration order; else an
/// error naming the type, `derive` and what `noun` the derive writes for it.
fn fieldless_variants<'a>(
    input: &'a DeriveInput,
    derive: &str,
    noun: &str,
) -> syn::Result<Vec<&'a syn::Variant>> {
    let ty = &input.ident;
    let Data::Enum(data) = &input.data else {
        return Err(syn::Error::new(
            ty.span(),
            format!("`{ty}` cannot derive {derive}: only a fieldless enum has a {noun}"),
        ));
    };
    if !input.generics.params.is_empty() {
        return Err(syn::Error::new(
            input.generics.span(),
            format!("`{ty}` cannot derive {derive}: a generic enum has no one {noun} encoding"),
        ));
    }
    if data.variants.is_empty() {
        return Err(syn::Error::new(
            ty.span(),
            format!("`{ty}` cannot derive {derive}: an enum with no variant has no {noun}"),
        ));
    }
    if let Some(variant) = data
        .variants
        .iter()
        .find(|v| !matches!(v.fields, Fields::Unit))
    {
        let name = &variant.ident;
        return Err(syn::Error::new(
            variant.span(),
            format!("`{ty}` cannot derive {derive}: variant `{name}` has fields"),
        ));
    }
    Ok(data.variants.iter().collect())
}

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

/// `#[raw_enum(raw = Type, to = name, from = name)]`: the range-checked type the values are
/// written over and the names of the two methods.
struct Raw {
    ty: Type,
    to: Ident,
    from: Ident,
}

fn raw_of(input: &DeriveInput) -> syn::Result<Raw> {
    let ty = &input.ident;
    let refused = |span: proc_macro2::Span, why: &str| {
        syn::Error::new(span, format!("`{ty}` cannot derive RawEnum: {why}"))
    };
    let mut attrs = input.attrs.iter().filter(|a| a.path().is_ident("raw_enum"));
    let Some(attr) = attrs.next() else {
        return Err(refused(
            ty.span(),
            "it needs `#[raw_enum(raw = Type, to = name, from = name)]`",
        ));
    };
    if attrs.next().is_some() {
        return Err(refused(attr.span(), "its `#[raw_enum(..)]` is given once"));
    }
    let (mut raw, mut to, mut from) = (None, None, None);
    attr.parse_nested_meta(|meta| {
        let slot = |taken: bool| {
            if taken {
                Err(meta.error("each `raw_enum` key is given once"))
            } else {
                Ok(())
            }
        };
        if meta.path.is_ident("raw") {
            slot(raw.is_some())?;
            raw = Some(meta.value()?.parse::<Type>()?);
        } else if meta.path.is_ident("to") {
            slot(to.is_some())?;
            to = Some(meta.value()?.parse::<Ident>()?);
        } else if meta.path.is_ident("from") {
            slot(from.is_some())?;
            from = Some(meta.value()?.parse::<Ident>()?);
        } else {
            return Err(meta.error("expected `raw`, `to` or `from`"));
        }
        Ok(())
    })
    .map_err(|e| refused(e.span(), &e.to_string()))?;
    match (raw, to, from) {
        (Some(ty), Some(to), Some(from)) => Ok(Raw { ty, to, from }),
        _ => Err(refused(
            attr.span(),
            "it needs `#[raw_enum(raw = Type, to = name, from = name)]`",
        )),
    }
}

/// Each variant's name and byte, in declaration order.
fn byte_rows(input: &DeriveInput, derive: &str) -> syn::Result<Vec<(Ident, LitInt)>> {
    values(input, derive, "wire", |lit, ty, name| {
        let refused = |span: proc_macro2::Span| {
            syn::Error::new(
                span,
                format!(
                    "`{ty}` cannot derive {derive}: variant `{name}` has a value that is no byte"
                ),
            )
        };
        let Lit::Int(int) = lit else {
            return Err(refused(lit.span()));
        };
        let byte = int.base10_parse::<u8>().map_err(|_| refused(int.span()))?;
        Ok((int, byte.to_string()))
    })
}

pub(crate) fn expand(input: TokenStream2) -> syn::Result<TokenStream2> {
    let input: DeriveInput = syn::parse2(input)?;
    let ty = &input.ident;
    let rows = byte_rows(&input, "RawEnum")?;
    let Raw { ty: raw, to, from } = raw_of(&input)?;
    let names: Vec<&Ident> = rows.iter().map(|(name, _)| name).collect();
    let bytes: Vec<&LitInt> = rows.iter().map(|(_, byte)| byte).collect();
    Ok(quote! {
        impl #ty {
            /// Every variant, in declaration order.
            pub const ALL: &'static [Self] = &[#(Self::#names),*];

            /// The value of the variant.
            #[must_use]
            pub const fn #to(self) -> #raw {
                match self {
                    #(Self::#names => match <#raw>::new(#bytes) {
                        ::core::option::Option::Some(raw) => raw,
                        ::core::option::Option::None => ::core::panic!("a `#[wire(..)]` value the raw type refuses"),
                    },)*
                }
            }

            /// The variant with this value, or `None` when no variant has it.
            #[must_use]
            pub const fn #from(raw: #raw) -> ::core::option::Option<Self> {
                match raw.get() {
                    #(#bytes => ::core::option::Option::Some(Self::#names),)*
                    _ => ::core::option::Option::None,
                }
            }
        }

        const _: () = {
            #(
                if <#raw>::new(#bytes).is_none() {
                    ::core::panic!("a `#[wire(..)]` value the raw type refuses");
                }
            )*
        };
    })
}
