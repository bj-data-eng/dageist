//! Offers against Polars' documented behavior, each result confirmed by
//! executing Polars on its own API.

use super::local::{offer, offers, wraps};

use crate::allowed::{After, Chosen, ConditionState, Ending, InsertionPoint, Unknown, Verdict};
use dageist_catalog::allowed::{
    Context, ContextPosition, Inner, Nested, Outer, Representative, ResultLength,
};
use dageist_engine_contract::RefusalSource;
use dageist_engine_contract::{Rule, Stage};

fn entry(id: &str) -> &'static dageist_catalog::Entry {
    dageist_catalog::entry(id).unwrap_or_else(|| panic!("no entry {id}"))
}

fn after(dtype: Representative) -> After {
    After::Value {
        dtype,
        result_length: ResultLength::FrameLength,
    }
}

fn select_after(dtype: Representative) -> InsertionPoint {
    InsertionPoint::new(Context::step(Outer::Select), after(dtype))
}

fn verdict(
    id: &str,
    insertion_point: &InsertionPoint,
    arguments: &[(&str, Representative)],
) -> Verdict {
    offer(
        entry(id),
        insertion_point,
        &Chosen::default().with_arguments(arguments),
    )
}

fn result_of(verdict: &Verdict) -> Option<String> {
    verdict
        .allowance()
        .and_then(|allowance| allowance.result())
        .map(ToString::to_string)
}

/// The `InsertionPoint` of what follows a value of `dtype` in an expression that
/// stands in `positions`, the outermost first.
fn deep_insertion_point(positions: &[ContextPosition], dtype: Representative) -> InsertionPoint {
    InsertionPoint::new(
        Context::from_context_positions(positions).expect("a position of a step comes first"),
        after(dtype),
    )
}

#[test]
fn a_key_of_a_window_inside_the_value_of_a_filters_condition_need_not_be_boolean() {
    // `filter(when(p).then(x.over(key)))`: the key is judged as a key, not as
    // the value of the condition that the filter needs to be Boolean.
    let key = deep_insertion_point(
        &[
            ContextPosition::Outer(Outer::Filter),
            ContextPosition::Nested(Nested::ConditionValue),
            ContextPosition::Nested(Nested::PartitionBy),
        ],
        Representative::Int64,
    );
    let offered = verdict("Expr.cum_sum", &key, &[]);
    let ending = offered.allowance().expect("offered").can_end();
    assert!(ending.is_allowed(), "{ending:?}");
}

#[test]
fn a_predicate_inside_the_value_of_a_condition_must_be_boolean() {
    // `select(when(p).then(when(q).then(..)))`: `q` is a predicate, though the
    // context it stands in is also inside a value.
    let predicate = deep_insertion_point(
        &[
            ContextPosition::Outer(Outer::Select),
            ContextPosition::Nested(Nested::ConditionValue),
            ContextPosition::Nested(Nested::ConditionPredicate),
        ],
        Representative::Int64,
    );
    let offered = verdict("Expr.cum_sum", &predicate, &[]);
    let refusal = offered
        .allowance()
        .expect("offered, to be continued")
        .can_end()
        .refusal()
        .expect("an integer is no condition");
    assert_eq!(
        refusal.source(),
        RefusalSource::Rule(Rule::ConditionPredicateIsBoolean)
    );
}

/// What is offered at `insertion_point` for the entry `id` that gives `dtype`, by what
/// the call decides.
fn giving(id: &str, insertion_point: &InsertionPoint, dtype: Representative) -> Verdict {
    offer(entry(id), insertion_point, &Chosen::default().giving(dtype))
}

#[test]
fn a_column_or_a_literal_given_its_dtype_gives_it() {
    let root = InsertionPoint::new(Context::step(Outer::Select), After::Root);
    let unknown = verdict("polars.col", &root, &[]);
    assert_eq!(result_of(&unknown).as_deref(), None);
    for dtype in [Representative::Int64, Representative::Datetime] {
        let given = giving("polars.col", &root, dtype);
        assert_eq!(
            result_of(&given).as_deref(),
            Some(dtype.name()),
            "{given:?}"
        );
        assert_eq!(
            given.allowance().expect("offered").result_length(),
            ResultLength::FrameLength
        );
    }
    // A literal is a scalar.
    let literal = giving("polars.lit", &root, Representative::Int8);
    assert_eq!(result_of(&literal).as_deref(), Some("Int8"), "{literal:?}");
    assert_eq!(
        literal.allowance().expect("offered").result_length(),
        ResultLength::Scalar
    );
}

#[test]
fn a_column_that_is_not_boolean_cannot_end_a_filters_predicate() {
    let root = InsertionPoint::new(Context::step(Outer::Filter), After::Root);
    let integer = giving("polars.col", &root, Representative::Int64);
    let refusal = integer
        .allowance()
        .expect("offered, to be continued")
        .can_end()
        .refusal()
        .expect("an integer is no predicate");
    assert_eq!(
        refusal.source(),
        RefusalSource::Rule(Rule::FilterPredicateIsBoolean)
    );
    let boolean = giving("polars.col", &root, Representative::Boolean);
    assert!(boolean.allowance().expect("offered").can_end().is_allowed());
}

#[test]
fn a_string_literal_cannot_end_a_conditions_predicate() {
    let root = InsertionPoint::new(
        Context::inside(Outer::Select, Nested::ConditionPredicate),
        After::Root,
    );
    let string = giving("polars.lit", &root, Representative::String);
    let refusal = string
        .allowance()
        .expect("offered, to be continued")
        .can_end()
        .refusal()
        .expect("a string is no condition");
    assert_eq!(
        refusal.source(),
        RefusalSource::Rule(Rule::ConditionPredicateIsBoolean)
    );
}

#[test]
fn the_values_of_a_condition_that_ends_in_otherwise_give_the_dtype_it_is_told() {
    let ended = InsertionPoint::new(
        Context::step(Outer::Filter),
        After::Condition(ConditionState::Then),
    );
    let integer = giving("Then.otherwise", &ended, Representative::Int64);
    assert_eq!(result_of(&integer).as_deref(), Some("Int64"), "{integer:?}");
    let refusal = integer
        .allowance()
        .expect("offered")
        .can_end()
        .refusal()
        .expect("an integer is no predicate");
    assert_eq!(
        refusal.source(),
        RefusalSource::Rule(Rule::FilterPredicateIsBoolean)
    );
    let boolean = giving("Then.otherwise", &ended, Representative::Boolean);
    assert!(boolean.allowance().expect("offered").can_end().is_allowed());
}

#[test]
fn a_function_whose_arguments_decide_whether_it_ends_is_not_known_until_its_dtype_is_given() {
    let ends = |verdict: &Verdict| verdict.allowance().expect("offered").can_end().clone();
    // A predicate needs a Boolean, which the column's dtype decides.
    let filter = InsertionPoint::new(Context::step(Outer::Filter), After::Root);
    assert_eq!(
        ends(&verdict("polars.col", &filter, &[])),
        Ending::NotKnown(Unknown::TheFunctionsDtype)
    );
    // A literal without an explicit dtype cannot end a join key's condition value, and one
    // with a dtype can: the table was measured with one without an explicit dtype.
    let key = InsertionPoint::new(
        Context::inside(Outer::JoinLeft, Nested::ConditionValue),
        After::Root,
    );
    assert_eq!(
        ends(&verdict("polars.lit", &key, &[])),
        Ending::NotKnown(Unknown::TheFunctionsDtype)
    );
    assert_eq!(
        ends(&giving("polars.lit", &key, Representative::Int8)),
        Ending::Allowed
    );
    // In a pivot's aggregation, `element` stands for the values of a group.
    let predicate = InsertionPoint::new(
        Context::inside(Outer::PivotAggregate, Nested::ConditionPredicate),
        After::Root,
    );
    assert_eq!(
        ends(&verdict("polars.element", &predicate, &[])),
        Ending::NotKnown(Unknown::TheFunctionsDtype)
    );
    assert_eq!(
        ends(&giving(
            "polars.element",
            &predicate,
            Representative::Boolean
        )),
        Ending::Allowed
    );
}

#[test]
fn a_function_that_its_arguments_do_not_decide_ends_without_its_dtype() {
    // Any column ends a select's item.
    let select = InsertionPoint::new(Context::step(Outer::Select), After::Root);
    let offered = verdict("polars.col", &select, &[]);
    assert_eq!(
        offered.allowance().expect("offered").can_end(),
        &Ending::Allowed
    );
}

#[test]
fn a_method_whose_result_the_arguments_decide_is_not_known_to_end_a_predicate() {
    // A subtraction gives what its argument decides, so without it no table says
    // whether a filter's predicate may end there.
    let insertion_point =
        InsertionPoint::new(Context::step(Outer::Filter), after(Representative::Date));
    let undecided = verdict("Expr.sub", &insertion_point, &[]);
    assert_eq!(result_of(&undecided).as_deref(), None);
    assert_eq!(
        undecided.allowance().expect("offered").can_end(),
        &Ending::NotKnown(Unknown::TheResultsDtype)
    );
    // Where no rule needs a Boolean, the result does not matter.
    let select = verdict("Expr.sub", &select_after(Representative::Date), &[]);
    assert_eq!(
        select.allowance().expect("offered").can_end(),
        &Ending::Allowed
    );
}

#[test]
fn a_method_is_offered_with_the_options_chosen_and_refused_for_one_it_does_not_have() {
    let insertion_point = select_after(Representative::Int64);
    let chosen = |options: &'static [(&'static str, &'static str)]| {
        offer(
            entry("Expr.cum_sum"),
            &insertion_point,
            &Chosen::default().with_options(options),
        )
    };
    let reversed = chosen(&[("reverse", "true")]);
    assert_eq!(
        result_of(&reversed).as_deref(),
        Some("Int64"),
        "{reversed:?}"
    );
    let refusal = chosen(&[("backwards", "true")])
        .refusal()
        .cloned()
        .expect("cum_sum has no such option");
    assert_eq!(refusal.source(), RefusalSource::Structure);
}

/// What the method `id` gives after `receiver` at a `select` item, with the
/// options `chosen` set, and for a window the partition it is measured with.
fn given_options(id: &str, receiver: Representative, chosen: &[(&str, &str)]) -> Option<String> {
    let partitioned = [("partition_by", Representative::Int64)];
    let arguments: &[(&str, Representative)] = if id == "Expr.over" { &partitioned } else { &[] };
    let verdict = offer(
        entry(id),
        &select_after(receiver),
        &Chosen::default()
            .with_arguments(arguments)
            .with_options(chosen),
    );
    verdict
        .allowance()
        .unwrap_or_else(|| panic!("{id} after {receiver} is offered: {verdict:?}"))
        .result()
        .map(|result| result.to_string())
}

/// The option table holds no line of this cast, and the dtype table measured the cast of the
/// receiver's own dtype.
#[test]
fn a_cast_gives_the_class_that_it_is_told() {
    let integers = Representative::List(Inner::Int64);
    assert_eq!(
        given_options("Expr.cast", integers, &[("dtype", "List(Boolean)")]).as_deref(),
        Some("List(Boolean)")
    );
}

#[test]
fn a_window_that_joins_gives_a_list_and_the_other_strategies_what_it_follows() {
    let over = |receiver, strategy| {
        given_options("Expr.over", receiver, &[("mapping_strategy", strategy)])
    };
    assert_eq!(
        over(Representative::Int64, "join").as_deref(),
        Some("List(Int64)")
    );
    for strategy in ["group_to_rows", "explode"] {
        assert_eq!(
            over(Representative::Int64, strategy).as_deref(),
            Some("Int64"),
            "{strategy}"
        );
    }
    // The option table was measured on an integer, and a list of what it
    // follows is what a window that joins gives after any dtype.
    assert_eq!(
        over(Representative::String, "join").as_deref(),
        Some("List(String)")
    );
    assert_eq!(
        over(Representative::String, "group_to_rows").as_deref(),
        Some("String")
    );
}

#[test]
fn an_option_set_to_its_default_is_not_a_choice() {
    let chosen = [
        ("descending", "false"),
        ("nulls_last", "false"),
        ("mapping_strategy", "join"),
    ];
    assert_eq!(
        given_options("Expr.over", Representative::Int64, &chosen).as_deref(),
        Some("List(Int64)")
    );
}

#[test]
fn options_whose_lines_give_different_results_leave_the_result_unknown() {
    // Each of the three pairs is measured: the two Booleans together give what
    // `over` follows, and each with a window that joins gives a list.
    let chosen = [
        ("descending", "true"),
        ("nulls_last", "true"),
        ("mapping_strategy", "join"),
    ];
    assert_eq!(
        given_options("Expr.over", Representative::Int64, &chosen),
        None
    );
}

#[test]
fn a_duration_in_fractional_days_is_a_float() {
    let days = |fractional| {
        given_options(
            "Expr.dt.total_days",
            Representative::Duration,
            &[("fractional", fractional)],
        )
    };
    assert_eq!(days("true").as_deref(), Some("Float64"));
    assert_eq!(days("false").as_deref(), Some("Int64"));
}

#[test]
fn an_option_that_does_not_change_the_result_leaves_what_the_method_gives() {
    let first = |receiver| given_options("Expr.first", receiver, &[("ignore_nulls", "true")]);
    assert_eq!(first(Representative::Int64).as_deref(), Some("Int64"));
    assert_eq!(first(Representative::String).as_deref(), Some("String"));
}

#[test]
fn a_method_gives_what_the_tables_say_whatever_it_is_told() {
    let insertion_point = select_after(Representative::Int64);
    let told = giving("Expr.cum_sum", &insertion_point, Representative::String);
    assert_eq!(result_of(&told).as_deref(), Some("Int64"), "{told:?}");
}

#[test]
fn and_and_or_are_offered_only_where_some_operand_is_allowed() {
    // Given no operand they are the expression they follow, so Polars allows them on any dtype,
    // but a step always gives them one: they are judged as they stand with an operand, which
    // some dtype of operand must fit.
    for id in ["Expr.and_", "Expr.or_"] {
        for refused in [
            Representative::Float64,
            Representative::String,
            Representative::Date,
            Representative::Duration,
        ] {
            let found = verdict(id, &select_after(refused), &[]);
            assert!(found.refusal().is_some(), "{id} after {refused}: {found:?}");
        }
        for allowed in [Representative::Int64, Representative::Boolean] {
            let found = verdict(id, &select_after(allowed), &[]);
            assert!(found.is_allowed(), "{id} after {allowed}: {found:?}");
        }
        // The operands given are judged as before.
        let given = verdict(
            id,
            &select_after(Representative::Boolean),
            &[("others", Representative::Boolean)],
        );
        assert_eq!(result_of(&given).as_deref(), Some("Boolean"), "{given:?}");
    }
}

#[test]
fn a_condition_method_is_offered_only_where_the_condition_has_come_to() {
    let insertion_point =
        |state| InsertionPoint::new(Context::step(Outer::Select), After::Condition(state));
    let allowed = |id: &str, state| verdict(id, &insertion_point(state), &[]).is_allowed();
    assert!(allowed("When.then", ConditionState::When));
    assert!(!allowed("Then.otherwise", ConditionState::When));
    assert!(allowed("Then.otherwise", ConditionState::Then));
    assert!(allowed("Then.when", ConditionState::Then));
    assert!(allowed("ChainedWhen.then", ConditionState::ChainedWhen));
    assert!(allowed(
        "ChainedThen.otherwise",
        ConditionState::ChainedThen
    ));
    assert!(!allowed("Expr.cum_sum", ConditionState::Then));
}

#[test]
fn two_arguments_that_give_different_results_leave_the_result_unknown() {
    // The tables measure each parameter with the other at its default, so what
    // the two give together is not in them: a `n` that leaves the dtype and a
    // `fill_value` string that makes it a `String` are not combined by guessing.
    let insertion_point = select_after(Representative::Int64);
    let given = verdict(
        "Expr.shift",
        &insertion_point,
        &[
            ("n", Representative::Int32),
            ("fill_value", Representative::String),
        ],
    );
    let allowance = given.allowance().expect("each argument fits alone");
    assert_eq!(allowance.result(), None, "{given:?}");
    // Each alone is known.
    for (parameter, dtype, expected) in [
        ("n", Representative::Int32, "Int64"),
        ("fill_value", Representative::String, "String"),
    ] {
        let alone = verdict("Expr.shift", &insertion_point, &[(parameter, dtype)]);
        assert_eq!(
            result_of(&alone).as_deref(),
            Some(expected),
            "{parameter}: {alone:?}"
        );
    }
}

#[test]
fn a_component_given_to_replace_is_refused_for_what_polars_says_of_the_call_that_has_it() {
    // Polars casts a component that `dt.replace` is given before it is combined with the value it
    // follows, so a string given a string as the month is refused for the cast, at execution,
    // where the call with no component is refused for the string, as no `Datetime`.
    let refused = verdict(
        "Expr.dt.replace",
        &select_after(Representative::String),
        &[("month", Representative::String)],
    );
    let refusal = refused.refusal().expect("refused after a string");
    assert_eq!(refusal.source(), RefusalSource::Polars(Stage::Execution));
    assert_eq!(refusal.reason(), "conversion from `str` to `i8` failed");
    let refused = verdict(
        "Expr.dt.replace",
        &select_after(Representative::String),
        &[],
    );
    let refusal = refused.refusal().expect("refused after a string");
    assert!(
        refusal
            .reason()
            .contains("`round` operation not supported for dtype `str`"),
        "{}",
        refusal.reason()
    );
}

#[test]
fn a_component_given_to_replace_beside_an_option_is_refused_as_cast_too() {
    // The option is measured with the value it follows alone, which is refused as no `Datetime`;
    // the component it is given beside is cast first, which is what Polars says of the call.
    let chosen = Chosen::default()
        .with_arguments(&[("month", Representative::String)])
        .with_options(&[("ambiguous", "raise")]);
    let refused = offer(
        entry("Expr.dt.replace"),
        &select_after(Representative::String),
        &chosen,
    );
    let refusal = refused.refusal().expect("refused after a string");
    assert_eq!(refusal.reason(), "conversion from `str` to `i8` failed");
}

#[test]
fn is_in_may_follow_a_value_whose_own_list_the_tables_measure_before_it_is_given_one() {
    // A value is looked up in a list of its own dtype, so the method stands after it where some
    // list fits, and not only where a list of integers or of strings does.
    for dtype in [
        Representative::Boolean,
        Representative::Date,
        Representative::Datetime,
        Representative::Float64,
        Representative::Int64,
        Representative::String,
    ] {
        let allowed = offer(
            entry("Expr.is_in"),
            &select_after(dtype),
            &Chosen::default(),
        );
        assert!(
            matches!(allowed, Verdict::Allowed(_)),
            "{dtype}: {allowed:?}"
        );
    }
}

#[test]
fn is_in_is_offered_after_a_value_of_every_class_where_a_collection_fits_it() {
    // Polars accepts a value looked up in a `List` or an `Array` of an inner dtype that fits it, in
    // every class: a float of any width, a `Duration`, a `Time`, a time-zone-aware `Datetime`, a
    // `Struct`, and a `List` or an `Array`, which is looked up in a list of lists. No class may
    // lose the method for it.
    for class in Representative::ALL {
        let allowed = offer(
            entry("Expr.is_in"),
            &select_after(class),
            &Chosen::default(),
        );
        assert!(
            matches!(allowed, Verdict::Allowed(_)),
            "{class}: {allowed:?}"
        );
    }
}

#[test]
fn the_entries_an_insertion_point_offers_are_those_that_can_follow_what_it_has() {
    let listed = offers(&select_after(Representative::Datetime));
    let allowed = |id: &str| {
        listed
            .iter()
            .find(|offer| offer.entry().id().as_str() == id)
            .unwrap_or_else(|| panic!("{id} is not listed"))
            .verdict()
            .is_allowed()
    };
    assert!(allowed("Expr.dt.date"));
    assert!(allowed("Expr.cum_count"));
    assert!(
        !allowed("Expr.dt.total_days"),
        "a datetime has no days to count"
    );
    // Not a method after a value, and no step stands in an expression.
    assert!(!allowed("polars.col"));
    assert!(
        listed
            .iter()
            .all(|offer| !offer.entry().id().as_str().starts_with("LazyFrame."))
    );

    let root = offers(&InsertionPoint::new(
        Context::step(Outer::Select),
        After::Root,
    ));
    let at_start = |id: &str| {
        root.iter()
            .find(|offer| offer.entry().id().as_str() == id)
            .expect("listed")
            .verdict()
            .is_allowed()
    };
    assert!(at_start("polars.col") && at_start("polars.lit") && at_start("polars.when"));
    assert!(!at_start("Expr.cum_sum") && !at_start("When.then"));
    assert!(!at_start("polars.element"));
}

#[test]
fn a_function_is_offered_to_wrap_an_expression_where_it_takes_a_value_of_what_that_gives() {
    let expression = select_after(Representative::Int64);
    let wrapping = wraps(&expression);
    let found = |id: &str| {
        wrapping
            .iter()
            .find(|offered| offered.entry().id().as_str() == id)
            .unwrap_or_else(|| panic!("no offer of {id}"))
    };
    // A function that takes a value for its first argument may wrap the expression.
    assert!(found("polars.coalesce").verdict().is_allowed());
    assert!(found("polars.from_epoch").verdict().is_allowed());
    // A column is picked by its name: it takes no expression to wrap.
    let column = found("polars.col").verdict().refusal().expect("refused");
    assert!(
        column.reason().contains("takes no expression"),
        "{column:?}"
    );
    // Only what can be the root of an expression is asked of: no method, no step.
    assert!(wrapping.iter().all(|offered| matches!(
        offered.entry().applies(),
        dageist_catalog::Applies::Function | dageist_catalog::Applies::Condition
    )));
}

#[test]
fn a_function_is_refused_where_the_expression_has_no_value_yet() {
    for expression in [
        InsertionPoint::new(Context::step(Outer::Select), After::Root),
        InsertionPoint::new(
            Context::step(Outer::Select),
            After::Condition(ConditionState::When),
        ),
    ] {
        let wrapping = wraps(&expression);
        assert!(!wrapping.is_empty());
        assert!(
            wrapping
                .iter()
                .all(|offered| offered.verdict().refusal().is_some())
        );
    }
}

#[test]
fn a_condition_holds_an_expression_as_its_predicate_only_where_the_expression_gives_a_boolean() {
    let integer = wraps(&select_after(Representative::Int64));
    let boolean = wraps(&select_after(Representative::Boolean));
    let when = |offered: &[crate::allowed::Offer]| {
        offered
            .iter()
            .find(|offer| offer.entry().id().as_str() == "polars.when")
            .map(|offer| offer.verdict().clone())
            .expect("an offer of when")
    };
    let refusal = when(&integer)
        .refusal()
        .cloned()
        .expect("an integer is no test");
    assert_eq!(
        refusal.source(),
        RefusalSource::Rule(Rule::ConditionPredicateIsBoolean)
    );
    assert!(when(&boolean).is_allowed(), "{:?}", when(&boolean));
}

#[test]
fn exclude_is_offered_after_a_value_of_each_row_alone() {
    // A selection gives one value per row, so `exclude` after a scalar or after a counted number
    // of values follows none: Python raises `InvalidOperationError`, as the expression is no
    // selector.
    for (result_length, offered) in [
        (ResultLength::FrameLength, true),
        (ResultLength::Scalar, false),
        (ResultLength::Counted, false),
    ] {
        let insertion_point = InsertionPoint::new(
            Context::step(Outer::Select),
            After::Value {
                dtype: Representative::Int64,
                result_length,
            },
        );
        let verdict = verdict("Expr.exclude", &insertion_point, &[]);
        match &verdict {
            Verdict::Refused(refusal) => {
                assert!(!offered, "{result_length:?}: {refusal}");
                assert_eq!(
                    refusal.source(),
                    RefusalSource::Rule(Rule::ExcludeFollowsASelection)
                );
            }
            _ => assert!(offered, "{result_length:?}: {verdict:?}"),
        }
    }
}
