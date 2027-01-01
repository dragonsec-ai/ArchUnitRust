//! Recognizes the code that a crate compiles only for its own tests.

use syn::{Attribute, ImplItem, Item, Meta, Token, TraitItem, punctuated::Punctuated};

/// Whether the code that a production target compiles only for tests is read or left out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum TestCode {
    /// The code is read like any other code, as it is by default and always in test, example and
    /// benchmark targets.
    #[default]
    Read,
    /// The code is left out, as it is from production targets when a check excludes test code.
    Skip,
}

/// Returns whether these attributes make an item compile only for tests: `#[cfg(test)]`, another
/// `cfg` that holds only with `test`, such as `#[cfg(all(test, unix))]`, or a test attribute such
/// as `#[test]` or `#[tokio::test]`.
///
/// `#[cfg(any(test, feature = "testing"))]` and `#[cfg_attr(test, ..)]` do not count, since the
/// item can compile without `test`.
pub(crate) fn is_test_only(attributes: &[Attribute]) -> bool {
    attributes.iter().any(|attribute| {
        let path = attribute.path();
        if path.is_ident("cfg") {
            attribute
                .parse_args::<Meta>()
                .is_ok_and(|predicate| requires_test(&predicate))
        } else {
            path.segments
                .last()
                .is_some_and(|segment| segment.ident == "test")
        }
    })
}

/// Returns whether a `cfg` predicate holds only when `test` is set.
fn requires_test(predicate: &Meta) -> bool {
    match predicate {
        Meta::Path(path) => path.is_ident("test"),
        Meta::List(list) => {
            let Ok(children) =
                list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
            else {
                return false;
            };
            if list.path.is_ident("all") {
                children.iter().any(requires_test)
            } else if list.path.is_ident("any") {
                !children.is_empty() && children.iter().all(requires_test)
            } else {
                false
            }
        }
        Meta::NameValue(_) => false,
    }
}

/// Returns the outer attributes of a module-level item.
pub(crate) fn item_attributes(item: &Item) -> &[Attribute] {
    match item {
        Item::Const(item) => &item.attrs,
        Item::Enum(item) => &item.attrs,
        Item::ExternCrate(item) => &item.attrs,
        Item::Fn(item) => &item.attrs,
        Item::ForeignMod(item) => &item.attrs,
        Item::Impl(item) => &item.attrs,
        Item::Macro(item) => &item.attrs,
        Item::Mod(item) => &item.attrs,
        Item::Static(item) => &item.attrs,
        Item::Struct(item) => &item.attrs,
        Item::Trait(item) => &item.attrs,
        Item::TraitAlias(item) => &item.attrs,
        Item::Type(item) => &item.attrs,
        Item::Union(item) => &item.attrs,
        Item::Use(item) => &item.attrs,
        _ => &[],
    }
}

/// Returns the outer attributes of an item in an `impl` block.
pub(crate) fn impl_item_attributes(item: &ImplItem) -> &[Attribute] {
    match item {
        ImplItem::Const(item) => &item.attrs,
        ImplItem::Fn(item) => &item.attrs,
        ImplItem::Type(item) => &item.attrs,
        ImplItem::Macro(item) => &item.attrs,
        _ => &[],
    }
}

/// Returns the outer attributes of an item in a trait.
pub(crate) fn trait_item_attributes(item: &TraitItem) -> &[Attribute] {
    match item {
        TraitItem::Const(item) => &item.attrs,
        TraitItem::Fn(item) => &item.attrs,
        TraitItem::Type(item) => &item.attrs,
        TraitItem::Macro(item) => &item.attrs,
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use syn::{File, Item};

    use super::{is_test_only, item_attributes};

    fn first_item(source: &str) -> Item {
        let file = syn::parse_str::<File>(source).expect("fixture source should parse");
        file.items
            .into_iter()
            .next()
            .expect("fixture source should declare an item")
    }

    #[test]
    fn recognizes_items_that_compile_only_for_tests() {
        for source in [
            "#[cfg(test)] mod tests;",
            "#[cfg(test)] mod tests {}",
            "#[cfg(all(test, not(loom)))] mod tests;",
            "#[cfg(all(unix, any(test, all(test, feature = \"x\"))))] use crate::a::b;",
            "#[cfg(any(test, all(test, unix)))] fn helper() {}",
            "#[test] fn works() {}",
            "#[tokio::test(flavor = \"multi_thread\")] async fn works() {}",
            "#[inline] #[cfg(test)] impl Value {}",
        ] {
            assert!(
                is_test_only(item_attributes(&first_item(source))),
                "{source} should be test code"
            );
        }
    }

    #[test]
    fn keeps_items_that_can_compile_without_tests() {
        for source in [
            "mod tests;",
            "#[cfg(not(test))] mod real;",
            "#[cfg(any(test, feature = \"testing\"))] pub mod testing;",
            "#[cfg(any())] mod never;",
            "#[cfg_attr(test, derive(Debug))] struct Value;",
            "#[cfg(feature = \"test\")] mod featured;",
            "#[test_case(1)] fn case(value: u8) {}",
            "#[cfg(unix)] mod unix;",
        ] {
            assert!(
                !is_test_only(item_attributes(&first_item(source))),
                "{source} should be production code"
            );
        }
    }
}
