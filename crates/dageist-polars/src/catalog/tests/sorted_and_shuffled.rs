//! `Expr.set_sorted` and `Expr.shuffle`, built through the catalogue and run on small tables. The
//! expected values are written here by hand, each as Python Polars 2.2.0 gives it of
//! `pl.col("a").set_sorted(...)`, `pl.col("a").set_sorted(...).is_sorted(...)` and
//! `pl.col("a").shuffle(seed=...)`, and the test says which.

use polars::lazy::dsl::FunctionExpr;
use polars::prelude::{DataFrame, DataType, Engine, Expr, IntoLazy, NamedFrom, Series, col};

use crate::catalog::{Argument, Arguments};
use dageist_engine_contract::BuildError;

use super::build::{boolean, integers, method, no_arguments, run};

/// The frame `frame` selected through `expression`, as the column `out`.
fn selected(frame: &DataFrame, expression: Expr) -> DataFrame {
    run(frame.clone().lazy().select([expression.alias("out")]))
}

/// The rows of `lazy` as the in-memory engine of Polars runs them.
fn run_in_memory(lazy: polars::prelude::LazyFrame) -> DataFrame {
    crate::startup::ensure();
    lazy.collect_with_engine(Engine::InMemory)
        .expect("rows")
        .unwrap_single()
}

/// Three integers in no order, and ten in the order of their indices.
fn unordered() -> DataFrame {
    DataFrame::new(3, vec![Series::new("a".into(), [3_i64, 1, 2]).into()]).unwrap()
}

fn ten() -> DataFrame {
    let indices: Vec<i64> = (0..10).collect();
    DataFrame::new(10, vec![Series::new("a".into(), indices).into()]).unwrap()
}

/// The Booleans of `set_sorted`, each given as a document gives it.
fn claim(descending: Option<bool>, nulls_last: Option<bool>) -> Arguments {
    let mut arguments = Arguments::new();
    if let Some(set) = descending {
        arguments = arguments.with("descending", boolean(set));
    }
    if let Some(set) = nulls_last {
        arguments = arguments.with("nulls_last", boolean(set));
    }
    arguments
}

/// The claim a built `set_sorted` carries: what Polars is asked to mark the values with.
fn marked(expression: &Expr) -> (Option<bool>, Option<bool>) {
    match expression {
        Expr::Function {
            function: FunctionExpr::SetSortedFlag(sorted),
            ..
        } => (sorted.descending, sorted.nulls_last),
        other => panic!("set_sorted built {other:?}, no claim of an order"),
    }
}

/// The claim is made of both Booleans as Python passes them: `descending` and `nulls_last` each
/// a bool, false where the call does not give one, and no Boolean read as the other. The nine
/// ways of giving two Booleans that are not `None` give four claims, each different from the
/// others.
#[test]
fn set_sorted_marks_the_values_with_both_booleans_as_python_passes_them() {
    let words = [None, Some(false), Some(true)];
    for descending in words {
        for nulls_last in words {
            let built = method("Expr.set_sorted", col("a"), &claim(descending, nulls_last))
                .expect("the method builds");
            assert_eq!(
                marked(&built),
                (
                    Some(descending.unwrap_or(false)),
                    Some(nulls_last.unwrap_or(false))
                ),
                "descending {descending:?}, nulls_last {nulls_last:?}"
            );
        }
    }
}

/// What the in-memory engine of Polars executes reads `descending` of the claim: Python Polars
/// 2.2.0 gives, of `[3, 1, 2]`, which is in no order, `True` for `is_sorted()` after a claim of
/// the ascending order, and `False` for `is_sorted(descending=True)`, and the other way round
/// after a claim of the descending order. The claim is not checked, which the streaming engine,
/// that reads the rows, shows. `nulls_last` is no Boolean that engine's execution reads, which the
/// claim built above holds.
#[test]
fn set_sorted_is_read_by_what_asks_whether_the_values_are_in_order() {
    let frame = unordered();
    let asks = |descending: bool| Arguments::new().with("descending", boolean(descending));
    for (claimed, ascending, descending) in [(false, true, false), (true, false, true)] {
        let marked = method("Expr.set_sorted", col("a"), &asks(claimed)).expect("builds");
        let mut answers = Vec::new();
        for asked in [false, true] {
            let is_sorted =
                method("Expr.is_sorted", marked.clone(), &asks(asked)).expect("the method builds");
            let result = run_in_memory(frame.clone().lazy().select([is_sorted.alias("out")]));
            answers.push(
                result
                    .column("out")
                    .expect("a column")
                    .bool()
                    .expect("flags")
                    .get(0),
            );
        }
        assert_eq!(
            answers,
            [Some(ascending), Some(descending)],
            "claimed descending {claimed}"
        );
    }
}

/// It gives the values it follows as they are, their dtype and their count: Python Polars 2.2.0
/// gives `[3, 1, 2]` of `[3, 1, 2]` whatever the claim.
#[test]
fn set_sorted_gives_the_values_as_they_are() {
    let frame = unordered();
    for (descending, nulls_last) in [(None, None), (Some(true), None), (Some(true), Some(true))] {
        let built = method("Expr.set_sorted", col("a"), &claim(descending, nulls_last))
            .expect("the method builds");
        let result = selected(&frame, built);
        assert_eq!(integers(&result, "out"), [Some(3), Some(1), Some(2)]);
        assert_eq!(result.column("out").unwrap().dtype(), &DataType::Int64);
    }
}

/// An argument that is not a Boolean is refused by the builder, as for every Boolean.
#[test]
fn set_sorted_refuses_an_argument_that_is_no_boolean() {
    for name in ["descending", "nulls_last"] {
        let refused = method(
            "Expr.set_sorted",
            col("a"),
            &Arguments::new().with(name, Argument::Choice("yes".to_owned())),
        );
        assert!(refused.is_err(), "{name} took a string for a Boolean");
    }
}

/// With a seed the order is the one Python Polars 2.2.0 gives, of the indices `0` to `9` and of
/// `[1, 2, 3]`: seed 0 gives `3, 0, 5, 8, 6, 1, 2, 7, 9, 4`, seed 1 gives
/// `4, 9, 8, 1, 6, 0, 3, 7, 5, 2` and `[2, 3, 1]`, and seed 7 gives `8, 5, 3, 9, 0, 7, 2, 1, 4, 6`;
/// a seed is the same in each run.
#[test]
fn shuffle_with_a_seed_gives_the_order_python_gives() {
    let seeded = |seed: i64| Arguments::new().with("seed", Argument::Integer(seed));
    let indices = |seed: i64| {
        let built = method("Expr.shuffle", col("a"), &seeded(seed)).expect("the method builds");
        integers(&selected(&ten(), built), "out")
            .into_iter()
            .collect::<Option<Vec<i64>>>()
            .expect("no null")
    };
    assert_eq!(indices(0), [3, 0, 5, 8, 6, 1, 2, 7, 9, 4]);
    assert_eq!(indices(1), [4, 9, 8, 1, 6, 0, 3, 7, 5, 2]);
    assert_eq!(indices(7), [8, 5, 3, 9, 0, 7, 2, 1, 4, 6]);
    assert_eq!(indices(1), indices(1));
    let three = DataFrame::new(3, vec![Series::new("a".into(), [1_i64, 2, 3]).into()]).unwrap();
    let built = method("Expr.shuffle", col("a"), &seeded(1)).expect("the method builds");
    assert_eq!(
        integers(&selected(&three, built), "out"),
        [Some(2), Some(3), Some(1)]
    );
}

/// Without a seed the order is a permutation of the values, which differs from run to run, so a
/// test sees the values, the dtype and the count: the ten indices come back as the ten indices.
#[test]
fn shuffle_without_a_seed_gives_the_values_in_some_order() {
    for arguments in [
        no_arguments(),
        Arguments::new().with("seed", Argument::Boolean(None)),
    ] {
        let built = method("Expr.shuffle", col("a"), &arguments).expect("the method builds");
        let result = selected(&ten(), built);
        assert_eq!(result.column("out").unwrap().dtype(), &DataType::Int64);
        let mut indices: Vec<i64> = integers(&result, "out")
            .into_iter()
            .collect::<Option<Vec<i64>>>()
            .expect("no null");
        indices.sort_unstable();
        assert_eq!(indices, (0..10).collect::<Vec<i64>>());
    }
}

/// The arm of no seed, which a test of the values cannot tell from a fixed seed: a document with no
/// seed builds the expression that `shuffle(None)` builds, which draws the order at random, and a
/// document with a seed, `0` among them, builds one that does not. The catalogue refuses a Boolean
/// where a method takes an integer, so no document holds a seed written as a Boolean of `None`; the
/// builder is given that argument directly here, for its arm that reads such an argument as no seed
/// is held to the same expression. No chance decides it, for the expressions are compared and not
/// the orders they give.
#[test]
fn shuffle_builds_no_seed_where_none_is_given_and_the_seed_where_one_is() {
    let unseeded = col("a").shuffle(None);
    for arguments in [
        no_arguments(),
        Arguments::new().with("seed", Argument::Boolean(None)),
    ] {
        let built = method("Expr.shuffle", col("a"), &arguments).expect("the method builds");
        assert_eq!(built, unseeded);
    }
    for seed in [0_i64, 1, i64::MAX] {
        let arguments = Arguments::new().with("seed", Argument::Integer(seed));
        let built = method("Expr.shuffle", col("a"), &arguments).expect("the method builds");
        assert_ne!(built, unseeded, "seed {seed}");
        assert_eq!(
            built,
            col("a").shuffle(Some(u64::try_from(seed).expect("a seed")))
        );
    }
}

/// The seed is a `u64`, as Python's binding takes it: a negative one is refused by the builder,
/// which the walk refuses before it, and the largest integer a document holds is taken. A seed that
/// is no integer is refused too.
#[test]
fn shuffle_refuses_a_seed_that_is_no_unsigned_integer() {
    let seeded = |seed: Argument| Arguments::new().with("seed", seed);
    let refused = method("Expr.shuffle", col("a"), &seeded(Argument::Integer(-1)));
    assert!(matches!(
        refused,
        Err(BuildError::OutOfRange { parameter, .. }) if parameter == "seed"
    ));
    assert!(
        method(
            "Expr.shuffle",
            col("a"),
            &seeded(Argument::Integer(i64::MAX))
        )
        .is_ok()
    );
    assert!(
        method(
            "Expr.shuffle",
            col("a"),
            &seeded(Argument::Choice("a".to_owned()))
        )
        .is_err()
    );
}
