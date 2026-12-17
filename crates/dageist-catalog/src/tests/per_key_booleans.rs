use dageist_engine_contract::{Call, NamedArgument, Rule, Value};

use crate::call::{key_count, per_key_booleans_refused};
use crate::entry;

fn expression(name: &str) -> Value {
    Value::List(vec![Value::String(name.to_owned())])
}

fn booleans(items: &[Option<bool>]) -> Value {
    Value::List(items.iter().copied().map(Value::Boolean).collect())
}

fn refused(
    id: &'static str,
    arguments: Vec<NamedArgument>,
) -> Option<(&'static str, Rule, String)> {
    let call = Call::from_parts(id, arguments);
    per_key_booleans_refused(&call, entry(id).expect("an entry"))
}

fn keys(count: usize) -> Value {
    Value::List(
        (0..count)
            .map(|at| Value::String(format!("k{at}")))
            .collect(),
    )
}

#[test]
fn a_list_of_booleans_of_the_length_of_the_keys_is_not_refused() {
    for (id, keys_parameter, per_key_booleans_parameter) in [
        ("Expr.top_k_by", "by", "reverse"),
        ("Expr.bottom_k_by", "by", "reverse"),
        ("LazyFrame.top_k", "by", "reverse"),
        ("LazyFrame.bottom_k", "by", "reverse"),
        ("LazyFrame.sort", "by", "descending"),
        ("LazyFrame.sort", "by", "nulls_last"),
    ] {
        for count in 1..4 {
            let booleans = booleans(&vec![Some(true); count]);
            let arguments = vec![
                NamedArgument::new(keys_parameter, keys(count)),
                NamedArgument::new(per_key_booleans_parameter, booleans),
            ];
            assert_eq!(
                refused(id, arguments),
                None,
                "{id} {per_key_booleans_parameter} {count}"
            );
        }
    }
}

#[test]
fn a_list_of_another_length_is_refused_in_the_words_of_python() {
    let (parameter, rule, said) = refused(
        "Expr.top_k_by",
        vec![
            NamedArgument::new("by", keys(2)),
            NamedArgument::new("reverse", booleans(&[Some(true)])),
        ],
    )
    .expect("refused");
    assert_eq!(parameter, "reverse");
    assert_eq!(rule, Rule::KeyFlagsAreOneForEachKey);
    assert_eq!(
        said,
        "the length of `reverse` (1) does not match the length of `by` (2)"
    );
    let (parameter, _, said) = refused(
        "LazyFrame.sort",
        vec![
            NamedArgument::new("by", keys(1)),
            NamedArgument::new(
                "nulls_last",
                booleans(&[Some(true), Some(false), Some(true)]),
            ),
        ],
    )
    .expect("refused");
    assert_eq!(parameter, "nulls_last");
    assert_eq!(
        said,
        "the length of `nulls_last` (3) does not match the length of `by` (1)"
    );
}

#[test]
fn a_boolean_that_is_not_set_is_refused_in_the_words_of_python() {
    let (_, rule, said) = refused(
        "LazyFrame.bottom_k",
        vec![
            NamedArgument::new("by", keys(2)),
            NamedArgument::new("reverse", booleans(&[Some(true), None])),
        ],
    )
    .expect("refused");
    assert_eq!(rule, Rule::KeyFlagsAreOneForEachKey);
    assert_eq!(said, "'None' is not an instance of 'bool'");
}

#[test]
fn the_keys_of_a_starred_parameter_count_with_the_one_before_it() {
    let call = Call::from_parts(
        "polars.arg_sort_by",
        vec![
            NamedArgument::new("exprs", Value::String("a".to_owned())),
            NamedArgument::new("more_exprs", expression("b")),
        ],
    );
    let entry = entry("polars.arg_sort_by").expect("an entry");
    assert_eq!(key_count(&call, entry, "exprs"), 2);
    let two = refused(
        "polars.arg_sort_by",
        vec![
            NamedArgument::new("exprs", Value::String("a".to_owned())),
            NamedArgument::new("more_exprs", expression("b")),
            NamedArgument::new("descending", booleans(&[Some(true), Some(false)])),
        ],
    );
    assert_eq!(two, None);
    let three = refused(
        "polars.arg_sort_by",
        vec![
            NamedArgument::new("exprs", Value::String("a".to_owned())),
            NamedArgument::new("more_exprs", expression("b")),
            NamedArgument::new("descending", booleans(&[Some(true); 3])),
        ],
    )
    .expect("refused");
    assert_eq!(three.0, "descending");
}

#[test]
fn one_boolean_and_an_entry_without_booleans_for_each_key_are_never_refused() {
    assert_eq!(
        refused(
            "Expr.top_k_by",
            vec![
                NamedArgument::new("by", keys(2)),
                NamedArgument::new("reverse", Value::Boolean(Some(true))),
            ]
        ),
        None
    );
    assert_eq!(refused("Expr.sum", vec![]), None);
}
