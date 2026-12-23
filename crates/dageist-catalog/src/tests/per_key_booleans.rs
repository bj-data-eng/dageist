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

fn set_sorted(
    column: &[&str],
    more: &[&str],
    given: &[(&'static str, Value)],
) -> Option<(&'static str, Rule, String)> {
    let names =
        |names: &[&str]| Value::Columns(names.iter().map(|name| (*name).to_owned()).collect());
    let mut arguments = vec![NamedArgument::new("column", names(column))];
    if !more.is_empty() {
        let each = more.iter().map(|name| names(&[name])).collect();
        arguments.push(NamedArgument::new("more_columns", Value::List(each)));
    }
    arguments.extend(
        given
            .iter()
            .map(|(parameter, value)| NamedArgument::new(*parameter, value.clone())),
    );
    refused("LazyFrame.set_sorted", arguments)
}

#[test]
fn set_sorted_compares_a_list_of_booleans_with_the_names_and_takes_a_list_of_one() {
    // Two names in `column` and one in `more_columns` are three columns.
    let three = booleans(&[Some(true), Some(false), Some(true)]);
    for given in [three, booleans(&[Some(true)]), Value::Boolean(Some(true))] {
        assert_eq!(
            set_sorted(&["a", "b"], &["c"], &[("descending", given.clone())]),
            None,
            "{given:?}"
        );
    }
    for length in [0, 2, 4] {
        let (parameter, rule, said) = set_sorted(
            &["a", "b"],
            &["c"],
            &[("nulls_last", booleans(&vec![Some(true); length]))],
        )
        .expect("refused");
        assert_eq!(parameter, "nulls_last", "{length}");
        assert_eq!(rule, Rule::KeyFlagsAreOneForEachKey);
        assert_eq!(
            said,
            "`set_sorted` expects the same amount of `columns` as `nulls_last` values."
        );
    }
    // No column takes a list of one or of none.
    for length in [0, 1] {
        let given = booleans(&vec![Some(true); length]);
        assert_eq!(
            set_sorted(&[], &[], &[("descending", given)]),
            None,
            "{length}"
        );
    }
    assert!(set_sorted(&[], &[], &[("descending", booleans(&[Some(true); 2]))]).is_some());
}

#[test]
fn set_sorted_refuses_an_unset_boolean_before_a_length_and_descending_before_nulls_last() {
    let long = booleans(&[Some(true); 3]);
    let (parameter, _, said) = set_sorted(
        &["a"],
        &[],
        &[
            ("descending", long.clone()),
            ("nulls_last", booleans(&[None])),
        ],
    )
    .expect("refused");
    assert_eq!(parameter, "nulls_last");
    assert_eq!(said, "'None' is not an instance of 'bool'");
    let (parameter, _, said) = set_sorted(
        &["a"],
        &[],
        &[("descending", long.clone()), ("nulls_last", long)],
    )
    .expect("refused");
    assert_eq!(parameter, "descending");
    assert_eq!(
        said,
        "`set_sorted` expects the same amount of `columns` as `descending` values."
    );
}

#[test]
fn sort_still_refuses_a_list_of_one_boolean_for_two_keys() {
    let (_, _, said) = refused(
        "LazyFrame.sort",
        vec![
            NamedArgument::new("by", keys(2)),
            NamedArgument::new("descending", booleans(&[Some(true)])),
        ],
    )
    .expect("refused");
    assert_eq!(
        said,
        "the length of `descending` (1) does not match the length of `by` (2)"
    );
}
