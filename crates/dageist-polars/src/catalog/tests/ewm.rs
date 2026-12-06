//! The exponentially weighted methods built through the catalogue and run on a small table, against
//! values worked out by hand, and the refusals of the decay in the words Python's `_prepare_alpha`
//! gives them.

use polars::prelude::{IntoLazy, col, df};

use crate::catalog::{Argument, Arguments};
use dageist_engine_contract::BuildError;

use super::build::{floats, method, run};

fn float(value: f64) -> Argument {
    Argument::Float(value)
}

/// `Expr.ewm_mean` of the column `x`, given `way` as the decay, run, and the floats it gives.
fn means(way: &'static str, value: f64) -> Result<Vec<f64>, BuildError> {
    let frame = df!("x" => [1.0_f64, 2.0, 3.0]).unwrap();
    let expr = method(
        "Expr.ewm_mean",
        col("x"),
        &Arguments::new().with(way, float(value)),
    )?;
    let out = run(frame.lazy().select([expr.alias("out")]));
    Ok(floats(&out, "out")
        .into_iter()
        .map(|value| value.expect("a value"))
        .collect())
}

/// The mean of 1, 2, 3 weighted by `(1 - alpha)` to the number of rows before, for `alpha` a half,
/// worked by hand: one, then (2 + 1/2) over (1 + 1/2), then (3 + 2/2 + 1/4) over (1 + 1/2 + 1/4).
const HALF: [f64; 3] = [1.0, 2.5 / 1.5, 4.25 / 1.75];

#[test]
fn each_way_of_giving_the_decay_becomes_the_smoothing_factor_python_makes_of_it() {
    // A centre of mass of one, a span of three, a half-life of one row and a factor of a half are the
    // same decay.
    for (way, value) in [
        ("com", 1.0),
        ("span", 3.0),
        ("half_life", 1.0),
        ("alpha", 0.5),
    ] {
        let found = means(way, value).unwrap_or_else(|error| panic!("{way}: {error}"));
        for (found, expected) in found.iter().zip(HALF) {
            assert!(
                (found - expected).abs() < 1e-9,
                "{way}={value}: {found} is not {expected}"
            );
        }
    }
}

#[test]
fn a_decay_outside_its_range_is_refused_in_python_words() {
    for (way, value, said) in [
        ("com", -1.0, "require `com` >= 0 (found -1.0)"),
        ("span", 0.5, "require `span` >= 1 (found 0.5)"),
        ("half_life", 0.0, "require `half_life` > 0 (found 0.0)"),
        ("alpha", 0.0, "require 0 < `alpha` <= 1 (found 0.0)"),
        ("alpha", 2.0, "require 0 < `alpha` <= 1 (found 2.0)"),
    ] {
        let error = means(way, value).expect_err(way);
        assert!(error.to_string().contains(said), "{way}: {error}");
    }
}

#[test]
fn none_of_the_four_and_more_than_one_are_refused_in_python_words() {
    let none = method("Expr.ewm_mean", col("x"), &Arguments::new()).expect_err("no decay");
    assert!(
        none.to_string()
            .contains("one of `com`, `span`, `half_life`, or `alpha` must be set"),
        "{none}"
    );
    let both = method(
        "Expr.ewm_mean",
        col("x"),
        &Arguments::new()
            .with("com", float(1.0))
            .with("span", float(3.0)),
    )
    .expect_err("two decays");
    assert!(
        both.to_string()
            .contains("parameters `com`, `span`, `half_life`, and `alpha` are mutually exclusive"),
        "{both}"
    );
}
