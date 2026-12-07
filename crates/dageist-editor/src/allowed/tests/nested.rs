//! The classes of lists and arrays: one for each scalar element dtype the tables cover.

use super::local::offer;

use dageist_catalog::allowed::{Inner, Representative};

#[test]
fn a_method_that_depends_on_the_element_is_refused_by_a_rule_after_a_class_it_is_not_measured_on() {
    use crate::allowed::{After, Chosen, OfferPlace, Verdict};
    use dageist_catalog::allowed::table::{SENSITIVE, measured_classes};
    use dageist_catalog::allowed::{Context, Outer, Shape};
    use dageist_engine_contract::RefusalSource;
    let mut allowed = Vec::new();
    for id in SENSITIVE {
        let entry = dageist_catalog::entry(id).expect("an entry");
        // A function starts an expression and follows no value: what it meets is judged by the
        // class of each expression it is given, which the walk reads.
        if entry.applies() != dageist_catalog::Applies::Expression {
            continue;
        }
        for class in Representative::ALL
            .into_iter()
            .filter(|class| class.is_nested() && !measured_classes(id).contains(class))
        {
            let place = OfferPlace::new(
                Context::step(Outer::Select),
                After::Value {
                    dtype: class,
                    shape: Shape::Many,
                },
            );
            // Polars is not asked of what the tables do not measure, and may panic on it: the
            // call is refused, and not allowed with nothing said of it.
            let by_a_rule = matches!(
                offer(entry, &place, &Chosen::default()),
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
    use crate::allowed::{After, Chosen, OfferPlace, Verdict};
    use dageist_catalog::allowed::{Context, Outer, Shape};
    use dageist_engine_contract::RefusalSource;
    // A fill takes a strategy in place of a value, so no line of the dtype table is asked of it.
    let entry = dageist_catalog::entry("Expr.fill_null").expect("an entry");
    for class in [
        Representative::List(Inner::Duration),
        Representative::Array(Inner::Null),
        Representative::List(Inner::Time),
    ] {
        let place = OfferPlace::new(
            Context::step(Outer::Select),
            After::Value {
                dtype: class,
                shape: Shape::Many,
            },
        );
        for strategy in ["forward", "mean", "zero"] {
            let verdict = offer(
                entry,
                &place,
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
