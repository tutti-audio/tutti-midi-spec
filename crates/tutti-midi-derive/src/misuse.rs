//! The refusals every derive makes the same way, and the attribute read they share.

use syn::spanned::Spanned;
use syn::{Attribute, DeriveInput, Ident};

/// The error for `derive` written on `ty` wrongly: it names the type, the derive and
/// `why`, on `span`.
pub(crate) fn refusal(
    span: impl Spanned,
    ty: &Ident,
    derive: &str,
    why: impl std::fmt::Display,
) -> syn::Error {
    syn::Error::new(span.span(), format!("`{ty}` cannot derive {derive}: {why}"))
}

/// The one attribute `name` of `attrs`; `missing` builds the refusal for none or for a second.
pub(crate) fn one_attr<'a>(
    attrs: &'a [Attribute],
    name: &str,
    missing: impl FnOnce() -> syn::Error,
) -> syn::Result<&'a Attribute> {
    let mut found = attrs.iter().filter(|a| a.path().is_ident(name));
    match (found.next(), found.next()) {
        (Some(attr), None) => Ok(attr),
        _ => Err(missing()),
    }
}

/// Refuses a generic type: it has no one `noun` encoding.
pub(crate) fn reject_generics(
    input: &DeriveInput,
    derive: &str,
    what: &str,
    noun: &str,
) -> syn::Result<()> {
    if input.generics.params.is_empty() {
        Ok(())
    } else {
        Err(refusal(
            input.generics.span(),
            &input.ident,
            derive,
            format!("a generic {what} has no one {noun}"),
        ))
    }
}
