use dageist_engine_contract::{Call, NamedArgument, Rule, Value};

use crate::call::week_mask_refused;
use crate::{Dtypes, Kind, entry};

fn refused(id: &'static str, mask: Vec<Option<bool>>) -> Option<(Rule, String)> {
    let mask = Value::List(mask.into_iter().map(Value::Boolean).collect());
    let call = Call::from_parts(id, vec![NamedArgument::new("week_mask", mask)]);
    week_mask_refused(&call, entry(id).expect("an entry"))
}

#[test]
fn a_week_mask_of_seven_booleans_with_a_day_true_is_not_refused() {
    let week: Vec<Option<bool>> = (0..7).map(|day| Some(day < 5)).collect();
    assert_eq!(refused("Expr.dt.is_business_day", week), None);
}

#[test]
fn a_week_mask_with_every_day_off_is_refused_by_the_rule_that_wants_one_day_on() {
    let (rule, said) = refused("Expr.dt.is_business_day", vec![Some(false); 7]).expect("refused");
    assert_eq!(rule, Rule::WeekMaskHasABusinessDay);
    assert!(said.contains("at least one business day"), "{said}");
}

#[test]
fn a_week_mask_of_another_length_or_an_unset_boolean_is_refused_by_the_rule_of_seven_booleans() {
    for length in [0, 1, 6, 8, 9] {
        let (rule, said) =
            refused("polars.business_day_count", vec![Some(true); length]).expect("refused");
        assert_eq!(rule, Rule::WeekMaskIsSevenFlags);
        assert_eq!(
            said,
            format!("expected a sequence of length 7 (got {length})")
        );
    }
    let mut unset = vec![Some(true); 7];
    unset[3] = None;
    let (rule, said) = refused("Expr.dt.add_business_days", unset).expect("refused");
    assert_eq!(rule, Rule::WeekMaskIsSevenFlags);
    assert_eq!(said, "'None' is not an instance of 'bool'");
}

#[test]
fn an_entry_with_no_week_mask_is_never_refused_for_one() {
    assert_eq!(refused("Expr.dt.year", vec![Some(false); 7]), None);
}

#[test]
fn a_week_mask_that_holds_what_is_no_boolean_is_left_to_the_dtype_of_its_items() {
    for item in [Value::Integer(1), Value::String("on".to_owned())] {
        let call = Call::from_parts(
            "Expr.dt.is_business_day",
            vec![NamedArgument::new("week_mask", Value::List(vec![item; 7]))],
        );
        assert_eq!(
            week_mask_refused(&call, entry("Expr.dt.is_business_day").expect("an entry")),
            None
        );
    }
}

#[test]
fn the_holidays_of_a_business_day_call_are_an_expression_of_a_list() {
    for id in [
        "Expr.dt.add_business_days",
        "Expr.dt.is_business_day",
        "polars.business_day_count",
    ] {
        let holidays = entry(id)
            .expect("an entry")
            .parameters()
            .iter()
            .find(|parameter| parameter.name() == "holidays")
            .expect("a parameter of holidays");
        assert_eq!(holidays.kind(), Kind::Expression(&[Dtypes::List]), "{id}");
    }
}
