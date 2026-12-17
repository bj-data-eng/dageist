//! The columns a function picks by their index in the table: the first, the last, and those at the
//! indices `nth` counts, which Polars reads against the schema of the table the expression is
//! resolved against.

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
    /// In a pivot's aggregate, the values the pivot aggregates: Polars takes `first()` and `nth(0)`,
    /// `strict` set or not, there as it takes `element()`.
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
fn names_given(start: &Call) -> Vec<String> {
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
    if let Some(Value::Many(items)) = start.argument("columns") {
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

/// What the function `start` picks of the table `schema`, where it is `first`, `last` or `nth`, and
/// `None` where it is another function. `in_a_pivot` says that it stands in a pivot's aggregate,
/// where Polars takes `first()` and `nth(0)`, `strict` set or not, as it takes `element()`, the
/// values of a group, and refuses every other form of these functions.
pub(super) fn picked(start: &Call, schema: Option<&Schema>, in_a_pivot: bool) -> Option<Picked> {
    if in_a_pivot && is_by_index(start.entry_id()) {
        let element = match start.entry_id() {
            "polars.first" => names_given(start).is_empty(),
            "polars.nth" => {
                matches!(start.argument("indices"), Some(Value::Many(items))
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
    let indices: Vec<i64> = match start.entry_id() {
        "polars.first" | "polars.last" => {
            let names = names_given(start);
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
            vec![if start.entry_id() == "polars.first" {
                0
            } else {
                -1
            }]
        }
        // The indices are integers, as admission holds them to be.
        "polars.nth" => match start.argument("indices") {
            Some(Value::Many(items)) => items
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
    let strict = !matches!(start.argument("strict"), Some(Value::Boolean(Some(false))));
    let Some(schema) = schema else {
        return Some(Picked::Unknown);
    };
    let mut columns = Vec::with_capacity(indices.len());
    for index in indices {
        match at(index, schema.len()) {
            Some(found) => columns.push(schema.fields()[found].name().to_owned()),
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
pub(super) fn is_a_value_of_named_columns(start: &Call) -> bool {
    matches!(start.entry_id(), "polars.first" | "polars.last") && !names_given(start).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dageist_engine_contract::{Dtype, Field, Given};

    fn table() -> Schema {
        Schema::try_from_fields(
            ["a", "b", "c"]
                .map(|name| Field::new(name, Dtype::Int64))
                .to_vec(),
        )
        .expect("three names")
    }

    fn call(entry: &str, arguments: Vec<(&str, Value)>) -> Call {
        let given = arguments
            .into_iter()
            .map(|(name, value)| Given::new(name, value))
            .collect();
        Call::from_parts(entry.to_owned(), given)
    }

    fn indices(indices: &[i64]) -> Value {
        Value::Many(indices.iter().copied().map(Value::Integer).collect())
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
        for start in [&first, &last] {
            assert!(matches!(
                picked(start, Some(&empty), false),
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
                    Value::Many(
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
        for start in [
            call("polars.last", vec![]),
            nth(&[1], None),
            nth(&[0, 1], None),
            nth(&[-3], None),
            nth(&[], None),
        ] {
            assert_eq!(
                picked(&start, Some(&table), true),
                Some(Picked::ReadsAColumn),
                "{start:?}"
            );
        }
        assert_eq!(
            picked(&call("polars.col", vec![]), Some(&table), true),
            None
        );
    }
}
