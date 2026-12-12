use quote::quote;

use crate::raw_enum;

fn out(input: proc_macro2::TokenStream) -> String {
    raw_enum::expand(input).expect("expands").to_string()
}

fn refusal(input: proc_macro2::TokenStream) -> String {
    raw_enum::expand(input)
        .expect_err("the input is refused")
        .to_string()
}

/// A raw type renames the two methods, writes them over it and adds the table of variants.
#[test]
fn a_raw_enum_writes_const_methods_and_the_table() {
    let out = out(quote! {
        #[raw_enum(raw = U4, to = subclass, from = from_subclass)]
        enum Row { #[wire(0x0)] First, #[wire(0xF)] Last }
    });
    for written in [
        "pub const ALL : & 'static [Self] = & [Self :: First , Self :: Last]",
        "pub const fn subclass (self) -> U4",
        "Self :: Last => match < U4 > :: new (0xF)",
        "pub const fn from_subclass (raw : U4) -> :: core :: option :: Option < Self >",
        "match raw . get ()",
        "0xF => :: core :: option :: Option :: Some (Self :: Last)",
        "if < U4 > :: new (0x0) . is_none ()",
        "if < U4 > :: new (0xF) . is_none ()",
    ] {
        assert!(out.contains(written), "{written}: {out}");
    }
    assert!(
        !out.contains("from_wire") && !out.contains(":: std"),
        "{out}"
    );
}

/// The container attribute names the type and both methods, once each.
#[test]
fn a_raw_enum_refuses_a_missing_incomplete_or_repeated_attribute() {
    for (input, reason) in [
        (
            quote! { enum E { #[wire(1)] A } },
            "it needs `#[raw_enum(raw = Type, to = name, from = name)]`",
        ),
        (
            quote! { #[raw_enum(raw = U4)] enum E { #[wire(1)] A } },
            "it needs `#[raw_enum(raw = Type, to = name, from = name)]`",
        ),
        (
            quote! { #[raw_enum(raw = U4, raw = U7, to = a, from = b)] enum E { #[wire(1)] A } },
            "each `raw_enum` key is given once",
        ),
        (
            quote! { #[raw_enum(raw = U4, to = a, from = b, by = c)] enum E { #[wire(1)] A } },
            "expected `raw`, `to` or `from`",
        ),
        (
            quote! { #[raw_enum(raw = U4, to = a, from = b)] #[raw_enum(raw = U4, to = a, from = b)] enum E { #[wire(1)] A } },
            "given once",
        ),
        (
            quote! { #[raw_enum(raw = U4, to = a, from = b)] enum E { #[wire(1)] A, #[wire(1)] B } },
            "both have the value 1",
        ),
    ] {
        let msg = refusal(input);
        assert!(
            msg.contains("`E`") && msg.contains(reason),
            "{reason}: {msg}"
        );
    }
}

/// The value is an integer literal that fits a `u8`, on every variant, once.
#[test]
fn a_raw_enum_refuses_a_variant_without_a_byte() {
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
    ] {
        let msg = refusal(input);
        assert!(msg.contains("`E`") && msg.contains(reason), "{msg}");
    }
}

/// What is no fieldless enum has no variants to number.
#[test]
fn a_raw_enum_refuses_what_is_not_a_fieldless_enum() {
    for (input, reason) in [
        (quote! { struct E { a: u8 } }, "only a fieldless enum"),
        (quote! { union E { a: u8, b: i8 } }, "only a fieldless enum"),
        (quote! { enum E<T> { A } }, "a generic enum"),
        (quote! { enum E {} }, "an enum with no variant"),
        (quote! { enum E { A(u8) } }, "variant `A` has fields"),
    ] {
        let msg = refusal(input);
        assert!(msg.contains("`E`") && msg.contains(reason), "{msg}");
    }
}
