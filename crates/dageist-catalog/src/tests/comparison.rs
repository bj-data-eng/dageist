use crate::{Comparison, entry};

#[test]
fn each_comparison_is_an_entry_that_takes_what_it_is_compared_with() {
    for comparison in Comparison::ALL {
        let found = entry(comparison.entry()).expect("an entry of the catalogue");
        assert!(
            found
                .parameters()
                .iter()
                .any(|parameter| parameter.name() == "other"),
            "{}",
            comparison.entry()
        );
        assert_eq!(Comparison::of_entry(comparison.entry()), Some(comparison));
    }
}

#[test]
fn an_entry_that_is_no_comparison_makes_none() {
    for id in [
        "Expr.shift",
        "Expr.is_null",
        "polars.col",
        "Expr.nothing",
        "",
    ] {
        assert_eq!(Comparison::of_entry(id), None, "{id}");
    }
}
