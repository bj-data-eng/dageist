//! The parts of a condition that the walk takes for of one kind, and those that it does not, where
//! no grid and no test of the harness writes the form: a connected list, which is a literal of
//! several values, and constraints.

use super::keeps_its_dtype;
use crate::is_given_a_constant_body;
use dageist_engine_contract::{Call, Expression, NamedArgument, Root, Value};

fn call(entry: &'static str, arguments: Vec<(&str, Value)>) -> Call {
    let given = arguments
        .into_iter()
        .map(|(name, value)| NamedArgument::new(name, value))
        .collect();
    Call::from_parts(entry, given)
}

fn root(entry: &'static str, arguments: Vec<(&str, Value)>) -> Expression {
    Expression::from_parts(Root::Call(call(entry, arguments)), Vec::new())
}

fn element() -> Expression {
    root("polars.element", Vec::new())
}

fn literal(value: Value) -> Expression {
    root("polars.lit", vec![("value", value)])
}

fn column(name: &str) -> Expression {
    root(
        "polars.col",
        vec![("name", Value::Columns(vec![name.to_owned()]))],
    )
}

/// `when(element().is_null()).then(value).otherwise(element())`.
fn condition(value: Expression, when: Vec<(&str, Value)>) -> Expression {
    let predicate = Expression::from_parts(
        element().root().clone(),
        vec![call("Expr.is_null", Vec::new())],
    );
    let mut given = vec![(
        "predicates",
        Value::List(vec![Value::Expression(predicate)]),
    )];
    given.extend(when);
    Expression::from_parts(
        Root::Call(call("polars.when", given)),
        vec![
            call("When.then", vec![("statement", Value::Expression(value))]),
            call(
                "Then.otherwise",
                vec![("statement", Value::Expression(element()))],
            ),
        ],
    )
}

#[test]
fn a_literal_of_one_value_and_a_connected_value_stand_beside_the_elements() {
    let is_a_list = |name: &str| name == "series";
    // Polars holds a list literal that a document writes as one value.
    for value in [
        literal(Value::Integer(1)),
        literal(Value::List(vec![Value::Integer(1), Value::Integer(2)])),
        Expression::from_parts(Root::Input("value".to_owned()), Vec::new()),
    ] {
        assert!(keeps_its_dtype(&condition(value, Vec::new()), &is_a_list));
    }
}

/// A connected list is a literal of as many values as it holds.
#[test]
fn a_connected_list_is_a_part_that_cannot_be_told() {
    let is_a_list = |name: &str| name == "series";
    let value = Expression::from_parts(Root::Input("series".to_owned()), Vec::new());
    assert!(!keeps_its_dtype(&condition(value, Vec::new()), &is_a_list));
}

/// `root` followed by each of `methods`.
fn then(root: Expression, methods: Vec<Call>) -> Expression {
    Expression::from_parts(root.root().clone(), methods)
}

/// Beside the elements, a part that reads nothing is a literal only where it is `lit` or a
/// connected value and calls that keep one, with literals alone.
#[test]
fn a_part_that_reads_nothing_is_a_literal_only_after_the_calls_that_keep_one() {
    let one = || literal(Value::Integer(1));
    let added = |other: Expression| {
        then(
            one(),
            vec![call("Expr.add", vec![("other", Value::Expression(other))])],
        )
    };
    let kept = |value: Expression| keeps_its_dtype(&condition(value, Vec::new()), &|_| false);
    assert!(kept(added(one())));
    for value in [
        then(one(), vec![call("Expr.shift", Vec::new())]),
        added(then(one(), vec![call("Expr.shift", Vec::new())])),
        root("polars.int_range", vec![("end", Value::Expression(one()))]),
    ] {
        assert!(!kept(value));
    }
}

/// A part that reads the prefix is told only where the planned heights say how Polars holds it,
/// and each call that needs a literal argument has one.
#[test]
fn a_part_that_reads_the_prefix_is_told_only_from_each_of_its_calls() {
    let kept = |value: Expression| keeps_its_dtype(&condition(value, Vec::new()), &|_| false);
    let length = root("polars.len", Vec::new());
    assert!(kept(root(
        "polars.int_range",
        vec![("end", Value::Expression(length))]
    )));
    let is_in = |other: Expression| {
        then(
            element(),
            vec![call(
                "Expr.is_in",
                vec![("other", Value::Expression(other))],
            )],
        )
    };
    assert!(kept(is_in(literal(Value::List(vec![Value::Integer(1)])))));
    assert!(!kept(is_in(element())));
    // A call of an unknown height after the aggregation leaves the part untold.
    let after = then(
        element(),
        vec![
            call("Expr.max", Vec::new()),
            call("Expr.unique", Vec::new()),
        ],
    );
    assert!(!kept(after));
}

/// `gather_every` of 2 or more gives `Null` values in place of the planned dtype where Polars runs
/// the body on no prefix, also before an aggregation, so no body holds the call.
#[test]
fn gather_every_is_no_call_of_a_body_that_keeps_its_dtype() {
    for n in [1, 2] {
        let body = then(
            element(),
            vec![
                call("Expr.gather_every", vec![("n", Value::Integer(n))]),
                call("Expr.sum", Vec::new()),
            ],
        );
        assert!(!keeps_its_dtype(&body, &|_| false), "{n}");
    }
}

/// A call of an unknown height leaves the part untold where no aggregation follows it: beside one
/// value of the prefix, `element().filter(..).sum()` stands and `element().drop_nulls()` does
/// not. An aggregation that Polars replaces by a literal, as `lower_bound`, does not tell it.
#[test]
fn a_call_of_an_unknown_height_leaves_a_part_untold_until_an_aggregation_follows() {
    let aggregated = |methods: Vec<Call>| then(element(), methods);
    let maximum = || call("Expr.max", Vec::new());
    let beside_one_value = |value: Expression| {
        let predicate = aggregated(vec![call("Expr.has_nulls", Vec::new())]);
        let predicates = Value::List(vec![Value::Expression(predicate)]);
        let body = Expression::from_parts(
            Root::Call(call("polars.when", vec![("predicates", predicates)])),
            vec![
                call("When.then", vec![("statement", Value::Expression(value))]),
                call(
                    "Then.otherwise",
                    vec![("statement", Value::Expression(aggregated(vec![maximum()])))],
                ),
            ],
        );
        keeps_its_dtype(&body, &|_| false)
    };
    assert!(beside_one_value(aggregated(vec![maximum()])));
    let distinct = || call("Expr.unique", Vec::new());
    let dropped = || call("Expr.drop_nulls", Vec::new());
    let positive = then(
        element(),
        vec![call(
            "Expr.gt",
            vec![("other", Value::Expression(literal(Value::Integer(0))))],
        )],
    );
    let filtered = call(
        "Expr.filter",
        vec![("predicates", Value::List(vec![Value::Expression(positive)]))],
    );
    let headed = call("Expr.head", vec![("n", Value::Integer(2))]);
    for methods in [
        vec![distinct(), maximum()],
        vec![dropped(), call("Expr.sum", Vec::new())],
        vec![filtered, call("Expr.sum", Vec::new())],
        vec![headed, maximum()],
        vec![dropped(), maximum(), call("Expr.abs", Vec::new())],
    ] {
        assert!(beside_one_value(aggregated(methods)));
    }
    for methods in [
        vec![dropped()],
        vec![distinct()],
        vec![maximum(), distinct()],
        vec![dropped(), call("Expr.lower_bound", Vec::new())],
    ] {
        assert!(!beside_one_value(aggregated(methods)));
    }
}

/// Polars takes another path for `bin_intervals` given a count and for `fill_null` with `min`,
/// `max` or `mean`, which gives `Null` values in place of the planned dtype on no prefix.
#[test]
fn a_form_that_takes_another_path_is_no_call_of_a_body_that_keeps_its_dtype() {
    let keeps = |method: Call| {
        let body = then(element(), vec![method, call("Expr.last", Vec::new())]);
        keeps_its_dtype(&body, &|_| false)
    };
    let binned = |intervals: Value| call("Expr.bin_intervals", vec![("intervals", intervals)]);
    assert!(keeps(binned(Value::List(vec![Value::Integer(1)]))));
    assert!(!keeps(binned(Value::Integer(2))));
    let filled = |word: &str| {
        let strategy = Value::Choice(word.to_owned());
        call("Expr.fill_null", vec![("strategy", strategy)])
    };
    for word in ["forward", "backward", "zero", "one"] {
        assert!(keeps(filled(word)), "{word}");
    }
    for word in ["min", "max", "mean"] {
        assert!(!keeps(filled(word)), "{word}");
    }
}

/// `first` given columns is the first value of a column and not the element, which the planned
/// height takes it for.
#[test]
fn first_given_columns_is_a_part_that_cannot_be_told() {
    let columns = Value::List(vec![Value::Columns(vec!["k".to_owned()])]);
    let value = root("polars.first", vec![("columns", columns)]);
    assert!(!keeps_its_dtype(&condition(value, Vec::new()), &|_| false));
    let element = root("polars.first", Vec::new());
    assert!(keeps_its_dtype(&condition(element, Vec::new()), &|_| false));
}

/// A constraint compares a column, which is one value for each prefix.
#[test]
fn a_constraint_is_one_value_for_each_prefix_beside_the_elements() {
    let constraints = vec![(
        "constraints",
        Value::Pairs(vec![(
            Value::Columns(vec!["k".to_owned()]),
            Value::Expression(literal(Value::Integer(1))),
        )]),
    )];
    let held = condition(literal(Value::Integer(1)), constraints);
    assert!(!keeps_its_dtype(&held, &|_| false));
}

/// A column that partitions a window, the first one or a further one, makes nothing of a body of
/// `cumulative_eval` vary. The walk refuses such a window for its column first, so the judge of a
/// constant body is asked alone.
#[test]
fn a_column_that_only_partitions_leaves_a_body_of_cumulative_eval_constant() {
    let columns = |name: &str| Value::List(vec![Value::Expression(column(name))]);
    let further = [("partition_by", columns("k")), ("more_exprs", columns("j"))];
    for given in [&further[..1], &further[..]] {
        let body = Expression::from_parts(
            literal(Value::Integer(1)).root().clone(),
            vec![
                call("Expr.sum", Vec::new()),
                call("Expr.over", given.to_vec()),
            ],
        );
        let accumulated = call(
            "Expr.cumulative_eval",
            vec![
                ("expr", Value::Expression(body)),
                ("min_samples", Value::Integer(0)),
            ],
        );
        assert!(is_given_a_constant_body(&accumulated), "{given:?}");
    }
}
