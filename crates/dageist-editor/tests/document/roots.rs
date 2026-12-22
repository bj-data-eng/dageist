//! What the walk says of the six functions that name the column they give or select columns by
//! index: `polars.row_index`, `ones`, `zeros`, `first`, `last` and `nth`. The dtype, the name and
//! the number of values each gives, and the refusals that are its own, are what Python Polars 2.2.0
//! gives; the engine-fuzz grid `named_and_indexed` holds the same functions to Polars cell by cell.

use crate::support::{
    FixtureEngine, RequestContext, call, column_argument, document, expression_from,
    integer_literal, many, schema, step,
};
use dageist_catalog::allowed::{Count, Representative, ResultLength};
use dageist_editor::allowed::{After, Ending};
use dageist_editor::document::{Document, Walk, WalkedExpression};
use dageist_engine_contract::polars::{RangeBound, RangeCount, RangeError, RangeRequest};
use dageist_engine_contract::{
    Dtype, Field, Inputs, RefusalSource, Rule, Schema, Segment, TimeUnit, TimeZonePolicy,
};
use serde_json::{Value, json};

/// `pl.DataFrame({"a": [..], "b": [..], "c": [..], "m": [..]})`, whose columns the indices count.
fn source() -> Schema {
    schema([
        ("a", Dtype::Int64),
        ("b", Dtype::String),
        (
            "c",
            Dtype::Datetime(TimeUnit::Milliseconds, Some("UTC".to_owned())),
        ),
        ("l", Dtype::List(Box::new(Dtype::Date))),
        ("s", Dtype::Struct(vec![Field::new("x", Dtype::Int64)])),
    ])
}

/// An engine that counts a repeat as the engine does: the numeric literal, or no count where it is
/// negative.
fn counting() -> FixtureEngine {
    FixtureEngine::with_range(|request| match request {
        RangeRequest::Repeat {
            count: RangeBound::Constant(count),
        } if *count < 0 => Err(RangeError::NegativeRepeats(*count)),
        RangeRequest::Repeat {
            count: RangeBound::Constant(count),
        } => Ok(RangeCount::Exact(count.unsigned_abs())),
        _ => Ok(RangeCount::Unknown),
    })
}

fn select_of(items: Vec<Value>, source: &Schema) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let engine = counting();
    let context = engine.context(&request);
    Document::read(
        &document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(items) }),
        )]),
        TimeZonePolicy::Validate,
    )
    .expect("a document")
    .steps()[0]
        .walk(
            0,
            source,
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the fixture supplies schema and questions")
}

fn selecting(root: Value) -> Walk {
    select_of(vec![expression_from(root, vec![])], &source())
}

fn selecting_then(root: Value, methods: Vec<Value>) -> Walk {
    select_of(vec![expression_from(root, methods)], &source())
}

fn item(walk: &Walk, at: usize) -> &WalkedExpression {
    let path = [Segment::Parameter("exprs".to_owned()), Segment::Item(at)];
    walk.expressions()
        .iter()
        .find(|expression| expression.location().path() == path)
        .unwrap_or_else(|| panic!("no item {at}"))
}

fn dtype_given(walk: &Walk) -> Option<Dtype> {
    item(walk, 0)
        .calls()
        .first()?
        .verdict()?
        .allowance()?
        .result()?
        .dtype()
        .cloned()
}

fn after_of(walk: &Walk) -> After {
    item(walk, 0)
        .insertion_points()
        .last()
        .copied()
        .flatten()
        .expect("an insertion point after the last call")
        .after()
}

fn names_of(walk: &Walk) -> Vec<Option<Vec<String>>> {
    item(walk, 0).names().to_vec()
}

fn named(words: &[&str]) -> Option<Vec<String>> {
    Some(words.iter().map(|word| (*word).to_owned()).collect())
}

fn rule_of(walk: &Walk) -> Option<&'static str> {
    walk.refusal()
        .map(|walked| match walked.refusal().source() {
            RefusalSource::Rule(rule) => rule.name(),
            RefusalSource::Polars(_) => "polars",
            _ => "another source",
        })
}

fn row_index(name: Option<&str>) -> Value {
    call(
        "polars.row_index",
        match name {
            Some(name) => json!({ "name": { "string": name } }),
            None => json!({}),
        },
    )
}

fn made(entry: &str, count: Value, word: Option<&str>) -> Value {
    let mut arguments = json!({ "n": count });
    if let Some(word) = word {
        arguments["dtype"] = json!({ "dtype": word });
    }
    call(entry, arguments)
}

fn nth(indices: &[i64], strict: Option<bool>) -> Value {
    let mut arguments = json!({
        "indices": many(indices.iter().map(|index| json!({ "integer": index })).collect())
    });
    if let Some(strict) = strict {
        arguments["strict"] = json!({ "boolean": strict });
    }
    call("polars.nth", arguments)
}

fn of_names(entry: &str, names: &[&str]) -> Value {
    call(
        entry,
        json!({ "columns": many(names.iter().map(|name| json!({ "columns": [name] })).collect()) }),
    )
}

// ---- row_index ---------------------------------------------------------------------------------

#[test]
fn the_index_of_the_rows_is_as_many_values_as_the_table_has_of_the_index_dtype_named_index() {
    // Python Polars 2.2.0: `pl.row_index()` is `int_range(pl.len(), dtype=UInt32).alias("index")`.
    let walk = selecting(row_index(None));
    assert_eq!(rule_of(&walk), None);
    assert_eq!(dtype_given(&walk), Some(Dtype::UInt32));
    assert_eq!(
        after_of(&walk),
        After::Value {
            dtype: Representative::UInt32,
            result_length: ResultLength::FrameLength
        }
    );
    assert_eq!(names_of(&walk), [named(&["index"])]);
    assert_eq!(item(&walk, 0).ending(), Some(&Ending::Allowed));
}

#[test]
fn the_index_of_the_rows_is_named_as_it_is_told_and_a_method_of_the_name_changes_it() {
    let walk = selecting(row_index(Some("i")));
    assert_eq!(names_of(&walk), [named(&["i"])]);
    let walk = selecting(row_index(Some("")));
    assert_eq!(names_of(&walk), [named(&[""])]);
    let walk = selecting_then(
        row_index(None),
        vec![call(
            "Expr.name.prefix",
            json!({ "prefix": { "string": "p_" } }),
        )],
    );
    assert_eq!(names_of(&walk), [named(&["index"]), named(&["p_index"])]);
    let walk = selecting_then(
        row_index(Some("i")),
        vec![call("Expr.alias", json!({ "name": { "string": "z" } }))],
    );
    assert_eq!(names_of(&walk), [named(&["i"]), named(&["z"])]);
}

#[test]
fn name_keep_after_an_index_is_refused_for_it_reads_no_column() {
    // Python Polars 2.2.0: "`name.keep_name` expected at least one column name".
    let walk = selecting_then(row_index(None), vec![call("Expr.name.keep", json!({}))]);
    assert_eq!(rule_of(&walk), Some("name-keep-needs-a-column"));
}

#[test]
fn an_index_a_column_of_ones_and_one_of_zeros_are_no_key_of_a_join() {
    // Python Polars 2.2.0: "'alias' is not allowed in a join key, use 'with_columns' first", for
    // each of the three is made with an alias; a function that selects columns by index is not.
    let left = schema([("a", Dtype::Int64), ("k", Dtype::Int64)]);
    let right = schema([("ra", Dtype::Int64), ("rk", Dtype::Int64)]);
    for (root, rule) in [
        (row_index(None), Some("alias-is-no-join-key")),
        (row_index(Some("k")), Some("alias-is-no-join-key")),
        (
            made("polars.ones", integer_literal(2), None),
            Some("alias-is-no-join-key"),
        ),
        (
            made("polars.zeros", integer_literal(2), Some("Int8")),
            Some("alias-is-no-join-key"),
        ),
        (nth(&[0], None), None),
        (of_names("polars.first", &[]), None),
        (of_names("polars.last", &[]), None),
    ] {
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let engine = counting();
        let context = engine.context(&request);
        let mut inputs = Inputs::new();
        inputs
            .add_frame("other", "Other", &engine.frame(right.clone()))
            .expect("a first input");
        let walk = Document::read(
            &document(vec![step(
                "s",
                "LazyFrame.join",
                json!({
                    "other": { "table": "other" },
                    "left_on": many(vec![expression_from(root.clone(), vec![])]),
                    "right_on": many(vec![column_argument("rk")]),
                }),
            )]),
            TimeZonePolicy::Validate,
        )
        .expect("a document")
        .steps()[0]
            .walk(
                0,
                &left,
                &inputs.facts(context.engine, context.request),
                context.questions(),
            )
            .expect("the fixture supplies schema and questions");
        assert_eq!(rule_of(&walk), rule, "{root}");
    }
}

// ---- ones and zeros ----------------------------------------------------------------------------

#[test]
fn ones_and_zeros_are_floats_of_a_count_named_for_what_they_are() {
    // Python Polars 2.2.0: `pl.ones(3)` is three `1.0` of `Float64` named `ones`.
    for (entry, name) in [("polars.ones", "ones"), ("polars.zeros", "zeros")] {
        let walk = selecting(made(entry, integer_literal(3), None));
        assert_eq!(rule_of(&walk), None, "{entry}");
        assert_eq!(dtype_given(&walk), Some(Dtype::Float64), "{entry}");
        assert_eq!(item(&walk, 0).count(), Some(Count::Exactly(3)), "{entry}");
        assert_eq!(
            after_of(&walk),
            After::Value {
                dtype: Representative::Float64,
                result_length: ResultLength::Counted
            },
            "{entry}"
        );
        assert_eq!(names_of(&walk), [named(&[name])], "{entry}");
    }
}

#[test]
fn ones_and_zeros_are_of_the_dtype_they_are_given_in_full() {
    for (word, dtype) in [
        ("Int8", Dtype::Int8),
        ("UInt64", Dtype::UInt64),
        ("String", Dtype::String),
        ("Boolean", Dtype::Boolean),
        ("List(Int64)", Dtype::List(Box::new(Dtype::Int64))),
        ("List(Date)", Dtype::List(Box::new(Dtype::Date))),
        (
            "List(List(String))",
            Dtype::List(Box::new(Dtype::List(Box::new(Dtype::String)))),
        ),
    ] {
        let walk = selecting(made("polars.ones", integer_literal(2), Some(word)));
        assert_eq!(rule_of(&walk), None, "{word}");
        assert_eq!(dtype_given(&walk), Some(dtype), "{word}");
    }
}

#[test]
fn a_dtype_python_has_no_one_or_zero_of_is_refused_by_its_rule() {
    // Python Polars 2.2.0: "invalid dtype for `ones`; found Date", whatever the rows; a list of
    // such a dtype is taken by Python, which fills it with nulls.
    for word in [
        "Date",
        "Time",
        "Datetime(time_unit='us', time_zone=None)",
        "Datetime(time_unit='ns', time_zone='UTC')",
        "Duration(time_unit='ms')",
        "Null",
    ] {
        for entry in ["polars.ones", "polars.zeros"] {
            let walk = selecting(made(entry, integer_literal(2), Some(word)));
            assert_eq!(
                rule_of(&walk),
                Some("one-or-zero-fits-the-dtype"),
                "{entry} {word}"
            );
        }
    }
    for word in ["List(Date)", "List(Null)"] {
        for entry in ["polars.ones", "polars.zeros"] {
            let walk = selecting(made(entry, integer_literal(2), Some(word)));
            assert_eq!(rule_of(&walk), None, "{entry} {word}");
        }
    }
}

#[test]
fn the_count_of_ones_and_zeros_is_read_as_the_count_of_a_repeat() {
    // A negative count, a column and more than one value are refused as `repeat`'s are.
    let below = selecting(made("polars.ones", integer_literal(-1), None));
    assert_eq!(rule_of(&below), Some("range-is-valid"));
    let rows = selecting(made("polars.zeros", column_argument("a"), None));
    assert_eq!(rule_of(&rows), Some("parameter-takes-one-value"));
    let none = selecting(made("polars.ones", integer_literal(0), None));
    assert_eq!(item(&none, 0).count(), Some(Count::Exactly(0)));
}

// ---- first, last and nth -----------------------------------------------------------------------

#[test]
fn first_and_last_are_the_first_and_the_last_column_of_the_table() {
    // Python Polars 2.2.0: `pl.first()` is the column `a`, `pl.last()` is the column `s`.
    let first = selecting(of_names("polars.first", &[]));
    assert_eq!(rule_of(&first), None);
    assert_eq!(dtype_given(&first), Some(Dtype::Int64));
    assert_eq!(names_of(&first), [named(&["a"])]);
    let last = selecting(of_names("polars.last", &[]));
    assert_eq!(
        dtype_given(&last),
        Some(Dtype::Struct(vec![Field::new("x", Dtype::Int64)]))
    );
    assert_eq!(names_of(&last), [named(&["s"])]);
}

#[test]
fn nth_gives_the_dtype_of_the_column_at_each_index_counted_from_either_end() {
    for (index, name, dtype) in [
        (0, "a", Dtype::Int64),
        (1, "b", Dtype::String),
        (
            2,
            "c",
            Dtype::Datetime(TimeUnit::Milliseconds, Some("UTC".to_owned())),
        ),
        (3, "l", Dtype::List(Box::new(Dtype::Date))),
        (-1, "s", Dtype::Struct(vec![Field::new("x", Dtype::Int64)])),
        (-5, "a", Dtype::Int64),
        (
            -3,
            "c",
            Dtype::Datetime(TimeUnit::Milliseconds, Some("UTC".to_owned())),
        ),
    ] {
        let walk = selecting(nth(&[index], None));
        assert_eq!(rule_of(&walk), None, "{index}");
        assert_eq!(dtype_given(&walk), Some(dtype), "{index}");
        assert_eq!(names_of(&walk), [named(&[name])], "{index}");
    }
}

#[test]
fn several_columns_are_named_in_the_order_the_indices_are_written_and_have_no_dtype() {
    // Python Polars 2.2.0: `pl.nth(-1, 0)` is `s` then `a`.
    let walk = selecting(nth(&[-1, 0], None));
    assert_eq!(rule_of(&walk), None);
    assert_eq!(names_of(&walk), [named(&["s", "a"])]);
    assert_eq!(dtype_given(&walk), None);
    // No column, and an index the table lacks that is left out where `strict` is false.
    // No column makes no expression: it has no names, and no dtype.
    let none = selecting(nth(&[], None));
    assert_eq!(names_of(&none), [named(&[])]);
    assert_eq!(dtype_given(&none), None);
    let loose = selecting(nth(&[9, 1], Some(false)));
    assert_eq!(names_of(&loose), [named(&["b"])]);
    assert_eq!(dtype_given(&loose), Some(Dtype::String));
}

#[test]
fn an_index_the_table_lacks_is_refused_where_strict_and_a_table_of_no_column_has_no_first() {
    // Python Polars 2.2.0: "cannot get the 5-th column when schema has 5 columns".
    for indices in [
        vec![5],
        vec![-6],
        vec![0, 5],
        vec![i64::MAX],
        vec![i64::MIN],
    ] {
        let walk = selecting(nth(&indices, None));
        assert_eq!(
            rule_of(&walk),
            Some("column-place-is-in-the-table"),
            "{indices:?}"
        );
        let walk = selecting(nth(&indices, Some(true)));
        assert_eq!(
            rule_of(&walk),
            Some("column-place-is-in-the-table"),
            "{indices:?}"
        );
        let walk = selecting(nth(&indices, Some(false)));
        assert_eq!(rule_of(&walk), None, "{indices:?}");
    }
    let empty = Schema::default();
    for entry in ["polars.first", "polars.last"] {
        let walk = select_of(vec![expression_from(of_names(entry, &[]), vec![])], &empty);
        assert_eq!(
            rule_of(&walk),
            Some("column-place-is-in-the-table"),
            "{entry}"
        );
    }
    let walk = select_of(
        vec![expression_from(nth(&[0], Some(false)), vec![])],
        &empty,
    );
    assert_eq!(rule_of(&walk), None);
    assert_eq!(
        Rule::ColumnPlaceIsInTheTable.name(),
        "column-place-is-in-the-table"
    );
}

#[test]
fn given_names_first_and_last_are_a_scalar_of_each_column() {
    // Python Polars 2.2.0: `pl.first("a")` is `col("a").first()`: one `Int64` named `a`.
    let walk = selecting(of_names("polars.first", &["a"]));
    assert_eq!(rule_of(&walk), None);
    assert_eq!(dtype_given(&walk), Some(Dtype::Int64));
    assert_eq!(names_of(&walk), [named(&["a"])]);
    assert_eq!(
        after_of(&walk),
        After::Value {
            dtype: Representative::Int64,
            result_length: ResultLength::Scalar
        }
    );
    let several = selecting(of_names("polars.last", &["b", "a"]));
    assert_eq!(names_of(&several), [named(&["b", "a"])]);
    assert_eq!(dtype_given(&several), None);
}

#[test]
fn name_keep_after_an_index_keeps_the_name_of_the_column_it_picks() {
    let walk = selecting_then(nth(&[1], None), vec![call("Expr.name.keep", json!({}))]);
    assert_eq!(rule_of(&walk), None);
    assert_eq!(names_of(&walk), [named(&["b"]), named(&["b"])]);
    let walk = selecting_then(
        of_names("polars.first", &[]),
        vec![
            call("Expr.alias", json!({ "name": { "string": "z" } })),
            call("Expr.name.keep", json!({})),
        ],
    );
    assert_eq!(names_of(&walk)[2], named(&["a"]));
}

#[test]
fn a_call_given_what_gives_no_expression_gives_none_unless_it_joins_or_flattens_its_inputs() {
    // Python Polars 2.2.0: `when(nth()).then(a).otherwise(a)`, and the same with an index that
    // `strict` set to false leaves out, resolves to no column. Where the condition is given more
    // than one predicate, or a constraint beside one, Python joins them with `all_horizontal`,
    // which leaves out a predicate that picks no column, so the condition gives its value, also
    // where every predicate picks none.
    let gives = |walk: &Walk| {
        walk.expressions().iter().any(|walked| {
            walked.location().path() == [Segment::Parameter("exprs".to_owned()), Segment::Item(0)]
                && walked
                    .written_names()
                    .is_some_and(|names| !names.is_empty())
        })
    };
    let nothing = || expression_from(nth(&[], None), vec![]);
    let nothing_left = || expression_from(nth(&[9], Some(false)), vec![]);
    let boolean = || column_argument("b");
    let constraint = || json!({ "pairs": [[{ "columns": ["a"] }, integer_literal(1)]] });
    let condition = |predicates: Vec<Value>, constraints: Option<Value>| {
        let mut given = json!({ "predicates": many(predicates) });
        if let Some(constraints) = constraints {
            given["constraints"] = constraints;
        }
        expression_from(
            call("polars.when", given),
            vec![
                call("When.then", json!({ "statement": column_argument("a") })),
                call(
                    "Then.otherwise",
                    json!({ "statement": column_argument("a") }),
                ),
            ],
        )
    };
    let then_when = |predicates: Vec<Value>| {
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![boolean()]) }),
            ),
            vec![
                call("When.then", json!({ "statement": column_argument("a") })),
                call("Then.when", json!({ "predicates": many(predicates) })),
                call(
                    "ChainedWhen.then",
                    json!({ "statement": column_argument("a") }),
                ),
                call(
                    "ChainedThen.otherwise",
                    json!({ "statement": integer_literal(1) }),
                ),
            ],
        )
    };
    let filter = |predicates: Vec<Value>| {
        expression_from(
            call("polars.col", json!({ "name": { "columns": ["a"] } })),
            vec![call(
                "Expr.filter",
                json!({ "predicates": many(predicates) }),
            )],
        )
    };
    let as_an_operand = |held: Value| {
        expression_from(
            call("polars.col", json!({ "name": { "columns": ["a"] } })),
            vec![call("Expr.add", json!({ "other": held }))],
        )
    };
    for (label, expression, expected) in [
        (
            "one predicate that picks none",
            condition(vec![nothing()], None),
            false,
        ),
        (
            "an index `strict` leaves out",
            condition(vec![nothing_left()], None),
            false,
        ),
        (
            "two that pick none",
            condition(vec![nothing(), nothing_left()], None),
            true,
        ),
        (
            "one beside a column",
            condition(vec![nothing(), boolean()], None),
            true,
        ),
        (
            "one beside a constraint",
            condition(vec![nothing()], Some(constraint())),
            true,
        ),
        ("Then.when alone", then_when(vec![nothing()]), false),
        (
            "Then.when beside a column",
            then_when(vec![boolean(), nothing()]),
            true,
        ),
        ("Expr.filter alone", filter(vec![nothing()]), false),
        (
            "Expr.filter beside a column",
            filter(vec![boolean(), nothing()]),
            true,
        ),
        (
            "a condition that leaves one out, as the argument of an operator",
            as_an_operand(condition(vec![boolean(), nothing()], None)),
            true,
        ),
        (
            "a condition given one alone, as the argument of an operator",
            as_an_operand(condition(vec![nothing()], None)),
            false,
        ),
    ] {
        let walk = select_of(vec![expression], &source());
        assert_eq!(gives(&walk), expected, "{label}");
    }
}

/// The names the walk gives the first item of a select, as it writes them.
fn written(walk: &Walk) -> Option<Vec<String>> {
    item(walk, 0).written_names().map(<[String]>::to_vec)
}

/// `pl.DataFrame({"n": [..], "m": [..]})`, the integer columns the inputs below are made of.
fn integers() -> Schema {
    schema([("n", Dtype::Int64), ("m", Dtype::Int64)])
}

#[test]
fn what_flattens_its_inputs_is_named_by_the_first_input_that_gives_an_expression() {
    // Python Polars 2.2.0: each of these resolves to one column, named for the first input that
    // gives an expression, which is `m` in all but `coalesce(nth(), n)` and
    // `concat_str(nth(), n, m)`, where it is `n`, whether the input left out is a function of no
    // column or a call given one, nested or not.
    let nothing = || expression_from(nth(&[], None), vec![]);
    let given_none = |method: Value| {
        expression_from(
            call("polars.col", json!({ "name": { "columns": ["n"] } })),
            vec![method],
        )
    };
    let plus_none = || given_none(call("Expr.add", json!({ "other": nothing() })));
    let inputs = |entry: &str, items: Vec<Value>| {
        let mut items = items.into_iter();
        let first = items.next().expect("an input");
        let rest: Vec<Value> = items.collect();
        let arguments = if matches!(
            entry,
            "polars.coalesce" | "polars.concat_str" | "polars.concat_list" | "polars.concat_arr"
        ) {
            json!({ "exprs": first, "more_exprs": many(rest) })
        } else {
            let mut all = vec![first];
            all.extend(rest);
            json!({ "exprs": many(all) })
        };
        expression_from(call(entry, arguments), vec![])
    };
    for (label, expression, expected) in [
        (
            "sum_horizontal(n + nth(), m)",
            inputs(
                "polars.sum_horizontal",
                vec![plus_none(), column_argument("m")],
            ),
            "m",
        ),
        (
            "coalesce(n.fill_null(nth()), m)",
            inputs(
                "polars.coalesce",
                vec![
                    given_none(call("Expr.fill_null", json!({ "value": nothing() }))),
                    column_argument("m"),
                ],
            ),
            "m",
        ),
        (
            "sum_horizontal(n.alias('z') + nth(), m)",
            inputs(
                "polars.sum_horizontal",
                vec![
                    expression_from(
                        call("polars.col", json!({ "name": { "columns": ["n"] } })),
                        vec![
                            call("Expr.alias", json!({ "name": { "string": "z" } })),
                            call("Expr.add", json!({ "other": nothing() })),
                        ],
                    ),
                    column_argument("m"),
                ],
            ),
            "m",
        ),
        (
            "concat_str(n + nth(), m)",
            inputs("polars.concat_str", vec![plus_none(), column_argument("m")]),
            "m",
        ),
        (
            "concat_list(n.sort_by(nth()), m)",
            inputs(
                "polars.concat_list",
                vec![
                    given_none(call("Expr.sort_by", json!({ "by": many(vec![nothing()]) }))),
                    column_argument("m"),
                ],
            ),
            "m",
        ),
        (
            "coalesce(nth(), n), a single first input that picks none",
            inputs("polars.coalesce", vec![nothing(), column_argument("n")]),
            "n",
        ),
        (
            "concat_str(nth(), n, m)",
            inputs(
                "polars.concat_str",
                vec![nothing(), column_argument("n"), column_argument("m")],
            ),
            "n",
        ),
        (
            "concat_list(nth(), m)",
            inputs("polars.concat_list", vec![nothing(), column_argument("m")]),
            "m",
        ),
        (
            "concat_arr(nth(), m)",
            inputs("polars.concat_arr", vec![nothing(), column_argument("m")]),
            "m",
        ),
    ] {
        let walk = select_of(vec![expression], &integers());
        assert_eq!(written(&walk), named(&[expected]), "{label}");
    }
}

#[test]
fn a_struct_pairs_what_it_is_given_with_its_inputs_where_one_is_left_out() {
    // Python Polars 2.2.0: `struct(nth(), a=n)` resolves to `{'a': Struct({'a': Int64})}`;
    // `struct(nth(), a=n, b=m)` resolves to the name `a` and the fields `a` and `b`, so that
    // `.struct.field('b')` after it resolves to `{'b': Int64}`; `struct(a=nth(), b=n)` resolves to
    // `{'b': Struct({'b': Int64})}`; `struct(nth(), a=n, n=m)` is taken. The tables hold no line
    // for a struct given a named input (#211), so the walk refuses each by its structure; what it
    // says of the names and of the fields is what these hold.
    let nothing = || expression_from(nth(&[], None), vec![]);
    let named_inputs = |pairs: Vec<(&str, Value)>| {
        let pairs: Vec<Value> = pairs
            .into_iter()
            .map(|(name, input)| json!([{ "columns": [name] }, input]))
            .collect();
        json!({ "pairs": pairs })
    };
    let made = |listed: Vec<Value>, pairs: Vec<(&str, Value)>, after: Vec<Value>| {
        let mut arguments = json!({ "named_exprs": named_inputs(pairs) });
        if !listed.is_empty() {
            arguments["exprs"] = many(listed);
        }
        expression_from(call("polars.struct", arguments), after)
    };
    let read = |name: &str| call("Expr.struct.field", json!({ "name": { "field": name } }));
    for (label, expression, expected) in [
        (
            "struct(nth(), a=n)",
            made(vec![nothing()], vec![("a", column_argument("n"))], vec![]),
            "a",
        ),
        (
            "struct(nth(), a=n, b=m)",
            made(
                vec![nothing()],
                vec![("a", column_argument("n")), ("b", column_argument("m"))],
                vec![],
            ),
            "a",
        ),
        (
            "struct(a=nth(), b=n)",
            made(
                vec![],
                vec![("a", nothing()), ("b", column_argument("n"))],
                vec![],
            ),
            "b",
        ),
        (
            "struct(nth(), a=n, n=m)",
            made(
                vec![nothing()],
                vec![("a", column_argument("n")), ("n", column_argument("m"))],
                vec![],
            ),
            "a",
        ),
        (
            "struct(nth(), a=n, b=m).struct.field('b')",
            made(
                vec![nothing()],
                vec![("a", column_argument("n")), ("b", column_argument("m"))],
                vec![read("b")],
            ),
            "b",
        ),
    ] {
        let walk = select_of(vec![expression], &integers());
        assert_eq!(written(&walk), named(&[expected]), "{label}");
        assert_ne!(rule_of(&walk), Some("field-is-of-the-struct"), "{label}");
        assert_ne!(
            rule_of(&walk),
            Some("field-names-fit-the-struct"),
            "{label}"
        );
    }
}

#[test]
fn a_constraint_beside_a_predicate_that_is_left_out_is_read_as_a_constraint() {
    // Python Polars 2.2.0 (`n.filter(nth(), n=1)`, and the same with `lit(1, Int64)`): the
    // predicate that picks no column is left out, the constraint stays one, and Polars takes
    // it, filtering by `n == 1`. The walk holds no context for a constraint's value, so it
    // cannot tell the numeric literal with no explicit dtype, and refuses one with a dtype by
    // the structure of the tables (#179), where a constraint read as the predicate it stands
    // beside would be refused by the rule that a predicate gives a Boolean.
    let nothing = || expression_from(nth(&[], None), vec![]);
    let filtered = |value: Value| {
        expression_from(
            call("polars.col", json!({ "name": { "columns": ["n"] } })),
            vec![call(
                "Expr.filter",
                json!({
                    "predicates": many(vec![nothing()]),
                    "constraints": { "pairs": [[{ "columns": ["n"] }, value]] },
                }),
            )],
        )
    };
    let literal_with_dtype = expression_from(
        call(
            "polars.lit",
            json!({ "value": { "integer": 1 }, "dtype": { "dtype": "Int64" } }),
        ),
        vec![],
    );
    let literal_without_dtype = select_of(vec![filtered(integer_literal(1))], &integers());
    assert!(literal_without_dtype.refusal().is_none());
    assert!(
        literal_without_dtype
            .not_known()
            .is_some_and(|said| said.contains("the dtype of an argument of `Expr.filter`"))
    );
    let literal_with_dtype = select_of(vec![filtered(literal_with_dtype)], &integers());
    assert_eq!(rule_of(&literal_with_dtype), Some("another source"));
}

#[test]
fn a_condition_is_named_for_its_first_value_as_that_value_is_walked_whatever_follows_the_value() {
    // Python Polars 2.2.0: a condition is named as its first value is named standing as an item of
    // its own, so it takes the name of the first input of a function that flattens its inputs
    // that gives an expression, with a call after the function, an input left out given as a
    // call, or both.
    let schema = schema([
        ("n", Dtype::Int64),
        ("m", Dtype::Int64),
        ("f", Dtype::Boolean),
    ]);
    let nothing = || expression_from(nth(&[], None), vec![]);
    let given_none = |column: &str| {
        expression_from(
            call("polars.col", json!({ "name": { "columns": [column] } })),
            vec![call("Expr.fill_null", json!({ "value": nothing() }))],
        )
    };
    let plus_none = || {
        expression_from(
            call("polars.col", json!({ "name": { "columns": ["n"] } })),
            vec![call("Expr.add", json!({ "other": nothing() }))],
        )
    };
    let flattened = |entry: &str, first: Value, second: Value, after: Vec<Value>| {
        let arguments = if entry == "polars.coalesce" {
            json!({ "exprs": first, "more_exprs": many(vec![second]) })
        } else {
            json!({ "exprs": many(vec![first, second]) })
        };
        expression_from(call(entry, arguments), after)
    };
    let when = |first: Value| {
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![column_argument("f")]) }),
            ),
            vec![
                call("When.then", json!({ "statement": first })),
                call(
                    "Then.otherwise",
                    json!({ "statement": column_argument("m") }),
                ),
            ],
        )
    };
    let plus_one = || vec![call("Expr.add", json!({ "other": integer_literal(1) }))];
    let cast = || vec![call("Expr.cast", json!({ "dtype": { "dtype": "Int32" } }))];
    let fill_zero = || {
        vec![call(
            "Expr.fill_null",
            json!({ "value": integer_literal(0) }),
        )]
    };
    for (label, expression, expected) in [
        (
            "sum_horizontal(n.fill_null(nth()), m) + 1",
            when(flattened(
                "polars.sum_horizontal",
                given_none("n"),
                column_argument("m"),
                plus_one(),
            )),
            "m",
        ),
        (
            "sum_horizontal(n.fill_null(nth()), m).cast(Int32)",
            when(flattened(
                "polars.sum_horizontal",
                given_none("n"),
                column_argument("m"),
                cast(),
            )),
            "m",
        ),
        (
            "sum_horizontal(n + nth(), m) + 1",
            when(flattened(
                "polars.sum_horizontal",
                plus_none(),
                column_argument("m"),
                plus_one(),
            )),
            "m",
        ),
        (
            "coalesce(n.fill_null(nth()), m) + 1",
            when(flattened(
                "polars.coalesce",
                given_none("n"),
                column_argument("m"),
                plus_one(),
            )),
            "m",
        ),
        (
            "coalesce(m.fill_null(nth()), n).fill_null(0)",
            when(flattened(
                "polars.coalesce",
                given_none("m"),
                column_argument("n"),
                fill_zero(),
            )),
            "n",
        ),
        (
            "a condition that is the first value of a condition",
            when(when(column_argument("n"))),
            "n",
        ),
        (
            "a condition with no `otherwise` that is the first value of a condition, the first value of which is a flattening call",
            expression_from(
                call(
                    "polars.when",
                    json!({ "predicates": many(vec![column_argument("f")]) }),
                ),
                vec![
                    call(
                        "When.then",
                        json!({ "statement": expression_from(
                            call(
                                "polars.when",
                                json!({ "predicates": many(vec![column_argument("f")]) })
                            ),
                            vec![call("When.then", json!({ "statement": flattened(
                                "polars.coalesce",
                                given_none("n"),
                                column_argument("m"),
                                vec![],
                            ) }))],
                        ) }),
                    ),
                    call(
                        "Then.otherwise",
                        json!({ "statement": column_argument("m") }),
                    ),
                ],
            ),
            "m",
        ),
        (
            "a condition that is the first value of a condition, the first value of which is a flattening call",
            when(when(flattened(
                "polars.coalesce",
                given_none("n"),
                column_argument("m"),
                vec![],
            ))),
            "m",
        ),
    ] {
        let walk = select_of(vec![expression], &schema);
        assert_eq!(written(&walk), named(&[expected]), "{label}");
    }
}

#[test]
fn a_struct_made_of_a_condition_with_no_otherwise_has_the_name_of_the_condition_for_a_field() {
    // Python Polars 2.2.0: `struct(when(f).then(n), m)` resolves to `{'n': Struct({'n', 'm'})}`,
    // and `struct(when(f).then(n), n)` is refused for the field `n` that it has twice.
    let schema = schema([
        ("n", Dtype::Int64),
        ("m", Dtype::Int64),
        ("f", Dtype::Boolean),
    ]);
    let unfinished = || {
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![column_argument("f")]) }),
            ),
            vec![call(
                "When.then",
                json!({ "statement": column_argument("n") }),
            )],
        )
    };
    let made = |second: &str| {
        expression_from(
            call(
                "polars.struct",
                json!({ "exprs": many(vec![unfinished(), column_argument(second)]) }),
            ),
            vec![],
        )
    };
    let walk = select_of(vec![made("m")], &schema);
    assert_eq!(written(&walk), named(&["n"]));
    let fields: Vec<&str> = item(&walk, 0)
        .fields()
        .last()
        .and_then(Option::as_ref)
        .map(|fields| fields.names().collect())
        .unwrap_or_default();
    assert_eq!(fields, ["n", "m"]);
    assert_eq!(rule_of(&walk), None);
    let walk = select_of(vec![made("n")], &schema);
    assert_eq!(rule_of(&walk), Some("field-names-fit-the-struct"));
}
