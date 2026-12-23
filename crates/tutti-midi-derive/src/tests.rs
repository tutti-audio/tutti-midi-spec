use quote::quote;

use crate::{checked_text, valued_enum};

fn wire_expansion(input: proc_macro2::TokenStream) -> String {
    valued_enum::expand_wire(input)
        .expect("expands")
        .to_string()
}

fn wire_refusal(input: proc_macro2::TokenStream) -> String {
    valued_enum::expand_wire(input)
        .expect_err("the input is refused")
        .to_string()
}

fn text_expansion(input: proc_macro2::TokenStream) -> String {
    valued_enum::expand_text(input)
        .expect("expands")
        .to_string()
}

fn text_refusal(input: proc_macro2::TokenStream) -> String {
    valued_enum::expand_text(input)
        .expect_err("the input is refused")
        .to_string()
}

/// The repr is `u8` or `u16`, and a value must fit it.
#[test]
fn a_wire_enum_refuses_a_repr_it_does_not_have_and_a_value_past_it() {
    let message = wire_refusal(quote! {
        #[wire_enum(repr = u32)]
        enum E { #[wire(1)] A }
    });
    assert!(
        message.contains("`E`") && message.contains("`u8` or `u16`"),
        "{message}"
    );
    let message = wire_refusal(quote! {
        #[wire_enum(repr = u16)]
        enum E { #[wire(65536)] A }
    });
    assert!(
        message.contains("variant `A` has a value that is no 16-bit value"),
        "{message}"
    );
}

/// Two variants with one byte could not both be read back.
#[test]
fn a_wire_enum_refuses_a_byte_two_variants_share() {
    let message = wire_refusal(quote! {
        enum Sign { #[wire(1)] A, #[wire(0x01)] B }
    });
    assert!(
        message.contains("`Sign`")
            && message.contains("`A` and `B`")
            && message.contains("value 1"),
        "{message}"
    );
}

/// The byte is an integer literal that fits a `u8`, on every variant, once.
#[test]
fn a_wire_enum_refuses_a_variant_without_a_byte() {
    for (input, reason) in [
        (
            quote! { enum E { A } },
            "variant `A` needs exactly one `#[wire(..)]`",
        ),
        (
            quote! { enum E { #[wire(1)] #[wire(2)] A } },
            "variant `A` needs exactly one `#[wire(..)]`",
        ),
        (
            quote! { enum E { #[wire(256)] A } },
            "variant `A` has a value that is no byte",
        ),
        (
            quote! { enum E { #[wire("a")] A } },
            "variant `A` has a value that is no byte",
        ),
        (
            quote! { enum E { #[wire(-1)] A } },
            "variant `A` has a value that is no byte",
        ),
        (
            quote! { enum E { #[wire] A } },
            "variant `A` needs a literal in `#[wire(..)]`",
        ),
        (
            quote! { enum E { #[wire(foo)] A } },
            "variant `A` needs a literal in `#[wire(..)]`",
        ),
    ] {
        let message = wire_refusal(input);
        assert!(
            message.contains("`E`") && message.contains(reason),
            "{message}"
        );
    }
}

/// What is no fieldless enum has no variants to number.
#[test]
fn a_wire_or_text_enum_refuses_what_is_not_a_fieldless_enum() {
    for refuse in [wire_refusal as fn(_) -> String, text_refusal] {
        for (input, reason) in [
            (quote! { struct E { a: u8 } }, "only a fieldless enum"),
            (quote! { union E { a: u8, b: i8 } }, "only a fieldless enum"),
            (quote! { enum E<T> { A } }, "a generic enum"),
            (quote! { enum E {} }, "an enum with no variant"),
            (quote! { enum E { A(u8) } }, "variant `A` has fields"),
        ] {
            let message = refuse(input);
            assert!(
                message.contains("`E`") && message.contains(reason),
                "{message}"
            );
        }
    }
}

/// Two variants with one text could not both be read back.
#[test]
fn a_text_enum_refuses_a_text_two_variants_share() {
    let message = text_refusal(quote! {
        #[text_enum(error = UnlistedText)]
        enum Kind { #[text("cc")] A, #[text("cc")] B }
    });
    assert!(
        message.contains("`Kind`") && message.contains("`A` and `B`") && message.contains("\"cc\""),
        "{message}"
    );
}

/// The text is a string literal on every variant, once, and the error struct is named.
#[test]
fn a_text_enum_refuses_a_missing_or_wrong_value_or_error() {
    for (input, reason) in [
        (
            quote! { #[text_enum(error = E)] enum Kind { A } },
            "variant `A` needs exactly one `#[text(..)]`",
        ),
        (
            quote! { #[text_enum(error = E)] enum Kind { #[text(1)] A } },
            "variant `A` has a value that is no string",
        ),
        (
            quote! { #[text_enum] enum Kind { #[text("a")] A } },
            "expected attribute arguments",
        ),
        (
            quote! { #[text_enum(error = E)] enum Kind { #[text] A } },
            "variant `A` needs a literal in `#[text(..)]`",
        ),
    ] {
        let message = text_refusal(input);
        assert!(
            message.contains("`Kind`") && message.contains(reason),
            "{message}"
        );
    }
}

fn checked_refusal(input: proc_macro2::TokenStream) -> String {
    checked_text::expand(input)
        .expect_err("the input is refused")
        .to_string()
}

/// Without a tuple struct of one field and the whole attribute there is no text to check.
#[test]
fn a_checked_text_refuses_what_it_cannot_write_naming_the_type() {
    let attr = quote! { #[checked_text(error = E, check = f)] };
    for (input, reason) in [
        (
            quote! { #attr enum Name { A } },
            "only a struct holds checked text",
        ),
        (
            quote! { #attr struct Name { text: String } },
            "a tuple struct with one field",
        ),
        (
            quote! { #attr struct Name(String, u8); },
            "a tuple struct with one field",
        ),
        (
            quote! { #attr struct Name; },
            "a tuple struct with one field",
        ),
        (quote! { #attr struct Name<T>(T); }, "a generic type"),
        (
            quote! { #attr struct Name(pub String); },
            "its field is private",
        ),
        (
            quote! { struct Name(String); },
            "it needs exactly one `#[checked_text(",
        ),
        (
            quote! { #[checked_text(error = E, )] struct Name(String); },
            "it needs exactly one `#[checked_text(",
        ),
        (
            quote! { #[checked_text(check = f)] struct Name(String); },
            "it needs exactly one `#[checked_text(",
        ),
        (
            quote! { #[checked_text(error = E, error = F, check = f)] struct Name(String); },
            "each `checked_text` key is given once",
        ),
        (
            quote! { #[checked_text(error = E, check = )] struct Name(String); },
            "expected a closure or a fn path",
        ),
    ] {
        let message = checked_refusal(input);
        assert!(
            message.contains("Name") && message.contains(reason),
            "{reason}: {message}"
        );
    }
}

/// A suffix that is not the repr would put a mismatched literal into the expansion.
#[test]
fn a_wire_enum_refuses_a_suffix_that_is_not_its_repr() {
    let message = wire_refusal(quote! {
        enum E { #[wire(1u16)] A }
    });
    assert!(
        message.contains("`E`")
            && message.contains("suffixed `u16`")
            && message.contains("repr is `u8`"),
        "{message}"
    );
    let ok = wire_expansion(quote! {
        enum E { #[wire(1u8)] A }
    });
    assert!(ok.contains("1u8 =>"), "{ok}");
}

/// A discriminant beside the attribute would read as the wire value and be ignored.
#[test]
fn an_enum_refuses_an_explicit_discriminant() {
    let message = wire_refusal(quote! {
        enum E { #[wire(1)] A = 7 }
    });
    assert!(
        message.contains("`E`") && message.contains("discriminant"),
        "{message}"
    );
}

/// The wire and text expansions name `::core` and never `::std`: a type derived in a `no_std`
/// crate compiles. A compile test of a `no_std` crate does not fit a proc-macro crate's tests,
/// so the expansion's tokens are read.
#[test]
fn the_wire_and_text_expansions_name_no_std_path() {
    let wire = wire_expansion(quote! {
        #[wire_enum(repr = u16)]
        enum Code { #[wire(1)] A, #[wire(0x0101)] B }
    });
    let text = text_expansion(quote! {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[text_enum(error = UnlistedText)]
        enum Kind { #[text("cc")] ControlChange }
    });
    let own_error = text_expansion(quote! {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        enum Kind { #[text("cc")] ControlChange }
    });
    assert!(own_error.contains("KindError"), "{own_error}");
    for out in [wire, text, own_error] {
        assert!(!out.contains(":: std"), "{out}");
    }
}
