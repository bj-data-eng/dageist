//! `Expr.sample` and `Expr.list.sample`, built through the catalogue and run on small tables. The
//! expected values are written here by hand, each as Python Polars 2.2.0 gives it of
//! `pl.col("a").sample(..., seed=1)` on the series named, and are the same in both engines; a draw
//! with no seed is held to its dtype, its count and the values it is made of.
//!
//! No test here asks for a sample of more than seven values: the builders hold a sample with
//! replacement to a thousand values and a fraction of 3 where the adapter is built for tests, and
//! the tests of that hold only build and never collect.

use polars::prelude::{
    DataFrame, DataType, Expr, IntoLazy, IntoSeries, ListChunked, NamedFrom, Series, col, len, lit,
};

use crate::catalog::{Argument, Arguments};
use dageist_engine_contract::BuildError;

use super::build::{boolean, method, run};

/// The seven words of a call that gives `n`.
fn count(n: i64) -> Arguments {
    Arguments::new().with("n", Argument::Expression(lit(n)))
}

fn with(arguments: Arguments, parameter: &'static str, argument: Argument) -> Arguments {
    arguments.with(parameter, argument)
}

fn seeded(arguments: Arguments) -> Arguments {
    with(arguments, "seed", Argument::Integer(1))
}

fn fraction(share: f64) -> Arguments {
    Arguments::new().with("fraction", Argument::Expression(lit(share)))
}

/// `[3, 1, 2, 5, 4]`.
fn five() -> DataFrame {
    DataFrame::new(5, vec![Series::new("a".into(), [3_i64, 1, 2, 5, 4]).into()]).expect("a table")
}

/// Two lists of five: `[[1, 2, 3, 4, 5], [6, 7, 8, 9, 10]]`.
fn lists() -> DataFrame {
    let rows = ListChunked::from_iter([
        Some(Series::new("".into(), [1_i64, 2, 3, 4, 5])),
        Some(Series::new("".into(), [6_i64, 7, 8, 9, 10])),
    ])
    .into_series()
    .with_name("a".into());
    DataFrame::new(2, vec![rows.into()]).expect("a table")
}

/// The values the sample `entry` of the column `a` of `frame` gives, as a column `out`.
fn drawn(entry: &str, frame: &DataFrame, arguments: &Arguments) -> Series {
    let built = method(entry, col("a"), arguments).expect("the method builds");
    run(frame.clone().lazy().select([built.alias("out")]))
        .column("out")
        .expect("a column")
        .as_materialized_series()
        .clone()
}

fn integer_values(series: &Series) -> Vec<i64> {
    series
        .i64()
        .expect("whole numbers")
        .iter()
        .map(|value| value.expect("no null"))
        .collect()
}

fn lists_of(series: &Series) -> Vec<Vec<i64>> {
    (0..series.len())
        .map(|row| match series.get(row).expect("a row") {
            polars::prelude::AnyValue::List(list) => integer_values(&list),
            other => panic!("not a list: {other:?}"),
        })
        .collect()
}

const SAMPLE: &str = "Expr.sample";
const LIST_SAMPLE: &str = "Expr.list.sample";

#[test]
fn a_seeded_sample_gives_the_values_python_gives() {
    let values = |arguments: Arguments| integer_values(&drawn(SAMPLE, &five(), &seeded(arguments)));
    assert_eq!(values(Arguments::new()), [4]);
    assert_eq!(values(count(2)), [4, 5]);
    assert_eq!(values(with(count(2), "shuffle", boolean(true))), [4, 5]);
    assert_eq!(values(with(count(2), "shuffle", boolean(false))), [5, 4]);
    assert_eq!(values(count(3)), [5, 2, 3]);
    assert_eq!(
        values(with(count(3), "with_replacement", boolean(true))),
        [4, 5, 3]
    );
    // The count of what it follows, with no shuffle, is the values as they are.
    assert_eq!(values(count(5)), [3, 1, 2, 5, 4]);
    assert_eq!(
        values(with(count(5), "shuffle", boolean(true))),
        [4, 2, 3, 1, 5]
    );
    assert_eq!(
        values(with(count(5), "with_replacement", boolean(true))),
        [4, 5, 3, 5, 3]
    );
    assert_eq!(
        values(with(
            with(count(5), "with_replacement", boolean(true)),
            "shuffle",
            boolean(false)
        )),
        [3, 3, 5, 5, 4]
    );
    assert_eq!(
        values(with(count(7), "with_replacement", boolean(true))),
        [4, 5, 3, 5, 3, 2, 4]
    );
}

#[test]
fn a_seeded_fraction_gives_the_values_python_gives() {
    let values = |arguments: Arguments| integer_values(&drawn(SAMPLE, &five(), &seeded(arguments)));
    assert_eq!(values(fraction(0.4)), [4, 5]);
    assert_eq!(values(fraction(1.0)), [3, 1, 2, 5, 4]);
    assert_eq!(
        values(with(fraction(1.5), "with_replacement", boolean(true))),
        [4, 5, 3, 5, 3, 2, 4]
    );
    assert!(values(fraction(0.0)).is_empty());
    assert!(values(fraction(-0.5)).is_empty());
    assert!(values(count(0)).is_empty());
}

#[test]
fn the_seeded_sample_of_a_list_draws_the_same_indices_from_each_list() {
    let values = |arguments: Arguments| lists_of(&drawn(LIST_SAMPLE, &lists(), &seeded(arguments)));
    assert_eq!(values(Arguments::new()), [[5], [10]]);
    assert_eq!(values(count(1)), [[5], [10]]);
    assert_eq!(values(count(2)), [[5, 4], [10, 9]]);
    assert_eq!(
        values(with(count(2), "shuffle", boolean(false))),
        [[4, 5], [9, 10]]
    );
    assert_eq!(values(count(3)), [[4, 3, 1], [9, 8, 6]]);
    assert_eq!(
        values(with(count(5), "shuffle", boolean(true))),
        [[5, 3, 1, 2, 4], [10, 8, 6, 7, 9]]
    );
    assert_eq!(
        values(with(count(5), "with_replacement", boolean(true))),
        [[5, 4, 1, 4, 1], [10, 9, 6, 9, 6]]
    );
    assert_eq!(values(fraction(0.4)), [[5, 4], [10, 9]]);
    assert_eq!(
        values(with(fraction(1.5), "with_replacement", boolean(true))),
        [[5, 4, 1, 4, 1, 3, 5], [10, 9, 6, 9, 6, 8, 10]]
    );
}

#[test]
fn a_sample_larger_than_what_it_follows_is_refused_by_polars_and_so_is_a_negative_count() {
    for (entry, frame) in [(SAMPLE, five()), (LIST_SAMPLE, lists())] {
        let built = method(entry, col("a"), &seeded(count(6))).expect("the method builds");
        let error = frame
            .clone()
            .lazy()
            .select([built.alias("out")])
            .collect()
            .expect_err("a sample of more than the population");
        assert!(
            error
                .to_string()
                .contains("cannot take a larger sample than the total population")
                || entry == LIST_SAMPLE,
            "{error}"
        );
    }
    let built = method(SAMPLE, col("a"), &seeded(count(-1))).expect("the method builds");
    let error = five()
        .lazy()
        .select([built.alias("out")])
        .collect()
        .expect_err("a count below nothing");
    assert!(error.to_string().contains("conversion from"), "{error}");
    let built = method(LIST_SAMPLE, col("a"), &seeded(fraction(1.5))).expect("the method builds");
    let error = lists()
        .lazy()
        .select([built.alias("out")])
        .collect()
        .expect_err("a fraction past 1 without replacement");
    assert!(
        error
            .to_string()
            .contains("fraction must be between 0.0 and 1.0"),
        "{error}"
    );
}

#[test]
fn a_sample_with_no_seed_gives_the_dtype_and_the_count_and_values_it_follows() {
    let mut taken = integer_values(&drawn(SAMPLE, &five(), &count(3)));
    assert_eq!(taken.len(), 3);
    taken.sort_unstable();
    taken.dedup();
    assert!(taken.iter().all(|value| (1..=5).contains(value)));
    let all = drawn(SAMPLE, &five(), &with(count(5), "shuffle", boolean(true)));
    assert_eq!(all.dtype(), &DataType::Int64);
    let mut all = integer_values(&all);
    all.sort_unstable();
    assert_eq!(all, [1, 2, 3, 4, 5]);
    let each = drawn(LIST_SAMPLE, &lists(), &count(2));
    assert_eq!(each.dtype(), &DataType::List(Box::new(DataType::Int64)));
    assert!(lists_of(&each).iter().all(|list| list.len() == 2));
}

/// The arm that tells no seed from a seed without drawing: a document with no seed builds the
/// expression that `sample_n(n, false, None, None)` builds, and one with a seed does not. A
/// Boolean written as `None` is no shuffle and no seed.
#[test]
fn a_sample_builds_no_seed_where_none_is_given_and_the_seed_where_one_is() {
    let unseeded = col("a").sample_n(lit(2), false, None, None);
    for arguments in [
        count(2),
        with(count(2), "seed", Argument::Boolean(None)),
        with(count(2), "shuffle", Argument::Boolean(None)),
    ] {
        let built = method(SAMPLE, col("a"), &arguments).expect("the method builds");
        assert_eq!(built, unseeded);
    }
    let built = method(SAMPLE, col("a"), &seeded(count(2))).expect("the method builds");
    assert_ne!(built, unseeded);
    assert_eq!(built, col("a").sample_n(lit(2), false, None, Some(1)));
    let shuffled = method(SAMPLE, col("a"), &with(count(2), "shuffle", boolean(false)))
        .expect("the method builds");
    assert_eq!(
        shuffled,
        col("a").sample_n(lit(2), false, Some(false), None)
    );
    let by_fraction = method(SAMPLE, col("a"), &fraction(0.5)).expect("the method builds");
    assert_eq!(
        by_fraction,
        col("a").sample_frac(lit(0.5), false, None, None)
    );
    let neither = method(SAMPLE, col("a"), &Arguments::new()).expect("the method builds");
    assert_eq!(neither, col("a").sample_n(lit(1), false, None, None));
}

#[test]
fn a_call_that_gives_both_n_and_a_fraction_is_refused_in_pythons_words_whatever_it_gives_besides() {
    for entry in [SAMPLE, LIST_SAMPLE] {
        for (n, share) in [(1, 0.5), (0, 0.0)] {
            let both = with(count(n), "fraction", Argument::Expression(lit(share)));
            // The seed is negative, which Python reads after it has refused the pair.
            for arguments in [both.clone(), with(both, "seed", Argument::Integer(-1))] {
                let error = method(entry, col("a"), &arguments).expect_err("both are given");
                assert!(
                    error
                        .to_string()
                        .contains("cannot specify both `n` and `fraction`"),
                    "{entry}: {error}"
                );
            }
        }
    }
}

#[test]
fn a_negative_seed_and_one_that_is_no_integer_are_refused() {
    for entry in [SAMPLE, LIST_SAMPLE] {
        let below = method(
            entry,
            col("a"),
            &with(Arguments::new(), "seed", Argument::Integer(-1)),
        );
        assert!(
            matches!(below, Err(BuildError::OutOfRange { .. })),
            "{entry}"
        );
        let built = method(
            entry,
            col("a"),
            &with(Arguments::new(), "seed", Argument::Choice("one".to_owned())),
        );
        assert!(built.is_err(), "{entry}");
    }
}

/// The test-util backstop through both builders: a sample with replacement of more than a thousand
/// values or a fraction past 3 is refused where it is built, in fixed words, and never collected.
#[test]
fn the_builders_hold_a_sample_with_replacement_to_what_the_tests_ask() {
    let replacing = |arguments: Arguments| with(arguments, "with_replacement", boolean(true));
    let held = |entry: &str, arguments: Arguments| match method(entry, col("a"), &arguments) {
        Err(BuildError::WrongKind {
            parameter,
            expected,
            ..
        }) => {
            let words = match parameter.as_ref() {
                "n" => {
                    "`n <= 1000` where `with_replacement=True`, in a build of the engine for tests"
                }
                "fraction" => {
                    "`fraction <= 3` where `with_replacement=True`, in a build of the engine for tests"
                }
                other => panic!("another parameter: {other}"),
            };
            assert_eq!(expected, words);
            true
        }
        Ok(_) => false,
        Err(other) => panic!("another refusal: {other:?}"),
    };
    for entry in [SAMPLE, LIST_SAMPLE] {
        assert!(held(entry, replacing(count(1_001))), "{entry}");
        assert!(held(entry, replacing(fraction(3.5))), "{entry}");
        assert!(!held(entry, replacing(count(1_000))), "{entry}");
        assert!(!held(entry, replacing(fraction(3.0))), "{entry}");
        // The same numbers without replacement are built, where Polars refuses them first.
        assert!(!held(entry, count(1_001)), "{entry}");
        assert!(!held(entry, fraction(3.5)), "{entry}");
        assert!(
            !held(
                entry,
                with(count(1_001), "with_replacement", boolean(false))
            ),
            "{entry}"
        );
        // A size that no numeric literal fixes is held, and one the length of the table is not.
        let sum: Expr = col("a").sum();
        assert!(held(
            entry,
            replacing(Arguments::new().with("n", Argument::Expression(sum)))
        ));
        assert!(!held(
            entry,
            replacing(Arguments::new().with("n", Argument::Expression(len())))
        ));
    }
}
