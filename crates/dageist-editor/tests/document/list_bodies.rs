//! What the walk says of `list.eval` and its body: the dtype of each element, what the body gives,
//! how a column is read there and what the rules of a body refuse.
//!
//! The table holds `a` (`Int64`), `k` (`Int64`), `l` (a `List` of `Int64`), `ll` (a `List` of
//! lists of `Int64`) and `t` (a `List` of `Datetime(ms)`). Every expected value is worked out by
//! hand from what Python Polars 2.2.0 does with such a table and from the rules of the catalogue,
//! not read from a run.

use crate::support::{
    RequestContext, call, col_call, column_argument, document, engine_context, expression_from,
    fixture_engine, grouping, integer_literal, many, schema, step,
};
use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::{
    Dtype, Field, Inputs, ListOrigin, RefusalSource, Rule, Scalar, ScalarValue, Schema, Segment,
    TimeUnit, TimeZonePolicy,
};
use serde_json::{Value, json};

fn list(inner: Dtype) -> Dtype {
    Dtype::List(Box::new(inner))
}

fn source() -> Schema {
    schema([
        ("a", Dtype::Int64),
        ("k", Dtype::Int64),
        ("l", list(Dtype::Int64)),
        ("ll", list(list(Dtype::Int64))),
        ("t", list(Dtype::Datetime(TimeUnit::Milliseconds, None))),
    ])
}

/// The walk of the document of one step.
fn walk_of(held: Value) -> Walk {
    walk_over(&source(), held)
}

fn walk_over(table: &Schema, held: Value) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let document =
        Document::read(&document(vec![held]), TimeZonePolicy::Validate).expect("a document");
    document.steps()[0]
        .walk(
            0,
            table,
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("a walk")
}

/// The walk of a select of `item`.
fn selected(item: Value) -> Walk {
    walk_of(step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![item]) }),
    ))
}

/// The walk of an `agg` of `item` in a group by `k`.
fn aggregated(item: Value) -> Walk {
    walk_of(grouping(
        "g",
        json!({ "by": many(vec![column_argument("k")]) }),
        vec![call("LazyGroupBy.agg", json!({ "aggs": many(vec![item]) }))],
    ))
}

fn element() -> Value {
    call("polars.element", json!({}))
}

/// The root `col("a")`.
fn column_root() -> Value {
    col_call("a")
}

/// The body of the root `root` and the methods `then`.
fn body(root: Value, then: Vec<Value>) -> Value {
    expression_from(root, then)
}

fn evaluated(body: Value) -> Value {
    call("Expr.list.eval", json!({ "expr": body }))
}

/// `col(name)`, then `list.eval` of `held`, then the calls `then`.
fn on(name: &str, held: Value, then: Vec<Value>) -> Value {
    let mut calls = vec![evaluated(held)];
    calls.extend(then);
    expression_from(col_call(name), calls)
}

/// The dtype that the walk says the last call of the first item of a select gives.
fn given(walk: &Walk) -> Dtype {
    assert_eq!(walk.refusal(), None);
    assert_eq!(walk.not_known(), None);
    let path = [Segment::Parameter("exprs".to_owned()), Segment::Item(0)];
    walk.expressions()
        .iter()
        .find(|expression| expression.location().path() == path)
        .expect("the item")
        .calls()
        .last()
        .and_then(|call| call.verdict()?.allowance()?.result()?.dtype())
        .expect("a dtype")
        .clone()
}

fn refused_by(walk: &Walk) -> Option<RefusalSource> {
    walk.refusal().map(|refusal| refusal.refusal().source())
}

fn rule(rule: Rule) -> Option<RefusalSource> {
    Some(RefusalSource::Rule(rule))
}

#[test]
fn list_eval_gives_a_list_of_what_its_body_gives_of_the_elements() {
    let added = call("Expr.add", json!({ "other": integer_literal(1) }));
    let cases = [
        ("l", body(element(), vec![added]), list(Dtype::Int64)),
        (
            "l",
            body(element(), vec![call("Expr.sum", json!({}))]),
            list(Dtype::Int64),
        ),
        (
            "l",
            body(
                element(),
                vec![call("Expr.gt", json!({ "other": integer_literal(1) }))],
            ),
            list(Dtype::Boolean),
        ),
        // The elements of a list of lists are lists, whose sum is an `Int64` of each.
        (
            "ll",
            body(element(), vec![call("Expr.list.len", json!({}))]),
            list(Dtype::UInt32),
        ),
        ("ll", body(element(), vec![]), list(list(Dtype::Int64))),
        // The time unit of an element is that of the column.
        (
            "t",
            body(element(), vec![]),
            list(Dtype::Datetime(TimeUnit::Milliseconds, None)),
        ),
    ];
    for (column, held, expected) in cases {
        let walk = selected(on(column, held.clone(), Vec::new()));
        assert_eq!(given(&walk), expected, "{column}: {held}");
    }
}

#[test]
fn a_body_after_a_body_and_a_body_in_a_body_read_the_elements_of_their_own_lists() {
    // A body on each element of `ll`, a list of `Int64`, whose own elements are `Int64`.
    let added = body(
        element(),
        vec![call("Expr.add", json!({ "other": integer_literal(1) }))],
    );
    let walk = selected(on(
        "ll",
        body(element(), vec![evaluated(added)]),
        Vec::new(),
    ));
    assert_eq!(given(&walk), list(list(Dtype::Int64)));
    // The second body reads the elements that the first one gives.
    let lengths = body(element(), vec![call("Expr.list.len", json!({}))]);
    let walk = selected(on("ll", lengths, vec![evaluated(body(element(), vec![]))]));
    assert_eq!(given(&walk), list(Dtype::UInt32));
}

#[test]
fn element_after_a_body_in_a_body_is_of_its_own_list_again() {
    // The inner body reads the strings that the element is cast to, and the sum after it adds
    // the `Int64` element of `l`.
    let held = body(
        element(),
        vec![
            call("Expr.cast", json!({ "dtype": { "dtype": "String" } })),
            call("Expr.implode", json!({})),
            evaluated(body(element(), vec![])),
            call("Expr.list.len", json!({})),
            call("Expr.add", json!({ "other": body(element(), vec![]) })),
        ],
    );
    let walk = selected(on("l", held, Vec::new()));
    assert_eq!(given(&walk), list(Dtype::Int64));
}

#[test]
fn first_nth_zero_and_the_empty_column_are_the_element_and_exclude_reads_the_table() {
    for root in [
        call("polars.first", json!({})),
        call(
            "polars.nth",
            json!({ "indices": { "list": [{ "integer": 0 }] } }),
        ),
        call("polars.col", json!({ "name": { "columns": [""] } })),
    ] {
        let walk = selected(on("l", body(root.clone(), vec![]), Vec::new()));
        assert_eq!(given(&walk), list(Dtype::Int64), "{root}");
    }
    // `first().exclude("k")` is the first column of the table, `a`, and no element.
    let excluded = body(
        call("polars.first", json!({})),
        vec![call(
            "Expr.exclude",
            json!({ "columns": { "columns": ["k"] } }),
        )],
    );
    let walk = selected(on("ll", excluded, Vec::new()));
    assert_eq!(given(&walk), list(Dtype::Int64));
}

#[test]
fn a_column_in_a_body_needs_a_value_for_each_row_where_polars_needs_it() {
    let reads = || {
        body(
            element(),
            vec![call("Expr.add", json!({ "other": column_argument("a") }))],
        )
    };
    let head = |n| call("Expr.head", json!({ "n": integer_literal(n) }));
    let first = call("Expr.first", json!({}));
    let held = |receiver: Vec<Value>| {
        let mut calls = receiver;
        calls.push(evaluated(reads()));
        expression_from(col_call("l"), calls)
    };
    let literal = || {
        expression_from(
            call(
                "polars.lit",
                json!({ "value": { "list": [{ "integer": 1 }] } }),
            ),
            vec![evaluated(reads())],
        )
    };
    // No value is not broadcast to the rows either.
    for none in [
        head(0),
        call("Expr.tail", json!({ "n": integer_literal(0) })),
        call("Expr.limit", json!({ "n": integer_literal(0) })),
        call(
            "Expr.slice",
            json!({ "offset": integer_literal(0), "length": integer_literal(0) }),
        ),
    ] {
        assert_eq!(
            refused_by(&selected(held(vec![none.clone()]))),
            rule(Rule::ColumnInABodyMeetsTheRows),
            "{none}"
        );
    }
    // In a select, a scalar and one value are broadcast to the rows.
    assert_eq!(refused_by(&selected(held(vec![]))), None);
    assert_eq!(refused_by(&selected(held(vec![first.clone()]))), None);
    assert_eq!(refused_by(&selected(held(vec![head(1)]))), None);
    assert_eq!(refused_by(&selected(literal())), None);
    assert_eq!(
        refused_by(&selected(held(vec![head(2)]))),
        rule(Rule::ColumnInABodyMeetsTheRows)
    );
    // In `agg`, a literal is taken and an aggregation or a count is not.
    assert_eq!(refused_by(&aggregated(held(vec![]))), None);
    assert_eq!(refused_by(&aggregated(literal())), None);
    // A literal that a method reverses is no literal to Polars.
    let reversed = expression_from(
        call(
            "polars.lit",
            json!({ "value": { "list": [{ "integer": 1 }] } }),
        ),
        vec![call("Expr.reverse", json!({})), evaluated(reads())],
    );
    assert_eq!(
        refused_by(&aggregated(reversed)),
        rule(Rule::ColumnInABodyMeetsTheRows)
    );
    for receiver in [vec![first.clone()], vec![head(1)]] {
        assert_eq!(
            refused_by(&aggregated(held(receiver))),
            rule(Rule::ColumnInABodyMeetsTheRows)
        );
    }
    // A window that follows evaluates the receiver for each group.
    let over = call(
        "Expr.over",
        json!({ "partition_by": many(vec![column_argument("k")]) }),
    );
    let mut windowed = vec![first.clone(), evaluated(reads())];
    windowed.push(over);
    assert_eq!(
        refused_by(&selected(expression_from(col_call("l"), windowed))),
        rule(Rule::ColumnInABodyMeetsTheRows)
    );
    // A body in a body reads the value of the row whatever it follows.
    let inner = body(
        element(),
        vec![call("Expr.add", json!({ "other": column_argument("a") }))],
    );
    let nested = body(
        element(),
        vec![
            call("Expr.first", json!({})),
            call("Expr.implode", json!({})),
            evaluated(inner),
        ],
    );
    assert_eq!(refused_by(&aggregated(on("l", nested, Vec::new()))), None);
}

#[test]
fn element_stands_in_no_context_outside_a_body() {
    assert_eq!(
        refused_by(&aggregated(expression_from(element(), vec![]))),
        rule(Rule::ElementOnlyInABody)
    );
}

#[test]
fn a_body_gives_one_column() {
    let two = body(
        call("polars.col", json!({ "name": { "columns": ["a", "k"] } })),
        vec![],
    );
    assert_eq!(
        refused_by(&selected(on("l", two, Vec::new()))),
        rule(Rule::BodyGivesOneColumn)
    );
}

#[test]
fn rolling_stands_in_no_body_of_a_list() {
    // By a column of the table, and by the element itself, which Polars takes.
    for index in ["a", ""] {
        let rolled = body(
            element(),
            vec![
                call("Expr.sum", json!({})),
                call(
                    "Expr.rolling",
                    json!({ "index_column": { "columns": [index] }, "period": { "duration": "2i" } }),
                ),
            ],
        );
        assert_eq!(
            refused_by(&selected(on("l", rolled, Vec::new()))),
            rule(Rule::RollingStandsInNoElementBody),
            "{index:?}"
        );
    }
}

#[test]
fn arg_sort_by_in_a_body_takes_an_aliased_key_or_a_column() {
    let sorted = |key: Value| body(call("polars.arg_sort_by", json!({ "exprs": key })), vec![]);
    let refused = |key: Value| {
        refused_by(&selected(on("l", sorted(key), Vec::new())))
            == rule(Rule::ArgSortByNamesItsFirstKey)
    };
    let root = |entry: &str, arguments: Value| body(call(entry, arguments), vec![]);
    let column = |name: &str| root("polars.col", json!({ "name": { "columns": [name] } }));
    let alias = || call("Expr.alias", json!({ "name": { "string": "x" } }));
    let aliased = |mut held: Value| {
        held["expression"]["methods"]
            .as_array_mut()
            .expect("the methods")
            .push(alias());
        held
    };
    let elements = |calls: Vec<Value>| body(element(), calls);
    let last = || root("polars.last", json!({}));
    let strip = || {
        call(
            "Expr.name.strip_prefix",
            json!({ "prefix": { "string": "a" } }),
        )
    };
    let keys = [
        elements(vec![]),
        elements(vec![call("Expr.abs", json!({}))]),
        last(),
        root(
            "polars.coalesce",
            json!({
                "exprs": elements(vec![strip()]),
                "more_exprs": many(vec![column("a")]),
            }),
        ),
    ];
    for key in keys {
        assert!(refused(key.clone()), "{key}");
        assert!(!refused(aliased(key.clone())), "{key}");
    }
    // A column by its name is named; a call after it, and an expression that Polars names from
    // its parts, take an alias.
    assert!(!refused(column("a")));
    assert!(!refused(column("")));
    for key in [
        body(column_root(), vec![call("Expr.abs", json!({}))]),
        root("polars.len", json!({})),
        integer_literal(1),
        elements(vec![call(
            "Expr.add",
            json!({ "other": integer_literal(1) }),
        )]),
    ] {
        assert!(refused(key.clone()), "{key}");
    }
}

#[test]
fn name_keep_takes_no_name_from_the_element_and_one_from_a_column_of_a_body() {
    let keep = || call("Expr.name.keep", json!({}));
    let element_alone = body(element(), vec![keep()]);
    assert_eq!(
        refused_by(&selected(on("l", element_alone, Vec::new()))),
        rule(Rule::NameKeepNeedsAColumn)
    );
    // After a literal receiver, `name.keep` names the result after the column of the body.
    let reads = body(
        element(),
        vec![call("Expr.add", json!({ "other": column_argument("a") }))],
    );
    let item = expression_from(
        call(
            "polars.lit",
            json!({ "value": { "list": [{ "integer": 1 }] } }),
        ),
        vec![evaluated(reads), keep()],
    );
    let walk = selected(item);
    assert_eq!(walk.refusal(), None);
    let path = [Segment::Parameter("exprs".to_owned()), Segment::Item(0)];
    let names = walk
        .expressions()
        .iter()
        .find(|expression| expression.location().path() == path)
        .and_then(|expression| expression.written_names())
        .expect("the names");
    assert_eq!(names, ["a".to_owned()]);
}

#[test]
fn the_angle_of_a_struct_element_is_refused_in_a_body_as_outside_one() {
    // Polars overflows its stack on it, so no grid asks Polars.
    let angle = body(
        call(
            "polars.arctan2",
            json!({ "y": body(element(), vec![]), "x": column_argument("a") }),
        ),
        vec![],
    );
    let table = schema([
        ("a", Dtype::Int64),
        (
            "s",
            list(Dtype::Struct(vec![Field::new("x", Dtype::Int64)])),
        ),
    ]);
    let walk = walk_over(
        &table,
        step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![on("s", angle, Vec::new())]) }),
        ),
    );
    assert_eq!(refused_by(&walk), rule(Rule::AngleIsNotOfAStruct));
}

#[test]
fn a_column_in_a_body_in_the_aggregate_of_a_pivot_is_refused() {
    // Polars refuses a column in the aggregate of a pivot, in a `list.eval` there as anywhere.
    let table = schema([("k", Dtype::Int64), ("l", list(Dtype::Int64))]);
    let reads = body(
        element(),
        vec![call("Expr.add", json!({ "other": column_argument("k") }))],
    );
    // A constraint of a condition reads its column, `k` here.
    let held = || expression_from(element(), Vec::new());
    let constrained = body(
        call(
            "polars.when",
            json!({ "constraints": { "pairs": [[{ "columns": ["k"] }, integer_literal(1)]] } }),
        ),
        vec![
            call("When.then", json!({ "statement": held() })),
            call("Then.otherwise", json!({ "statement": held() })),
        ],
    );
    for body in [reads, constrained] {
        let walk = walk_over(
            &table,
            step(
                "s",
                "LazyFrame.pivot",
                json!({
                    "on": { "columns": ["k"] },
                    "on_columns": { "table": "on_k" },
                    "index": { "columns": ["k"] },
                    "values": { "columns": ["l"] },
                    "aggregate_function": expression_from(
                        element(),
                        vec![evaluated(body.clone()), call("Expr.first", json!({}))],
                    ),
                }),
            ),
        );
        assert_eq!(
            refused_by(&walk),
            rule(Rule::PivotAggregateReadsNoColumn),
            "{body}"
        );
    }
}

#[test]
fn a_body_after_a_connected_list_reads_the_elements_of_what_the_calls_give() {
    let listed = list(Dtype::Int64);
    let read = |calls: Vec<Value>, held: Value| {
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let context = engine_context(&request);
        let mut inputs = Inputs::new();
        inputs
            .add_list(
                "series",
                ListOrigin::Parameter,
                fixture_engine().column(listed.clone()),
            )
            .expect("a connected list");
        let mut methods = calls;
        methods.push(evaluated(held));
        let item = json!({ "expression": { "root": { "input": "series" }, "methods": methods } });
        let document = Document::read(
            &document(vec![step(
                "s",
                "LazyFrame.select",
                json!({ "exprs": many(vec![item]) }),
            )]),
            TimeZonePolicy::Validate,
        )
        .expect("a document");
        document.steps()[0]
            .walk(
                0,
                &source(),
                &inputs.facts(context.engine, context.request),
                context.questions(),
            )
            .expect("a walk")
    };
    let cast = || call("Expr.cast", json!({ "dtype": { "dtype": "List(String)" } }));
    let lengths = || body(element(), vec![call("Expr.str.len_chars", json!({}))]);
    let added = || {
        body(
            element(),
            vec![call("Expr.add", json!({ "other": integer_literal(1) }))],
        )
    };
    // The dtype that a cast names is that of what `list.eval` gives of the elements.
    let floats = call(
        "Expr.cast",
        json!({ "dtype": { "dtype": "List(Float64)" } }),
    );
    assert_eq!(
        given(&read(vec![floats], body(element(), vec![]))),
        list(Dtype::Float64)
    );
    // The elements of the list cast to strings are strings.
    assert_eq!(given(&read(vec![cast()], lengths())), list(Dtype::UInt32));
    let added_to_one = body(
        element(),
        vec![call(
            "Expr.add",
            json!({ "other": expression_from(
                call("polars.lit", json!({ "value": { "integer": 1 }, "dtype": { "dtype": "Int64" } })),
                vec![],
            ) }),
        )],
    );
    assert!(read(vec![cast()], added_to_one).refusal().is_some());
    // The elements of the imploded list are lists.
    let implode = || call("Expr.implode", json!({}));
    let of_lists = body(element(), vec![call("Expr.list.len", json!({}))]);
    assert_eq!(given(&read(vec![implode()], of_lists)), list(Dtype::UInt32));
    let walk = read(vec![implode()], added());
    assert_eq!(walk.refusal(), None);
    assert!(walk.not_known().is_some());
}

#[test]
fn a_body_reads_a_column_in_a_group_after_a_literal_alone() {
    let listed = || {
        call(
            "polars.lit",
            json!({ "value": { "list": [{ "integer": 1 }, { "integer": 2 }] } }),
        )
    };
    let one = || {
        call(
            "polars.lit",
            json!({ "value": { "integer": 1 }, "dtype": { "dtype": "Int64" } }),
        )
    };
    let reads = || {
        body(
            element(),
            vec![call("Expr.add", json!({ "other": column_argument("a") }))],
        )
    };
    let after = |root: Value, mut calls: Vec<Value>| {
        calls.push(evaluated(reads()));
        aggregated(expression_from(root, calls))
    };
    let implode = || call("Expr.implode", json!({}));
    let suffix = || call("Expr.name.suffix", json!({ "suffix": { "string": "x" } }));
    let alias = || call("Expr.alias", json!({ "name": { "string": "x" } }));
    let cast = || {
        call(
            "Expr.cast",
            json!({ "dtype": { "dtype": "List(Float64)" } }),
        )
    };
    for calls in [vec![], vec![cast()], vec![alias(), suffix()]] {
        assert_eq!(
            refused_by(&after(listed(), calls.clone())),
            None,
            "{calls:?}"
        );
    }
    let literal = || expression_from(one(), Vec::new());
    let when = || {
        call(
            "polars.when",
            json!({ "predicates": many(vec![expression_from(
                call("polars.lit", json!({ "value": { "boolean": true } })),
                vec![],
            )]) }),
        )
    };
    let branches = || {
        vec![
            call("When.then", json!({ "statement": literal() })),
            call("Then.otherwise", json!({ "statement": literal() })),
        ]
    };
    let mut condition = branches();
    condition.push(implode());
    let added = call("Expr.add", json!({ "other": literal() }));
    let others = [
        // A literal gathered into a list is one to Polars only where Polars folds what it follows.
        (one(), vec![added.clone(), implode()]),
        (one(), vec![call("Expr.set_sorted", json!({})), implode()]),
        (listed(), vec![added.clone(), implode()]),
        (
            call("polars.coalesce", json!({ "exprs": literal() })),
            vec![implode()],
        ),
        (when(), condition),
        (listed(), vec![evaluated(reads()), implode()]),
        // Other calls of a literal, which the walk takes none of.
        (listed(), vec![added]),
        (listed(), vec![call("Expr.list.reverse", json!({}))]),
        (listed(), vec![call("Expr.reverse", json!({}))]),
        (listed(), vec![call("Expr.drop_nulls", json!({}))]),
        // A column that a call is given does not make the literal a column.
        (
            listed(),
            vec![call("Expr.add", json!({ "other": column_argument("a") }))],
        ),
        (
            listed(),
            vec![call("Expr.sort_by", json!({ "by": many(vec![literal()]) }))],
        ),
        (
            listed(),
            vec![call(
                "Expr.over",
                json!({ "partition_by": many(vec![column_argument("k")]) }),
            )],
        ),
    ];
    for (root, calls) in others {
        assert_eq!(
            refused_by(&after(root.clone(), calls.clone())),
            rule(Rule::ColumnInABodyMeetsTheRows),
            "{root} {calls:?}"
        );
    }
}

#[test]
fn a_column_in_a_body_gives_the_one_value_of_the_row() {
    // The first two elements are as many as the data decide, and the value of `a` in the row is
    // broadcast to them.
    let held = body(
        element(),
        vec![
            call("Expr.head", json!({ "n": integer_literal(2) })),
            call("Expr.add", json!({ "other": column_argument("a") })),
        ],
    );
    assert_eq!(refused_by(&selected(on("l", held, Vec::new()))), None);
}

#[test]
fn what_a_body_reads_of_a_column_makes_no_literal_of_the_list_before_it() {
    let read = expression_from(
        call(
            "polars.lit",
            json!({ "value": { "list": [{ "integer": 1 }] } }),
        ),
        vec![
            evaluated(column_argument("a")),
            call("Expr.list.first", json!({})),
        ],
    );
    let item = expression_from(
        call("polars.concat_list", json!({ "exprs": read })),
        vec![call(
            "Expr.replace",
            json!({ "old": column_argument("a"), "new": integer_literal(2) }),
        )],
    );
    assert_ne!(
        refused_by(&aggregated(item)),
        rule(Rule::LiteralBesideValuesInAGroup)
    );
}

#[test]
fn several_columns_in_an_argument_of_a_body_are_not_told() {
    // Polars refuses the two columns that each of these bodies gives.
    let table = schema([
        ("a", Dtype::Int64),
        ("k", Dtype::Int64),
        ("l", list(Dtype::Int64)),
    ]);
    let two = || {
        body(
            call(
                "polars.col",
                json!({
                    "name": { "columns": ["a"] },
                    "more_names": many(vec![json!({ "columns": ["k"] })]),
                }),
            ),
            vec![],
        )
    };
    let all = || body(call("polars.all", json!({})), vec![]);
    let above = body(element(), vec![call("Expr.is_not_null", json!({}))]);
    let held = [
        body(element(), vec![call("Expr.add", json!({ "other": two() }))]),
        body(element(), vec![call("Expr.add", json!({ "other": all() }))]),
        body(
            call("polars.when", json!({ "predicates": many(vec![above]) })),
            vec![
                call("When.then", json!({ "statement": two() })),
                call("Then.otherwise", json!({ "statement": integer_literal(0) })),
            ],
        ),
        body(
            element(),
            vec![call(
                "Expr.filter",
                json!({ "predicates": many(vec![two()]) }),
            )],
        ),
    ];
    for body in held {
        let walk = walk_over(
            &table,
            step(
                "s",
                "LazyFrame.select",
                json!({ "exprs": many(vec![on("l", body.clone(), Vec::new())]) }),
            ),
        );
        assert!(walk.not_known().is_some(), "{body}");
    }
}

#[test]
fn a_body_after_a_cast_of_a_list_and_another_call_cannot_tell_the_element() {
    // Polars gives `Float64` elements after each of these, where the class of the walk is that of
    // the list before the cast.
    let cast = || {
        call(
            "Expr.cast",
            json!({ "dtype": { "dtype": "List(Float64)" } }),
        )
    };
    let table = schema([("s", list(Dtype::String)), ("k", Dtype::Int64)]);
    for after in [
        call("Expr.list.reverse", json!({})),
        call("Expr.sort", json!({})),
        call("Expr.reverse", json!({})),
        call("Expr.shift", json!({})),
        call(
            "Expr.over",
            json!({ "partition_by": many(vec![column_argument("k")]) }),
        ),
    ] {
        for held in [
            body(element(), vec![]),
            body(element(), vec![call("Expr.str.len_chars", json!({}))]),
        ] {
            let item = expression_from(col_call("s"), vec![cast(), after.clone(), evaluated(held)]);
            let walk = walk_over(
                &table,
                step(
                    "s",
                    "LazyFrame.select",
                    json!({ "exprs": many(vec![item]) }),
                ),
            );
            assert_eq!(walk.refusal(), None, "{after}");
            assert!(walk.not_known().is_some(), "{after}");
            let claimed = walk
                .expressions()
                .iter()
                .find(|expression| {
                    expression.location().path()
                        == [Segment::Parameter("exprs".to_owned()), Segment::Item(0)]
                })
                .and_then(|expression| {
                    expression
                        .calls()
                        .last()?
                        .verdict()?
                        .allowance()?
                        .result()?
                        .dtype()
                        .cloned()
                });
            assert_ne!(claimed, Some(list(Dtype::String)), "{after}");
        }
    }
}

#[test]
fn a_slice_from_the_end_of_the_values_that_are_left_gives_none() {
    let reads = body(
        element(),
        vec![call("Expr.add", json!({ "other": column_argument("a") }))],
    );
    let head = call("Expr.head", json!({ "n": integer_literal(1) }));
    let slice = call(
        "Expr.slice",
        json!({ "offset": integer_literal(1), "length": integer_literal(1) }),
    );
    let item = expression_from(col_call("l"), vec![head, slice, evaluated(reads)]);
    assert_eq!(
        refused_by(&selected(item)),
        rule(Rule::ColumnInABodyMeetsTheRows)
    );
}

#[test]
fn a_body_reads_a_column_in_a_group_after_a_connected_list_value() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let mut inputs = Inputs::new();
    let item = Scalar::new(Dtype::Int64, ScalarValue::Integer(1)).expect("an element");
    inputs
        .add_parameter(
            "v",
            Scalar::new(list(Dtype::Int64), ScalarValue::List(vec![item])).expect("a value"),
        )
        .expect("a connected value");
    let reads = body(
        element(),
        vec![call("Expr.add", json!({ "other": column_argument("a") }))],
    );
    let cast = call(
        "Expr.cast",
        json!({ "dtype": { "dtype": "List(Float64)" } }),
    );
    let item = json!({ "expression": {
        "root": { "input": "v" },
        "methods": [cast, evaluated(reads)],
    } });
    let document = Document::read(
        &document(vec![grouping(
            "g",
            json!({ "by": many(vec![column_argument("k")]) }),
            vec![call("LazyGroupBy.agg", json!({ "aggs": many(vec![item]) }))],
        )]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    let walk = document.steps()[0]
        .walk(
            0,
            &source(),
            &inputs.facts(context.engine, context.request),
            context.questions(),
        )
        .expect("a walk");
    assert_eq!(walk.refusal(), None);
}

/// The keyword constraint `a=1` of a condition, which reads the column `a`.
fn constraint() -> Value {
    json!({ "pairs": [[{ "columns": ["a"] }, integer_literal(1)]] })
}

/// `when(a=1).then(element()).otherwise(element())`.
fn constrained_elements() -> Value {
    let held = || expression_from(element(), Vec::new());
    body(
        call("polars.when", json!({ "constraints": constraint() })),
        vec![
            call("When.then", json!({ "statement": held() })),
            call("Then.otherwise", json!({ "statement": held() })),
        ],
    )
}

#[test]
fn a_constraint_reads_its_column_as_a_column_does() {
    // Polars refuses each of these, as it refuses a body that reads `col("a")` there, and takes
    // the body after a column that is read row by row.
    let head = || call("Expr.head", json!({ "n": integer_literal(2) }));
    let first = || call("Expr.first", json!({}));
    let counted = expression_from(
        col_call("l"),
        vec![head(), evaluated(constrained_elements())],
    );
    let grouped = expression_from(
        col_call("l"),
        vec![first(), evaluated(constrained_elements())],
    );
    for walk in [selected(counted), aggregated(grouped)] {
        assert_eq!(refused_by(&walk), rule(Rule::ColumnInABodyMeetsTheRows));
    }
    let row_by_row = expression_from(col_call("l"), vec![evaluated(constrained_elements())]);
    assert_eq!(aggregated(row_by_row).refusal(), None);
    // In a body, a constraint of a condition that is a body in a body reads the table too.
    let inner = body(element(), vec![evaluated(constrained_elements())]);
    let implode = call("Expr.implode", json!({}));
    let nested = expression_from(list_literal(), vec![implode, evaluated(inner)]);
    assert_eq!(
        refused_by(&aggregated(nested)),
        rule(Rule::ColumnInABodyMeetsTheRows)
    );
}

/// A literal list, `lit([1, 2])`.
fn list_literal() -> Value {
    call(
        "polars.lit",
        json!({ "value": { "list": [{ "integer": 1 }, { "integer": 2 }] } }),
    )
}

/// `when(predicate).then(taken).otherwise(left)`.
fn condition(predicate: Value, taken: Value, left: Value) -> (Value, Vec<Value>) {
    (
        call("polars.when", predicate),
        vec![
            call("When.then", json!({ "statement": taken })),
            call("Then.otherwise", json!({ "statement": left })),
        ],
    )
}

/// The receiver followed by `list.eval(element() + col("a"))`.
fn reading_a_column((root, mut calls): (Value, Vec<Value>)) -> Value {
    calls.push(evaluated(body(
        element(),
        vec![call("Expr.add", json!({ "other": column_argument("a") }))],
    )));
    expression_from(root, calls)
}

#[test]
fn a_condition_and_a_function_read_a_column_in_any_of_their_parts() {
    // Polars takes a condition of which one predicate or one branch reads a column row by row, and
    // a function of which one argument does. It refuses one whose columns are all aggregated
    // beside literals, and a body after it.
    let column = || expression_from(col_call("l"), Vec::new());
    let first = || expression_from(col_call("l"), vec![call("Expr.first", json!({}))]);
    let literal = || expression_from(list_literal(), Vec::new());
    let holds = || {
        json!({ "predicates": many(vec![expression_from(
            call("polars.lit", json!({ "value": { "boolean": true } })),
            Vec::new(),
        )]) })
    };
    let coalesce = |one: Value, other: Value| {
        (
            call(
                "polars.coalesce",
                json!({ "exprs": one, "more_exprs": many(vec![other]) }),
            ),
            Vec::new(),
        )
    };
    let taken = [
        condition(holds(), column(), column()),
        condition(holds(), column(), literal()),
        condition(holds(), literal(), column()),
        coalesce(column(), first()),
        coalesce(literal(), column()),
    ];
    for receiver in taken {
        let item = reading_a_column(receiver.clone());
        assert_eq!(aggregated(item).refusal(), None, "{receiver:?}");
    }
    let refused = [
        condition(holds(), first(), literal()),
        condition(holds(), first(), first()),
        coalesce(literal(), first()),
    ];
    for receiver in refused {
        assert_eq!(
            refused_by(&aggregated(reading_a_column(receiver.clone()))),
            rule(Rule::ColumnInABodyMeetsTheRows),
            "{receiver:?}"
        );
    }
    // A later predicate of the chain reads a column as the first does, and a chain of literals
    // alone is refused.
    let other = || {
        expression_from(
            call(
                "polars.lit",
                json!({ "value": { "list": [{ "integer": 3 }] } }),
            ),
            Vec::new(),
        )
    };
    let chained = |predicate: Value| {
        (
            call("polars.when", holds()),
            vec![
                call("When.then", json!({ "statement": literal() })),
                call("Then.when", json!({ "predicates": many(vec![predicate]) })),
                call("ChainedWhen.then", json!({ "statement": other() })),
                call("ChainedThen.otherwise", json!({ "statement": literal() })),
            ],
        )
    };
    let positive = expression_from(
        col_call("a"),
        vec![call("Expr.gt", json!({ "other": integer_literal(0) }))],
    );
    let walk = aggregated(reading_a_column(chained(positive)));
    assert_eq!(walk.refusal(), None);
    let fixed = expression_from(
        call("polars.lit", json!({ "value": { "boolean": false } })),
        Vec::new(),
    );
    assert_eq!(
        refused_by(&aggregated(reading_a_column(chained(fixed)))),
        rule(Rule::ColumnInABodyMeetsTheRows)
    );
}

#[test]
fn a_body_after_a_value_that_holds_a_cast_to_a_list_never_takes_the_dtype_before_the_cast() {
    // Polars gives the elements of the dtype that the cast names, where the class of the walk can
    // be that of the list before the cast. So the walk tells what the cast names, or nothing.
    let table = schema([
        ("s", list(Dtype::String)),
        ("n", list(Dtype::Int64)),
        ("x", list(list(Dtype::String))),
    ]);
    let cast = |name: &str| call("Expr.cast", json!({ "dtype": { "dtype": name } }));
    let floats = || cast("List(Float64)");
    let cast_column = |name| expression_from(col_call(name), vec![floats()]);
    let reverse = || call("Expr.list.reverse", json!({}));
    let head = || call("Expr.head", json!({ "n": integer_literal(2) }));
    let read = || body(element(), vec![call("Expr.str.len_chars", json!({}))]);
    let function =
        |name: &str, held: Value| (call(name, json!({ "exprs": held })), Vec::<Value>::new());
    let inner = body(element(), vec![cast("List(Float64)")]);
    let deeper = body(element(), vec![evaluated(read())]);
    // The root and the methods before the body, the body, and the dtype before the cast.
    let cases = [
        (
            (col_call("s"), vec![floats(), floats(), reverse()]),
            read(),
            list(Dtype::String),
        ),
        (
            (col_call("s"), vec![floats(), head(), floats(), reverse()]),
            read(),
            list(Dtype::String),
        ),
        (
            function("polars.coalesce", cast_column("s")),
            read(),
            list(Dtype::String),
        ),
        (
            function("polars.concat_list", cast_column("s")),
            read(),
            list(Dtype::String),
        ),
        (
            function("polars.max_horizontal", many(vec![cast_column("s")])),
            read(),
            list(Dtype::String),
        ),
        (
            (
                col_call("n"),
                vec![call("Expr.fill_null", json!({ "value": cast_column("n") }))],
            ),
            body(element(), vec![]),
            list(Dtype::Int64),
        ),
        (
            (col_call("x"), vec![evaluated(inner)]),
            deeper,
            list(list(Dtype::UInt32)),
        ),
        (
            (
                call(
                    "polars.struct",
                    json!({ "exprs": many(vec![cast_column("s")]) }),
                ),
                vec![call(
                    "Expr.struct.field",
                    json!({ "name": { "field": "s" } }),
                )],
            ),
            read(),
            list(Dtype::String),
        ),
    ];
    let mut wrong = Vec::new();
    for ((root, mut calls), held, before) in cases {
        calls.push(evaluated(held));
        let item = expression_from(root, calls);
        let walk = walk_over(
            &table,
            step(
                "s",
                "LazyFrame.select",
                json!({ "exprs": many(vec![item.clone()]) }),
            ),
        );
        let claimed = walk
            .expressions()
            .iter()
            .find(|expression| {
                expression.location().path()
                    == [Segment::Parameter("exprs".to_owned()), Segment::Item(0)]
            })
            .and_then(|expression| {
                expression
                    .calls()
                    .last()?
                    .verdict()?
                    .allowance()?
                    .result()?
                    .dtype()
                    .cloned()
            });
        if walk.not_known().is_none() || claimed == Some(before) {
            wrong.push(format!("{item}: {claimed:?}"));
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}

fn aggregated_elements(body: Value) -> Value {
    call("Expr.list.agg", json!({ "expr": body }))
}

fn filtered(predicate: Value) -> Value {
    call("Expr.list.filter", json!({ "predicate": predicate }))
}

/// `col(name)`, then the calls `calls`.
fn after(name: &str, calls: Vec<Value>) -> Value {
    expression_from(col_call(name), calls)
}

fn of_one(method: &str, other: Value) -> Value {
    call(method, json!({ "other": other }))
}

fn greater_than(value: i64) -> Value {
    of_one("Expr.gt", integer_literal(value))
}

fn bare(method: &str) -> Value {
    call(method, json!({}))
}

#[test]
fn list_agg_gives_the_value_of_a_scalar_body_and_otherwise_a_list_of_it() {
    // The dtypes of `collect_schema` in Python Polars 2.2.0: a scalar body gives its value and no
    // list, among them an aggregation, `len()` and a column, which is the one value of the row.
    let cases = [
        ("l", body(element(), vec![bare("Expr.sum")]), Dtype::Int64),
        ("l", body(element(), vec![]), list(Dtype::Int64)),
        (
            "l",
            body(element(), vec![of_one("Expr.add", integer_literal(1))]),
            list(Dtype::Int64),
        ),
        (
            "l",
            body(call("polars.len", json!({})), vec![]),
            Dtype::UInt32,
        ),
        ("l", body(column_root(), vec![]), Dtype::Int64),
        (
            "l",
            body(column_root(), vec![call("Expr.head", json!({}))]),
            list(Dtype::Int64),
        ),
        (
            "l",
            body(element(), vec![greater_than(1), bare("Expr.any")]),
            Dtype::Boolean,
        ),
        (
            "t",
            body(element(), vec![bare("Expr.max")]),
            Dtype::Datetime(TimeUnit::Milliseconds, None),
        ),
        // The body counts in a unit of its own, not in that of the elements that it follows.
        (
            "t",
            body(
                element(),
                vec![
                    call(
                        "Expr.dt.cast_time_unit",
                        json!({ "time_unit": { "choice": "us" } }),
                    ),
                    bare("Expr.max"),
                ],
            ),
            Dtype::Datetime(TimeUnit::Microseconds, None),
        ),
        (
            "ll",
            body(element(), vec![bare("Expr.first")]),
            list(Dtype::Int64),
        ),
    ];
    for (column, held, expected) in cases {
        let walk = selected(after(column, vec![aggregated_elements(held.clone())]));
        assert_eq!(given(&walk), expected, "{column}: {held}");
    }
}

#[test]
fn what_follows_list_agg_of_a_scalar_is_of_the_value_and_no_list() {
    let sum = aggregated_elements(body(element(), vec![bare("Expr.sum")]));
    let walk = selected(after(
        "l",
        vec![sum.clone(), of_one("Expr.add", integer_literal(1))],
    ));
    assert_eq!(given(&walk), Dtype::Int64);
    // The value ends a filter where it is a `Boolean`, which the `List` that the tables measured
    // does not.
    let any = aggregated_elements(body(element(), vec![greater_than(1), bare("Expr.any")]));
    let filter = walk_of(step(
        "s",
        "LazyFrame.filter",
        json!({ "predicates": many(vec![after("l", vec![any])]) }),
    ));
    assert_eq!(filter.refusal(), None);
    assert_eq!(filter.not_known(), None);
    let summed = walk_of(step(
        "s",
        "LazyFrame.filter",
        json!({ "predicates": many(vec![after("l", vec![sum])]) }),
    ));
    assert_eq!(refused_by(&summed), rule(Rule::FilterPredicateIsBoolean));
}

#[test]
fn list_filter_gives_the_list_it_follows() {
    let cases = [
        (
            "l",
            body(element(), vec![greater_than(1)]),
            list(Dtype::Int64),
        ),
        (
            "ll",
            body(element(), vec![bare("Expr.list.len"), greater_than(1)]),
            list(list(Dtype::Int64)),
        ),
        (
            "t",
            body(element(), vec![bare("Expr.is_null")]),
            list(Dtype::Datetime(TimeUnit::Milliseconds, None)),
        ),
    ];
    for (column, held, expected) in cases {
        let walk = selected(after(column, vec![filtered(held.clone())]));
        assert_eq!(given(&walk), expected, "{column}: {held}");
    }
}

/// The dtype of a `Datetime` in milliseconds in `zone`.
fn zoned(zone: &str) -> Dtype {
    Dtype::Datetime(TimeUnit::Milliseconds, Some(zone.to_owned()))
}

/// The walk of a select of `item` over `column`, beside the column `u` of `Datetime` values in
/// UTC.
fn selected_over(column: (&str, Dtype), item: Value) -> Walk {
    walk_over(
        &schema([column, ("u", zoned("UTC"))]),
        step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![item]) }),
        ),
    )
}

#[test]
fn what_follows_list_agg_is_in_the_time_zone_of_its_body() {
    let latest_in = |zone: &str| {
        let converted = body(
            element(),
            vec![
                bare("Expr.max"),
                call(
                    "Expr.dt.convert_time_zone",
                    json!({ "time_zone": { "time_zone": zone } }),
                ),
            ],
        );
        after(
            "z",
            vec![
                aggregated_elements(converted),
                of_one("Expr.sub", column_argument("u")),
            ],
        )
    };
    let column = ("z", list(zoned("UTC")));
    // Polars subtracts two `Datetime` values of one time zone alone.
    let walk = selected_over(column.clone(), latest_in("Europe/London"));
    assert_eq!(refused_by(&walk), rule(Rule::MomentsShareAZone));
    let walk = selected_over(column, latest_in("UTC"));
    assert_eq!(walk.refusal(), None);
    assert_eq!(walk.not_known(), None);
}

#[test]
fn what_follows_list_agg_is_in_the_time_unit_of_its_body() {
    let counted = call(
        "Expr.dt.cast_time_unit",
        json!({ "time_unit": { "choice": "us" } }),
    );
    let latest = aggregated_elements(body(element(), vec![counted, bare("Expr.max")]));
    let first = call(
        "polars.coalesce",
        json!({
            "exprs": after("t", vec![latest]),
            "more_exprs": many(vec![column_argument("n")]),
        }),
    );
    let table = schema([
        ("t", list(Dtype::Datetime(TimeUnit::Milliseconds, None))),
        ("n", Dtype::Datetime(TimeUnit::Nanoseconds, None)),
    ]);
    let walk = walk_over(
        &table,
        step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression_from(first, vec![])]) }),
        ),
    );
    // The dtype of `collect_schema` in Python Polars 2.2.0: the coarser unit of the value of the
    // body and of the column, whatever unit the lists count in.
    assert_eq!(given(&walk), Dtype::Datetime(TimeUnit::Microseconds, None));
}

#[test]
fn what_follows_list_agg_of_an_array_reads_the_width_of_the_value() {
    let pair = Dtype::Array(Box::new(Dtype::Int64), 2);
    let first = || aggregated_elements(body(element(), vec![bare("Expr.first")]));
    let got = |index| {
        let get = call("Expr.arr.get", json!({ "index": integer_literal(index) }));
        selected_over(("la", list(pair.clone())), after("la", vec![first(), get]))
    };
    assert_eq!(refused_by(&got(2)), rule(Rule::ArrayPlaceIsInTheWidth));
    assert_eq!(given(&got(1)), Dtype::Int64);
}

#[test]
fn what_follows_list_agg_of_a_struct_reads_the_fields_of_the_value() {
    let field = Field::new;
    let both = Dtype::Struct(vec![field("x", Dtype::Int64), field("y", Dtype::String)]);
    let first = aggregated_elements(body(element(), vec![bare("Expr.first")]));
    let read = call("Expr.struct.field", json!({ "name": { "field": "y" } }));
    let walk = selected_over(("ls", list(both)), after("ls", vec![first, read]));
    assert_eq!(given(&walk), Dtype::String);
}

#[test]
fn the_predicate_of_list_filter_is_a_boolean() {
    for predicate in [
        body(element(), vec![]),
        body(element(), vec![bare("Expr.sum")]),
        integer_literal(1),
        body(
            call("polars.lit", json!({ "value": { "boolean": null } })),
            vec![],
        ),
        body(column_root(), vec![]),
    ] {
        assert_eq!(
            refused_by(&selected(after("l", vec![filtered(predicate.clone())]))),
            rule(Rule::ListFilterPredicateIsBoolean),
            "{predicate}"
        );
    }
    // An element that is a list is no `Boolean` either.
    assert_eq!(
        refused_by(&selected(after(
            "ll",
            vec![filtered(body(element(), vec![]))]
        ))),
        rule(Rule::ListFilterPredicateIsBoolean)
    );
    // A null given the dtype `Boolean` is a `Boolean`, which Polars takes as a predicate.
    let null = call(
        "polars.lit",
        json!({ "value": { "boolean": null }, "dtype": { "dtype": "Boolean" } }),
    );
    let walk = selected(after("l", vec![filtered(body(null, vec![]))]));
    assert_eq!(walk.refusal(), None);
    assert_eq!(walk.not_known(), None);
    // One value of the predicate is broadcast to the elements, and several are not.
    let truth = call("polars.lit", json!({ "value": { "boolean": true } }));
    assert_eq!(
        refused_by(&selected(after("l", vec![filtered(body(truth, vec![]))]))),
        None
    );
    let two = body(
        element(),
        vec![
            greater_than(1),
            call("Expr.head", json!({ "n": integer_literal(2) })),
        ],
    );
    assert_eq!(
        refused_by(&selected(after("l", vec![filtered(two)]))),
        rule(Rule::ValuesMeetInCount)
    );
}

/// Bodies that Polars makes constants after it rewrites a part of them: each compares a count,
/// which `len`, `null_count` or the sum of `is_null` makes, so that no count fails.
fn bodies_of_a_count() -> Vec<Value> {
    let zero = || integer_literal(0);
    let at_least_zero = |root: Value, mut methods: Vec<Value>| {
        methods.push(of_one("Expr.ge", integer_literal(0)));
        body(root, methods)
    };
    let between = |low: Value, high: Value| {
        call(
            "Expr.is_between",
            json!({ "lower_bound": low, "upper_bound": high }),
        )
    };
    let big = || integer_literal(5_000_000_000);
    let one = || call("polars.lit", json!({ "value": { "integer": 1 } }));
    let null = || {
        body(
            call("polars.lit", json!({ "value": { "boolean": null } })),
            vec![],
        )
    };
    let no = body(
        call("polars.lit", json!({ "value": { "boolean": false } })),
        vec![],
    );
    let small = || {
        call(
            "polars.lit",
            json!({ "value": { "integer": 0 }, "dtype": { "dtype": "Int8" } }),
        )
    };
    let count = || body(element(), vec![bare("Expr.len")]);
    vec![
        at_least_zero(element(), vec![bare("Expr.is_null"), bare("Expr.sum")]),
        at_least_zero(one(), vec![bare("Expr.is_null"), bare("Expr.sum")]),
        at_least_zero(
            element(),
            vec![
                bare("Expr.is_null"),
                call("Expr.alias", json!({ "name": { "string": "x" } })),
                bare("Expr.sum"),
            ],
        ),
        at_least_zero(
            element(),
            vec![of_one("Expr.eq_missing", null()), bare("Expr.sum")],
        ),
        at_least_zero(
            element(),
            vec![bare("Expr.len"), bare("Expr.not_"), bare("Expr.not_")],
        ),
        at_least_zero(
            element(),
            vec![
                bare("Expr.len"),
                call("Expr.sort_by", json!({ "by": many(vec![]) })),
            ],
        ),
        at_least_zero(element(), vec![bare("Expr.drop_nulls"), bare("Expr.len")]),
        at_least_zero(element(), vec![bare("Expr.sort"), bare("Expr.len")]),
        body(element(), vec![bare("Expr.len"), of_one("Expr.ge", no)]),
        body(element(), vec![bare("Expr.len"), between(zero(), big())]),
        body(
            element(),
            vec![bare("Expr.null_count"), between(zero(), big())],
        ),
        body(small(), vec![between(count(), integer_literal(1000))]),
        body(small(), vec![between(integer_literal(-1000), count())]),
    ]
}

/// Bodies that Polars makes constants of a literal that it does not hold as it is written, and of
/// an `is_between` whose bound it cannot reach, which drops the other with what it reads.
fn bodies_of_a_literal_held_otherwise() -> Vec<Value> {
    let typed = |value: Value, dtype: &str| {
        body(
            call(
                "polars.lit",
                json!({ "value": value, "dtype": { "dtype": dtype } }),
            ),
            vec![],
        )
    };
    let small = call(
        "polars.lit",
        json!({ "value": { "integer": 0 }, "dtype": { "dtype": "Int8" } }),
    );
    let largest = || body(element(), vec![bare("Expr.max")]);
    let above_int128 = json!({ "string": "170141183460469231731687303715884105728" });
    vec![
        body(
            small,
            vec![call(
                "Expr.is_between",
                json!({ "lower_bound": largest(), "upper_bound": integer_literal(-200) }),
            )],
        ),
        body(
            element(),
            vec![
                bare("Expr.len"),
                of_one("Expr.ge", typed(json!({ "float": 0.5 }), "Int64")),
            ],
        ),
        body(
            element(),
            vec![
                bare("Expr.max"),
                of_one("Expr.ge", typed(json!({ "integer": 2_932_896 }), "Date")),
            ],
        ),
        body(
            element(),
            vec![
                bare("Expr.max"),
                of_one("Expr.eq", typed(above_int128, "UInt128")),
            ],
        ),
    ]
}

/// A literal sorted by a key of one value, which Polars takes out as it optimizes the plan.
fn bodies_of_a_key_taken_out() -> Vec<Value> {
    let sorted = |key: Value| {
        body(
            call("polars.lit", json!({ "value": { "integer": 1 } })),
            vec![call("Expr.sort_by", json!({ "by": many(vec![key]) }))],
        )
    };
    vec![
        sorted(body(element(), vec![bare("Expr.sum")])),
        sorted(body(call("polars.len", json!({})), vec![])),
    ]
}

#[test]
fn a_constant_body_of_list_agg_is_refused_in_every_context_and_at_every_depth() {
    let literal = || call("polars.lit", json!({ "value": { "integer": 1 } }));
    let one = || integer_literal(1);
    let constants = [
        one(),
        body(literal(), vec![bare("Expr.sort")]),
        body(literal(), vec![bare("Expr.implode")]),
        body(element(), vec![bare("Expr.lower_bound")]),
        body(
            element(),
            vec![bare("Expr.len"), of_one("Expr.ge", integer_literal(0))],
        ),
        body(
            element(),
            vec![
                bare("Expr.sum"),
                of_one(
                    "Expr.eq",
                    body(
                        call("polars.lit", json!({ "value": { "boolean": null } })),
                        vec![],
                    ),
                ),
            ],
        ),
        body(
            element(),
            vec![
                bare("Expr.first"),
                of_one("Expr.eq_missing", integer_literal(200)),
            ],
        ),
        body(
            call(
                "polars.coalesce",
                json!({ "exprs": one(), "more_exprs": many(vec![
                    body(
                        element(),
                        vec![
                            bare("Expr.sum"),
                            of_one(
                                "Expr.add",
                                body(
                                    call("polars.nth", json!({})),
                                    vec![],
                                ),
                            ),
                        ],
                    ),
                ]) }),
            ),
            vec![],
        ),
    ];
    for held in constants
        .into_iter()
        .chain(bodies_of_a_count())
        .chain(bodies_of_a_literal_held_otherwise())
        .chain(bodies_of_a_key_taken_out())
    {
        let item = after("l", vec![aggregated_elements(held.clone())]);
        for walk in [selected(item.clone()), aggregated(item)] {
            assert_eq!(
                refused_by(&walk),
                rule(Rule::AggregatedBodyIsNoConstant),
                "{held}"
            );
        }
        // In a body, and in a body in a body.
        let inner = body(element(), vec![aggregated_elements(held.clone())]);
        let walk = selected(after("ll", vec![evaluated(inner.clone())]));
        assert_eq!(
            refused_by(&walk),
            rule(Rule::AggregatedBodyIsNoConstant),
            "{held}"
        );
        let deeper = body(element(), vec![evaluated(inner)]);
        let lists = schema([("lll", list(list(list(Dtype::Int64))))]);
        let walk = walk_over(
            &lists,
            step(
                "s",
                "LazyFrame.select",
                json!({ "exprs": many(vec![after("lll", vec![evaluated(deeper)])]) }),
            ),
        );
        assert_eq!(
            refused_by(&walk),
            rule(Rule::AggregatedBodyIsNoConstant),
            "{held}"
        );
    }
}

#[test]
fn a_constant_body_is_refused_after_a_receiver_that_the_walk_cannot_tell() {
    // A connected list has no `list` method that the walk can tell, and the rule still refuses.
    let walk = selected(expression_from(
        json!({ "input": "p" }),
        vec![aggregated_elements(integer_literal(1))],
    ));
    assert_eq!(refused_by(&walk), rule(Rule::AggregatedBodyIsNoConstant));
}

#[test]
fn a_body_that_varies_is_taken_by_list_agg_and_a_constant_one_by_list_eval_and_filter() {
    for held in [
        body(call("polars.len", json!({})), vec![]),
        body(
            call("polars.lit", json!({ "value": { "integer": 1 } })),
            vec![bare("Expr.sum")],
        ),
        body(element(), vec![of_one("Expr.gt", integer_literal(1))]),
        body(column_root(), vec![]),
    ] {
        let walk = selected(after("l", vec![aggregated_elements(held.clone())]));
        assert_eq!(walk.refusal(), None, "{held}");
    }
    let walk = selected(on("l", integer_literal(1), Vec::new()));
    assert_eq!(walk.refusal(), None);
}

#[test]
fn the_rules_of_a_body_hold_for_list_agg_and_list_filter() {
    let two = body(
        call("polars.col", json!({ "name": { "columns": ["a", "k"] } })),
        vec![],
    );
    let rolled = body(
        element(),
        vec![
            bare("Expr.sum"),
            call(
                "Expr.rolling",
                json!({ "index_column": { "columns": ["a"] }, "period": { "duration": "2i" } }),
            ),
        ],
    );
    let reads = body(element(), vec![of_one("Expr.gt", column_argument("a"))]);
    for method in [aggregated_elements as fn(Value) -> Value, filtered] {
        assert_eq!(
            refused_by(&selected(after("l", vec![method(two.clone())]))),
            rule(Rule::BodyGivesOneColumn)
        );
        assert_eq!(
            refused_by(&selected(after("l", vec![method(rolled.clone())]))),
            rule(Rule::RollingStandsInNoElementBody)
        );
        let first = after("l", vec![bare("Expr.first"), method(reads.clone())]);
        assert_eq!(refused_by(&selected(first.clone())), None);
        assert_eq!(
            refused_by(&aggregated(first)),
            rule(Rule::ColumnInABodyMeetsTheRows)
        );
    }
}

#[test]
fn a_body_in_a_body_that_reads_a_column_gives_the_one_value_of_the_row_to_the_outer_body() {
    // The column that the inner body reads is the value of the row in the outer body too, so the
    // inner body of a scalar receiver is a scalar, and `list.agg` gives its value and no list of
    // lists, as `collect_schema` of Python Polars 2.2.0 does.
    let inner = body(element(), vec![of_one("Expr.add", column_argument("a"))]);
    let held = body(element(), vec![bare("Expr.implode"), evaluated(inner)]);
    let walk = selected(after("l", vec![aggregated_elements(held)]));
    assert_eq!(given(&walk), list(Dtype::Int64));
}

#[test]
fn a_predicate_of_list_filter_of_a_counted_number_of_elements_is_refused() {
    // Polars refuses the predicate on each sub-list that holds another number of elements than it
    // does, as `filter` outside a body does of a predicate of another length than the column.
    let kept = body(
        element(),
        vec![
            call("Expr.head", json!({ "n": integer_literal(2) })),
            bare("Expr.is_not_null"),
        ],
    );
    let walk = selected(after("l", vec![filtered(kept)]));
    assert_eq!(refused_by(&walk), rule(Rule::ValuesMeetInCount));
}
