//! The columns of the two tables that a predicate of `join_where` reads.

use crate::columns_of_both;

/// The names of the columns, or `None` where two take one name.
fn names(first: &[&str], second: &[&str], suffix: &str) -> Option<Vec<String>> {
    let held = |names: &[&str]| {
        names
            .iter()
            .map(|name| ((*name).to_owned(), ()))
            .collect::<Vec<_>>()
    };
    columns_of_both(held(first), held(second), suffix)
        .map(|columns| columns.into_iter().map(|(name, ())| name).collect())
}

// The expected names are the schema that Python Polars 2.2.0 gives of
// `a.join_where(b, pl.lit(True), suffix=suffix).collect_schema().names()` for tables of these
// columns, and `None` is its `DuplicateError`.

#[test]
fn a_column_of_the_second_table_takes_the_suffix_only_where_the_first_table_has_its_name() {
    assert_eq!(
        names(&["a", "k"], &["k", "b"], "_right"),
        Some(vec!["a".into(), "k".into(), "k_right".into(), "b".into()])
    );
    assert_eq!(
        names(&["a", "k"], &["k", "a"], "_x"),
        Some(vec!["a".into(), "k".into(), "k_x".into(), "a_x".into()])
    );
    // A name that is a suffixed one of the first table's, and that the first table lacks, is kept.
    assert_eq!(
        names(&["a"], &["a_right"], "_right"),
        Some(vec!["a".into(), "a_right".into()])
    );
    assert_eq!(
        names(&["a"], &["b"], ""),
        Some(vec!["a".into(), "b".into()])
    );
    assert_eq!(names(&[], &["a"], "_right"), Some(vec!["a".into()]));
}

#[test]
fn two_columns_of_one_name_have_no_table() {
    assert_eq!(names(&["a"], &["a"], ""), None);
    assert_eq!(names(&["a", "a_right"], &["a"], "_right"), None);
    assert_eq!(names(&["a"], &["a", "a_right"], "_right"), None);
    assert_eq!(names(&["a"], &["a_right", "a"], "_right"), None);
}

#[test]
fn each_column_keeps_what_it_is_given_with() {
    let columns = columns_of_both(
        vec![("a".to_owned(), 1)],
        vec![("a".to_owned(), 2), ("b".to_owned(), 3)],
        "_right",
    );
    assert_eq!(
        columns,
        Some(vec![
            ("a".to_owned(), 1),
            ("a_right".to_owned(), 2),
            ("b".to_owned(), 3)
        ])
    );
}
