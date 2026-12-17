//! Offers against Polars' documented behavior, each result confirmed by
//! running Polars on its own API.

use super::local::offer;

use polars::prelude::{
    DataType, Expr, IntoLazy, NULL, SortOptions, WindowMapping, col, element, lit,
};
use std::sync::Arc;

use dageist_catalog::allowed::{
    Context, Nested, Outer, Representative, ResultLength, options,
    rule_forbids_a_key_known_not_elementwise, rule_forbids_a_repeated_pair_of_key_names,
};
use dageist_editor::allowed::{After, Chosen, InsertionPoint, Verdict};
use dageist_engine_contract::RefusalSource;
use dageist_engine_contract::{Rule, Stage};
use dageist_polars::polars_types::from_polars_dtype;

use super::oracle::{Seen, see, selected};
use super::sample::Frames;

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

#[test]
fn dt_date_is_offered_after_a_datetime_and_refused_after_a_string_with_polars_reason() {
    let offered = verdict("Expr.dt.date", &select_after(Representative::Datetime), &[]);
    assert_eq!(result_of(&offered).as_deref(), Some("Date"), "{offered:?}");
    let refused = verdict("Expr.dt.date", &select_after(Representative::String), &[]);
    let refusal = refused.refusal().expect("refused after text");
    // The schema resolves and the rows refuse it: only running it shows the mistake.
    assert_eq!(refusal.source(), RefusalSource::Polars(Stage::Execution));
    assert!(
        refusal.reason().contains("Datetime or Date"),
        "{}",
        refusal.reason()
    );

    // Polars, by hand: the schema of `dt.date` on a string is a `Date`, and execution fails.
    let string_frames = Frames::new(
        Representative::String,
        Representative::String,
        &DataType::Int64,
    );
    let mut frame = string_frames
        .rows
        .clone()
        .lazy()
        .select([col("a").dt().date()]);
    assert_eq!(
        frame.collect_schema().expect("a schema").get("a"),
        Some(&DataType::Date)
    );
    assert!(frame.collect().is_err());
    assert_eq!(
        selected(
            Representative::Datetime,
            Representative::Int64,
            col("a").dt().date()
        ),
        Seen::Ran(DataType::Date)
    );
}

#[test]
fn cum_count_gives_a_uint32_whatever_it_counts() {
    // Polars documents `cum_count` as giving the row count so far in `UInt32`.
    for dtype in Representative::ALL {
        let verdict = verdict("Expr.cum_count", &select_after(dtype), &[]);
        assert_eq!(
            result_of(&verdict).as_deref(),
            Some("UInt32"),
            "{dtype}: {verdict:?}"
        );
        assert_eq!(
            selected(dtype, Representative::Int64, col("a").cum_count(false)),
            Seen::Ran(DataType::UInt32),
            "{dtype}"
        );
    }
}

/// `col("f")` windowed by `order_by` and by `partition_by`, built on Polars' own API.
fn windowed(order_by: Expr) -> Expr {
    col("f")
        .over_with_options(
            Some(vec![col("k")]),
            Some((vec![order_by], SortOptions::default())),
            WindowMapping::GroupsToRows,
        )
        .expect("a window")
}

#[test]
fn a_window_inside_another_windows_order_by_is_allowed_as_polars_allows_it() {
    let insertion_point = InsertionPoint::new(
        Context::inside(Outer::Select, Nested::OrderBy),
        after(Representative::Int64),
    );
    let inside = verdict("Expr.over", &insertion_point, &[]);
    assert!(inside.is_allowed(), "{inside:?}");
    // Polars, by hand: the window ordered by another window runs.
    let inner = col("a")
        .over_with_options(
            Some(vec![col("k")]),
            None::<(Vec<Expr>, SortOptions)>,
            WindowMapping::GroupsToRows,
        )
        .expect("a window");
    assert_eq!(
        selected(
            Representative::Int64,
            Representative::Int64,
            windowed(inner)
        ),
        Seen::Ran(DataType::Boolean)
    );
}

#[test]
fn a_window_is_refused_as_a_join_key_with_polars_reason() {
    let insertion_point =
        InsertionPoint::new(Context::step(Outer::JoinLeft), after(Representative::Int64));
    let key = verdict("Expr.over", &insertion_point, &[]);
    let refusal = key.refusal().expect("a window cannot be a join key");
    assert_eq!(
        refusal.source(),
        RefusalSource::Polars(Stage::SchemaResolution)
    );
    assert!(
        refusal.reason().contains("elementwise"),
        "{}",
        refusal.reason()
    );
    // Polars, by hand: a join on a window of the left table's column is refused.
    let frames = Frames::new(
        Representative::Int64,
        Representative::Int64,
        &DataType::Int64,
    );
    let window = col("a")
        .over_with_options(
            Some(vec![col("k")]),
            None::<(Vec<Expr>, SortOptions)>,
            WindowMapping::GroupsToRows,
        )
        .expect("a window");
    let joined = frames
        .rows
        .clone()
        .lazy()
        .join_builder()
        .with(frames.other_rows.clone().lazy())
        .left_on(vec![window])
        .right_on(vec![col("rk")])
        .finish();
    assert!(joined.and_then(|mut frame| frame.collect_schema()).is_err());
}

#[test]
fn a_repeated_pair_of_key_names_is_refused_by_a_rule_only_in_a_joins_own_keys() {
    for context in [
        Context::step(Outer::JoinLeft),
        Context::step(Outer::JoinRight),
    ] {
        let refusal = rule_forbids_a_repeated_pair_of_key_names(context).expect_err("a key");
        assert_eq!(
            refusal.source(),
            RefusalSource::Rule(Rule::JoinKeyNamesAreNotRepeated),
            "{context}"
        );
    }
    // A key inside another expression is not one of the join's keys, and no
    // other position of a step has keys that are paired.
    for context in [
        Context::inside(Outer::JoinLeft, Nested::ConditionValue),
        Context::inside(Outer::JoinRight, Nested::PartitionBy),
        Context::step(Outer::Select),
        Context::step(Outer::Sort),
    ] {
        assert!(
            rule_forbids_a_repeated_pair_of_key_names(context).is_ok(),
            "{context}"
        );
    }

    // Polars, by hand: the same pair of names twice is refused at the join's schema resolution, and
    // a name repeated on one side only is not.
    let frames = Frames::new(
        Representative::Int64,
        Representative::Int64,
        &DataType::Int64,
    );
    let planned = |left_on: Vec<Expr>, right_on: Vec<Expr>| {
        frames
            .rows
            .clone()
            .lazy()
            .join_builder()
            .with(frames.other_rows.clone().lazy())
            .left_on(left_on)
            .right_on(right_on)
            .finish()
            .and_then(|mut frame| frame.collect_schema())
    };
    assert!(
        planned(
            vec![col("k"), col("k").sum()],
            vec![col("rk"), col("rk").sum()]
        )
        .is_err()
    );
    assert!(planned(vec![col("k"), col("k").sum()], vec![col("rk"), col("ra")]).is_ok());
}

#[test]
fn a_key_with_a_single_value_beside_a_column_is_refused_by_a_rule_only_in_a_joins_own_keys() {
    for context in [
        Context::step(Outer::JoinLeft),
        Context::step(Outer::JoinRight),
    ] {
        let refusal = rule_forbids_a_key_known_not_elementwise(context).expect_err("a key");
        assert_eq!(
            refusal.source(),
            RefusalSource::Rule(Rule::KeyIsElementwise),
            "{context}"
        );
    }
    // Polars accepts a window whose key holds a single value beside a column,
    // in every position that holds a window, and a sort key.
    for context in [
        Context::inside(Outer::Select, Nested::PartitionBy),
        Context::inside(Outer::Select, Nested::OrderBy),
        Context::inside(Outer::Filter, Nested::PartitionBy),
        Context::inside(Outer::Filter, Nested::OrderBy),
        Context::inside(Outer::Sort, Nested::PartitionBy),
        Context::step(Outer::Select),
        Context::step(Outer::Sort),
        Context::inside(Outer::JoinLeft, Nested::ConditionValue),
        Context::inside(Outer::Select, Nested::ConditionPredicate),
    ] {
        assert!(
            rule_forbids_a_key_known_not_elementwise(context).is_ok(),
            "{context}"
        );
    }

    // Polars, by hand: a key that adds an aggregate to a column is refused at the join's schema
    // resolution, and one that adds another column to it is not.
    let frames = Frames::new(
        Representative::Int64,
        Representative::Int64,
        &DataType::Int64,
    );
    let planned = |key: Expr| {
        frames
            .rows
            .clone()
            .lazy()
            .join_builder()
            .with(frames.other_rows.clone().lazy())
            .left_on(vec![key])
            .right_on(vec![col("rk")])
            .finish()
            .and_then(|mut frame| frame.collect_schema())
    };
    let mixed = col("k") + col("u").max();
    let reason = planned(mixed).expect_err("not elementwise").to_string();
    assert!(reason.contains("elementwise"), "{reason}");
    assert!(planned(col("k") + col("u")).is_ok());
}

#[test]
fn a_pivot_aggregate_must_give_one_value_although_polars_lets_it_give_more() {
    let pivot = |shape| {
        InsertionPoint::new(
            Context::step(Outer::PivotAggregate),
            After::Value {
                dtype: Representative::Int64,
                result_length: shape,
            },
        )
    };
    // A sum is one value for a group, a running sum is a value for each row of it.
    let sum = verdict("Expr.sum", &pivot(ResultLength::FrameLength), &[]);
    let sum = sum.allowance().expect("a sum is offered");
    assert_eq!(sum.result_length(), ResultLength::Scalar);
    assert!(sum.can_end().is_allowed());
    let running = verdict("Expr.cum_sum", &pivot(ResultLength::FrameLength), &[]);
    let running = running
        .allowance()
        .expect("a running sum is offered to be continued");
    assert_eq!(running.result_length(), ResultLength::FrameLength);
    let refusal = running
        .can_end()
        .refusal()
        .expect("it cannot end the aggregate");
    assert_eq!(
        refusal.source(),
        RefusalSource::Rule(Rule::PivotAggregateGivesOneValue)
    );
    // An expression that has given one value keeps giving one.
    let one = verdict("Expr.cum_sum", &pivot(ResultLength::Scalar), &[]);
    assert!(one.allowance().expect("offered").can_end().is_allowed());

    // Polars, by hand: the first group holds two values, and a running sum
    // over them is not refused: the rule is dageist's, not Polars'.
    let frames = Frames::new(
        Representative::Int64,
        Representative::Int64,
        &DataType::Int64,
    );
    let pivoted = frames.rows.clone().lazy().pivot(
        polars::prelude::cols(["h"]),
        Arc::new(frames.on_h.clone()),
        polars::prelude::cols(["k"]),
        polars::prelude::cols(["a"]),
        element().cum_sum(false),
        false,
        "_".into(),
        polars::frame::PivotColumnNaming::Auto,
    );
    assert!(pivoted.collect().is_ok());
}

#[test]
fn element_is_in_a_pivot_aggregate_and_nowhere_else() {
    let root = |context| InsertionPoint::new(context, After::Root);
    let in_pivot = verdict(
        "polars.element",
        &root(Context::step(Outer::PivotAggregate)),
        &[],
    );
    assert!(in_pivot.is_allowed(), "{in_pivot:?}");
    for outer in [
        Outer::Select,
        Outer::Filter,
        Outer::Sort,
        Outer::JoinLeft,
        Outer::JoinRight,
    ] {
        let outside = verdict("polars.element", &root(Context::step(outer)), &[]);
        let refusal = outside
            .refusal()
            .unwrap_or_else(|| panic!("{outer:?}: {outside:?}"));
        assert_eq!(
            refusal.source(),
            RefusalSource::Rule(Rule::ElementOnlyInPivotAggregate),
            "{outer:?}"
        );
        assert!(refusal.reason().contains("element"), "{}", refusal.reason());
    }
    // Polars, by hand: `element` selected from a table is refused.
    let frames = Frames::new(
        Representative::Int64,
        Representative::Int64,
        &DataType::Int64,
    );
    assert_eq!(
        see(&frames.rows, &frames.empty, |frame| frame
            .select([element()])),
        Seen::Refused(Stage::SchemaResolution)
    );
}

/// What is offered at `insertion_point` for the entry `id` that gives `dtype`, by what
/// the call decides.

#[test]
fn a_window_that_joins_after_one_value_is_not_known_to_give_a_list() {
    // The option table was measured on a column. After an aggregate, a window
    // that joins gives the value again, and Polars says so.
    let insertion_point = InsertionPoint::new(
        Context::step(Outer::Select),
        After::Value {
            dtype: Representative::Int64,
            result_length: ResultLength::Scalar,
        },
    );
    let over = |options: &'static [(&'static str, &'static str)]| {
        offer(
            entry("Expr.over"),
            &insertion_point,
            &Chosen::default()
                .with_arguments(&[("partition_by", Representative::Int64)])
                .with_options(options),
        )
    };
    let joined = over(&[("mapping_strategy", "join")]);
    assert_eq!(result_of(&joined).as_deref(), None, "{joined:?}");
    let grouped = over(&[("mapping_strategy", "group_to_rows")]);
    assert_eq!(result_of(&grouped).as_deref(), Some("Int64"), "{grouped:?}");

    let frames = Frames::new(
        Representative::Int64,
        Representative::Int64,
        &DataType::Int64,
    );
    let mut frame = frames.rows.clone().lazy().select([col("a")
        .sum()
        .over_with_options(Some([col("k")]), None, WindowMapping::Join)
        .expect("a window")]);
    assert_eq!(
        frame.collect_schema().expect("a schema").get("a"),
        Some(&DataType::Int64)
    );
}

/// What `Expr.over` gives after an integer at a `select` item, given the arguments `arguments` and
/// the options `chosen`, with no other argument.
fn given_window(arguments: &[(&str, Representative)], chosen: &[(&str, &str)]) -> Option<String> {
    let verdict = offer(
        entry("Expr.over"),
        &select_after(Representative::Int64),
        &Chosen::default()
            .with_arguments(arguments)
            .with_options(chosen),
    );
    verdict
        .allowance()
        .unwrap_or_else(|| panic!("a window is offered: {verdict:?}"))
        .result()
        .map(|result| result.to_string())
}

/// What Polars gives for `a` over a window ordered by `k` and given no
/// `partition_by`, run on its own API.
fn polars_window_ordered_by_k(options: SortOptions, mapping: WindowMapping) -> DataType {
    let frames = Frames::new(
        Representative::Int64,
        Representative::Int64,
        &DataType::Int64,
    );
    let mut frame = frames.rows.clone().lazy().select([col("a")
        .over_with_options(None::<Vec<Expr>>, Some((vec![col("k")], options)), mapping)
        .expect("a window with an order and no partition")]);
    frame
        .collect_schema()
        .expect("a schema")
        .get("a")
        .expect("a column")
        .clone()
}

#[test]
fn a_window_ordered_without_a_partition_gives_what_it_gives_with_one() {
    // Polars gives the window the same dtype, whatever its Boolean parameters and strategy, with no
    // `partition_by` as with one: the rows are one group, and `join` gives each row the list of the
    // group.
    let ordered = [("order_by", Representative::Int64)];
    let check = |chosen: &[(&str, &str)],
                 descending: bool,
                 nulls_last: bool,
                 mapping: WindowMapping,
                 expected: &str| {
        let options = SortOptions {
            descending,
            nulls_last,
            maintain_order: true,
            ..SortOptions::default()
        };
        let polars = polars_window_ordered_by_k(options, mapping);
        assert_eq!(
            Representative::of(&from_polars_dtype(&polars)).map(|class| class.to_string()),
            Some(expected.to_owned()),
            "Polars, {chosen:?}"
        );
        assert_eq!(
            given_window(&ordered, chosen).as_deref(),
            Some(expected),
            "the tables, {chosen:?}"
        );
    };
    let rows = WindowMapping::GroupsToRows;
    check(&[], false, false, rows, "Int64");
    check(&[("nulls_last", "true")], false, true, rows, "Int64");
    check(&[("descending", "true")], true, false, rows, "Int64");
    check(
        &[("descending", "true"), ("nulls_last", "true")],
        true,
        true,
        rows,
        "Int64",
    );
    check(
        &[("mapping_strategy", "explode")],
        false,
        false,
        WindowMapping::Explode,
        "Int64",
    );
    let join = WindowMapping::Join;
    check(
        &[("mapping_strategy", "join")],
        false,
        false,
        join,
        "List(Int64)",
    );
    check(
        &[("nulls_last", "true"), ("mapping_strategy", "join")],
        false,
        true,
        join,
        "List(Int64)",
    );
}

#[test]
fn a_window_with_no_partition_or_order_is_refused_by_polars_whatever_its_options() {
    // No argument, or only the Boolean parameters and the strategy, which have no effect without an
    // order, is no window: Polars refuses it, so there is no dtype to carry.
    for mapping in [
        WindowMapping::GroupsToRows,
        WindowMapping::Join,
        WindowMapping::Explode,
    ] {
        let refused = col("a")
            .over_with_options(None::<Vec<Expr>>, None, mapping)
            .expect_err("Polars refuses a window with neither");
        assert!(
            refused
                .to_string()
                .contains("At least one of `partition_by`"),
            "{refused}"
        );
    }
    for chosen in [
        &[][..],
        &[("nulls_last", "true")],
        &[("descending", "true")],
        &[("mapping_strategy", "join")],
    ] {
        assert_eq!(given_window(&[], chosen), None, "{chosen:?}");
    }
}

#[test]
fn a_condition_predicate_that_is_not_boolean_cannot_end_the_predicate() {
    let predicate = |dtype| {
        InsertionPoint::new(
            Context::inside(Outer::Select, Nested::ConditionPredicate),
            after(dtype),
        )
    };
    // `first` gives what it follows, so after an integer it gives one.
    let first = verdict("Expr.first", &predicate(Representative::Int64), &[]);
    let refusal = first
        .allowance()
        .expect("offered, to be continued")
        .can_end()
        .refusal()
        .expect("a whole number is no condition");
    assert_eq!(
        refusal.source(),
        RefusalSource::Rule(Rule::ConditionPredicateIsBoolean)
    );
    let boolean = verdict("Expr.first", &predicate(Representative::Boolean), &[]);
    assert!(boolean.allowance().expect("offered").can_end().is_allowed());
    // A comparison gives a Boolean whatever it compares.
    let comparison = verdict(
        "Expr.gt",
        &predicate(Representative::Int64),
        &[("other", Representative::Int64)],
    );
    assert_eq!(result_of(&comparison).as_deref(), Some("Boolean"));
    assert!(
        comparison
            .allowance()
            .expect("offered")
            .can_end()
            .is_allowed()
    );

    // Polars, by hand: an integer as the predicate of a condition resolves a schema, and execution
    // refuses it.
    let frames = Frames::new(
        Representative::Int64,
        Representative::Int64,
        &DataType::Int64,
    );
    let condition = polars::prelude::when(col("k"))
        .then(lit(1))
        .otherwise(lit(NULL));
    assert_eq!(
        see(&frames.rows, &frames.empty, |frame| frame
            .select([condition.clone()])),
        Seen::Refused(Stage::Execution)
    );
}

#[test]
fn an_argument_decides_what_a_subtraction_gives() {
    let insertion_point = select_after(Representative::Date);
    // A date less a date is a duration; less a duration, a date.
    let dates = verdict(
        "Expr.sub",
        &insertion_point,
        &[("other", Representative::Date)],
    );
    assert_eq!(
        result_of(&dates).as_deref(),
        Some("Duration(us)"),
        "{dates:?}"
    );
    let duration = verdict(
        "Expr.sub",
        &insertion_point,
        &[("other", Representative::Duration)],
    );
    assert_eq!(
        result_of(&duration).as_deref(),
        Some("Date"),
        "{duration:?}"
    );
    let string = verdict(
        "Expr.sub",
        &insertion_point,
        &[("other", Representative::String)],
    );
    assert!(string.refusal().is_some(), "{string:?}");
    // Without an argument the method is offered where some dtype fits.
    let undecided = verdict("Expr.sub", &insertion_point, &[]);
    assert!(undecided.is_allowed());
    assert_eq!(result_of(&undecided).as_deref(), None);
    assert!(
        verdict("Expr.sub", &select_after(Representative::String), &[])
            .refusal()
            .is_some()
    );
    // Polars, by hand.
    assert_eq!(
        selected(
            Representative::Date,
            Representative::Date,
            col("a") - col("b")
        ),
        Seen::Ran(DataType::Duration(polars::prelude::TimeUnit::Microseconds))
    );
    assert_eq!(
        selected(
            Representative::Date,
            Representative::Duration,
            col("a") - col("b")
        ),
        Seen::Ran(DataType::Date)
    );
}

#[test]
fn options_that_polars_refuses_together_are_refused_with_its_reason() {
    let join = entry("LazyFrame.join");
    assert!(options(join, &[("how", "inner"), ("validate", "1:1")]).is_ok());
    let refusal = options(join, &[("validate", "1:1"), ("how", "semi")])
        .expect_err("a semi join cannot be validated");
    assert_eq!(
        refusal.source(),
        RefusalSource::Polars(Stage::SchemaResolution)
    );
    assert!(refusal.reason().contains("SEMI"), "{}", refusal.reason());
    // Polars, by hand.
    let frames = Frames::new(
        Representative::Int64,
        Representative::Int64,
        &DataType::Int64,
    );
    let semi = frames
        .rows
        .clone()
        .lazy()
        .join_builder()
        .with(frames.rows.clone().lazy())
        .left_on(vec![col("u")])
        .right_on(vec![col("u")])
        .how(polars::prelude::JoinType::Semi)
        .validate(polars::prelude::JoinValidation::OneToOne)
        .finish();
    assert!(semi.and_then(|mut frame| frame.collect_schema()).is_err());
}

/// What Polars does with `filter(predicate)` on the sample table whose column
/// `a` has the dtype `receiver`.
fn filtered(receiver: Representative, predicate: Expr) -> Seen {
    let frames = Frames::new(receiver, Representative::Int64, &DataType::Int64);
    see(&frames.rows, &frames.empty, |frame| {
        frame.filter(predicate.clone())
    })
}

fn filter_after(dtype: Representative) -> InsertionPoint {
    InsertionPoint::new(Context::step(Outer::Filter), after(dtype))
}

/// Asserts that `id` is offered after `receiver` in a filter's predicate, as a method to be
/// continued: it gives `shape`, and the expression may not end there, since a predicate ends
/// `Boolean`.
fn assert_is_in_the_middle_of_a_filter_predicate(
    id: &str,
    receiver: Representative,
    shape: ResultLength,
) {
    let offered = verdict(id, &filter_after(receiver), &[]);
    let allowance = offered
        .allowance()
        .unwrap_or_else(|| panic!("{id} after {receiver}: {offered:?}"));
    assert_eq!(allowance.result_length(), shape, "{id} after {receiver}");
    let refusal = allowance
        .can_end()
        .refusal()
        .expect("a filter's predicate must end Boolean, and this is not one");
    assert!(
        matches!(refusal.source(), RefusalSource::Rule(_)),
        "{id} after {receiver}: {refusal:?}"
    );
    assert!(
        refusal.reason().contains("Boolean"),
        "{id} after {receiver}: {}",
        refusal.reason()
    );
}

#[test]
fn dt_date_after_a_datetime_may_be_in_the_middle_of_a_filter_predicate() {
    // Polars, by hand: the date of a timestamp, tested for a value, filters.
    assert!(matches!(
        filtered(Representative::Datetime, col("a").dt().date().is_not_null()),
        Seen::Ran(_)
    ));
    assert_is_in_the_middle_of_a_filter_predicate(
        "Expr.dt.date",
        Representative::Datetime,
        ResultLength::FrameLength,
    );
}

#[test]
fn cum_sum_after_an_integer_may_be_in_the_middle_of_a_filter_predicate() {
    // Polars, by hand: a running sum compared with a number filters.
    assert!(matches!(
        filtered(Representative::Int64, col("a").cum_sum(false).gt(2)),
        Seen::Ran(_)
    ));
    assert_is_in_the_middle_of_a_filter_predicate(
        "Expr.cum_sum",
        Representative::Int64,
        ResultLength::FrameLength,
    );
}

#[test]
fn sum_after_an_integer_may_be_in_the_middle_of_a_filter_predicate() {
    // Polars, by hand: a total compared with a number filters.
    assert!(matches!(
        filtered(Representative::Int64, col("a").sum().gt(2)),
        Seen::Ran(_)
    ));
    assert_is_in_the_middle_of_a_filter_predicate(
        "Expr.sum",
        Representative::Int64,
        ResultLength::Scalar,
    );
}

#[test]
fn len_after_an_integer_may_be_in_the_middle_of_a_filter_predicate() {
    // Polars, by hand: a count compared with a number filters.
    assert!(matches!(
        filtered(Representative::Int64, col("a").len().gt(0)),
        Seen::Ran(_)
    ));
    assert_is_in_the_middle_of_a_filter_predicate(
        "Expr.len",
        Representative::Int64,
        ResultLength::Scalar,
    );
}

#[test]
fn the_methods_that_may_be_in_a_filter_predicate_are_offered_in_the_values_of_its_conditions() {
    // `filter(when(f).then(a.cum_sum() > 2).otherwise(true))`: the value of a
    // condition in a filter is continued to a Boolean as the predicate is.
    // Polars, by hand.
    let condition = |predicate: Expr| {
        polars::prelude::when(col("f"))
            .then(predicate)
            .otherwise(lit(true))
    };
    for (receiver, predicate) in [
        (Representative::Datetime, col("a").dt().date().is_not_null()),
        (Representative::Int64, col("a").cum_sum(false).gt(2)),
        (Representative::Int64, col("a").sum().gt(2)),
        (Representative::Int64, col("a").len().gt(0)),
    ] {
        assert!(
            matches!(filtered(receiver, condition(predicate)), Seen::Ran(_)),
            "{receiver}"
        );
    }

    let insertion_point = |dtype| {
        InsertionPoint::new(
            Context::inside(Outer::Filter, Nested::ConditionValue),
            after(dtype),
        )
    };
    for (id, receiver) in [
        ("Expr.dt.date", Representative::Datetime),
        ("Expr.cum_sum", Representative::Int64),
        ("Expr.sum", Representative::Int64),
        ("Expr.len", Representative::Int64),
    ] {
        let offered = verdict(id, &insertion_point(receiver), &[]);
        assert!(offered.is_allowed(), "{id} after {receiver}: {offered:?}");
    }
}

#[test]
fn a_fill_value_decides_what_a_shift_gives() {
    // Polars, by hand: an integer column shifted and filled with a string is a `String`, not the
    // integers it was.
    assert_eq!(
        selected(
            Representative::UInt32,
            Representative::String,
            col("a").shift_and_fill(lit(1), lit(1).cast(DataType::String)),
        ),
        Seen::Ran(DataType::String)
    );
    let insertion_point = select_after(Representative::UInt32);
    let filled = verdict(
        "Expr.shift",
        &insertion_point,
        &[("fill_value", Representative::String)],
    );
    assert_eq!(result_of(&filled).as_deref(), Some("String"), "{filled:?}");
    // With no fill value, the shift gives what it shifts.
    let plain = verdict("Expr.shift", &insertion_point, &[]);
    assert_eq!(result_of(&plain).as_deref(), Some("UInt32"), "{plain:?}");
}

#[test]
fn two_arguments_that_give_the_same_result_give_it() {
    // Polars, by hand: a shift of 32-bit integers filled with 64-bit integers gives the 64 bits of
    // what it shifts.
    assert_eq!(
        selected(
            Representative::Int64,
            Representative::Int64,
            col("a").shift_and_fill(lit(1).cast(DataType::Int32), lit(1)),
        ),
        Seen::Ran(DataType::Int64)
    );
    let insertion_point = select_after(Representative::Int64);
    let given = verdict(
        "Expr.shift",
        &insertion_point,
        &[
            ("n", Representative::Int32),
            ("fill_value", Representative::Int64),
        ],
    );
    assert_eq!(result_of(&given).as_deref(), Some("Int64"), "{given:?}");
}
