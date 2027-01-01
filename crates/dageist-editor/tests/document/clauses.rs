//! The clause a rule's refusal adds to its statement: the words of the case that the case line
//! does not show. It names the parameter, the value or the dtype that was given, as that dtype is
//! known to the walk, and never a dtype the tables were measured on in place of it. Each expected
//! text is written here by hand.

use dageist_catalog::allowed::reason_parts;
use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::polars::RangeCount;
use dageist_engine_contract::{
    Dtype, Field, Inputs, ListOrigin, Refusal, RefusalSource, Rule, Schema, TimeUnit,
    TimeZonePolicy,
};
use serde_json::{Value, json};

use crate::support::{
    FixtureEngine, RequestContext, call, col_then, column_argument, document, expression_from,
    fixture_engine, integer_literal, many, schema, step, string_literal,
};

fn zoned(unit: TimeUnit, zone: &str) -> Dtype {
    Dtype::Datetime(unit, Some(zone.to_owned()))
}

fn list(inner: Dtype) -> Dtype {
    Dtype::List(Box::new(inner))
}

fn array(inner: Dtype, width: usize) -> Dtype {
    Dtype::Array(Box::new(inner), width)
}

fn columns() -> Schema {
    schema([
        ("a", Dtype::Int64),
        ("k", Dtype::Int64),
        ("f", Dtype::Boolean),
        ("s", Dtype::String),
        ("d", Dtype::Date),
        ("bin", Dtype::Binary),
        ("t_us", Dtype::Datetime(TimeUnit::Microseconds, None)),
        ("t_ms", Dtype::Datetime(TimeUnit::Milliseconds, None)),
        ("t_ns", Dtype::Datetime(TimeUnit::Nanoseconds, None)),
        ("z_utc", zoned(TimeUnit::Microseconds, "UTC")),
        ("z_tokyo", zoned(TimeUnit::Nanoseconds, "Asia/Tokyo")),
        ("u_us", Dtype::Duration(TimeUnit::Microseconds)),
        ("u_ns", Dtype::Duration(TimeUnit::Nanoseconds)),
        ("m_small", Dtype::Decimal(10, 2)),
        ("m_wide", Dtype::Decimal(38, 10)),
        ("st", Dtype::Struct(vec![Field::new("a", Dtype::Int64)])),
        (
            "st_text",
            Dtype::Struct(vec![Field::new("t", Dtype::String)]),
        ),
        (
            "st_binary",
            Dtype::Struct(vec![Field::new("b", Dtype::Binary)]),
        ),
        ("r2", array(Dtype::Int64, 2)),
        ("r3", array(Dtype::Int64, 3)),
        (
            "rt2",
            array(Dtype::Datetime(TimeUnit::Microseconds, None), 2),
        ),
        (
            "rt3",
            array(Dtype::Datetime(TimeUnit::Microseconds, None), 3),
        ),
        ("l_int", list(Dtype::Int64)),
        ("l_null", list(Dtype::Null)),
        ("l_dur", list(Dtype::Duration(TimeUnit::Nanoseconds))),
        ("l_tokyo", list(zoned(TimeUnit::Nanoseconds, "Asia/Tokyo"))),
    ])
}

/// The walk of `select(item)` over the columns.
fn selecting(item: Value) -> Walk {
    selecting_by(fixture_engine(), item)
}

/// The walk of `select(item)` over the columns, asked of `engine`.
fn selecting_by(engine: &FixtureEngine, item: Value) -> Walk {
    selecting_with(engine, &Inputs::new(), item)
}

/// The walk of `select(item)` over the columns, asked of `engine`, with the connected `inputs`.
fn selecting_with(engine: &FixtureEngine, inputs: &Inputs, item: Value) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine.context(&request);
    let written = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![item]) }),
    )]);
    Document::read(&written, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &columns(),
            &inputs.facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the fixture answers")
}

/// The refusal of the one item of a select, which `rule` made.
fn refused_by(rule: Rule, item: Value) -> Refusal {
    refusal_in(rule, &selecting(item))
}

/// The refusal of the one item of a select over the connected `inputs`, which `rule` made.
fn refused_by_with(rule: Rule, inputs: &Inputs, item: Value) -> Refusal {
    refusal_in(rule, &selecting_with(fixture_engine(), inputs, item))
}

fn refusal_in(rule: Rule, walk: &Walk) -> Refusal {
    let refusal = walk
        .refusal()
        .unwrap_or_else(|| panic!("`{}` refused nothing", rule.name()))
        .refusal()
        .clone();
    assert_eq!(refusal.source(), RefusalSource::Rule(rule), "{refusal}");
    refusal
}

/// The clause of the refusal of the one item of a select, which `rule` made.
fn clause_of(rule: Rule, item: Value) -> Option<String> {
    reason_parts(&refused_by(rule, item))
        .detail()
        .map(str::to_owned)
}

fn method(column: &str, entry: &str, arguments: Value) -> Value {
    col_then(column, vec![call(entry, arguments)])
}

#[test]
fn a_shift_fill_clause_names_the_dtype_given_with_every_part_of_it() {
    let shift = |fill: &str| {
        clause_of(
            Rule::ShiftFillMeetsTheShiftedDtype,
            method(
                "bin",
                "Expr.shift",
                json!({ "fill_value": column_argument(fill) }),
            ),
        )
    };
    for (column, clause) in [
        ("z_tokyo", "`fill_value` is `Datetime(ns, Asia/Tokyo)`"),
        ("z_utc", "`fill_value` is `Datetime(us, UTC)`"),
        ("t_ms", "`fill_value` is `Datetime(ms)`"),
        ("t_ns", "`fill_value` is `Datetime(ns)`"),
        ("u_ns", "`fill_value` is `Duration(ns)`"),
        ("u_us", "`fill_value` is `Duration(us)`"),
        ("m_wide", "`fill_value` is `Decimal(38, 10)`"),
        ("m_small", "`fill_value` is `Decimal(10, 2)`"),
        ("st", "`fill_value` is `Struct(a: Int64)`"),
        ("r3", "`fill_value` is `Array(Int64, 3)`"),
        ("rt3", "`fill_value` is `Array(Datetime(us), 3)`"),
        (
            "l_tokyo",
            "`fill_value` is `List(Datetime(ns, Asia/Tokyo))`",
        ),
        ("a", "`fill_value` is `Int64`"),
    ] {
        assert_eq!(shift(column).as_deref(), Some(clause), "{column}");
    }
}

#[test]
fn a_shift_fill_clause_says_a_literal_without_an_explicit_dtype_and_the_dtypes_of_no_class() {
    let clause = |shifted: &str, fill: Value| {
        clause_of(
            Rule::ShiftFillMeetsTheShiftedDtype,
            method(shifted, "Expr.shift", json!({ "fill_value": fill })),
        )
    };
    assert_eq!(
        clause("st", integer_literal(1)).as_deref(),
        Some("`fill_value` is a literal without an explicit dtype")
    );
    // A `Binary` given for a column of integers, and a column of `Binary` shifted with one of
    // integers, are no dtypes of one class.
    assert_eq!(
        clause("a", column_argument("bin")).as_deref(),
        Some("`fill_value` is `Binary`")
    );
    assert_eq!(
        clause("bin", column_argument("a")).as_deref(),
        Some("`fill_value` is `Int64`")
    );
}

#[test]
fn a_shift_fill_clause_names_the_dtype_of_no_class_that_item_keeps() {
    let clause = clause_of(
        Rule::ShiftFillMeetsTheShiftedDtype,
        method(
            "a",
            "Expr.shift",
            json!({ "fill_value": col_then("bin", vec![call("Expr.item", json!({}))]) }),
        ),
    );
    assert_eq!(clause.as_deref(), Some("`fill_value` is `Binary`"));
}

#[test]
fn a_clause_names_the_class_alone_where_the_dtype_given_is_not_known() {
    // `round` of a decimal gives a decimal of a precision the walk does not follow.
    let clause = clause_of(
        Rule::ShiftFillMeetsTheShiftedDtype,
        method(
            "bin",
            "Expr.shift",
            json!({ "fill_value": expression_from(
                call("polars.col", json!({ "name": { "columns": ["m_wide"] } })),
                vec![call("Expr.round", json!({ "decimals": { "integer": 1 } }))],
            ) }),
        ),
    );
    assert_eq!(clause.as_deref(), Some("`fill_value` is `Decimal`"));
}

#[test]
fn the_clause_of_an_index_given_a_struct_names_the_parameter_and_the_class() {
    let clause = clause_of(
        Rule::PlaceIsNotAStruct,
        method(
            "l_int",
            "Expr.list.get",
            json!({ "index": column_argument("st") }),
        ),
    );
    assert_eq!(clause.as_deref(), Some("`index` `Struct`"));
}

#[test]
fn the_clause_of_an_angle_given_a_struct_names_the_parameter_and_the_class() {
    let item = |y: &str, x: &str| {
        expression_from(
            call(
                "polars.arctan2",
                json!({ "y": column_argument(y), "x": column_argument(x) }),
            ),
            vec![],
        )
    };
    assert_eq!(
        clause_of(Rule::AngleIsNotOfAStruct, item("st", "a")).as_deref(),
        Some("`y` `Struct`")
    );
    assert_eq!(
        clause_of(Rule::AngleIsNotOfAStruct, item("a", "st")).as_deref(),
        Some("`x` `Struct`")
    );
}

#[test]
fn the_clause_of_a_value_looked_up_in_a_collection_nested_as_it_is_names_the_class_given() {
    let clause = |receiver: &str, other: &str| {
        clause_of(
            Rule::IsInTakesAList,
            method(
                receiver,
                "Expr.is_in",
                json!({ "other": column_argument(other) }),
            ),
        )
    };
    assert_eq!(
        clause("z_tokyo", "z_utc").as_deref(),
        Some("`other` `Datetime`, a form deprecated in pola-rs/polars#22149")
    );
    assert_eq!(
        clause("a", "k").as_deref(),
        Some("`other` `Int64`, a form deprecated in pola-rs/polars#22149")
    );
    assert_eq!(
        clause("u_ns", "u_us").as_deref(),
        Some("`other` `Duration`, a form deprecated in pola-rs/polars#22149")
    );
}

#[test]
fn the_clause_of_a_set_method_names_the_list_given() {
    // A list of nulls has no kernel beside another list of nulls.
    let clause = clause_of(
        Rule::ElementDtypeIsImplemented,
        method(
            "l_null",
            "Expr.list.set_union",
            json!({ "other": column_argument("l_null") }),
        ),
    );
    assert_eq!(clause.as_deref(), Some("`other` `List(Null)`"));
}

#[test]
fn the_clause_of_an_argument_the_tables_do_not_judge_names_the_parameter_and_the_class() {
    let clause = clause_of(
        Rule::ElementDtypeIsMeasured,
        method(
            "a",
            "Expr.add",
            json!({ "other": column_argument("l_dur") }),
        ),
    );
    assert_eq!(clause.as_deref(), Some("`other` `List(Duration)`"));
}

#[test]
fn the_clause_of_two_expressions_the_tables_do_not_judge_names_the_class_that_is_not() {
    let clause = clause_of(
        Rule::ElementDtypeIsMeasured,
        expression_from(
            call(
                "polars.coalesce",
                json!({ "exprs": column_argument("l_dur"), "more_exprs": many(vec![column_argument("l_dur")]) }),
            ),
            vec![],
        ),
    );
    assert_eq!(clause.as_deref(), Some("`exprs` `List(Duration)`"));
}

#[test]
fn the_clause_of_gather_indices_of_another_class_names_the_class() {
    let walk = {
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let context = fixture_engine().context(&request);
        let written = document(vec![step(
            "g",
            "LazyFrame.gather",
            json!({ "indices": column_argument("t_ns") }),
        )]);
        Document::read(&written, TimeZonePolicy::Validate)
            .expect("a document")
            .steps()[0]
            .walk(
                0,
                &columns(),
                &Inputs::new().facts(context.engine, context.request),
                context.questions(),
            )
            .expect("the fixture answers")
    };
    let refusal = walk.refusal().expect("a refusal").refusal();
    assert_eq!(
        refusal.source(),
        RefusalSource::Rule(Rule::GatherIndicesAreWholeNumbers)
    );
    assert_eq!(
        reason_parts(refusal).polars(),
        Some("`gather` indices must have integer dtype, got `Datetime`")
    );
}

#[test]
fn an_append_without_an_upcast_names_the_part_of_the_dtype_that_differs() {
    let clause = |receiver: &str, other: &str| {
        clause_of(
            Rule::AppendWithoutUpcastMeetsOneDtype,
            method(
                receiver,
                "Expr.append",
                json!({ "other": column_argument(other), "upcast": { "boolean": false } }),
            ),
        )
    };
    // A class that differs is named as the dtype given.
    assert_eq!(clause("a", "s").as_deref(), Some("`other` `String`"));
    assert_eq!(
        clause("a", "t_ns").as_deref(),
        Some("`other` `Datetime(ns)`")
    );
    assert_eq!(
        clause("a", "z_tokyo").as_deref(),
        Some("`other` `Datetime(ns, Asia/Tokyo)`")
    );
    assert_eq!(
        clause("a", "m_wide").as_deref(),
        Some("`other` `Decimal(38, 10)`")
    );
    // The time unit and the precision of one class.
    assert_eq!(
        clause("t_us", "t_ns").as_deref(),
        Some("`other` has time unit `ns`")
    );
    assert_eq!(
        clause("u_us", "u_ns").as_deref(),
        Some("`other` has time unit `ns`")
    );
    assert_eq!(
        clause("m_small", "m_wide").as_deref(),
        Some("`other` `Decimal(38, 10)`")
    );
}

#[test]
fn an_append_without_an_upcast_of_a_literal_without_an_explicit_dtype_says_so() {
    let clause = clause_of(
        Rule::AppendWithoutUpcastMeetsOneDtype,
        method(
            "a",
            "Expr.append",
            json!({ "other": integer_literal(1), "upcast": { "boolean": false } }),
        ),
    );
    assert_eq!(
        clause.as_deref(),
        Some("`other` is a literal without an explicit dtype")
    );
}

#[test]
fn arrays_of_other_widths_give_the_width_of_the_operand_that_differs() {
    let clause = |receiver: &str, entry: &str, other: Value| {
        clause_of(
            Rule::ArraysMeetAtOneWidth,
            method(receiver, entry, json!({ "other": other })),
        )
    };
    assert_eq!(
        clause("r2", "Expr.arr.dot", column_argument("r3")).as_deref(),
        Some("`other` has width 3")
    );
    assert_eq!(
        clause("r3", "Expr.list.concat", many(vec![column_argument("r2")])).as_deref(),
        Some("`other` has width 2")
    );
}

#[test]
fn the_values_of_a_condition_that_are_arrays_of_other_widths_name_the_widths() {
    let condition = |then: &str, otherwise: &str| {
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![column_argument("f")]) }),
            ),
            vec![
                call("When.then", json!({ "statement": column_argument(then) })),
                call(
                    "Then.otherwise",
                    json!({ "statement": column_argument(otherwise) }),
                ),
            ],
        )
    };
    assert_eq!(
        clause_of(Rule::ArraysMeetAtOneWidth, condition("r2", "r3")).as_deref(),
        Some("widths 2 and 3")
    );
}

#[test]
fn a_window_given_another_mapping_strategy_names_it() {
    let item = expression_from(
        call("polars.col", json!({ "name": { "columns": ["a"] } })),
        vec![
            call("Expr.head", json!({ "n": integer_literal(2) })),
            call(
                "Expr.over",
                json!({
                    "partition_by": many(vec![column_argument("k")]),
                    "mapping_strategy": { "choice": "group_to_rows" },
                }),
            ),
        ],
    );
    assert_eq!(
        clause_of(Rule::WindowInputIsNotCounted, item).as_deref(),
        Some("`mapping_strategy=\"group_to_rows\"`")
    );
}

#[test]
fn a_date_shifted_with_a_literal_names_the_literal_given() {
    let item = |fill: Value| method("d", "Expr.shift", json!({ "fill_value": fill }));
    assert_eq!(
        clause_of(
            Rule::MomentIsNotShiftedInAnOpenNumber,
            item(integer_literal(5))
        )
        .as_deref(),
        Some("`fill_value=5`")
    );
    assert_eq!(
        clause_of(
            Rule::MomentIsNotShiftedInAnOpenNumber,
            item(expression_from(
                call("polars.lit", json!({ "value": { "float": 2.5 } })),
                vec![]
            ))
        )
        .as_deref(),
        Some("`fill_value=2.5`")
    );
}

#[test]
fn a_literal_clipped_by_a_struct_names_the_bound() {
    let item = |bound: &str| {
        expression_from(
            call("polars.lit", json!({ "value": { "integer": 5 } })),
            vec![call("Expr.clip", json!({ bound: column_argument("st") }))],
        )
    };
    assert_eq!(
        clause_of(Rule::StructIsNoBoundOfALiteral, item("lower_bound")).as_deref(),
        Some("`lower_bound`")
    );
    assert_eq!(
        clause_of(Rule::StructIsNoBoundOfALiteral, item("upper_bound")).as_deref(),
        Some("`upper_bound`")
    );
}

#[test]
fn holidays_that_are_not_a_list_of_dates_name_the_dtype_given() {
    let clause = |holidays: &str| {
        clause_of(
            Rule::HolidaysAreAListOfDates,
            method(
                "d",
                "Expr.dt.add_business_days",
                json!({ "n": integer_literal(1), "holidays": column_argument(holidays) }),
            ),
        )
    };
    assert_eq!(
        clause("t_ns").as_deref(),
        Some("dtype of holidays list must be List(Date), got Datetime(ns) instead")
    );
    assert_eq!(
        clause("l_tokyo").as_deref(),
        Some(
            "dtype of holidays list must be List(Date), got List(Datetime(ns, Asia/Tokyo)) instead"
        )
    );
}

#[test]
fn holidays_of_a_class_the_walk_follows_no_further_name_the_class() {
    // The precision and the scale of a decimal are not followed through `round`.
    let holidays = expression_from(
        call("polars.col", json!({ "name": { "columns": ["m_wide"] } })),
        vec![call("Expr.round", json!({ "decimals": { "integer": 1 } }))],
    );
    let clause = clause_of(
        Rule::HolidaysAreAListOfDates,
        method(
            "d",
            "Expr.dt.add_business_days",
            json!({ "n": integer_literal(1), "holidays": holidays }),
        ),
    );
    assert_eq!(
        clause.as_deref(),
        Some("dtype of holidays list must be List(Date), got Decimal instead")
    );
}

#[test]
fn a_statement_and_its_clause_read_as_one_reason_with_no_punctuation_doubled() {
    let refusal = refused_by(
        Rule::StructIsNoBoundOfALiteral,
        expression_from(
            call("polars.lit", json!({ "value": { "integer": 5 } })),
            vec![call(
                "Expr.clip",
                json!({ "lower_bound": column_argument("st") }),
            )],
        ),
    );
    assert_eq!(
        refusal.reason(),
        "`clip` of a literal does not take a `Struct` as `lower_bound` or `upper_bound`. Clip a field with `struct.field`, or clip a column. `lower_bound`"
    );
}

/// The statement of `struct-arithmetic-needs-numbers`, as `rules.rs` says it.
const STRUCT_ARITHMETIC: &str = "`abs`, `neg`, `sign`, `clip` and `pow` take no `Struct`, and `+`, `-`, `*`, `/`, `//`, `%` and `truncdiv` take no `List` after a `Struct`, nor a numeric or `Boolean` operand beside a `Struct` with a `String`, `Binary`, `Date`, `Datetime` or `Time` field. Beside a null, at any depth of `Struct`s, `-` takes no `Date`, `Datetime` or `Time` field and `+` no `Boolean` field; `+`, `-`, `*`, `//`, `%` and `truncdiv` take no `Decimal` field of a precision below 38, `List` of `Boolean` or `Array` of `Boolean` or `Null`; and `/` takes no `Struct` of numeric fields only. Apply the operation to a field with `struct.field`.";

/// The statement of `field-names-fit-the-struct`.
const FIELD_NAMES: &str = "`struct.rename_fields` and `arr.to_struct` take one name per field, and the fields of a `Struct`, the items of `struct.eval` and `struct.with_fields` included, must have distinct names. Give one distinct name per field.";

/// The statement of `field-is-of-the-struct`.
const FIELD_OF_THE_STRUCT: &str = "`struct.field`, `struct.drop` and `pl.field()` must name a field of the `Struct`. Name one of its fields, or set `strict=False` on `struct.drop`.";

#[test]
fn a_method_that_takes_no_struct_is_refused_by_its_rule_alone_where_the_struct_is_the_expression() {
    // The method and the dtype of the expression are the case, which the case line shows.
    for (entry, arguments) in [
        ("Expr.abs", json!({})),
        ("Expr.neg", json!({})),
        ("Expr.sign", json!({})),
        ("Expr.clip", json!({ "lower_bound": column_argument("a") })),
        ("Expr.pow", json!({ "exponent": column_argument("a") })),
    ] {
        let refusal = refused_by(
            Rule::StructArithmeticNeedsNumbers,
            method("st", entry, arguments),
        );
        assert_eq!(refusal.reason(), STRUCT_ARITHMETIC, "{entry}");
        assert_eq!(reason_parts(&refusal).detail(), None, "{entry}");
    }
}

#[test]
fn a_power_of_a_struct_names_the_exponent_that_is_one() {
    let refusal = refused_by(
        Rule::StructArithmeticNeedsNumbers,
        method(
            "a",
            "Expr.pow",
            json!({ "exponent": column_argument("st") }),
        ),
    );
    assert_eq!(
        reason_parts(&refusal).detail(),
        Some("`exponent` `Struct(a: Int64)`")
    );
}

#[test]
fn an_operator_of_a_struct_and_a_list_names_the_list_given_and_not_the_operator() {
    for entry in [
        "Expr.add",
        "Expr.sub",
        "Expr.mul",
        "Expr.truediv",
        "Expr.floordiv",
        "Expr.mod",
    ] {
        let refusal = refused_by(
            Rule::StructArithmeticNeedsNumbers,
            method("st", entry, json!({ "other": column_argument("l_int") })),
        );
        assert_eq!(
            reason_parts(&refusal).detail(),
            Some("`other` `List(Int64)`"),
            "{entry}"
        );
    }
}

#[test]
fn a_struct_with_a_field_that_is_not_numeric_is_refused_with_the_field_and_its_dtype() {
    // The clause is Polars' own error, with the name and the dtype of the field, which the rule
    // draws as dageist's words.
    for (column, field) in [
        ("st_text", "(field: t, dtype: String)"),
        ("st_binary", "(field: b, dtype: Binary)"),
    ] {
        let refusal = refused_by(
            Rule::StructArithmeticNeedsNumbers,
            method(column, "Expr.add", json!({ "other": integer_literal(1) })),
        );
        assert_eq!(
            reason_parts(&refusal).detail(),
            Some(format!("cannot + a struct with non-numeric field: {field}").as_str()),
            "{column}"
        );
    }
}

#[test]
fn names_that_are_not_as_many_as_the_fields_name_how_many_were_given() {
    let names = |names: &[&str]| many(names.iter().map(|name| json!({ "string": name })).collect());
    let renamed = refused_by(
        Rule::FieldNamesFitTheStruct,
        method(
            "st",
            "Expr.struct.rename_fields",
            json!({ "names": names(&["x", "y", "z"]) }),
        ),
    );
    assert_eq!(
        renamed.reason(),
        format!("{FIELD_NAMES} `names` is given 3 names")
    );
    assert_eq!(
        reason_parts(&renamed).detail(),
        Some("`names` is given 3 names")
    );
    let array = |given: &[&str]| {
        refused_by(
            Rule::FieldNamesFitTheStruct,
            method(
                "r3",
                "Expr.arr.to_struct",
                json!({ "fields": names(given) }),
            ),
        )
    };
    assert_eq!(
        reason_parts(&array(&["x"])).detail(),
        Some("`fields` is given 1 name")
    );
    assert_eq!(
        reason_parts(&array(&["x", "y"])).detail(),
        Some("`fields` is given 2 names")
    );
}

#[test]
fn a_field_that_the_struct_lacks_is_named_and_the_fields_it_has_are_not_listed() {
    let refusal = refused_by(
        Rule::FieldIsOfTheStruct,
        method(
            "st",
            "Expr.struct.field",
            json!({ "name": { "field": "zz" } }),
        ),
    );
    assert_eq!(
        refusal.reason(),
        format!("{FIELD_OF_THE_STRUCT} field \"zz\"")
    );
    assert_eq!(reason_parts(&refusal).detail(), Some("field \"zz\""));
}

#[test]
fn a_shift_fill_of_a_struct_that_the_walk_knows_no_field_of_names_the_class_alone() {
    // `to_struct` with no names gives a struct whose fields Polars reads from the rows.
    let fill = expression_from(
        call("polars.col", json!({ "name": { "columns": ["l_int"] } })),
        vec![call("Expr.list.to_struct", json!({}))],
    );
    assert_eq!(
        clause_of(
            Rule::ShiftFillMeetsTheShiftedDtype,
            method("bin", "Expr.shift", json!({ "fill_value": fill })),
        )
        .as_deref(),
        Some("`fill_value` is `Struct`")
    );
}

#[test]
fn the_bounds_of_a_linear_space_of_no_dtype_in_common_name_the_dtypes_given() {
    let space = |root: Value, end: Value| {
        let engine = FixtureEngine::with_range(|_| Ok(RangeCount::Exact(3)));
        let walk = selecting_by(
            &engine,
            expression_from(
                call(
                    "polars.linear_space",
                    json!({ "start": root, "end": end, "num_samples": integer_literal(5) }),
                ),
                vec![],
            ),
        );
        let refusal = refusal_in(Rule::RangeIsValid, &walk);
        reason_parts(&refusal).detail().map(str::to_owned)
    };
    let first = |column: &str| col_then(column, vec![call("Expr.first", json!({}))]);
    assert_eq!(
        space(first("t_us"), first("u_ns")).as_deref(),
        Some("'start' and 'end' have incompatible dtypes, got Datetime(us) and Duration(ns)")
    );
    assert_eq!(
        space(first("z_tokyo"), first("a")).as_deref(),
        Some("'start' and 'end' have incompatible dtypes, got Datetime(ns, Asia/Tokyo) and Int64")
    );
    // A literal without an explicit dtype is no dtype that was given.
    assert_eq!(
        space(first("t_us"), integer_literal(1)).as_deref(),
        Some(
            "'start' and 'end' have incompatible dtypes, got Datetime(us) and a literal without an explicit dtype"
        )
    );
    assert_eq!(
        space(integer_literal(1), first("u_ns")).as_deref(),
        Some(
            "'start' and 'end' have incompatible dtypes, got a literal without an explicit dtype and Duration(ns)"
        )
    );
}

#[test]
fn an_append_of_arrays_of_two_widths_is_refused_by_the_rule_of_widths_and_names_the_width() {
    // The rule of widths refuses it before the append is asked of one dtype, so no word of the
    // append's own rule says the width.
    for (receiver, other) in [("r2", "r3"), ("rt2", "rt3")] {
        let refusal = refused_by(
            Rule::ArraysMeetAtOneWidth,
            method(
                receiver,
                "Expr.append",
                json!({ "other": column_argument(other), "upcast": { "boolean": false } }),
            ),
        );
        assert_eq!(
            reason_parts(&refusal).detail(),
            Some("`other` has width 3"),
            "{receiver} {other}"
        );
    }
}

#[test]
fn the_values_of_a_condition_with_two_branches_that_are_arrays_of_two_widths_name_the_widths() {
    let condition = expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![column_argument("f")]) }),
        ),
        vec![
            call("When.then", json!({ "statement": column_argument("r2") })),
            call(
                "Then.when",
                json!({ "predicates": many(vec![column_argument("f")]) }),
            ),
            call(
                "ChainedWhen.then",
                json!({ "statement": column_argument("r3") }),
            ),
            call(
                "ChainedThen.otherwise",
                json!({ "statement": column_argument("r2") }),
            ),
        ],
    );
    assert_eq!(
        clause_of(Rule::ArraysMeetAtOneWidth, condition).as_deref(),
        Some("widths 2, 3 and 2")
    );
}

#[test]
fn a_power_of_a_struct_of_no_known_field_names_the_class_alone() {
    // `to_struct` with no names gives a struct whose fields Polars reads from the rows: it is no
    // struct of no field, and `Struct()` was never given.
    let exponent = expression_from(
        call("polars.col", json!({ "name": { "columns": ["l_int"] } })),
        vec![call("Expr.list.to_struct", json!({}))],
    );
    let refusal = refused_by(
        Rule::StructArithmeticNeedsNumbers,
        method("a", "Expr.pow", json!({ "exponent": exponent })),
    );
    assert_eq!(reason_parts(&refusal).detail(), Some("`exponent` `Struct`"));
}

/// The connected inputs `arrs`, a list of arrays of width 3, and `booleans`, a list of Booleans.
fn inputs_of_arrays() -> Inputs {
    let mut inputs = Inputs::new();
    inputs
        .add_list(
            "arrs",
            ListOrigin::Parameter,
            fixture_engine().column(array(Dtype::Int64, 3)),
        )
        .expect("a list");
    inputs
        .add_list(
            "booleans",
            ListOrigin::Parameter,
            fixture_engine().column(Dtype::Boolean),
        )
        .expect("a list");
    inputs
}

#[test]
fn an_array_of_a_connected_list_has_no_known_width_and_the_refusal_says_so() {
    // The width of the arrays of a connected list is not carried by the walk.
    let refusal = refused_by_with(
        Rule::ArraysMeetAtOneWidth,
        &inputs_of_arrays(),
        method(
            "r2",
            "Expr.arr.dot",
            json!({ "other": expression_from(json!({ "input": "arrs" }), vec![]) }),
        ),
    );
    assert_eq!(
        reason_parts(&refusal).detail(),
        Some("the width of `other` is not known")
    );
}

#[test]
fn the_values_of_a_condition_where_a_width_is_not_known_say_which() {
    let inputs = inputs_of_arrays();
    let input = |name: &str| expression_from(json!({ "input": name }), vec![]);
    let head = |column: &str| {
        col_then(
            column,
            vec![call("Expr.head", json!({ "n": integer_literal(2) }))],
        )
    };
    let condition = |then: Value, otherwise: Value| {
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![input("booleans")]) }),
            ),
            vec![
                call("When.then", json!({ "statement": then })),
                call("Then.otherwise", json!({ "statement": otherwise })),
            ],
        )
    };
    for (then, otherwise, clause) in [
        (head("r2"), input("arrs"), "widths 2 and not known"),
        (input("arrs"), head("r2"), "widths not known and 2"),
        (
            input("arrs"),
            input("arrs"),
            "widths not known and not known",
        ),
    ] {
        let refusal = refused_by_with(
            Rule::ArraysMeetAtOneWidth,
            &inputs,
            condition(then, otherwise),
        );
        assert_eq!(reason_parts(&refusal).detail(), Some(clause), "{clause}");
    }
}

#[test]
fn a_power_of_a_struct_whose_fields_the_walk_does_not_carry_names_the_class_alone() {
    // A `splitn` into more fields than a struct the walk carries gives a struct of fields that are
    // not known at all.
    let exponent = expression_from(
        call("polars.col", json!({ "name": { "columns": ["s"] } })),
        vec![call(
            "Expr.str.splitn",
            json!({ "by": string_literal("-"), "n": { "integer": 5000 } }),
        )],
    );
    let refusal = refused_by(
        Rule::StructArithmeticNeedsNumbers,
        method("a", "Expr.pow", json!({ "exponent": exponent })),
    );
    assert_eq!(reason_parts(&refusal).detail(), Some("`exponent` `Struct`"));
}
