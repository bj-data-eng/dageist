//! What a parameter holds when it is not given, what it is first set to, and what a
//! new step is given, against Python Polars' own signatures.
//!
//! The expectations are written from the signatures in
//! `vendor/polars/py-polars/src/polars/lazyframe/frame.py` and the first word of each
//! choice's `Literal`: `join(how="inner", suffix="_right", validate="m:m",
//! nulls_equal=False, coalesce=None, maintain_order=None, allow_parallel=True)`,
//! `sort(descending=False)`, and the other `how` words in the order Python lists them.

use dageist_catalog::Entry;

fn entry(id: &str) -> &'static Entry {
    dageist_catalog::entry(id).unwrap_or_else(|| panic!("the catalogue has {id}"))
}

#[test]
fn a_method_starts_with_a_slot_for_each_parameter_a_step_must_give_and_is_incomplete_for_those_only()
 {
    use polars::prelude::{DataType, col, lit};

    use dageist_engine_contract::BuildError;
    use dageist_polars::catalog::{Argument, Arguments, Build, builder};

    use dageist_editor::allowed::unset_parameters_at_root;

    let value = || Argument::Expression(lit("_"));
    // The slots of each method, and what fills each: Python requires them and gives no default.
    // The first parameter, where it is an expression, is the argument and not among them.
    /// A method, its slots, and what fills each and gives the argument.
    type Case = (
        &'static str,
        &'static [&'static str],
        Vec<(&'static str, Argument)>,
    );
    let cases: [Case; 5] = [
        (
            "Expr.str.contains",
            &["pattern"],
            vec![("pattern", Argument::Pattern("a".to_owned()))],
        ),
        (
            "Expr.str.replace",
            &["pattern", "value"],
            vec![
                ("pattern", Argument::Pattern("a".to_owned())),
                ("value", value()),
            ],
        ),
        (
            "Expr.str.replace_all",
            &["pattern", "value"],
            vec![
                ("pattern", Argument::Pattern("a".to_owned())),
                ("value", value()),
            ],
        ),
        (
            "Expr.cast",
            &["dtype"],
            vec![("dtype", Argument::Dtype(DataType::String))],
        ),
        (
            "Expr.is_between",
            &["upper_bound"],
            vec![
                ("lower_bound", Argument::Expression(col("i"))),
                ("upper_bound", Argument::Expression(col("i"))),
            ],
        ),
    ];
    for (id, slots, given) in cases {
        assert_eq!(unset_parameters_at_root(entry(id)), slots, "{id}");
        let entry = entry(id);
        let Some(Build::Expression(build)) = builder(&entry.id()) else {
            panic!("{id} has an expression builder");
        };
        // Given every slot, and the argument where there is one, the method is complete.
        let complete =
            Arguments::for_entry(entry, given.iter().cloned()).expect("valid given arguments");
        assert!(build(col("s"), &complete).is_ok(), "{id}");
        // Left without any one slot, it is refused for that slot, and no other.
        for slot in slots {
            let without = Arguments::for_entry(
                entry,
                given.iter().filter(|(name, _)| name != slot).cloned(),
            )
            .expect("valid given arguments with the slot omitted");
            let refused = build(col("s"), &without);
            assert!(
                matches!(&refused, Err(BuildError::Missing { parameter }) if parameter == slot),
                "{id} without {slot}: {refused:?}"
            );
        }
    }
    // A parameter with a default, or left to None, is an option and no slot, and so is the
    // argument and what is no method.
    for id in [
        "Expr.str.head",
        "Expr.str.strip_chars",
        "Expr.str.pad_start",
        "Expr.str.to_uppercase",
        "Expr.shift",
        "Expr.round",
        "Expr.over",
        "polars.col",
        "LazyFrame.sort",
    ] {
        assert_eq!(
            unset_parameters_at_root(entry(id)),
            Vec::<&str>::new(),
            "{id}"
        );
    }
}
