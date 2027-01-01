//! List and array classes and widths reported by the document walk.

use std::collections::BTreeMap;

use dageist_catalog::allowed::{Inner, Representative, dtype_name, forbids_cast, unknown_dtype};
use dageist_editor::allowed::After;
use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::{
    Dtype, Field, Inputs, RefusalSource, Rule, Schema, Segment, TimeUnit, TimeZonePolicy,
    polars::RangeCount,
};
use serde_json::{Value, json};

use crate::support::{
    FixtureEngine, RequestContext, call, col_call, column_argument, document, engine_context,
    expression_from, many, step,
};

/// The name of the column that holds lists or arrays of `class`.
fn column_of(class: Representative) -> String {
    class.name().replace(['(', ')', ','], "_").replace(' ', "")
}

#[test]
fn the_walk_names_the_classes_of_the_columns_by_the_tables() {
    let scalar = Dtype::Int64;
    let list = Dtype::List(Box::new(scalar.clone()));
    let array = Dtype::Array(Box::new(scalar.clone()), 2);
    let record = Dtype::Struct(vec![Field::new("x", scalar)]);
    let beyond = [
        ("deep_list", Dtype::List(Box::new(list))),
        ("deep_array", Dtype::List(Box::new(array))),
        (
            "deep_struct",
            Dtype::List(Box::new(Dtype::List(Box::new(record)))),
        ),
    ];
    // The schema has a column of every measured list or array class and three deeper columns.
    let schema = Schema::try_from_columns(
        Representative::ALL
            .into_iter()
            .filter(|class| class.is_nested())
            .map(|class| Field::new(column_of(class), class.example_dtype()))
            .chain(
                beyond
                    .iter()
                    .map(|(name, dtype)| Field::new(*name, dtype.clone())),
            )
            .collect(),
    )
    .expect("distinct column names");
    let classes: BTreeMap<&str, Option<Representative>> = schema
        .iter()
        .map(|field| (field.name(), Representative::of(field.dtype())))
        .collect();
    for class in Representative::ALL
        .into_iter()
        .filter(|class| class.is_nested())
    {
        assert_eq!(classes[column_of(class).as_str()], Some(class));
    }
    for (column, _) in beyond {
        assert_eq!(classes[column], None, "{column} is beyond one level");
    }
}

fn walked_class(schema: &Schema, expression: Value) -> Option<Representative> {
    let path = [Segment::Parameter("exprs".to_owned()), Segment::Item(0)];
    let document = Document::read(
        &document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression]) }),
        )]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let inputs = Inputs::new();
    let facts = inputs.facts(context.engine, context.request);
    let walk = document.steps()[0]
        .walk(0, schema, &facts, context.questions())
        .expect("a walk");
    walk.expressions()
        .iter()
        .find(|walked| walked.location().path() == path)
        .and_then(|walked| walked.insertion_points().last().copied().flatten())
        .and_then(|insertion_point| match insertion_point.after() {
            After::Value { dtype, .. } => Some(dtype),
            _ => None,
        })
}

#[test]
fn the_walk_claims_an_array_only_when_the_arrays_have_the_same_width() {
    let two = column_of(Representative::Array(Inner::Int64));
    let three = "arr_wide";
    let schema = Schema::try_from_columns(vec![
        Field::new(&two, Dtype::Array(Box::new(Dtype::Int64), 2)),
        Field::new(three, Dtype::Array(Box::new(Dtype::Int64), 3)),
    ])
    .expect("distinct column names");
    let on = |column: &str, methods: Vec<Value>| expression_from(col_call(column), methods);
    let true_literal = || {
        expression_from(
            call("polars.lit", json!({ "value": { "boolean": true } })),
            vec![],
        )
    };
    let condition = |then: &str, otherwise: &str| {
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![true_literal()]) }),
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
    let different = [
        (
            "an array of two plus an array of three",
            on(
                &two,
                vec![call("Expr.add", json!({ "other": column_argument(three) }))],
            ),
        ),
        (
            "an array of two filled with an array of three",
            on(
                &two,
                vec![call(
                    "Expr.fill_null",
                    json!({ "value": column_argument(three) }),
                )],
            ),
        ),
        (
            "an array of three filled with an array of two",
            on(
                three,
                vec![call(
                    "Expr.fill_null",
                    json!({ "value": column_argument(&two) }),
                )],
            ),
        ),
        (
            "a condition of an array of two and of three",
            condition(&two, three),
        ),
        (
            "a condition of an array of three and of two",
            condition(three, &two),
        ),
    ];
    let same = [
        (
            "an array of two filled with an array of two",
            on(
                &two,
                vec![call(
                    "Expr.fill_null",
                    json!({ "value": column_argument(&two) }),
                )],
            ),
        ),
        ("a condition of two arrays of two", condition(&two, &two)),
        (
            "an array of three plus an array of three",
            on(
                three,
                vec![call("Expr.add", json!({ "other": column_argument(three) }))],
            ),
        ),
    ];

    for (label, expression) in different {
        let claimed = walked_class(&schema, expression);
        assert!(
            !matches!(claimed, Some(Representative::Array(_))),
            "{label}: {claimed:?}"
        );
    }
    for (label, expression) in same {
        assert_eq!(
            walked_class(&schema, expression),
            Some(Representative::Array(Inner::Int64)),
            "{label}",
        );
    }
}

/// The walk of `expression` in a `select` of a table of the columns `columns`.
fn walked(columns: &[(&str, Dtype)], expression: Value) -> Walk {
    let schema = Schema::try_from_columns(
        columns
            .iter()
            .map(|(name, dtype)| Field::new(*name, dtype.clone()))
            .collect(),
    )
    .expect("distinct column names");
    let document = Document::read(
        &document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression]) }),
        )]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    // A `repeat` asks how many values it gives.
    let engine = FixtureEngine::with_range(|_| Ok(RangeCount::Exact(2)));
    let context = engine.context(&request);
    let inputs = Inputs::new();
    let facts = inputs.facts(context.engine, context.request);
    document.steps()[0]
        .walk(0, &schema, &facts, context.questions())
        .expect("a walk")
}

/// The dtype that the walk claims for the last method of `expression`.
fn claimed(columns: &[(&str, Dtype)], expression: Value) -> Option<String> {
    let path = [Segment::Parameter("exprs".to_owned()), Segment::Item(0)];
    walked(columns, expression)
        .expressions()
        .iter()
        .find(|walked| walked.location().path() == path)
        .and_then(|walked| walked.calls().last())
        .and_then(|call| call.verdict()?.allowance()?.result()?.dtype())
        .map(dtype_name)
}

/// A cast gives the dtype that the document names, whatever it follows, so what follows it is
/// judged of that dtype: a `List` that a cast gives of an `Array` meets the width rules no more,
/// and one of `Boolean` that it gives of a `List` of integers is not added beside a null.
#[test]
fn what_a_cast_gives_is_the_dtype_that_the_document_names() {
    let datetime =
        |unit: TimeUnit, zone: Option<&str>| Dtype::Datetime(unit, zone.map(str::to_owned));
    let columns = [
        ("at", datetime(TimeUnit::Milliseconds, None)),
        (
            "in_tokyo",
            datetime(TimeUnit::Milliseconds, Some("Asia/Tokyo")),
        ),
        ("in_utc", datetime(TimeUnit::Nanoseconds, Some("UTC"))),
        ("number", Dtype::Int64),
        ("flag", Dtype::Boolean),
        ("flags", Dtype::Array(Box::new(Dtype::Boolean), 2)),
    ];
    let read = |column: &str, methods: Vec<Value>| expression_from(col_call(column), methods);
    let after = |mut held: Value, method: Value| {
        held["expression"]["methods"]
            .as_array_mut()
            .expect("the methods")
            .push(method);
        held
    };
    let cast = |dtype: &str| call("Expr.cast", json!({ "dtype": { "dtype": dtype } }));
    let bare = |method: &str| call(method, json!({}));
    let naive = "Datetime(time_unit='us', time_zone=None)";
    let in_utc = "Datetime(time_unit='ns', time_zone='UTC')";
    for (column, methods, said) in [
        ("number", vec![cast(naive)], "Datetime(us)"),
        (
            "number",
            vec![cast("Duration(time_unit='ns')")],
            "Duration(ns)",
        ),
        ("number", vec![cast("Float32")], "Float32"),
        (
            "at",
            vec![
                bare("Expr.implode"),
                cast("List(Datetime(time_unit='ns', time_zone=None))"),
            ],
            "List(Datetime(ns))",
        ),
        (
            "number",
            vec![bare("Expr.implode"), cast("List(Float64)")],
            "List(Float64)",
        ),
        (
            "at",
            vec![cast(naive), bare("Expr.dt.month_start")],
            "Datetime(us)",
        ),
        (
            "in_tokyo",
            vec![cast(in_utc), bare("Expr.dt.month_start")],
            "Datetime(ns, UTC)",
        ),
        ("flags", vec![cast("List(Float64)")], "List(Float64)"),
    ] {
        assert_eq!(
            claimed(&columns, read(column, methods)).as_deref(),
            Some(said)
        );
    }
    // The zone is that of the cast too, by which the walk finds zones that clash.
    let moved = || read("in_tokyo", vec![cast(in_utc)]);
    let filled = |column: &str| {
        after(
            moved(),
            call(
                "Expr.fill_null",
                json!({ "value": read(column, Vec::new()) }),
            ),
        )
    };
    assert!(walked(&columns, filled("in_tokyo")).refusal().is_some());
    assert_eq!(walked(&columns, filled("in_utc")).refusal(), None);
    let listed = || read("flags", vec![cast("List(Float64)")]);
    let condition = expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![read("flag", Vec::new())]) }),
        ),
        vec![
            call("When.then", json!({ "statement": listed() })),
            call("Then.otherwise", json!({ "statement": listed() })),
        ],
    );
    for held in [
        after(listed(), call("Expr.add", json!({ "other": listed() }))),
        after(
            listed(),
            call(
                "Expr.fill_null",
                json!({ "value": read("flags", Vec::new()) }),
            ),
        ),
        condition,
    ] {
        assert_eq!(walked(&columns, held).refusal(), None);
    }
    let nothing = expression_from(
        call("polars.lit", json!({ "value": { "boolean": null } })),
        Vec::new(),
    );
    let added = after(
        read("number", vec![bare("Expr.implode"), cast("List(Boolean)")]),
        call("Expr.add", json!({ "other": nothing })),
    );
    assert!(walked(&columns, added).refusal().is_some());
}

/// A `List` of `Null`, a `List` of `Enum` and a `List` name values that Polars does not give of
/// some values cast to them: it keeps the values of a cast to a `List` of `Null`, holds the bytes
/// of `Binary` as `UInt8`, and casts each field of a `Struct`.
#[test]
fn a_cast_that_gives_other_values_than_it_names_is_refused() {
    let list = |dtype: Dtype| Dtype::List(Box::new(dtype));
    let columns = [
        ("texts", list(Dtype::String)),
        ("flags", Dtype::Array(Box::new(Dtype::Boolean), 2)),
        ("bytes", Dtype::Binary),
        ("list_bytes", list(Dtype::Binary)),
        (
            "record",
            Dtype::Struct(vec![Field::new("x", list(Dtype::Int64))]),
        ),
        ("deep", list(list(Dtype::Int64))),
        ("nulls", list(Dtype::Null)),
        ("number", Dtype::Int64),
        ("integers", list(Dtype::Int64)),
    ];
    let read = |column: &str, methods: Vec<Value>| expression_from(col_call(column), methods);
    let cast = |dtype: &str| call("Expr.cast", json!({ "dtype": { "dtype": dtype } }));
    let refused = |expression: Value| {
        walked(&columns, expression)
            .refusal()
            .map(|refusal| refusal.refusal().source())
    };
    let rule = Some(RefusalSource::Rule(Rule::CastGivesTheNamedDtype));
    let enumeration = "List(Enum(categories=['a', 'b']))";
    for (column, dtype) in [
        ("texts", "List(Null)"),
        ("flags", "List(Null)"),
        ("deep", "List(Null)"),
        ("deep", "List(List(Null))"),
        ("bytes", enumeration),
        ("list_bytes", "List(List(Enum(categories=['a', 'b'])))"),
        ("record", "List(Int64)"),
        ("record", "Int64"),
        ("record", "Boolean"),
    ] {
        assert_eq!(
            refused(read(column, vec![cast(dtype)])),
            rule,
            "{column} {dtype}"
        );
    }
    let summed = read(
        "texts",
        vec![
            cast("List(Null)"),
            call("Expr.list.first", json!({})),
            call("Expr.sum", json!({})),
        ],
    );
    assert_eq!(refused(summed), rule);
    // Casts that give the dtype they name, and of no list.
    for (column, dtype) in [
        ("flags", "List(Int64)"),
        ("bytes", "String"),
        ("number", "Float64"),
    ] {
        assert_eq!(
            refused(read(column, vec![cast(dtype)])),
            None,
            "{column} {dtype}"
        );
    }
    // `replace_strict` casts the values of `new` and of `default`, and `repeat` its value.
    let texts = || read("texts", Vec::new());
    let nulls = || read("nulls", Vec::new());
    let replaced = |new: Value, default: Value, dtype: &str| {
        read(
            "number",
            vec![call(
                "Expr.replace_strict",
                json!({
                    "old": read("number", Vec::new()),
                    "new": new,
                    "default": default,
                    "return_dtype": { "dtype": dtype },
                }),
            )],
        )
    };
    assert_eq!(refused(replaced(texts(), nulls(), "List(Null)")), rule);
    assert_eq!(refused(replaced(nulls(), texts(), "List(Null)")), rule);
    let repeated = |column: &str, dtype: &str| {
        expression_from(
            call(
                "polars.repeat",
                json!({
                    "value": read(column, vec![call("Expr.first", json!({}))]),
                    "n": expression_from(
                        call("polars.lit", json!({ "value": { "integer": 2 } })),
                        Vec::new(),
                    ),
                    "dtype": { "dtype": dtype },
                }),
            ),
            Vec::new(),
        )
    };
    assert_eq!(refused(repeated("texts", "List(Null)")), rule);
    assert_eq!(refused(repeated("integers", "List(Int64)")), None);
    // A value that is given, of no class, is read by its dtype in full.
    let deep = || read("deep", Vec::new());
    assert_eq!(refused(replaced(deep(), nulls(), "List(Null)")), rule);
    assert_eq!(refused(repeated("deep", "List(Null)")), rule);
    // A `Struct` is cast to `String` only, given too.
    let record = || read("record", vec![call("Expr.first", json!({}))]);
    let number = || read("number", Vec::new());
    assert_eq!(refused(replaced(record(), number(), "Int64")), rule);
    assert_eq!(refused(replaced(number(), record(), "Int64")), rule);
    assert_eq!(refused(repeated("record", "Int64")), rule);
    assert_ne!(refused(repeated("record", "String")), rule);
}

/// A null literal holds no value that a cast keeps or casts field by field, so Polars gives nulls
/// of the dtype that the cast names, and the rule of a cast leaves it to the tables: but for a
/// `List` or an `Array`, whose inner dtype a cast to a `List` of `Null` keeps.
#[test]
fn a_cast_of_a_null_literal_gives_the_dtype_that_it_names_but_for_a_list() {
    let nulls_of = |dtype: &str, methods: Vec<Value>| {
        expression_from(
            call(
                "polars.lit",
                json!({ "value": { "boolean": null }, "dtype": { "dtype": dtype } }),
            ),
            methods,
        )
    };
    let cast = |dtype: &str| call("Expr.cast", json!({ "dtype": { "dtype": dtype } }));
    let enumeration = "List(Enum(categories=['a', 'b']))";
    let refused_over = |columns: &[(&str, Dtype)], expression: Value| {
        walked(columns, expression)
            .refusal()
            .map(|refusal| refusal.refusal().source())
    };
    let refused = |expression: Value| {
        walked(&[], expression)
            .refusal()
            .map(|refusal| refusal.refusal().source())
    };
    let repeated = |value: Value| {
        expression_from(
            call(
                "polars.repeat",
                json!({
                    "value": value,
                    "n": expression_from(
                        call("polars.lit", json!({ "value": { "integer": 2 } })),
                        Vec::new(),
                    ),
                    "dtype": { "dtype": enumeration },
                }),
            ),
            Vec::new(),
        )
    };
    // The tables refuse these, as they measured the cast on values.
    let rule = Some(RefusalSource::Rule(Rule::CastGivesTheNamedDtype));
    for held in [
        nulls_of("Binary", vec![cast(enumeration)]),
        nulls_of(
            "Binary",
            vec![call("Expr.first", json!({})), cast(enumeration)],
        ),
        repeated(nulls_of("Binary", Vec::new())),
        expression_from(
            col_call("number"),
            vec![call(
                "Expr.replace_strict",
                json!({
                    "old": expression_from(col_call("number"), Vec::new()),
                    "new": nulls_of("Binary", Vec::new()),
                    "return_dtype": { "dtype": enumeration },
                }),
            )],
        ),
    ] {
        assert_ne!(refused_over(&[("number", Dtype::Int64)], held), rule);
    }
    // A call that may put a value in place of the null leaves no null literal.
    let filled = call(
        "Expr.fill_null",
        json!({ "value": expression_from(col_call("bytes"), Vec::new()) }),
    );
    let held = nulls_of("Binary", vec![filled, cast(enumeration)]);
    assert_eq!(
        walked(&[("bytes", Dtype::Binary)], held)
            .refusal()
            .map(|refusal| refusal.refusal().source()),
        rule
    );
    assert_eq!(
        refused(nulls_of("List(String)", vec![cast("List(Null)")])),
        Some(RefusalSource::Rule(Rule::CastGivesTheNamedDtype))
    );
}

/// A part of a value whose dtype is not known is not refused: a run asks the rule of it.
#[test]
fn a_cast_of_an_inner_dtype_that_is_not_known_is_not_refused() {
    let list = |dtype: Dtype| Dtype::List(Box::new(dtype));
    assert_eq!(
        forbids_cast(&list(Dtype::Null), &list(unknown_dtype())),
        None
    );
    assert_eq!(
        forbids_cast(&list(Dtype::Null), &list(Dtype::Int64)),
        Some(Rule::CastGivesTheNamedDtype)
    );
}

/// A `cast` of a table casts each column it names.
#[test]
fn a_cast_of_a_table_that_gives_other_values_than_it_names_is_refused() {
    let columns = [("texts", Dtype::List(Box::new(Dtype::String)))];
    let document = Document::read(
        &document(vec![step(
            "s",
            "LazyFrame.cast",
            json!({ "dtypes": { "pairs": [[
                { "columns": ["texts"] },
                { "dtype": "List(Null)" },
            ]] } }),
        )]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    let schema = Schema::try_from_columns(
        columns
            .iter()
            .map(|(name, dtype)| Field::new(*name, dtype.clone()))
            .collect(),
    )
    .expect("distinct column names");
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let inputs = Inputs::new();
    let facts = inputs.facts(context.engine, context.request);
    let walk = document.steps()[0]
        .walk(0, &schema, &facts, context.questions())
        .expect("a walk");
    assert_eq!(
        walk.refusal().map(|refusal| refusal.refusal().source()),
        Some(RefusalSource::Rule(Rule::CastGivesTheNamedDtype))
    );
}
