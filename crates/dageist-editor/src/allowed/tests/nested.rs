//! The classes of lists and arrays: one for each scalar inner dtype the tables cover.

use super::local::offer;

use dageist_catalog::allowed::{Inner, Representative};

#[test]
fn a_method_that_reads_the_inner_dtype_is_refused_by_a_rule_after_a_class_not_measured_for_it() {
    use crate::allowed::{After, Chosen, InsertionPoint, Verdict};
    use dageist_catalog::allowed::table::{SENSITIVE, measured_classes};
    use dageist_catalog::allowed::{Context, Outer, ResultLength};
    use dageist_engine_contract::RefusalSource;
    let mut allowed = Vec::new();
    for id in SENSITIVE {
        let entry = dageist_catalog::entry(id).expect("an entry");
        // A function begins an expression and follows no value: what it combines is judged by
        // the class of each expression it is given, which the walk reads.
        if entry.applies() != dageist_catalog::Applies::Expression {
            continue;
        }
        for class in Representative::ALL
            .into_iter()
            .filter(|class| class.is_nested() && !measured_classes(id).contains(class))
        {
            let insertion_point = InsertionPoint::new(
                Context::step(Outer::Select),
                After::Value {
                    dtype: class,
                    result_length: ResultLength::FrameLength,
                },
            );
            // Polars is not asked of what the tables do not measure, and may panic on it: the
            // call is refused, and not allowed with no reason given.
            let by_a_rule = matches!(
                offer(entry, &insertion_point, &Chosen::default()),
                Verdict::Refused(refusal) if matches!(refusal.source(), RefusalSource::Rule(_))
            );
            if !by_a_rule {
                allowed.push(format!("{id} after {class}"));
            }
        }
    }
    assert!(
        allowed.is_empty(),
        "{} calls follow a class they are not measured on without a rule that refuses them: {:?}",
        allowed.len(),
        &allowed[..allowed.len().min(12)]
    );
}

#[test]
fn a_fill_by_a_strategy_is_refused_after_a_class_it_is_not_measured_on() {
    use crate::allowed::{After, Chosen, InsertionPoint, Verdict};
    use dageist_catalog::allowed::{Context, Outer, ResultLength};
    use dageist_engine_contract::RefusalSource;
    // A fill takes a strategy in place of a value, so no line of the dtype table is asked of it.
    let entry = dageist_catalog::entry("Expr.fill_null").expect("an entry");
    for class in [
        Representative::List(Inner::Duration),
        Representative::Array(Inner::Null),
        Representative::List(Inner::Time),
    ] {
        let insertion_point = InsertionPoint::new(
            Context::step(Outer::Select),
            After::Value {
                dtype: class,
                result_length: ResultLength::FrameLength,
            },
        );
        for strategy in ["forward", "mean", "zero"] {
            let verdict = offer(
                entry,
                &insertion_point,
                &Chosen::default().with_options(&[("strategy", strategy)]),
            );
            assert!(
                matches!(
                    &verdict,
                    Verdict::Refused(refusal) if matches!(refusal.source(), RefusalSource::Rule(_))
                ),
                "a fill by {strategy} after {class}: {verdict:?}"
            );
        }
    }
}

/// `explode` and `list.explode` are offered after a `List` or an `Array` as its elements, a count
/// of values, and after a column that is neither as that column, which Polars gives as it is: as
/// many values, and one where it follows one. `arr.explode` follows arrays only, and is offered as
/// their elements.
#[test]
fn explode_is_offered_as_the_elements_of_a_list_and_as_the_column_it_follows_that_is_no_list() {
    use crate::allowed::{After, Chosen, InsertionPoint, Verdict};
    use dageist_catalog::allowed::{Context, Outer, ResultLength};
    let result_length_of = |id: &str, dtype: Representative, result_length: ResultLength| {
        let entry = dageist_catalog::entry(id).expect("an entry");
        let insertion_point = InsertionPoint::new(
            Context::step(Outer::Select),
            After::Value {
                dtype,
                result_length,
            },
        );
        match offer(entry, &insertion_point, &Chosen::default()) {
            Verdict::Allowed(allowance) => Some(allowance.result_length()),
            Verdict::Refused(_) => None,
        }
    };
    for (class, result_length, offered) in [
        (
            Representative::Int64,
            ResultLength::FrameLength,
            ResultLength::FrameLength,
        ),
        (
            Representative::Int64,
            ResultLength::Scalar,
            ResultLength::Scalar,
        ),
        (
            Representative::String,
            ResultLength::FrameLength,
            ResultLength::FrameLength,
        ),
        (
            Representative::Date,
            ResultLength::FrameLength,
            ResultLength::FrameLength,
        ),
        (
            Representative::Struct,
            ResultLength::FrameLength,
            ResultLength::FrameLength,
        ),
        (
            Representative::List(Inner::Int64),
            ResultLength::FrameLength,
            ResultLength::Counted,
        ),
        (
            Representative::List(Inner::String),
            ResultLength::FrameLength,
            ResultLength::Counted,
        ),
        (
            Representative::Array(Inner::Int64),
            ResultLength::FrameLength,
            ResultLength::Counted,
        ),
    ] {
        for id in ["Expr.explode", "Expr.list.explode"] {
            assert_eq!(
                result_length_of(id, class, result_length),
                Some(offered),
                "{id} after {class}, {result_length:?}"
            );
        }
    }
    for (class, offered) in [
        (
            Representative::Array(Inner::Int64),
            Some(ResultLength::Counted),
        ),
        (Representative::List(Inner::Int64), None),
        (Representative::Int64, None),
    ] {
        assert_eq!(
            result_length_of("Expr.arr.explode", class, ResultLength::FrameLength),
            offered,
            "arr.explode after {class}"
        );
    }
}
