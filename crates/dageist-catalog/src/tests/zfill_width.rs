use dageist_engine_contract::limits::{Limit, LimitExceeded};
use dageist_engine_contract::{Call, Expression, Given, Start, Value};

use crate::call::zfill_too_wide;
use crate::entry;

fn typed(number: i64) -> Value {
    Value::Expression(Expression::from_parts(
        Start::Call(Call::from_parts(
            "polars.lit",
            vec![Given::new("value", Value::Integer(number))],
        )),
        vec![],
    ))
}

fn over(id: &'static str, value: Value) -> Option<LimitExceeded> {
    let call = Call::from_parts(id, vec![Given::new("length", value)]);
    zfill_too_wide(&call, entry(id).expect("an entry"))
}

#[test]
fn a_width_typed_in_past_what_polars_writes_is_held_and_the_edge_and_below_it_are_not() {
    let most = i64::try_from(Limit::ZfillCharacters.maximum()).unwrap();
    assert_eq!(over("Expr.str.zfill", typed(most)), None);
    assert_eq!(over("Expr.str.zfill", typed(0)), None);
    assert_eq!(over("Expr.str.zfill", typed(-1)), None);
    assert_eq!(
        over("Expr.str.zfill", typed(most + 1)),
        Some(LimitExceeded::new(Limit::ZfillCharacters, 65_536))
    );
    assert_eq!(
        over("Expr.str.zfill", Value::Integer(i64::MAX)),
        Some(LimitExceeded::new(Limit::ZfillCharacters, i64::MAX as u64))
    );
}

#[test]
fn a_width_the_rows_decide_and_the_other_pads_are_not_judged_by_the_catalogue() {
    let column = Value::Expression(Expression::from_parts(
        Start::Call(Call::from_parts(
            "polars.col",
            vec![Given::new("name", Value::Columns(vec!["n".to_owned()]))],
        )),
        vec![],
    ));
    assert_eq!(over("Expr.str.zfill", column), None);
    // Only `str.zfill` is held to what Polars writes the zeros through.
    assert_eq!(over("Expr.str.pad_start", typed(1_000_000)), None);
}
