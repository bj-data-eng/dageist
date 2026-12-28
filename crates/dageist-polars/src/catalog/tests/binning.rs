//! `bin_intervals`, `bin_quantiles` and `bin_ranks` built through the catalogue and executed on a
//! column of the integers 1, 5, 3 and 2 and a null, against the bins that Python Polars 2.2.0
//! gives, each worked out below by hand.

use polars::prelude::{DataFrame, DataType, IntoLazy, PolarsResult, Series, col, df};

use dageist_engine_contract::BuildError;
use dageist_engine_contract::limits::{Limit, LimitExceeded, MAX_BIN_COUNT};

use crate::catalog::{Argument, Arguments};

use super::build::{boolean, many, method, string};

fn values() -> DataFrame {
    df!("v" => [Some(1_i64), Some(5), Some(3), Some(2), None]).expect("a column")
}

fn given(parameters: &[(&'static str, Argument)]) -> Arguments {
    parameters
        .iter()
        .fold(Arguments::new(), |arguments, (name, argument)| {
            arguments.with(name, argument.clone())
        })
}

fn run(id: &str, parameters: &[(&'static str, Argument)]) -> PolarsResult<Series> {
    let expr = method(id, col("v"), &given(parameters)).expect("the method builds");
    crate::startup::ensure();
    let out = values().lazy().select([expr.alias("out")]).collect()?;
    Ok(out.column("out")?.as_materialized_series().clone())
}

/// The index of the bin of each value, where `labels` is `False`.
fn bins(id: &str, parameters: &[(&'static str, Argument)]) -> Vec<Option<u32>> {
    let mut all = vec![("labels", Argument::Boolean(Some(false)))];
    all.extend_from_slice(parameters);
    run(id, &all)
        .expect("Polars runs the method")
        .u32()
        .expect("`UInt32` bins")
        .iter()
        .collect()
}

fn integers(values: &[i64]) -> Argument {
    many(
        values
            .iter()
            .map(|value| Argument::Integer(*value))
            .collect(),
    )
}

fn floats(values: &[f64]) -> Argument {
    many(values.iter().map(|value| Argument::Float(*value)).collect())
}

fn labels(labels: &[&str]) -> Argument {
    many(labels.iter().map(|label| string(label)).collect())
}

const fn some(bins: [u32; 4]) -> [Option<u32>; 5] {
    [
        Some(bins[0]),
        Some(bins[1]),
        Some(bins[2]),
        Some(bins[3]),
        None,
    ]
}

/// The breakpoints 2 and 3 close each bin on the left, `[2, 3)`, and on the right with
/// `right_closed`, `(2, 3]`.
#[test]
fn breakpoints_bound_each_bin_on_the_side_that_right_closed_says() {
    let breaks = ("intervals", integers(&[2, 3]));
    assert_eq!(
        bins("Expr.bin_intervals", std::slice::from_ref(&breaks)),
        some([0, 2, 2, 1])
    );
    assert_eq!(
        bins(
            "Expr.bin_intervals",
            &[breaks, ("right_closed", boolean(true))]
        ),
        some([0, 2, 1, 0])
    );
}

/// A count makes bins of equal width over 1 to 5: of two, the threshold is 3, and of three, the
/// thresholds 7/3 and 11/3 round up to 3 and 4. Closed on the right, the threshold of two is 3
/// and belongs to the first bin.
#[test]
fn a_count_makes_bins_of_equal_width() {
    let count = |count| [("intervals", Argument::Integer(count))];
    assert_eq!(bins("Expr.bin_intervals", &count(2)), some([0, 1, 1, 0]));
    assert_eq!(bins("Expr.bin_intervals", &count(3)), some([0, 2, 1, 0]));
    assert_eq!(
        bins(
            "Expr.bin_intervals",
            &[
                ("intervals", Argument::Integer(2)),
                ("right_closed", boolean(true))
            ]
        ),
        some([0, 1, 0, 0])
    );
}

/// The quantile `q` of the four sorted values 1, 2, 3 and 5 is the one at `floor(q * 3)`: the
/// median 2 for two bins, and 3 for 0.75, whether it is given as a list or as a float.
#[test]
fn quantiles_take_their_breakpoints_from_the_values() {
    let quantiles = |given| [("quantiles", given)];
    let median = quantiles(Argument::Integer(2));
    assert_eq!(bins("Expr.bin_quantiles", &median), some([0, 1, 1, 1]));
    assert_eq!(
        bins(
            "Expr.bin_quantiles",
            &[
                ("quantiles", Argument::Integer(2)),
                ("right_closed", boolean(true))
            ]
        ),
        some([0, 1, 1, 0])
    );
    for upper in [floats(&[0.75]), Argument::Float(0.75)] {
        assert_eq!(
            bins("Expr.bin_quantiles", &quantiles(upper)),
            some([0, 1, 1, 0])
        );
    }
}

/// Two ranks of four values hold two each: 1 and 2, then 3 and 5. The fraction 0.25 puts the
/// first value alone, and the integers 0 and 1 are fractions too.
#[test]
fn ranks_split_the_values_by_their_position_in_sorted_order() {
    let ranks = |given| [("ranks", given)];
    assert_eq!(
        bins("Expr.bin_ranks", &ranks(Argument::Integer(2))),
        some([0, 1, 1, 0])
    );
    assert_eq!(
        bins("Expr.bin_ranks", &ranks(floats(&[0.25]))),
        some([0, 1, 1, 1])
    );
    assert_eq!(
        bins("Expr.bin_ranks", &ranks(integers(&[0, 1]))),
        some([1, 1, 1, 1])
    );
}

/// Labels make an `Enum` of them, in their order.
#[test]
fn labels_give_an_enum_of_the_bins() {
    let column = run(
        "Expr.bin_intervals",
        &[
            ("intervals", integers(&[2, 3])),
            ("labels", labels(&["c", "b", "a"])),
        ],
    )
    .expect("Polars runs the method");
    assert!(matches!(column.dtype(), DataType::Enum(..)), "{column:?}");
    let strings = column.cast(&DataType::String).expect("strings");
    assert_eq!(
        strings.str().expect("strings").iter().collect::<Vec<_>>(),
        [Some("c"), Some("a"), Some("a"), Some("b"), None]
    );
    assert_eq!(
        column
            .to_physical_repr()
            .u8()
            .expect("codes")
            .iter()
            .collect::<Vec<_>>(),
        [Some(0), Some(2), Some(2), Some(1), None]
    );
}

/// Each method takes its labels: of the median 2, the values 5, 3 and 2 are in the second bin of
/// `bin_quantiles`, and of two ranks the values 5 and 3.
#[test]
fn quantiles_and_ranks_give_the_labels_of_their_bins() {
    for (id, parameter, expected) in [
        (
            "Expr.bin_quantiles",
            "quantiles",
            ["low", "high", "high", "high"],
        ),
        ("Expr.bin_ranks", "ranks", ["low", "high", "high", "low"]),
    ] {
        let column = run(
            id,
            &[
                (parameter, Argument::Integer(2)),
                ("labels", labels(&["low", "high"])),
            ],
        )
        .expect("Polars runs the method");
        let strings = column.cast(&DataType::String).expect("strings");
        let found: Vec<_> = strings.str().expect("strings").iter().collect();
        assert_eq!(found[..4], expected.map(Some), "{id}");
        assert_eq!(found[4], None, "{id}");
    }
}

/// With `include_intervals`, each bin stands beside the breakpoints on its two sides, null at
/// the ends: of the ranks, the value 3 that starts the second bin.
#[test]
fn include_intervals_gives_the_breakpoints_beside_each_bin() {
    for (id, parameter, expected) in [
        (
            "Expr.bin_intervals",
            ("intervals", integers(&[3])),
            [
                (None, Some(3)),
                (Some(3), None),
                (Some(3), None),
                (None, Some(3)),
            ],
        ),
        (
            "Expr.bin_quantiles",
            ("quantiles", Argument::Integer(2)),
            [
                (None, Some(2)),
                (Some(2), None),
                (Some(2), None),
                (Some(2), None),
            ],
        ),
        (
            "Expr.bin_ranks",
            ("ranks", Argument::Integer(2)),
            [
                (None, Some(3)),
                (Some(3), None),
                (Some(3), None),
                (None, Some(3)),
            ],
        ),
    ] {
        let column = run(
            id,
            &[
                parameter,
                ("labels", Argument::Boolean(Some(false))),
                ("include_intervals", boolean(true)),
            ],
        )
        .expect("Polars runs the method");
        let fields = column.struct_().expect("a struct");
        let side = |name: &str| {
            fields
                .field_by_name(name)
                .expect("a field")
                .i64()
                .expect("integers")
                .iter()
                .collect::<Vec<_>>()
        };
        let sides: Vec<_> = side("left").into_iter().zip(side("right")).collect();
        assert_eq!(sides[..4], expected, "{id}");
        assert_eq!(sides[4], (None, None), "{id}");
    }
}

/// A count is `1 <= n <= MAX_BIN_COUNT`: a larger one is never built, so Polars never allocates
/// its breakpoints, and zero and a negative one are refused as Python refuses them.
#[test]
fn a_count_of_bins_past_its_bounds_is_not_built() {
    for (id, parameter) in [
        ("Expr.bin_intervals", "intervals"),
        ("Expr.bin_quantiles", "quantiles"),
        ("Expr.bin_ranks", "ranks"),
    ] {
        let built = |count: i64| {
            method(
                id,
                col("v"),
                &given(&[
                    (parameter, Argument::Integer(count)),
                    ("labels", Argument::Boolean(Some(false))),
                ]),
            )
        };
        let most = i64::try_from(MAX_BIN_COUNT).expect("a bound an `Int64` holds");
        assert!(built(most).is_ok(), "{id}");
        let Err(BuildError::OverLimit {
            parameter: named,
            exceeded,
        }) = built(most + 1)
        else {
            panic!("{id} takes a count past the bound");
        };
        assert_eq!(named, parameter, "{id}");
        assert_eq!(
            exceeded,
            LimitExceeded::new(Limit::BinCount, MAX_BIN_COUNT + 1),
            "{id}"
        );
        for count in [0, -1] {
            assert!(
                matches!(built(count), Err(BuildError::OutOfRange { .. })),
                "{id} of {count}"
            );
        }
    }
}

/// Python takes a list of strings or `False` as `labels`, and each method requires it.
#[test]
fn labels_are_a_list_of_strings_or_false() {
    let built = |labels: Option<Argument>| {
        let mut parameters = vec![("intervals", Argument::Integer(2))];
        parameters.extend(labels.map(|labels| ("labels", labels)));
        method("Expr.bin_intervals", col("v"), &given(&parameters))
    };
    assert!(matches!(built(None), Err(BuildError::Missing { .. })));
    for (wrong, given) in [
        ("True", boolean(true)),
        ("a string", string("ab")),
        (
            "a list of integers",
            many(vec![Argument::Integer(1), Argument::Integer(2)]),
        ),
    ] {
        assert!(
            matches!(built(Some(given)), Err(BuildError::WrongKind { .. })),
            "{wrong}"
        );
    }
}
