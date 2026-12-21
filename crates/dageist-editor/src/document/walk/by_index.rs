//! The columns that a function picks by their index in the table: the first, the last, and those at
//! the indices of `nth`. Polars reads them against the schema of the table that the expression is
//! resolved against.
//!
//! `first()` and `last()` select the first and the last column of the table. `nth(*indices,
//! strict)` selects the columns at the indices, in the order written, and counts from the end where
//! an index is negative. Given names, `first` and `last` are `col(*names).first()` and
//! `col(*names).last()`. The catalogue has `Expr.first` and `Expr.last` for these. The parameter
//! `columns` is in the signature and is built as Python builds it, but it is not offered.
//!
//! # What the walk reads
//!
//! Polars resolves the indices against the table that a step starts from. For the `right_on` of a
//! join it resolves them against the other table. The walk reads them against the schema it is
//! given.
//!
//! If an index picks one column, the walk gives the name and the dtype in full, as `col` of
//! that column does. If the indices pick several columns, the walk gives each its name in the order
//! written. It leaves the dtype of each column open, as it does for `col` of several names. If the
//! schema is unknown, the walk says so.
//!
//! An index can pick zero columns. `nth()` does so, and so does an index that `strict`, set to
//! false, leaves out. Polars makes no expression of it. The walk records that such a call gives no
//! expression.
//!
//! A call that is given such a call gives no expression either, and so does each call that follows
//! it. Some calls take the columns of all their inputs as their inputs, and these calls leave such
//! an input out. `gives_none_given` in `expressions.rs` states which calls do so.
//!
//! Polars refuses two indices that pick one column, such as `1` and `1` or `0` and `-3` of three
//! columns, with "duplicate column name". The walk leaves the dtype of the two columns open and
//! leaves the refusal to Polars. The walk does not look up a name that `first` or `last` is given.
//!
//! # Rules
//!
//! - `column-place-is-in-the-table`: `first` and `last` need a column. For a table of `n` columns,
//!   `nth` takes indices from `-n` to `n - 1`. If `strict` is false, it leaves out the other
//!   indices. Polars refuses an index that the table lacks, and `first()` of a table with no
//!   column, whatever the rows.
//! - `pivot-aggregate-reads-no-column`: a `pivot` aggregate reads its values with `pl.element()`,
//!   `first()` or `nth(0)`. Polars takes `first()` and `nth(0)` there as it takes `element()`,
//!   whether `strict` is set or not. It refuses each other form of `first`, `last` and `nth`. The
//!   walk gives `first()` and `nth(0)` the dtype of the column that the pivot takes its values
//!   from.
//!
//! The grids of `named_and_indexed.rs` hold each function to the names and dtypes that Polars
//! resolves. Their `Known` lines name each difference between the walk and Polars.

use dageist_engine_contract::{Call, Schema, Value};

/// What a function that selects columns by index picks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Picked {
    /// These columns, in the order the indices are written. A column two indices pick is named
    /// twice, which Polars refuses.
    Columns(Vec<String>),
    /// No column, for this reason: Polars refuses an index the table does not hold, whatever the
    /// rows.
    Refused(String),
    /// In a pivot's aggregate, the values the pivot aggregates: Polars takes `first()` and
    /// `nth(0)`, `strict` set or not, there as it takes `element()`.
    Element,
    /// In a pivot's aggregate, a column selected by its index or by its name, which Polars refuses.
    ReadsAColumn,
    /// The columns are not known: the table is not, or a name is a pattern.
    Unknown,
}

/// Whether `entry` selects columns by index: `first`, `last` and `nth`.
pub(super) fn is_by_index(entry: &str) -> bool {
    matches!(entry, "polars.first" | "polars.last" | "polars.nth")
}

/// The names `first` or `last` is given, which Python makes `col(*names).first()` of, in the order
/// written and once each, as Polars drops a name it has met.
fn names_given(root: &Call) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut take = |value: &Value| {
        if let Value::Columns(given) = value {
            for name in given {
                if !names.contains(name) {
                    names.push(name.clone());
                }
            }
        }
    };
    if let Some(Value::List(items)) = root.argument("columns") {
        items.iter().for_each(&mut take);
    }
    names
}

/// The column at `index` of a table of `width` columns, counted from the end where it is below
/// nothing, as Polars counts it: none where it is outside the table.
fn at(index: i64, width: usize) -> Option<usize> {
    if index >= 0 {
        usize::try_from(index).ok().filter(|index| *index < width)
    } else {
        width.checked_sub(usize::try_from(index.unsigned_abs()).ok()?)
    }
}

/// What the function `root` picks of the table `schema`, where it is `first`, `last` or `nth`, and
/// `None` where it is another function. `in_a_pivot` says that it stands in a pivot's aggregate,
/// where Polars takes `first()` and `nth(0)`, `strict` set or not, as it takes `element()`, the
/// values of a group, and refuses every other form of these functions.
pub(super) fn picked(root: &Call, schema: Option<&Schema>, in_a_pivot: bool) -> Option<Picked> {
    if in_a_pivot && is_by_index(root.entry_id()) {
        let element = match root.entry_id() {
            "polars.first" => names_given(root).is_empty(),
            "polars.nth" => {
                matches!(root.argument("indices"), Some(Value::List(items))
                    if matches!(items.as_slice(), [Value::Integer(0)]))
            }
            _ => false,
        };
        return Some(if element {
            Picked::Element
        } else {
            Picked::ReadsAColumn
        });
    }
    let indices: Vec<i64> = match root.entry_id() {
        "polars.first" | "polars.last" => {
            let names = names_given(root);
            if !names.is_empty() {
                // The first or the last value of the columns named, which `col` reads: a pattern
                // picks columns the walk does not read.
                return Some(
                    if names
                        .iter()
                        .any(|name| dageist_catalog::allowed::is_a_pattern(name))
                    {
                        Picked::Unknown
                    } else {
                        Picked::Columns(names)
                    },
                );
            }
            vec![if root.entry_id() == "polars.first" {
                0
            } else {
                -1
            }]
        }
        // The indices are integers, as admission holds them to be.
        "polars.nth" => match root.argument("indices") {
            Some(Value::List(items)) => items
                .iter()
                .filter_map(|item| match item {
                    Value::Integer(index) => Some(*index),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        },
        _ => return None,
    };
    let strict = !matches!(root.argument("strict"), Some(Value::Boolean(Some(false))));
    let Some(schema) = schema else {
        return Some(Picked::Unknown);
    };
    let mut columns = Vec::with_capacity(indices.len());
    for index in indices {
        match at(index, schema.len()) {
            Some(found) => columns.push(schema.columns()[found].name().to_owned()),
            None if strict => {
                return Some(Picked::Refused(format!(
                    "cannot get the {index}-th column when schema has {} columns",
                    schema.len()
                )));
            }
            None => {}
        }
    }
    Some(Picked::Columns(columns))
}

/// Whether the first call reads the first or the last value of the columns it names, which is one
/// value for each and not the column.
pub(super) fn is_a_value_of_named_columns(root: &Call) -> bool {
    matches!(root.entry_id(), "polars.first" | "polars.last") && !names_given(root).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dageist_engine_contract::{Dtype, Field, NamedArgument};

    fn table() -> Schema {
        Schema::try_from_columns(
            ["a", "b", "c"]
                .map(|name| Field::new(name, Dtype::Int64))
                .to_vec(),
        )
        .expect("three names")
    }

    fn call(entry: &str, arguments: Vec<(&str, Value)>) -> Call {
        let given = arguments
            .into_iter()
            .map(|(name, value)| NamedArgument::new(name, value))
            .collect();
        Call::from_parts(entry.to_owned(), given)
    }

    fn indices(indices: &[i64]) -> Value {
        Value::List(indices.iter().copied().map(Value::Integer).collect())
    }

    fn nth(indices_given: &[i64], strict: Option<bool>) -> Call {
        let mut arguments = vec![("indices", indices(indices_given))];
        if let Some(strict) = strict {
            arguments.push(("strict", Value::Boolean(Some(strict))));
        }
        call("polars.nth", arguments)
    }

    fn names(picked: Option<Picked>) -> Vec<String> {
        match picked {
            Some(Picked::Columns(names)) => names,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_index_counts_from_the_front_and_from_the_back() {
        let table = table();
        for (index, name) in [
            (0, "a"),
            (1, "b"),
            (2, "c"),
            (-1, "c"),
            (-2, "b"),
            (-3, "a"),
        ] {
            assert_eq!(
                names(picked(&nth(&[index], None), Some(&table), false)),
                [name],
                "{index}"
            );
        }
        assert_eq!(
            names(picked(&nth(&[-1, 0, 1], None), Some(&table), false)),
            ["c", "a", "b"]
        );
    }

    #[test]
    fn an_index_the_table_lacks_is_refused_where_strict_and_left_out_where_it_is_not() {
        let table = table();
        for index in [3, -4, i64::MAX, i64::MIN] {
            let refused = picked(&nth(&[0, index], None), Some(&table), false);
            assert_eq!(
                refused,
                Some(Picked::Refused(format!(
                    "cannot get the {index}-th column when schema has 3 columns"
                ))),
                "{index}"
            );
            assert_eq!(
                picked(&nth(&[0, index], Some(true)), Some(&table), false),
                refused
            );
            assert_eq!(
                names(picked(&nth(&[index, 1], Some(false)), Some(&table), false)),
                ["b"]
            );
        }
        // The first index that fails is the one said, in the order written.
        assert_eq!(
            picked(&nth(&[7, 9], None), Some(&table), false),
            Some(Picked::Refused(
                "cannot get the 7-th column when schema has 3 columns".to_owned()
            ))
        );
    }

    #[test]
    fn first_and_last_are_the_two_ends_and_a_table_of_no_column_has_none() {
        let table = table();
        let first = call("polars.first", vec![]);
        let last = call("polars.last", vec![]);
        assert_eq!(names(picked(&first, Some(&table), false)), ["a"]);
        assert_eq!(names(picked(&last, Some(&table), false)), ["c"]);
        let empty = Schema::default();
        for root in [&first, &last] {
            assert!(matches!(
                picked(root, Some(&empty), false),
                Some(Picked::Refused(_))
            ));
        }
        assert_eq!(picked(&first, None, false), Some(Picked::Unknown));
        assert_eq!(picked(&nth(&[], None), None, false), Some(Picked::Unknown));
        assert_eq!(
            names(picked(&nth(&[], None), Some(&table), false)),
            Vec::<String>::new()
        );
    }

    #[test]
    fn first_and_last_given_names_are_the_columns_named_once_each_and_a_pattern_is_not_read() {
        let table = table();
        let named = |entry: &str, names: &[&str]| {
            call(
                entry,
                vec![(
                    "columns",
                    Value::List(
                        names
                            .iter()
                            .map(|name| Value::Columns(vec![(*name).to_owned()]))
                            .collect(),
                    ),
                )],
            )
        };
        assert_eq!(
            names(picked(
                &named("polars.first", &["b", "a", "b"]),
                Some(&table),
                false
            )),
            ["b", "a"]
        );
        assert_eq!(
            picked(&named("polars.last", &["^a$"]), Some(&table), false),
            Some(Picked::Unknown)
        );
        assert!(is_a_value_of_named_columns(&named("polars.last", &["a"])));
        assert!(!is_a_value_of_named_columns(&call("polars.last", vec![])));
        assert!(!is_a_value_of_named_columns(&nth(&[0], None)));
    }

    #[test]
    fn a_pivots_aggregate_reads_first_and_the_zeroth_index_as_the_element_and_no_other_column() {
        let table = table();
        assert_eq!(
            picked(&call("polars.first", vec![]), Some(&table), true),
            Some(Picked::Element)
        );
        assert_eq!(
            picked(&nth(&[0], None), Some(&table), true),
            Some(Picked::Element)
        );
        assert_eq!(
            picked(&nth(&[0], Some(false)), Some(&table), true),
            Some(Picked::Element)
        );
        for root in [
            call("polars.last", vec![]),
            nth(&[1], None),
            nth(&[0, 1], None),
            nth(&[-3], None),
            nth(&[], None),
        ] {
            assert_eq!(
                picked(&root, Some(&table), true),
                Some(Picked::ReadsAColumn),
                "{root:?}"
            );
        }
        assert_eq!(
            picked(&call("polars.col", vec![]), Some(&table), true),
            None
        );
    }
}
