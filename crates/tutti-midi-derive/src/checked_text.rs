//! `#[derive(CheckedText)]`.

use proc_macro2::{TokenStream as TokenStream2, TokenTree};
use quote::quote;
use syn::{Data, DeriveInput, Fields, Token, Type, Visibility, parse::ParseStream};

use crate::misuse::{one_attr, refusal, reject_generics};

/// The refusal of `CheckedText` on `ty`.
fn refused(
    span: impl syn::spanned::Spanned,
    ty: &syn::Ident,
    why: impl std::fmt::Display,
) -> syn::Error {
    refusal(span, ty, "CheckedText", why)
}

/// The tokens up to the next comma outside a group: a closure or a fn path.
fn until_comma(input: ParseStream) -> syn::Result<TokenStream2> {
    let mut tokens = TokenStream2::new();
    while !input.is_empty() && !input.peek(Token![,]) {
        tokens.extend([input.parse::<TokenTree>()?]);
    }
    if tokens.is_empty() {
        return Err(input.error("expected a closure or a fn path"));
    }
    Ok(tokens)
}

/// `#[checked_text(error = Err, check = ..)]`, read.
struct Attr {
    error: Type,
    check: TokenStream2,
}

fn attr_of(input: &DeriveInput) -> syn::Result<Attr> {
    let ty = &input.ident;
    let needs = "it needs exactly one `#[checked_text(error = Err, check = ..)]`";
    let attr = one_attr(&input.attrs, "checked_text", || refused(ty, ty, needs))?;
    let (mut error, mut check) = (None, None);
    attr.parse_nested_meta(|meta| {
        let once = |taken: bool| {
            if taken {
                Err(meta.error("each `checked_text` key is given once"))
            } else {
                Ok(())
            }
        };
        if meta.path.is_ident("error") {
            once(error.is_some())?;
            error = Some(meta.value()?.parse::<Type>()?);
        } else if meta.path.is_ident("check") {
            once(check.is_some())?;
            check = Some(until_comma(meta.value()?)?);
        } else {
            return Err(meta.error("expected `error` or `check`"));
        }
        Ok(())
    })
    .map_err(|e| refused(e.span(), ty, &e))?;
    match (error, check) {
        (Some(error), Some(check)) => Ok(Attr { error, check }),
        _ => Err(refused(ty, ty, needs)),
    }
}

pub(crate) fn expand(input: TokenStream2) -> syn::Result<TokenStream2> {
    let input: DeriveInput = syn::parse2(input)?;
    let ty = &input.ident;
    let Data::Struct(data) = &input.data else {
        return Err(refused(ty, ty, "only a struct holds checked text"));
    };
    reject_generics(&input, "CheckedText", "type", "text")?;
    let store = match &data.fields {
        Fields::Unnamed(fields) if fields.unnamed.len() == 1 => {
            let field = &fields.unnamed[0];
            if !matches!(field.vis, Visibility::Inherited) {
                return Err(refused(
                    &field.vis,
                    ty,
                    "its field is private: a public one lets a refused text in",
                ));
            }
            &field.ty
        }
        _ => {
            return Err(refused(
                ty,
                ty,
                "it is a tuple struct with one field `Name(Store)`",
            ));
        }
    };
    let Attr { error, check } = attr_of(&input)?;
    Ok(quote! {
        impl #ty {
            // The check, run before the inner value is built.
            const CHECK: fn(&str) -> ::core::result::Result<(), #error> = #check;

            /// Returns the value for `text`, or `None` if `text` is not accepted. To find out why,
            /// use `TryFrom`.
            #[must_use]
            pub fn new(text: &str) -> ::core::option::Option<Self> {
                ::core::result::Result::ok(<Self as ::core::convert::TryFrom<&str>>::try_from(text))
            }

            /// Returns the text.
            #[must_use]
            pub fn as_str(&self) -> &str {
                ::core::convert::AsRef::as_ref(&self.0)
            }
        }

        #[automatically_derived]
        impl ::core::convert::TryFrom<&str> for #ty {
            type Error = #error;

            fn try_from(text: &str) -> ::core::result::Result<Self, #error> {
                Self::CHECK(text)?;
                <#store as ::core::str::FromStr>::from_str(text)
                    .map(Self)
                    .map_err(<#error as ::core::convert::From<_>>::from)
            }
        }

        #[automatically_derived]
        impl ::core::convert::TryFrom<::alloc::string::String> for #ty {
            type Error = #error;

            fn try_from(text: ::alloc::string::String) -> ::core::result::Result<Self, #error> {
                <Self as ::core::convert::TryFrom<&str>>::try_from(text.as_str())
            }
        }

        #[automatically_derived]
        impl ::core::convert::From<#ty> for ::alloc::string::String {
            fn from(value: #ty) -> ::alloc::string::String {
                ::alloc::borrow::ToOwned::to_owned(value.as_str())
            }
        }

        #[automatically_derived]
        impl ::core::fmt::Display for #ty {
            fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                f.write_str(self.as_str())
            }
        }
    })
}
