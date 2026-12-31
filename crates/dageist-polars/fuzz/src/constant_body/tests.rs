//! Which documents hold a constant body of `list.agg`, `arr.agg`, `arr.eval` or `cumulative_eval`
//! where a group or a window evaluates it. No test here asks Polars of such a body: each document
//! is read as text, and a case that is held back is never built.

use polars::prelude::{DataFrame, df};
use serde_json::{Value, json};

use super::{
    AGGREGATIONS, AGGREGATIONS_THAT_LOSE_A_DTYPE, KEEPS_ITS_DTYPE, can_be_constant, is_in_a_group,
};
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

/// The root `element` followed by the aggregation `aggregation` and by the call of `entry` given
/// `argument` as `other`.
fn compared(aggregation: &str, entry: &str, argument: Value) -> Value {
    body(
        the_element(),
        vec![method(aggregation), taking(entry, "other", argument)],
    )
}

fn null() -> Value {
    body(literal(json!({ "boolean": null })), Vec::new())
}

/// `lit(number, dtype)`.
fn typed(number: Value, dtype: &str) -> Value {
    body(
        call(
            "polars.lit",
            json!({ "value": number, "dtype": { "dtype": dtype } }),
        ),
        Vec::new(),
    )
}

/// `element()` followed by `aggregation` and `is_between(lower, upper)`.
fn between(aggregation: &str, lower: Value, upper: Value) -> Value {
    body(
        the_element(),
        vec![
            method(aggregation),
            call(
                "Expr.is_between",
                json!({ "lower_bound": lower, "upper_bound": upper }),
            ),
        ],
    )
}

/// `entry` given `exclude('l')`, which leaves it no column in a body.
fn of_no_column(entry: &str) -> Value {
    let excluded = body(
        call("polars.exclude", json!({ "columns": { "columns": ["l"] } })),
        Vec::new(),
    );
    body(call(entry, json!({ "exprs": excluded })), Vec::new())
}

/// The bodies that Polars puts a literal in the place of, each in a `select` of two lists giving
/// one value for each element.
#[test]
fn each_form_that_polars_makes_a_literal_of_is_held_back() {
    let sum = || body(the_element(), vec![method("Expr.sum")]);
    let equals_null = || compared("Expr.sum", "Expr.eq", null());
    let largest = || typed(json!({ "integer": u64::MAX }), "UInt64");
    let cases = [
        // A comparison of a scalar with a null literal.
        ("sum == null", equals_null()),
        (
            "null == sum",
            body(
                literal(json!({ "boolean": null })),
                vec![taking("Expr.eq", "other", sum())],
            ),
        ),
        ("first < null", compared("Expr.first", "Expr.lt", null())),
        (
            "len() == null",
            body(
                method("polars.len"),
                vec![taking("Expr.eq", "other", null())],
            ),
        ),
        (
            "lit(1).sum() == null",
            body(
                one(),
                vec![method("Expr.sum"), taking("Expr.eq", "other", null())],
            ),
        ),
        (
            "(sum == null).not()",
            body(
                the_element(),
                vec![
                    method("Expr.sum"),
                    taking("Expr.eq", "other", null()),
                    method("Expr.not_"),
                ],
            ),
        ),
        (
            "any_horizontal(sum == null)",
            body(
                call("polars.any_horizontal", json!({ "exprs": equals_null() })),
                Vec::new(),
            ),
        ),
        // A horizontal function of the Booleans that a selector leaves no column.
        (
            "any_horizontal(exclude('l'))",
            of_no_column("polars.any_horizontal"),
        ),
        (
            "all_horizontal(exclude('l'))",
            of_no_column("polars.all_horizontal"),
        ),
        // With `eq_missing` and `ne_missing`, with a literal that no value of the dtype equals.
        (
            "sum.eq_missing(2^64 - 1)",
            compared("Expr.sum", "Expr.eq_missing", largest()),
        ),
        (
            "count.eq_missing(-1)",
            compared("Expr.count", "Expr.eq_missing", integer_literal(-1)),
        ),
        (
            "n_unique.ne_missing(-1)",
            compared("Expr.n_unique", "Expr.ne_missing", integer_literal(-1)),
        ),
        (
            "sum.eq_missing(1.5)",
            compared(
                "Expr.sum",
                "Expr.eq_missing",
                body(literal(json!({ "float": 1.5 })), Vec::new()),
            ),
        ),
        // `is_between` with a null bound.
        (
            "sum.is_between(0, null)",
            between("Expr.sum", integer_literal(0), null()),
        ),
        (
            "max.is_between(null, null)",
            between("Expr.max", null(), null()),
        ),
        // A comparison of a count that no comparison can fail.
        (
            "element().len() >= 0",
            compared("Expr.len", "Expr.ge", integer_literal(0)),
        ),
        (
            "0 <= element().null_count()",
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
            "element().len().name.suffix('n') != -1",
            body(
                the_element(),
                vec![
                    method("Expr.len"),
                    taking("Expr.name.suffix", "suffix", json!({ "string": "n" })),
                    taking("Expr.ne", "other", integer_literal(-1)),
                ],
            ),
        ),
        // The bounds of a dtype.
        (
            "element().sum().lower_bound()",
            body(
                the_element(),
                vec![method("Expr.sum"), method("Expr.lower_bound")],
            ),
        ),
        (
            "element().upper_bound()",
            body(the_element(), vec![method("Expr.upper_bound")]),
        ),
    ];
    for (label, constant) in cases {
        assert!(held(&in_a_group(aggregated(constant))), "{label}");
    }
}

/// A call with a body after a list or an array that literals make gives as many values as they
/// do, whatever its body reads, so Polars makes one value for each element of the outer body.
#[test]
fn a_call_with_a_body_after_a_constant_value_is_held_back() {
    let pair = || literal(json!({ "list": [{ "integer": 1 }, { "integer": 2 }] }));
    let listed = || body(pair(), Vec::new());
    let of_the_element = || element();
    let summed = || body(the_element(), vec![method("Expr.sum")]);
    let multiplied = || body(the_element(), vec![method("Expr.product")]);
    assert!(held(&in_a_group(then(
        column("k"),
        [call(
            "Expr.cumulative_eval",
            json!({ "expr": multiplied() })
        )],
    ))));
    let not_null = body(the_element(), vec![method("Expr.is_not_null")]);
    let joined = |entry: &str, arguments: Value| body(call(entry, arguments), Vec::new());
    let beside = |count: usize| {
        let mut arguments = json!({ "exprs": integer_literal(1) });
        if count == 2 {
            arguments["more_exprs"] = many(vec![integer_literal(1)]);
        }
        arguments
    };
    let cases = [
        (
            "lit([1, 2]).list.eval(element())",
            evaluating(listed(), "Expr.list.eval", of_the_element()),
        ),
        (
            "lit([1, 2]).list.eval(element().sum())",
            evaluating(listed(), "Expr.list.eval", summed()),
        ),
        (
            "lit([1, 2]).list.agg(element().sum())",
            evaluating(listed(), "Expr.list.agg", summed()),
        ),
        (
            "lit([1, 2]).list.filter(element().is_not_null())",
            evaluating(listed(), "Expr.list.filter", not_null),
        ),
        (
            "concat_list(lit(1)).list.eval(element())",
            evaluating(
                joined("polars.concat_list", beside(1)),
                "Expr.list.eval",
                of_the_element(),
            ),
        ),
        (
            "lit([1, 2]).list.agg(element().sum()) + lit(1)",
            then(
                evaluating(listed(), "Expr.list.agg", summed()),
                [taking("Expr.add", "other", integer_literal(1))],
            ),
        ),
        (
            "concat_arr(lit(1)).arr.eval(element())",
            evaluating(
                joined("polars.concat_arr", beside(1)),
                "Expr.arr.eval",
                of_the_element(),
            ),
        ),
        (
            "concat_arr(lit(1), lit(1)).arr.agg(element().sum())",
            evaluating(
                joined("polars.concat_arr", beside(2)),
                "Expr.arr.agg",
                summed(),
            ),
        ),
    ];
    for (label, constant) in cases {
        assert!(held(&in_a_group(aggregated(constant))), "{label}");
    }
    // The value that the call follows reads the element, so the call varies.
    let of_the_element = evaluating(body(the_element(), Vec::new()), "Expr.list.eval", summed());
    assert!(!held(&in_a_group(aggregated(of_the_element))));
}

/// `lit(1)` and `other` as the inputs of `entry`, a function that takes any number of them.
fn beside_one(entry: &str, other: Value) -> Value {
    body(
        call(
            entry,
            json!({ "exprs": integer_literal(1), "more_exprs": many(vec![other]) }),
        ),
        Vec::new(),
    )
}

/// The root `entry` given `arguments`, alone.
fn root(entry: &str, arguments: Value) -> Value {
    body(call(entry, arguments), Vec::new())
}

fn named_columns(names: &[&str]) -> Value {
    json!({ "columns": names })
}

/// `element()` followed by `entry` given `arguments`, and by `sum`.
fn summed_after(entry: &str, arguments: Value) -> Value {
    body(
        the_element(),
        vec![call(entry, arguments), method("Expr.sum")],
    )
}

/// A selector of no column: `exclude('^.*$')`.
fn no_column() -> Value {
    root(
        "polars.exclude",
        json!({ "columns": named_columns(&["^.*$"]) }),
    )
}

/// Each body below can be left with `lit(1)`, for Polars drops what a selector of no column
/// stands in.
#[test]
fn a_body_that_polars_can_drop_a_part_of_is_held_back() {
    let summed = || body(the_element(), vec![method("Expr.sum")]);
    let multiplied = || body(the_element(), vec![method("Expr.product")]);
    assert!(held(&in_a_group(then(
        column("k"),
        [call(
            "Expr.cumulative_eval",
            json!({ "expr": multiplied() })
        )],
    ))));
    let field = |arguments: Value| summed_after("Expr.struct.field", arguments);
    let nth = |arguments: Value| root("polars.nth", arguments);
    let others = [
        ("exclude('^.*$')", no_column()),
        (
            "element().sum() + exclude('^.*$').sum()",
            body(
                the_element(),
                vec![
                    method("Expr.sum"),
                    taking(
                        "Expr.add",
                        "other",
                        body(no_column(), vec![method("Expr.sum")]),
                    ),
                ],
            ),
        ),
        (
            "element().filter(exclude('^.*$')).sum()",
            summed_after("Expr.filter", json!({ "predicate": no_column() })),
        ),
        (
            "element().sort_by(exclude('^.*$')).sum()",
            summed_after("Expr.sort_by", json!({ "by": no_column() })),
        ),
        (
            "when(exclude('^.*$')).then(element().sum())",
            when(no_column(), summed(), Some(integer_literal(0))),
        ),
        (
            "corr(exclude('^.*$'), element())",
            root("polars.corr", json!({ "a": no_column(), "b": element() })),
        ),
        (
            "element().list.eval(exclude('^.*$')).sum()",
            body(
                evaluating(
                    body(the_element(), Vec::new()),
                    "Expr.list.eval",
                    no_column(),
                ),
                Vec::new(),
            ),
        ),
        (
            "element().struct.field('^z$').sum()",
            field(json!({ "name": { "field": "^z$" } })),
        ),
        (
            "element().struct.field('a', 'b').sum()",
            field(json!({ "name": { "field": "a" }, "more_names": { "fields": ["b"] } })),
        ),
        (
            "element().struct.unnest().sum()",
            summed_after("Expr.struct.unnest", json!({})),
        ),
        (
            "col('^z$')",
            root("polars.col", json!({ "name": named_columns(&["^z$"]) })),
        ),
        (
            "col('*')",
            root("polars.col", json!({ "name": named_columns(&["*"]) })),
        ),
        (
            "col([])",
            root("polars.col", json!({ "name": named_columns(&[]) })),
        ),
        (
            "col('k', 'l')",
            root(
                "polars.col",
                json!({
                    "name": named_columns(&["k"]),
                    "more_names": { "list": [named_columns(&["l"])] },
                }),
            ),
        ),
        (
            "element().sum() + exclude('k')",
            body(
                the_element(),
                vec![
                    method("Expr.sum"),
                    taking(
                        "Expr.add",
                        "other",
                        root(
                            "polars.exclude",
                            json!({ "columns": named_columns(&["k"]) }),
                        ),
                    ),
                ],
            ),
        ),
        (
            "element().sum() + all()",
            body(
                the_element(),
                vec![
                    method("Expr.sum"),
                    taking("Expr.add", "other", root("polars.all", json!({}))),
                ],
            ),
        ),
        (
            "first('^z$')",
            root(
                "polars.first",
                json!({ "columns": named_columns(&["^z$"]) }),
            ),
        ),
        (
            "first().exclude('k')",
            body(
                call("polars.first", json!({})),
                vec![call(
                    "Expr.exclude",
                    json!({ "columns": named_columns(&["k"]) }),
                )],
            ),
        ),
        (
            "nth(9, strict=False)",
            nth(
                json!({ "indices": { "list": [{ "integer": 9 }] }, "strict": { "boolean": false } }),
            ),
        ),
        ("nth()", nth(json!({ "indices": { "list": [] } }))),
    ];
    for (label, other) in others {
        let constant = beside_one("polars.coalesce", other);
        assert!(held(&in_a_group(aggregated(constant))), "{label}");
    }
    // Each function that takes any number of inputs drops one that is no column.
    for entry in [
        "polars.concat_list",
        "polars.list",
        "polars.sum_horizontal",
        "polars.min_horizontal",
        "polars.max_horizontal",
        "polars.struct",
        "polars.concat_str",
        "polars.concat_arr",
        "polars.any_horizontal",
        "polars.all_horizontal",
    ] {
        let constant = beside_one(entry, no_column());
        assert!(held(&in_a_group(aggregated(constant))), "{entry}");
    }
    let concatenated = body(
        literal(json!({ "list": [{ "integer": 1 }] })),
        vec![taking("Expr.list.concat", "other", no_column())],
    );
    assert!(held(&in_a_group(aggregated(concatenated))));
}

/// Nothing is dropped of a body that selects by one plain name or one index.
#[test]
fn a_body_that_polars_drops_no_part_of_is_not_held_back() {
    let summed = || body(the_element(), vec![method("Expr.sum")]);
    let multiplied = || body(the_element(), vec![method("Expr.product")]);
    assert!(held(&in_a_group(then(
        column("k"),
        [call(
            "Expr.cumulative_eval",
            json!({ "expr": multiplied() })
        )],
    ))));
    let others = [
        ("element().sum()", summed()),
        (
            "element().struct.field('a').sum()",
            summed_after("Expr.struct.field", json!({ "name": { "field": "a" } })),
        ),
        ("col('k')", column("k")),
        (
            "col('')",
            root("polars.col", json!({ "name": named_columns(&[""]) })),
        ),
        (
            "nth(0)",
            root(
                "polars.nth",
                json!({ "indices": { "list": [{ "integer": 0 }] } }),
            ),
        ),
        ("first()", root("polars.first", json!({}))),
        (
            "last('k')",
            root("polars.last", json!({ "columns": named_columns(&["k"]) })),
        ),
    ];
    for (label, other) in others {
        let varying = beside_one("polars.coalesce", other);
        assert!(!held(&in_a_group(aggregated(varying))), "{label}");
    }
    let listed = beside_one("polars.concat_list", element());
    assert!(!held(&in_a_group(aggregated(listed))));
}

#[test]
fn a_body_that_polars_can_make_of_no_value_of_the_sub_list_is_held_back() {
    let cases = [
        ("lit(1)", integer_literal(1)),
        (
            "lit(1).implode()",
            body(one(), vec![method("Expr.implode")]),
        ),
        ("lit(1).sort()", body(one(), vec![method("Expr.sort")])),
        // A key that only orders a value is no part of it.
        (
            "lit(1).top_k_by(element())",
            body(
                one(),
                vec![taking("Expr.top_k_by", "by", many(vec![the_element()]))],
            ),
        ),
        (
            "lit(1).bottom_k_by(element())",
            body(
                one(),
                vec![taking("Expr.bottom_k_by", "by", many(vec![the_element()]))],
            ),
        ),
        (
            "lit(1).over(order_by=element())",
            body(
                one(),
                vec![taking("Expr.over", "order_by", many(vec![the_element()]))],
            ),
        ),
        (
            "lit(1).sort_by(element().sum())",
            body(
                one(),
                vec![taking(
                    "Expr.sort_by",
                    "by",
                    many(vec![body(the_element(), vec![method("Expr.sum")])]),
                )],
            ),
        ),
        (
            "lit(1).sort_by(len())",
            body(
                one(),
                vec![taking(
                    "Expr.sort_by",
                    "by",
                    many(vec![body(method("polars.len"), Vec::new())]),
                )],
            ),
        ),
        (
            "lit(1) + lit(1)",
            body(one(), vec![taking("Expr.add", "other", integer_literal(1))]),
        ),
        (
            "len().lower_bound()",
            body(method("polars.len"), vec![method("Expr.lower_bound")]),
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
        // A comparison is held back whatever it is compared with.
        (
            "element() > 1",
            body(
                the_element(),
                vec![taking("Expr.gt", "other", integer_literal(1))],
            ),
        ),
        (
            "element().len().cast(Int64) > 0",
            body(
                the_element(),
                vec![
                    method("Expr.len"),
                    taking("Expr.cast", "dtype", json!({ "dtype": "Int64" })),
                    taking("Expr.gt", "other", integer_literal(0)),
                ],
            ),
        ),
        (
            "(element().sum() > 0) & lit(False)",
            body(
                the_element(),
                vec![
                    method("Expr.sum"),
                    taking("Expr.gt", "other", integer_literal(0)),
                    taking(
                        "Expr.and_",
                        "other",
                        body(literal(json!({ "boolean": false })), Vec::new()),
                    ),
                ],
            ),
        ),
        (
            "when(lit(True)).then(lit(1))",
            when(
                body(literal(json!({ "boolean": true })), Vec::new()),
                integer_literal(1),
                None,
            ),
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
    let aggregate = |entry: &str| body(the_element(), vec![method(entry)]);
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
            "struct(lit(1), element())",
            body(
                call(
                    "polars.struct",
                    json!({ "exprs": integer_literal(1), "more_exprs": many(vec![of_the_element()]) }),
                ),
                Vec::new(),
            ),
        ),
        // A comparison of two values that vary.
        (
            "element().len() > element().sum()",
            compared("Expr.len", "Expr.gt", aggregate("Expr.sum")),
        ),
        (
            "element().sum().is_between(element().min(), element().max())",
            between("Expr.sum", aggregate("Expr.min"), aggregate("Expr.max")),
        ),
        // An aggregation of a literal that Polars makes of a comparison.
        (
            "(element().sum() == null).sum()",
            body(
                the_element(),
                vec![
                    method("Expr.sum"),
                    taking("Expr.eq", "other", null()),
                    method("Expr.sum"),
                ],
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
            "when(lit(True)).then(lit(1)).otherwise(lit(1).sum())",
            when(
                body(literal(json!({ "boolean": true })), Vec::new()),
                integer_literal(1),
                Some(summed()),
            ),
        ),
        (
            "when(element().is_null()).then(lit(1))",
            when(
                body(the_element(), vec![method("Expr.is_null")]),
                integer_literal(1),
                None,
            ),
        ),
    ];
    for (label, varying) in cases {
        assert!(!held(&in_a_group(aggregated(varying))), "{label}");
    }
}

#[test]
fn a_constant_body_of_an_array_method_is_held_back() {
    for entry in ["Expr.arr.agg", "Expr.arr.eval"] {
        let item = evaluating(column("l"), entry, integer_literal(1));
        assert!(held(&in_a_group(item.clone())), "{entry} in a group");
        assert!(held(&selecting(over(item.clone()))), "{entry} in a window");
        assert!(!held(&selecting(item)), "{entry} in a select");
    }
}

#[test]
fn a_body_of_an_array_method_that_reads_the_element_is_not_held_back() {
    for entry in ["Expr.arr.agg", "Expr.arr.eval"] {
        let text = in_a_group(evaluating(column("l"), entry, element()));
        assert!(!held(&text), "{entry}");
    }
}

#[test]
fn a_body_of_another_method_is_not_held_back() {
    for entry in ["Expr.list.eval", "Expr.list.filter"] {
        let text = in_a_group(evaluating(column("l"), entry, integer_literal(1)));
        assert!(!held(&text), "{entry}");
    }
}

#[test]
fn a_text_that_cannot_be_read_and_may_name_the_method_is_held_back() {
    assert!(held("Expr.list.agg {"));
    assert!(held("Expr.arr.agg {"));
    assert!(held("Expr.arr.eval {"));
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

/// `k.cumulative_eval(body)` with `min_samples` as written, where it is.
fn accumulated(body: Value, min_samples: Option<i64>) -> Value {
    let mut arguments = json!({ "expr": body });
    if let Some(samples) = min_samples {
        arguments["min_samples"] = json!({ "integer": samples });
    }
    then(column("k"), [call("Expr.cumulative_eval", arguments)])
}

/// Polars gives one value of a constant body of `cumulative_eval` for the whole column at
/// `min_samples=0`. The guard holds such a body out of each group and window whatever
/// `min_samples` is.
#[test]
fn a_constant_body_of_cumulative_eval_is_held_back_in_a_group_at_each_min_samples() {
    for min_samples in [None, Some(0), Some(1), Some(2)] {
        let constant = || accumulated(integer_literal(1), min_samples);
        for (context, text) in [
            ("agg", in_a_group(constant())),
            ("over", selecting(over(constant()))),
            (
                "a body",
                selecting(evaluating(column("l"), "Expr.list.eval", constant())),
            ),
            (
                "the body of another",
                selecting(accumulated(
                    then(
                        element(),
                        [call(
                            "Expr.cumulative_eval",
                            json!({ "expr": integer_literal(1) }),
                        )],
                    ),
                    min_samples,
                )),
            ),
        ] {
            assert!(held(&text), "{context}, min_samples {min_samples:?}");
        }
        assert!(!held(&selecting(constant())), "min_samples {min_samples:?}");
    }
}

/// An aggregation of a constant gives one value for each sub-list, and still one value for the
/// whole column of `cumulative_eval`.
#[test]
fn an_aggregation_of_a_constant_is_constant_in_cumulative_eval_alone() {
    let aggregated_constants = || {
        [
            ("lit(1).sum()", body(one(), vec![method("Expr.sum")])),
            ("lit(1).first()", body(one(), vec![method("Expr.first")])),
            (
                "lit(1).sum().abs()",
                body(one(), vec![method("Expr.sum"), method("Expr.abs")]),
            ),
            (
                "lit(1) + lit(1).max()",
                body(
                    one(),
                    vec![taking(
                        "Expr.add",
                        "other",
                        body(one(), vec![method("Expr.max")]),
                    )],
                ),
            ),
            (
                "lit(1).dot(element())",
                body(one(), vec![taking("Expr.dot", "other", element())]),
            ),
            (
                "lit(1).over(element())",
                body(
                    one(),
                    vec![call(
                        "Expr.over",
                        json!({ "partition_by": many(vec![element()]) }),
                    )],
                ),
            ),
            (
                "lit(1).sum().over(element(), element())",
                body(
                    one(),
                    vec![
                        method("Expr.sum"),
                        call(
                            "Expr.over",
                            json!({
                                "partition_by": many(vec![element()]),
                                "more_exprs": many(vec![element()]),
                            }),
                        ),
                    ],
                ),
            ),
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
        ]
    };
    for (label, constant) in aggregated_constants() {
        assert!(
            held(&in_a_group(accumulated(constant.clone(), Some(0)))),
            "{label}"
        );
    }
    for (label, constant) in aggregated_constants() {
        // In a body of a list, the guard takes each for one value for each sub-list.
        let held_of_a_list = held(&in_a_group(aggregated(constant)));
        assert!(!held_of_a_list, "{label}");
    }
}

/// A body that reads the element, a column or `len` and aggregates it, or gives it row by row,
/// varies.
#[test]
fn a_body_of_cumulative_eval_that_reads_the_prefix_is_not_held_back() {
    let summed = body(the_element(), vec![method("Expr.sum")]);
    for (label, varying) in [
        ("element().sum()", summed.clone()),
        ("len()", body(method("polars.len"), Vec::new())),
        (
            "col('k').first()",
            body(
                call("polars.col", json!({ "name": { "columns": ["k"] } })),
                vec![method("Expr.first")],
            ),
        ),
        (
            "lit(1) + element().sum()",
            body(one(), vec![taking("Expr.add", "other", summed.clone())]),
        ),
        (
            "element().len().sum()",
            body(the_element(), vec![method("Expr.len"), method("Expr.sum")]),
        ),
    ] {
        assert!(!held(&in_a_group(accumulated(varying, Some(0)))), "{label}");
    }
}

/// Polars can read past the end of a buffer after `cumulative_eval` of a scalar that a group
/// evaluates, so the guard holds such a call, whatever its body reads.
#[test]
fn a_scalar_before_cumulative_eval_is_held_back_in_a_group() {
    let summed = || body(the_element(), vec![method("Expr.sum")]);
    let multiplied = || body(the_element(), vec![method("Expr.product")]);
    assert!(held(&in_a_group(then(
        column("k"),
        [call(
            "Expr.cumulative_eval",
            json!({ "expr": multiplied() })
        )],
    ))));
    let followed = |root: Value, methods: Vec<Value>| {
        let mut methods = methods;
        methods.push(call("Expr.cumulative_eval", json!({ "expr": summed() })));
        expression_from(root, methods)
    };
    let k = || call("polars.col", json!({ "name": { "columns": ["k"] } }));
    let five = || call("polars.lit", json!({ "value": { "integer": 5 } }));
    let added = |other: Value| taking("Expr.add", "other", other);
    let condition = |then: Value| {
        let when = call(
            "polars.when",
            json!({ "predicates": many(vec![column("k")]) }),
        );
        followed(
            when,
            vec![
                taking("When.then", "statement", then.clone()),
                taking("Then.otherwise", "statement", then),
            ],
        )
    };
    // `first` and `last` of names give one value of each column that they name, as a document
    // writes them: the names in a list.
    let of_names = |entry: &str| {
        call(
            entry,
            json!({ "columns": many(vec![named_columns(&["k"])]) }),
        )
    };
    let scalars = [
        ("first()", followed(k(), vec![method("Expr.first")])),
        ("first('k')", followed(of_names("polars.first"), Vec::new())),
        ("last('k')", followed(of_names("polars.last"), Vec::new())),
        (
            "sum().head(2)",
            followed(k(), vec![method("Expr.sum"), method("Expr.head")]),
        ),
        ("len()", followed(method("polars.len"), Vec::new())),
        ("implode()", followed(k(), vec![method("Expr.implode")])),
        (
            "upper_bound()",
            followed(k(), vec![method("Expr.upper_bound")]),
        ),
        (
            "lower_bound()",
            followed(k(), vec![method("Expr.lower_bound")]),
        ),
        ("a literal", followed(five(), Vec::new())),
        (
            "a connected value",
            followed(json!({ "input": "value" }), Vec::new()),
        ),
        (
            "first() plus a literal",
            followed(k(), vec![method("Expr.first"), added(integer_literal(1))]),
        ),
        (
            "a condition of a scalar",
            condition(body(k(), vec![method("Expr.first")])),
        ),
    ];
    for (label, item) in scalars {
        assert!(held(&in_a_group(item.clone())), "{label} in agg");
        assert!(held(&selecting(over(item.clone()))), "{label} in over");
        assert!(!held(&selecting(item)), "{label} in select");
    }
    // The element of a body is a scalar after a bound of it too.
    let of_a_bound = body(
        the_element(),
        vec![
            method("Expr.upper_bound"),
            call("Expr.cumulative_eval", json!({ "expr": summed() })),
        ],
    );
    assert!(
        held(&selecting(evaluating(
            column("l"),
            "Expr.list.eval",
            of_a_bound
        ))),
        "a bound of the element in a body"
    );
    // A column in a body is the value of the row.
    let of_a_row = evaluating(column("l"), "Expr.list.eval", followed(k(), Vec::new()));
    assert!(held(&selecting(of_a_row)), "a column in a body");
    let given = [
        ("a column", followed(k(), Vec::new())),
        (
            "the first column of the table",
            followed(call("polars.first", json!({})), Vec::new()),
        ),
        ("a running sum", followed(k(), vec![method("Expr.cum_sum")])),
        ("first() over k", {
            followed(
                k(),
                vec![
                    method("Expr.first"),
                    call(
                        "Expr.over",
                        json!({ "partition_by": many(vec![column("k")]) }),
                    ),
                ],
            )
        }),
        (
            "first() plus a column",
            followed(k(), vec![method("Expr.first"), added(column("k"))]),
        ),
        ("a condition of columns", condition(column("k"))),
    ];
    for (label, item) in given {
        assert!(!held(&in_a_group(item)), "{label}");
    }
    let of_the_element = evaluating(
        column("l"),
        "Expr.list.eval",
        followed(the_element(), Vec::new()),
    );
    assert!(!held(&selecting(of_the_element)), "the element in a body");
}

/// A body that runs a call on each group gives a `Null` column where no prefix is selected, which
/// Polars cannot put with the others of a group, so the guard holds it in a group and where a call
/// reads what it gives.
#[test]
fn a_body_of_cumulative_eval_that_can_lose_its_dtype_is_held_back_where_it_is_read() {
    let running = || {
        body(
            the_element(),
            vec![method("Expr.cum_sum"), method("Expr.last")],
        )
    };
    let summed = || body(the_element(), vec![method("Expr.sum")]);
    let multiplied = || body(the_element(), vec![method("Expr.product")]);
    assert!(held(&in_a_group(then(
        column("k"),
        [call(
            "Expr.cumulative_eval",
            json!({ "expr": multiplied() })
        )],
    ))));
    let accumulate = |held: Value| {
        then(
            column("k"),
            [call("Expr.cumulative_eval", json!({ "expr": held }))],
        )
    };
    for (context, text) in [
        ("agg", in_a_group(accumulate(running()))),
        ("over", selecting(over(accumulate(running())))),
        (
            "followed by a call",
            selecting(then(accumulate(running()), [call("Expr.sum", json!({}))])),
        ),
        (
            "an argument",
            selecting(then(
                column("k"),
                [taking("Expr.add", "other", accumulate(running()))],
            )),
        ),
        (
            "a predicate",
            document(vec![step(
                "s",
                "LazyFrame.filter",
                json!({ "predicates": many(vec![accumulate(running())]) }),
            )]),
        ),
    ] {
        assert!(held(&text), "{context}");
    }
    assert!(!held(&selecting(accumulate(running()))), "a select of it");
    for text in [
        in_a_group(accumulate(summed())),
        selecting(then(accumulate(summed()), [call("Expr.sum", json!({}))])),
    ] {
        assert!(!held(&text), "{text}");
    }
}

/// What the guard takes to keep the dtype of a body is on the list of the catalogue, each entry of
/// which a test of this package asks of Polars.
#[test]
fn what_the_guard_takes_to_keep_a_dtype_is_on_the_list_of_the_catalogue() {
    let of_aggregations = AGGREGATIONS
        .iter()
        .filter(|entry| !AGGREGATIONS_THAT_LOSE_A_DTYPE.contains(entry));
    for entry in KEEPS_ITS_DTYPE.iter().chain(of_aggregations) {
        assert!(
            dageist_catalog::CALLS_THAT_KEEP_A_DTYPE.contains(entry),
            "{entry}"
        );
    }
}

/// The partitions of a window make nothing vary in a body of `cumulative_eval`, those of
/// `more_exprs` among them. The guard holds such a body for its `over` too, so the judge of a
/// constant body is asked alone.
#[test]
fn a_second_partition_leaves_a_body_of_cumulative_eval_constant() {
    let partitioned = body(
        one(),
        vec![
            method("Expr.sum"),
            call(
                "Expr.over",
                json!({
                    "partition_by": many(vec![element()]),
                    "more_exprs": many(vec![element()]),
                }),
            ),
        ],
    );
    let given = json!({ "expr": partitioned });
    assert!(can_be_constant("Expr.cumulative_eval", &given));
    assert!(!can_be_constant("Expr.list.agg", &given));
}

/// The guard reads the parts of a condition alone: each a bare literal or a value for each element,
/// or each a bare literal or one aggregation of the element. It holds every other condition and
/// every `fill_nan` that a group evaluates.
#[test]
fn a_condition_of_parts_that_are_not_plainly_of_one_kind_is_held_back_in_a_group() {
    let when = |predicate: Value, statement: Value, other: Value| {
        body(
            call(
                "polars.when",
                json!({ "predicates": many(vec![predicate]) }),
            ),
            vec![
                taking("When.then", "statement", statement),
                taking("Then.otherwise", "statement", other),
                method("Expr.last"),
            ],
        )
    };
    let element = || body(the_element(), Vec::new());
    let each = |name: &str| body(the_element(), vec![method(name)]);
    let accumulate = |held: Value| {
        then(
            column("k"),
            [call("Expr.cumulative_eval", json!({ "expr": held }))],
        )
    };
    let beside_the_elements = |statement: Value| when(each("Expr.is_null"), statement, element());
    let of_a_literal = |methods: Vec<Value>| then(integer_literal(1), methods);
    let filled = body(
        the_element(),
        vec![
            taking("Expr.fill_nan", "value", each("Expr.first")),
            method("Expr.last"),
        ],
    );
    let constrained = body(
        call(
            "polars.when",
            json!({
                "predicates": many(vec![each("Expr.is_null")]),
                "constraints": { "pairs": [] },
            }),
        ),
        vec![
            taking("When.then", "statement", element()),
            method("Expr.last"),
        ],
    );
    let beside_the_maximum = body(
        the_element(),
        vec![taking("Expr.add", "other", each("Expr.max"))],
    );
    for (label, held_body) in [
        (
            "an aggregation beside the elements",
            beside_the_elements(each("Expr.max")),
        ),
        (
            "elements beside an aggregation",
            when(each("Expr.has_nulls"), each("Expr.abs"), each("Expr.max")),
        ),
        (
            "an ordering beside an aggregation",
            when(each("Expr.has_nulls"), each("Expr.sort"), each("Expr.max")),
        ),
        ("a column", beside_the_elements(column("k"))),
        (
            "an aggregation beside the elements in one part",
            beside_the_elements(beside_the_maximum),
        ),
        (
            "a shifted literal",
            beside_the_elements(of_a_literal(vec![method("Expr.shift")])),
        ),
        (
            "a value of a literal by its place",
            beside_the_elements(of_a_literal(vec![taking(
                "Expr.get",
                "index",
                integer_literal(0),
            )])),
        ),
        (
            "the sum of a range",
            beside_the_elements(body(
                call("polars.int_range", json!({ "end": integer_literal(3) })),
                vec![method("Expr.sum")],
            )),
        ),
        (
            "a correlation of literals",
            beside_the_elements(body(
                call(
                    "polars.corr",
                    json!({ "a": integer_literal(1), "b": integer_literal(2) }),
                ),
                Vec::new(),
            )),
        ),
        (
            "an aggregation that gather_every follows",
            beside_the_elements(body(
                the_element(),
                vec![
                    method("Expr.max"),
                    call("Expr.gather_every", json!({ "n": { "integer": 1 } })),
                ],
            )),
        ),
        ("fill_nan", filled),
        ("constraints", constrained),
        (
            "a connected input",
            beside_the_elements(
                json!({ "expression": { "root": { "input": "series" }, "methods": [] } }),
            ),
        ),
    ] {
        assert!(held(&in_a_group(accumulate(held_body))), "{label}");
    }
    let compared = body(
        the_element(),
        vec![taking("Expr.gt", "other", integer_literal(1))],
    );
    for (label, kept_body) in [
        (
            "the elements beside a literal",
            when(compared, element(), integer_literal(1)),
        ),
        (
            "one aggregation of the element in each part",
            when(each("Expr.has_nulls"), each("Expr.max"), each("Expr.min")),
        ),
    ] {
        assert!(!held(&in_a_group(accumulate(kept_body))), "{label}");
    }
}

/// `receiver.struct.eval(items)`.
fn struct_body(receiver: Value, items: Vec<Value>) -> Value {
    then(
        receiver,
        [call("Expr.struct.eval", json!({ "exprs": many(items) }))],
    )
}

/// `field(name)`, followed by `methods`.
fn field(methods: Vec<Value>) -> Value {
    expression_from(
        call(
            "polars.field",
            json!({ "name": { "list": [{ "field": "x" }] } }),
        ),
        methods,
    )
}

#[test]
fn an_item_of_a_struct_body_makes_no_body_vary() {
    // Polars computes what a struct body gives from the struct it follows, and drops an item that
    // no later call reads: a body after a literal struct is constant whatever its items read.
    for item in [
        field(vec![call("Expr.sum", json!({}))]),
        column("k"),
        element(),
    ] {
        let body = struct_body(integer_literal(1), vec![item.clone()]);
        let text = in_a_group(aggregated(body));
        assert!(is_in_a_group(&text), "{item}");
    }
    // The struct that the call follows decides it.
    let body = struct_body(element(), vec![integer_literal(1)]);
    assert!(!is_in_a_group(&in_a_group(aggregated(body))));
}
