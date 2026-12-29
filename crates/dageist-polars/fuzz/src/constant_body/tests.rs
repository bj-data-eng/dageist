//! Which documents hold a constant body of `list.agg` where a group or a window evaluates it. No
//! test here asks Polars of such a body: each document is read as text, and a case that is held
//! back is never built.

use polars::prelude::{DataFrame, df};
use serde_json::{Value, json};

use crate::doc::{
    CONSTANT_BODY_NOT_ASKED, call, column, column_then, columns, document, element, evaluating,
    expression_from, grouping, integer_literal, many, named, step, then, window_grouping,
};
use crate::judge::{Case, Connections};

/// Two rows: `k` of 1 and 2.
fn two() -> DataFrame {
    df!("k" => [1_i64, 2]).expect("a table")
}

/// Whether the case of the document `text` is held back for a constant body.
fn held(text: &str) -> bool {
    Case::of_document(text, two(), Connections::new())
        .err()
        .as_deref()
        == Some(CONSTANT_BODY_NOT_ASKED)
}

/// `l.list.agg(body)`.
fn aggregated(body: Value) -> Value {
    evaluating(column("l"), "Expr.list.agg", body)
}

/// `lit(1)`, the plainest constant body, evaluated over the lists of `l`.
fn constant() -> Value {
    aggregated(integer_literal(1))
}

fn selecting(item: Value) -> String {
    document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![item]) }),
    )])
}

/// The aggregate `item` of a group by `k`.
fn in_a_group(item: Value) -> String {
    document(vec![grouping(
        "s",
        json!({ "by": many(vec![column("k")]) }),
        vec![call("LazyGroupBy.agg", json!({ "aggs": many(vec![item]) }))],
    )])
}

/// `item` followed by `over(k)`.
fn over(item: Value) -> Value {
    then(
        item,
        [call(
            "Expr.over",
            json!({ "partition_by": many(vec![column("k")]) }),
        )],
    )
}

#[test]
fn a_constant_body_is_held_back_in_each_context_that_evaluates_it_in_a_group() {
    let having = document(vec![grouping(
        "s",
        json!({ "by": many(vec![column("k")]) }),
        vec![
            call(
                "LazyGroupBy.having",
                json!({ "predicates": many(vec![constant()]) }),
            ),
            call("LazyGroupBy.len", json!({})),
        ],
    )]);
    let agg = || {
        vec![call(
            "LazyGroupBy.agg",
            json!({ "aggs": many(vec![constant()]) }),
        )]
    };
    let dynamic = document(vec![window_grouping(
        "s",
        "LazyFrame.group_by_dynamic",
        json!({ "index_column": columns(&["k"]), "every": { "duration": "1i" } }),
        agg(),
    )]);
    let rolling = document(vec![window_grouping(
        "s",
        "LazyFrame.rolling",
        json!({ "index_column": columns(&["k"]), "period": { "duration": "1i" } }),
        agg(),
    )]);
    for (context, text) in [
        ("agg of group_by", in_a_group(constant())),
        ("having of group_by", having),
        ("agg of group_by_dynamic", dynamic),
        ("agg of rolling", rolling),
    ] {
        assert!(held(&text), "{context}");
    }
}

#[test]
fn a_constant_body_is_held_back_in_each_window() {
    let rolled = then(
        constant(),
        [call(
            "Expr.rolling",
            json!({ "index_column": columns(&["k"]), "period": { "duration": "1i" } }),
        )],
    );
    // In the receiver of the window, after a call of the receiver, and in what a window is
    // given.
    let summed = then(constant(), [call("Expr.sum", json!({}))]);
    let partitioned_by = then(
        column("k"),
        [call(
            "Expr.over",
            json!({ "partition_by": many(vec![constant()]) }),
        )],
    );
    for (context, item) in [
        ("over", over(constant())),
        ("over after a call", over(summed)),
        ("partition_by of over", partitioned_by),
        ("rolling of an expression", rolled),
    ] {
        assert!(held(&selecting(item)), "{context}");
    }
}

#[test]
fn a_constant_body_is_held_back_in_each_body() {
    let inner = || evaluating(element(), "Expr.list.agg", integer_literal(1));
    let pivot = document(vec![step(
        "s",
        "LazyFrame.pivot",
        json!({
            "on": columns(&["k"]),
            "on_columns": { "table": "on_k" },
            "values": columns(&["k"]),
            "aggregate_function": inner(),
        }),
    )]);
    assert!(held(&pivot), "the aggregate of a pivot");
    for entry in [
        "Expr.list.agg",
        "Expr.list.eval",
        "Expr.list.filter",
        "Expr.arr.agg",
        "Expr.arr.eval",
        "Expr.cumulative_eval",
    ] {
        let text = selecting(evaluating(column("l"), entry, inner()));
        assert!(held(&text), "{entry}");
    }
}

#[test]
fn a_constant_body_that_no_group_and_no_window_evaluates_is_not_held_back() {
    for entry in [
        "LazyFrame.select",
        "LazyFrame.with_columns",
        "LazyFrame.filter",
        "LazyFrame.sort",
    ] {
        let parameter = match entry {
            "LazyFrame.filter" => "predicates",
            "LazyFrame.sort" => "by",
            _ => "exprs",
        };
        let mut arguments = json!({});
        arguments[parameter] = many(vec![constant()]);
        assert!(
            !held(&document(vec![step("s", entry, arguments)])),
            "{entry}"
        );
    }
    let key = document(vec![grouping(
        "s",
        json!({ "by": many(vec![constant()]) }),
        vec![call("LazyGroupBy.len", json!({}))],
    )]);
    assert!(!held(&key), "a key of group_by");
}

/// The body `root` followed by `methods`.
fn body(root: Value, methods: Vec<Value>) -> Value {
    expression_from(root, methods)
}

fn literal(value: Value) -> Value {
    call("polars.lit", json!({ "value": value }))
}

fn one() -> Value {
    literal(json!({ "integer": 1 }))
}

fn the_element() -> Value {
    call("polars.element", json!({}))
}

fn method(entry: &str) -> Value {
    call(entry, json!({}))
}

fn taking(entry: &str, parameter: &str, argument: Value) -> Value {
    let mut arguments = json!({});
    arguments[parameter] = argument;
    call(entry, arguments)
}

/// `when(predicate).then(truthy)`, and `.otherwise(falsy)` where one is given.
fn when(predicate: Value, truthy: Value, falsy: Option<Value>) -> Value {
    let mut methods = vec![taking("When.then", "statement", truthy)];
    methods.extend(falsy.map(|falsy| taking("Then.otherwise", "statement", falsy)));
    expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![predicate]) }),
        ),
        methods,
    )
}

#[test]
fn a_body_that_polars_can_make_of_no_value_of_the_sub_list_is_held_back() {
    let sum_of_one = || body(one(), vec![method("Expr.sum")]);
    let positive = || {
        vec![
            method("Expr.sum"),
            taking("Expr.gt", "other", integer_literal(0)),
        ]
    };
    let no = || body(literal(json!({ "boolean": false })), Vec::new());
    let yes = || body(literal(json!({ "boolean": true })), Vec::new());
    let cases = [
        ("lit(1)", integer_literal(1)),
        (
            "lit(1).implode()",
            body(one(), vec![method("Expr.implode")]),
        ),
        ("lit(1).sort()", body(one(), vec![method("Expr.sort")])),
        (
            "lit(1) + lit(1)",
            body(one(), vec![taking("Expr.add", "other", integer_literal(1))]),
        ),
        (
            "len().lower_bound()",
            body(method("polars.len"), vec![method("Expr.lower_bound")]),
        ),
        (
            "element().sum().upper_bound()",
            body(
                the_element(),
                vec![method("Expr.sum"), method("Expr.upper_bound")],
            ),
        ),
        (
            "element().lower_bound() + lit(1)",
            body(
                the_element(),
                vec![
                    method("Expr.lower_bound"),
                    taking("Expr.add", "other", integer_literal(1)),
                ],
            ),
        ),
        // Polars folds `x & False` and `x | True` of a scalar `x` into the literal.
        (
            "(element().sum() > 0) & lit(False)",
            body(the_element(), {
                let mut methods = positive();
                methods.push(taking("Expr.and_", "other", no()));
                methods
            }),
        ),
        (
            "(element().sum() > 0) | lit(True)",
            body(the_element(), {
                let mut methods = positive();
                methods.push(taking("Expr.or_", "other", yes()));
                methods
            }),
        ),
        // And a comparison of a count that no count can fail.
        (
            "element().len() > lit(-1)",
            body(
                the_element(),
                vec![
                    method("Expr.len"),
                    taking("Expr.gt", "other", integer_literal(-1)),
                ],
            ),
        ),
        (
            "lit(0) <= element().null_count()",
            body(
                literal(json!({ "integer": 0 })),
                vec![taking(
                    "Expr.le",
                    "other",
                    body(the_element(), vec![method("Expr.null_count")]),
                )],
            ),
        ),
        (
            "element().len().alias('n') >= lit(0)",
            body(
                the_element(),
                vec![
                    method("Expr.len"),
                    taking("Expr.alias", "name", json!({ "string": "n" })),
                    taking("Expr.ge", "other", integer_literal(0)),
                ],
            ),
        ),
        // Polars drops the branch that a literal predicate does not take.
        (
            "when(lit(True)).then(lit(1)).otherwise(lit(1).sum())",
            when(yes(), integer_literal(1), Some(sum_of_one())),
        ),
        // And the predicate of a condition whose branches are one.
        (
            "when(element().sum() > 0).then(lit(1)).otherwise(lit(1))",
            when(
                body(the_element(), positive()),
                integer_literal(1),
                Some(integer_literal(1)),
            ),
        ),
        // With no `otherwise`, the other branch is a null literal.
        (
            "when(lit(False)).then(element().sum())",
            when(no(), body(the_element(), vec![method("Expr.sum")]), None),
        ),
        (
            "a connected value",
            json!({ "expression": { "root": { "input": "x" }, "methods": [] } }),
        ),
        ("no expression", json!({ "integer": 1 })),
    ];
    for (label, constant) in cases {
        assert!(held(&in_a_group(aggregated(constant))), "{label}");
    }
}

#[test]
fn a_body_that_reads_the_sub_list_or_aggregates_is_not_held_back() {
    let summed = || body(one(), vec![method("Expr.sum")]);
    let of_the_element = || element();
    let cases = [
        ("len()", body(method("polars.len"), Vec::new())),
        ("lit(1).sum()", summed()),
        (
            "lit(1).sum().abs()",
            body(one(), vec![method("Expr.sum"), method("Expr.abs")]),
        ),
        ("lit(1).first()", body(one(), vec![method("Expr.first")])),
        ("element()", of_the_element()),
        (
            "element().lower_bound().sum()",
            body(
                the_element(),
                vec![method("Expr.lower_bound"), method("Expr.sum")],
            ),
        ),
        ("col('k')", column("k")),
        ("first()", body(method("polars.first"), Vec::new())),
        (
            "corr(lit(1), lit(1))",
            body(
                call(
                    "polars.corr",
                    json!({ "a": integer_literal(1), "b": integer_literal(1) }),
                ),
                Vec::new(),
            ),
        ),
        (
            "lit(1) + element()",
            body(one(), vec![taking("Expr.add", "other", of_the_element())]),
        ),
        (
            "struct(element(), lit(1))",
            body(
                call(
                    "polars.struct",
                    json!({ "exprs": of_the_element(), "more_exprs": many(vec![integer_literal(1)]) }),
                ),
                Vec::new(),
            ),
        ),
        (
            "element() > lit(1)",
            body(
                the_element(),
                vec![taking("Expr.gt", "other", integer_literal(1))],
            ),
        ),
        (
            "element().is_null() & element().is_not_null()",
            body(
                the_element(),
                vec![
                    method("Expr.is_null"),
                    taking(
                        "Expr.and_",
                        "other",
                        body(the_element(), vec![method("Expr.is_not_null")]),
                    ),
                ],
            ),
        ),
        (
            "when(element().is_null()).then(lit(1).sum()).otherwise(element())",
            when(
                body(the_element(), vec![method("Expr.is_null")]),
                summed(),
                Some(of_the_element()),
            ),
        ),
        (
            "when(element() > 1).then(element())",
            when(
                body(
                    the_element(),
                    vec![taking("Expr.gt", "other", integer_literal(1))],
                ),
                of_the_element(),
                None,
            ),
        ),
    ];
    for (label, varying) in cases {
        assert!(!held(&in_a_group(aggregated(varying))), "{label}");
    }
}

#[test]
fn a_body_of_another_method_is_not_held_back() {
    for entry in ["Expr.list.eval", "Expr.arr.agg", "Expr.cumulative_eval"] {
        let text = in_a_group(evaluating(column("l"), entry, integer_literal(1)));
        assert!(!held(&text), "{entry}");
    }
}

#[test]
fn a_text_that_cannot_be_read_and_may_name_the_method_is_held_back() {
    assert!(held("Expr.list.agg {"));
    // `\u0061` is an `a`, which a scan of the words cannot find.
    assert!(held("{ \"entry\": \"Expr.list.\\u0061gg\", }"));
    assert!(!held("not a document"));
    // And an entry written with an escape in a document that can be read is read as it is.
    let escaped = in_a_group(constant()).replace("Expr.list.agg", "Expr.list.\\u0061gg");
    assert!(held(&escaped));
}

#[test]
fn a_document_of_several_steps_is_held_back_as_one_step_is() {
    let first = step(
        "a",
        "LazyFrame.with_columns",
        json!({ "exprs": many(vec![column("k")]) }),
    );
    let second = step(
        "b",
        "LazyFrame.select",
        json!({ "exprs": many(vec![over(constant())]) }),
    );
    assert!(held(&document(vec![first, second])));
    // A constant body beside a column, and in an expression with a name.
    assert!(held(&in_a_group(column_then(
        "k",
        vec![taking("Expr.add", "other", constant())],
    ))));
    let named_item = named(vec![("out", constant())]);
    assert!(held(&document(vec![grouping(
        "s",
        json!({ "by": many(vec![column("k")]) }),
        vec![call("LazyGroupBy.agg", json!({ "named_aggs": named_item }),)],
    )])));
}
