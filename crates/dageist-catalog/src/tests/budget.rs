use dageist_engine_contract::limits::{
    Limit, LimitExceeded, MAX_MADE_VALUES, MAX_SPLIT_FIELDS, MAX_ZFILL_CHARACTERS,
};
use dageist_engine_contract::{Call, Expression, Given, Start, Value};

use crate::call::made_over_budget;
use crate::{Counting, Family, Role, entries, entry};

fn typed(number: i64) -> Value {
    Value::Expression(Expression::from_parts(
        Start::Call(Call::from_parts(
            "polars.lit",
            vec![Given::new("value", Value::Integer(number))],
        )),
        vec![],
    ))
}

fn over(id: &'static str, parameter: &'static str, value: Value) -> Option<LimitExceeded> {
    let call = Call::from_parts(id, vec![Given::new(parameter, value)]);
    made_over_budget(&call, entry(id).expect("an entry"))
}

#[test]
fn a_text_padded_or_split_to_a_count_typed_in_is_held_to_the_budget_of_its_limit() {
    for (id, limit) in [
        ("Expr.str.pad_start", Limit::MadeCharacters),
        ("Expr.str.pad_end", Limit::MadeCharacters),
        ("Expr.str.zfill", Limit::MadeZeros),
    ] {
        let most = i64::try_from(limit.maximum()).unwrap();
        assert_eq!(over(id, "length", typed(most)), None, "{id}");
        assert_eq!(over(id, "length", typed(-1)), None, "{id}");
        assert_eq!(
            over(id, "length", typed(most + 1)),
            Some(LimitExceeded::new(limit, limit.maximum() + 1)),
            "{id}"
        );
    }
    // Two budgets: a length that the budget holds and `zfill` does not.
    let between = i64::try_from(MAX_ZFILL_CHARACTERS).unwrap() + 1;
    assert_eq!(over("Expr.str.pad_start", "length", typed(between)), None);
    assert!(over("Expr.str.zfill", "length", typed(between)).is_some());

    // A split into `n` pieces makes `n` fields, and `split_exact` one more.
    let most = i64::try_from(MAX_SPLIT_FIELDS).unwrap();
    assert_eq!(over("Expr.str.splitn", "n", Value::Integer(most)), None);
    assert_eq!(
        over("Expr.str.splitn", "n", Value::Integer(most + 1)),
        Some(LimitExceeded::new(Limit::MadeFields, MAX_SPLIT_FIELDS + 1))
    );
    assert_eq!(
        over("Expr.str.split_exact", "n", Value::Integer(most - 1)),
        None
    );
    assert_eq!(
        over("Expr.str.split_exact", "n", Value::Integer(most)),
        Some(LimitExceeded::new(Limit::MadeFields, MAX_SPLIT_FIELDS + 1))
    );
}

#[test]
fn a_count_the_rows_decide_is_not_judged_by_the_catalogue() {
    let column = Value::Expression(Expression::from_parts(
        Start::Call(Call::from_parts(
            "polars.col",
            vec![Given::new("name", Value::Columns(vec!["n".to_owned()]))],
        )),
        vec![],
    ));
    assert_eq!(over("Expr.str.pad_start", "length", column), None);
}

#[test]
fn every_call_that_makes_values_of_a_count_is_one_the_budget_knows() {
    // The calls the catalogue says make values of their arguments are the functions that start a
    // range, which the engine counts; the methods of text that pad to a length or split into a
    // number of fields are held here. A new one that is neither is a call to hold to the budget.
    let mut known: Vec<&str> = Vec::new();
    for entry in entries() {
        let id = entry.id().as_str();
        let pads = entry.family() == Family::Text
            && entry
                .parameters()
                .iter()
                .any(|parameter| parameter.role() == Role::Length && parameter.is_needed());
        let counted = Counting::of(entry, &[]) == Some(Counting::TheArguments);
        let splits = matches!(id, "Expr.str.splitn" | "Expr.str.split_exact");
        if pads || counted || splits {
            known.push(id);
        }
    }
    assert_eq!(
        known,
        [
            "Expr.str.pad_end",
            "Expr.str.pad_start",
            "Expr.str.split_exact",
            "Expr.str.splitn",
            "Expr.str.zfill",
            "polars.date_range",
            "polars.datetime_range",
            "polars.int_range",
            "polars.linear_space",
            "polars.repeat",
            "polars.time_range",
        ]
    );
}
