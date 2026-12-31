//! The planned heights of bodies, written by hand from how `aexpr_projection_height` of
//! `polars-plan` combines them. The grid `array-body-heights` of the harness holds the fact of
//! each call to Polars.

use dageist_engine_contract::{Call, Expression, NamedArgument, Root, Value};

use super::{Height, SELECTIONS, call_height, planned_height};
use crate::{EntryKind, entries};

fn call(entry: &'static str, arguments: Vec<(&str, Value)>) -> Call {
    Call::from_parts(
        entry,
        arguments
            .into_iter()
            .map(|(name, value)| NamedArgument::new(name, value))
            .collect(),
    )
}

fn expression(root: Call, methods: Vec<Call>) -> Expression {
    Expression::from_parts(Root::Call(root), methods)
}

fn element() -> Expression {
    expression(call("polars.element", vec![]), vec![])
}

fn column(name: &str) -> Expression {
    let columns = Value::Columns(vec![name.to_owned()]);
    expression(call("polars.col", vec![("name", columns)]), vec![])
}

fn then(value: &Expression, method: Call) -> Expression {
    let mut methods = value.methods().to_vec();
    methods.push(method);
    Expression::from_parts(value.root().clone(), methods)
}

fn of(value: Expression) -> Value {
    Value::Expression(value)
}

fn height(body: &Expression) -> Height {
    planned_height(body, &|name| name == "list")
}

#[test]
fn every_method_and_function_and_condition_has_a_height() {
    for entry in entries() {
        let expression_call = matches!(
            entry.kind(),
            EntryKind::Expression
                | EntryKind::Function
                | EntryKind::Condition
                | EntryKind::ConditionStep
                | EntryKind::ConditionEnd
        );
        let id = entry.id().as_str();
        assert_eq!(
            call_height(id).is_some() || SELECTIONS.contains(&id),
            expression_call,
            "{id}"
        );
    }
}

#[test]
fn two_heights_combine_as_polars_zips_them() {
    use Height::{Column, Range, Scalar, Unknown};
    let held = [
        (Scalar, Column, Column),
        (Scalar, Range, Range),
        (Scalar, Unknown, Unknown),
        (Range, Column, Column),
        (Range, Unknown, Range),
        (Unknown, Column, Unknown),
        (Column, Column, Column),
        (Range, Range, Range),
        (Unknown, Unknown, Unknown),
    ];
    for (first, second, given) in held {
        assert_eq!(first.zip_with(second), given, "{first:?} {second:?}");
        assert_eq!(second.zip_with(first), given, "{second:?} {first:?}");
    }
}

#[test]
fn a_column_is_one_value_and_an_element_as_many_as_the_elements() {
    assert_eq!(height(&element()), Height::Column);
    assert_eq!(height(&column("n")), Height::Scalar);
    // `col("")`, `first()` and `nth(0)` are the elements.
    assert_eq!(height(&column("")), Height::Column);
    let first = expression(call("polars.first", vec![]), vec![]);
    assert_eq!(height(&first), Height::Column);
    // An `exclude` after it reads the column instead.
    let excluded = then(&first, call("Expr.exclude", vec![]));
    assert_eq!(height(&excluded), Height::Scalar);
    // `first` of names is no element: it is one value of each column that it names.
    let named = Value::List(vec![Value::Columns(vec!["n".to_owned()])]);
    let first_of_names = expression(call("polars.first", vec![("columns", named)]), vec![]);
    assert_eq!(height(&first_of_names), Height::Scalar);
    let last = expression(call("polars.last", vec![]), vec![]);
    assert_eq!(height(&last), Height::Scalar);
    let listed = Expression::from_parts(Root::Input("list".to_owned()), vec![]);
    assert_eq!(height(&listed), Height::Range);
    let value = Expression::from_parts(Root::Input("value".to_owned()), vec![]);
    assert_eq!(height(&value), Height::Scalar);
}

#[test]
fn a_call_combines_the_heights_as_its_fact_says() {
    let summed = then(&element(), call("Expr.sum", vec![]));
    assert_eq!(height(&summed), Height::Scalar);
    let added = |other: Expression| call("Expr.add", vec![("other", of(other))]);
    assert_eq!(
        height(&then(&element(), added(summed.clone()))),
        Height::Column
    );
    let head = then(&element(), call("Expr.head", vec![]));
    assert_eq!(height(&head), Height::Unknown);
    assert_eq!(
        height(&then(&element(), added(head.clone()))),
        Height::Unknown
    );
    let range = expression(call("polars.int_range", vec![]), vec![]);
    assert_eq!(height(&range), Height::Range);
    assert_eq!(height(&then(&range, added(head.clone()))), Height::Range);
    assert_eq!(height(&then(&range, added(element()))), Height::Column);
    // `gather` has the height of its indices, whatever it takes them from.
    let gathered = |indices: Expression| {
        let gather = call("Expr.gather", vec![("indices", of(indices))]);
        height(&then(&summed, gather))
    };
    assert_eq!(gathered(element()), Height::Column);
    assert_eq!(gathered(range.clone()), Height::Range);
    assert_eq!(gathered(summed.clone()), Height::Unknown);
    // `replace` has the height of its value alone, and `replace_strict` that of its default too.
    let replaced = call("Expr.replace", vec![("old", of(element()))]);
    assert_eq!(height(&then(&summed, replaced)), Height::Scalar);
    let strict = call("Expr.replace_strict", vec![("default", of(element()))]);
    assert_eq!(height(&then(&summed, strict)), Height::Column);
    let quantile = call("Expr.approx_quantile", vec![("quantile", of(head))]);
    assert_eq!(height(&then(&element(), quantile)), Height::Unknown);
    let dropped = call(
        "Expr.diff",
        vec![("null_behavior", Value::Choice("drop".to_owned()))],
    );
    assert_eq!(height(&then(&element(), dropped)), Height::Unknown);
    let exploded = call(
        "Expr.over",
        vec![("mapping_strategy", Value::Choice("explode".to_owned()))],
    );
    assert_eq!(height(&then(&element(), exploded)), Height::Unknown);
    let over = call("Expr.over", vec![("partition_by", of(element()))]);
    assert_eq!(height(&then(&summed, over)), Height::Column);
    let sorted = call("polars.arg_sort_by", vec![("exprs", of(summed))]);
    assert_eq!(height(&expression(sorted, vec![])), Height::Range);
}
