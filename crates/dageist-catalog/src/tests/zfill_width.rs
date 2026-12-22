use dageist_engine_contract::limits::{Limit, LimitExceeded};
use dageist_engine_contract::{
    Call, DocumentDtype, Dtype, Expression, NamedArgument, Root, TimeZonePolicy, Value,
};

use crate::call::zfill_too_wide;
use crate::entry;

fn integer_literal(integer: i64) -> Value {
    Value::Expression(Expression::from_parts(
        Root::Call(Call::from_parts(
            "polars.lit",
            vec![NamedArgument::new("value", Value::Integer(integer))],
        )),
        vec![],
    ))
}

fn over(id: &'static str, value: Value) -> Option<LimitExceeded> {
    let call = Call::from_parts(id, vec![NamedArgument::new("length", value)]);
    zfill_too_wide(&call, entry(id).expect("an entry"))
}

#[test]
fn a_literal_width_above_what_polars_writes_is_held_and_the_edge_and_below_it_are_not() {
    let most = i64::try_from(Limit::ZfillCharacters.maximum()).unwrap();
    assert_eq!(over("Expr.str.zfill", integer_literal(most)), None);
    assert_eq!(over("Expr.str.zfill", integer_literal(0)), None);
    assert_eq!(over("Expr.str.zfill", integer_literal(-1)), None);
    assert_eq!(
        over("Expr.str.zfill", integer_literal(most + 1)),
        Some(LimitExceeded::new(Limit::ZfillCharacters, 65_536))
    );
    assert_eq!(
        over("Expr.str.zfill", Value::Integer(i64::MAX)),
        Some(LimitExceeded::new(Limit::ZfillCharacters, i64::MAX as u64))
    );
}

#[test]
fn a_literal_width_with_an_explicit_dtype_is_not_taken_as_the_integer_it_was_written_as() {
    // Given `Boolean`, a literal of 70000 is `true`, and given `Int8` it is refused when it is
    // built.
    let given = |dtype: Dtype| {
        let dtype = DocumentDtype::new(dtype, TimeZonePolicy::Validate).expect("a dtype");
        Value::Expression(Expression::from_parts(
            Root::Call(Call::from_parts(
                "polars.lit",
                vec![
                    NamedArgument::new("value", Value::Integer(70_000)),
                    NamedArgument::new("dtype", Value::Dtype(dtype)),
                ],
            )),
            vec![],
        ))
    };
    for dtype in [Dtype::Boolean, Dtype::Int32] {
        assert_eq!(
            over("Expr.str.zfill", given(dtype.clone())),
            None,
            "{dtype:?}"
        );
    }
}

#[test]
fn a_width_the_rows_decide_and_the_other_pads_are_not_judged_by_the_catalogue() {
    let column = Value::Expression(Expression::from_parts(
        Root::Call(Call::from_parts(
            "polars.col",
            vec![NamedArgument::new(
                "name",
                Value::Columns(vec!["n".to_owned()]),
            )],
        )),
        vec![],
    ));
    assert_eq!(over("Expr.str.zfill", column), None);
    // Only `str.zfill` is held to what Polars writes the zeros through.
    assert_eq!(over("Expr.str.pad_start", integer_literal(1_000_000)), None);
}
