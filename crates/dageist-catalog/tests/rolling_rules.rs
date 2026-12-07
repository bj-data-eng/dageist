//! The rules of the rolling methods, which refuse by what Polars does whatever the values are.

use dageist_catalog::allowed::{forbids_numbers, forbids_receiver};
use dageist_engine_contract::{Dtype, Field, Rule};

fn a_struct() -> Dtype {
    Dtype::Struct(vec![Field::new("x", Dtype::Int64)])
}

#[test]
fn a_struct_is_refused_to_the_statistics_that_cast_it_to_numbers_and_to_no_other() {
    for entry in [
        "Expr.rolling_mean",
        "Expr.rolling_mean_by",
        "Expr.rolling_median",
        "Expr.rolling_median_by",
        "Expr.rolling_quantile",
        "Expr.rolling_quantile_by",
        "Expr.rolling_std",
        "Expr.rolling_std_by",
        "Expr.rolling_var",
        "Expr.rolling_var_by",
    ] {
        let (rule, _) = forbids_receiver(entry, &a_struct()).expect("a struct is refused");
        assert_eq!(rule, Rule::RollingValuesAreNotAStruct, "{entry}");
    }
    for entry in [
        "Expr.rolling_max",
        "Expr.rolling_min",
        "Expr.rolling_sum",
        "Expr.rolling_rank",
        "Expr.rolling_skew",
        "Expr.rolling_kurtosis",
    ] {
        assert!(forbids_receiver(entry, &a_struct()).is_none(), "{entry}");
    }
    assert!(forbids_receiver("Expr.rolling_mean", &Dtype::Int64).is_none());
}

#[test]
fn more_samples_than_the_window_holds_are_refused_where_polars_refuses_them() {
    for entry in [
        "Expr.rolling_sum",
        "Expr.rolling_min",
        "Expr.rolling_max",
        "Expr.rolling_mean",
        "Expr.rolling_median",
        "Expr.rolling_std",
        "Expr.rolling_var",
        "Expr.rolling_rank",
        "Expr.rolling_quantile",
        "polars.rolling_corr",
        "polars.rolling_cov",
    ] {
        let (rule, said) = forbids_numbers(entry, &[("window_size", 2), ("min_samples", 3)])
            .expect("a window that needs more than it holds is refused");
        assert_eq!(rule, Rule::RollingMinSamplesFitsTheWindow, "{entry}");
        assert_eq!(said, "`min_samples` (3) should be <= `window_size` (2)");
        assert!(
            forbids_numbers(entry, &[("window_size", 3), ("min_samples", 3)]).is_none(),
            "{entry}"
        );
        assert!(
            forbids_numbers(entry, &[("window_size", 2)]).is_none(),
            "{entry}"
        );
    }
}

#[test]
fn the_skew_and_the_kurtosis_give_nothing_for_it_and_are_not_refused() {
    for entry in ["Expr.rolling_skew", "Expr.rolling_kurtosis"] {
        assert!(
            forbids_numbers(entry, &[("window_size", 2), ("min_samples", 3)]).is_none(),
            "{entry}"
        );
    }
}

#[test]
fn a_quantile_is_given_a_window_of_two_values_where_it_is_not_given_one() {
    assert!(forbids_numbers("Expr.rolling_quantile", &[("min_samples", 2)]).is_none());
    let (rule, said) =
        forbids_numbers("Expr.rolling_quantile", &[("min_samples", 3)]).expect("refused");
    assert_eq!(rule, Rule::RollingMinSamplesFitsTheWindow);
    assert_eq!(said, "`min_samples` (3) should be <= `window_size` (2)");
    assert!(forbids_numbers("Expr.rolling_sum", &[("min_samples", 3)]).is_none());
}
