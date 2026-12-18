//! The `str` methods that match many patterns at once, built through the catalogue and
//! executed on a table of strings. The expected values are what Python Polars 2.2.0 gives of the
//! same calls, written here by hand, on rows where each option makes a difference: the match that
//! ends first against the one that starts first, the case of ASCII letters, and matches that
//! overlap.

use polars::prelude::{DataFrame, DataType, IntoLazy, col, df};

use crate::catalog::{Argument, Arguments};
use dageist_engine_contract::BuildError;

use super::build::{boolean, dtype_of, expression_arg, function, many, method, run, string};

fn table() -> DataFrame {
    df!("t" => [Some("abc"), Some("xAbcx"), Some("ABc a"), None, Some("cab")]).expect("a table")
}

/// A list literal of strings, as `pl.lit` of it, with a null where `None` is given.
fn strings(items: &[Option<&str>]) -> Argument {
    let items = items
        .iter()
        .map(|item| item.map_or(Argument::Boolean(None), string))
        .collect();
    let list = function("polars.lit", &Arguments::new().with("value", many(items)))
        .expect("the list builds");
    expression_arg(list)
}

fn words(items: &[&str]) -> Argument {
    strings(&items.iter().map(|item| Some(*item)).collect::<Vec<_>>())
}

fn given(patterns: &Argument, options: &[(&'static str, bool)]) -> Arguments {
    options.iter().fold(
        Arguments::new().with("patterns", patterns.clone()),
        |arguments, (name, value)| arguments.with(name, boolean(*value)),
    )
}

fn ask(id: &str, arguments: &Arguments) -> polars::prelude::Column {
    let built = method(id, col("t"), arguments).expect("the method builds");
    run(table().lazy().select([built.alias("out")]))
        .column("out")
        .expect("a column")
        .clone()
}

fn booleans(id: &str, arguments: &Arguments) -> Vec<Option<bool>> {
    ask(id, arguments).bool().expect("flags").iter().collect()
}

fn offsets(id: &str, arguments: &Arguments) -> Vec<Option<Vec<Option<u32>>>> {
    ask(id, arguments)
        .list()
        .expect("lists")
        .amortized_iter()
        .map(|row| {
            row.map(|row| {
                row.as_ref()
                    .u32()
                    .expect("offsets")
                    .iter()
                    .collect::<Vec<_>>()
            })
        })
        .collect()
}

fn found(id: &str, arguments: &Arguments) -> Vec<Option<Vec<String>>> {
    ask(id, arguments)
        .list()
        .expect("lists")
        .amortized_iter()
        .map(|row| {
            row.map(|row| {
                row.as_ref()
                    .str()
                    .expect("a string")
                    .iter()
                    .map(|item| item.expect("a string").to_owned())
                    .collect::<Vec<_>>()
            })
        })
        .collect()
}

fn replaced(arguments: &Arguments) -> Vec<Option<String>> {
    ask("Expr.str.replace_many", arguments)
        .str()
        .expect("a string")
        .iter()
        .map(|item| item.map(str::to_owned))
        .collect()
}

fn integer_values(values: &[u32]) -> Option<Vec<Option<u32>>> {
    Some(values.iter().copied().map(Some).collect())
}

fn all(values: &[&str]) -> Option<Vec<String>> {
    Some(values.iter().map(|value| (*value).to_owned()).collect())
}

fn replacing(patterns: &[&str], with: &Argument, options: &[(&'static str, bool)]) -> Arguments {
    options.iter().fold(
        Arguments::new()
            .with("patterns", words(patterns))
            .with("replace_with", with.clone()),
        |arguments, (name, value)| arguments.with(name, boolean(*value)),
    )
}

// pl.col("t").str.contains_any(["ab", "zz"]) gives [True, False, False, None, True], and with
// ascii_case_insensitive=True [True, True, True, None, True]
#[test]
fn contains_any_tests_for_any_of_the_strings_and_reads_the_case_as_asked() {
    let patterns = words(&["ab", "zz"]);
    assert_eq!(
        booleans("Expr.str.contains_any", &given(&patterns, &[])),
        vec![Some(true), Some(false), Some(false), None, Some(true)]
    );
    assert_eq!(
        booleans(
            "Expr.str.contains_any",
            &given(&patterns, &[("ascii_case_insensitive", true)])
        ),
        vec![Some(true), Some(true), Some(true), None, Some(true)]
    );
}

// pl.col("t").str.find_many(["ab", "a"]) gives [[0], [], [4], None, [1]]; with
// ascii_case_insensitive=True, [[0], [1], [0, 4], None, [1]]; with overlapping=True,
// [[0, 0], [], [4], None, [1, 1]]; with both, [[0, 0], [1, 1], [0, 0, 4], None, [1, 1]]
#[test]
fn find_many_gives_the_offsets_of_the_matches_as_asked() {
    let patterns = words(&["ab", "a"]);
    let id = "Expr.str.find_many";
    assert_eq!(
        offsets(id, &given(&patterns, &[])),
        vec![
            integer_values(&[0]),
            integer_values(&[]),
            integer_values(&[4]),
            None,
            integer_values(&[1])
        ]
    );
    assert_eq!(
        offsets(id, &given(&patterns, &[("ascii_case_insensitive", true)])),
        vec![
            integer_values(&[0]),
            integer_values(&[1]),
            integer_values(&[0, 4]),
            None,
            integer_values(&[1])
        ]
    );
    assert_eq!(
        offsets(id, &given(&patterns, &[("overlapping", true)])),
        vec![
            integer_values(&[0, 0]),
            integer_values(&[]),
            integer_values(&[4]),
            None,
            integer_values(&[1, 1])
        ]
    );
    assert_eq!(
        offsets(
            id,
            &given(
                &patterns,
                &[("ascii_case_insensitive", true), ("overlapping", true)]
            )
        ),
        vec![
            integer_values(&[0, 0]),
            integer_values(&[1, 1]),
            integer_values(&[0, 0, 4]),
            None,
            integer_values(&[1, 1])
        ]
    );
}

// pl.col("t").str.find_many(["b", "abc"]) gives [[1], [2], [], None, [2]], where "b" ends before "abc"
// does; with leftmost=True, [[0], [2], [], None, [2]], where "abc" starts first; with
// ascii_case_insensitive=True, [[1], [2], [1], None, [2]]; with both, [[0], [1], [0], None, [2]];
// with overlapping=True, [[1, 0], [2], [], None, [2]]
#[test]
fn find_many_gives_the_offset_of_the_match_that_starts_first_where_leftmost_is_set() {
    let patterns = words(&["b", "abc"]);
    let id = "Expr.str.find_many";
    assert_eq!(
        offsets(id, &given(&patterns, &[])),
        vec![
            integer_values(&[1]),
            integer_values(&[2]),
            integer_values(&[]),
            None,
            integer_values(&[2])
        ]
    );
    assert_eq!(
        offsets(id, &given(&patterns, &[("leftmost", true)])),
        vec![
            integer_values(&[0]),
            integer_values(&[2]),
            integer_values(&[]),
            None,
            integer_values(&[2])
        ]
    );
    assert_eq!(
        offsets(id, &given(&patterns, &[("ascii_case_insensitive", true)])),
        vec![
            integer_values(&[1]),
            integer_values(&[2]),
            integer_values(&[1]),
            None,
            integer_values(&[2])
        ]
    );
    assert_eq!(
        offsets(
            id,
            &given(
                &patterns,
                &[("ascii_case_insensitive", true), ("leftmost", true)]
            )
        ),
        vec![
            integer_values(&[0]),
            integer_values(&[1]),
            integer_values(&[0]),
            None,
            integer_values(&[2])
        ]
    );
    assert_eq!(
        offsets(id, &given(&patterns, &[("overlapping", true)])),
        vec![
            integer_values(&[1, 0]),
            integer_values(&[2]),
            integer_values(&[]),
            None,
            integer_values(&[2])
        ]
    );
}

// pl.col("t").str.extract_many(["ab", "a"]) gives [["a"], [], ["a"], None, ["a"]]; with
// leftmost=True, [["ab"], [], ["a"], None, ["ab"]]; with ascii_case_insensitive=True,
// [["a"], ["A"], ["A", "a"], None, ["a"]]; with overlapping=True,
// [["a", "ab"], [], ["a"], None, ["a", "ab"]]; with ascii_case_insensitive=True and leftmost=True,
// [["ab"], ["Ab"], ["AB", "a"], None, ["ab"]]
#[test]
fn extract_many_gives_the_strings_found_as_asked() {
    let patterns = words(&["ab", "a"]);
    let id = "Expr.str.extract_many";
    assert_eq!(
        found(id, &given(&patterns, &[])),
        vec![all(&["a"]), all(&[]), all(&["a"]), None, all(&["a"])]
    );
    assert_eq!(
        found(id, &given(&patterns, &[("leftmost", true)])),
        vec![all(&["ab"]), all(&[]), all(&["a"]), None, all(&["ab"])]
    );
    assert_eq!(
        found(id, &given(&patterns, &[("ascii_case_insensitive", true)])),
        vec![
            all(&["a"]),
            all(&["A"]),
            all(&["A", "a"]),
            None,
            all(&["a"])
        ]
    );
    assert_eq!(
        found(id, &given(&patterns, &[("overlapping", true)])),
        vec![
            all(&["a", "ab"]),
            all(&[]),
            all(&["a"]),
            None,
            all(&["a", "ab"])
        ]
    );
    assert_eq!(
        found(
            id,
            &given(
                &patterns,
                &[("ascii_case_insensitive", true), ("leftmost", true)]
            )
        ),
        vec![
            all(&["ab"]),
            all(&["Ab"]),
            all(&["AB", "a"]),
            None,
            all(&["ab"])
        ]
    );
}

fn some(values: &[Option<&str>]) -> Vec<Option<String>> {
    values
        .iter()
        .map(|value| value.map(str::to_owned))
        .collect()
}

// pl.col("t").str.replace_many(["ab", "a"], ["1", "2"]) gives
// ["2bc", "xAbcx", "ABc 2", None, "c2b"]; with leftmost=True, ["1c", "xAbcx", "ABc 2", None, "c1"];
// with ascii_case_insensitive=True, ["2bc", "x2bcx", "2Bc 2", None, "c2b"]; with both,
// ["1c", "x1cx", "1c 2", None, "c1"]
#[test]
fn replace_many_replaces_the_strings_found_as_asked() {
    let with = words(&["1", "2"]);
    assert_eq!(
        replaced(&replacing(&["ab", "a"], &with, &[])),
        some(&[Some("2bc"), Some("xAbcx"), Some("ABc 2"), None, Some("c2b")])
    );
    assert_eq!(
        replaced(&replacing(&["ab", "a"], &with, &[("leftmost", true)])),
        some(&[Some("1c"), Some("xAbcx"), Some("ABc 2"), None, Some("c1")])
    );
    assert_eq!(
        replaced(&replacing(
            &["ab", "a"],
            &with,
            &[("ascii_case_insensitive", true)]
        )),
        some(&[Some("2bc"), Some("x2bcx"), Some("2Bc 2"), None, Some("c2b")])
    );
    assert_eq!(
        replaced(&replacing(
            &["ab", "a"],
            &with,
            &[("ascii_case_insensitive", true), ("leftmost", true)]
        )),
        some(&[Some("1c"), Some("x1cx"), Some("1c 2"), None, Some("c1")])
    );
}

// pl.col("t").str.replace_many(["ab", "a"], ["-"]) gives ["-bc", "xAbcx", "ABc -", None, "c-b"]:
// the one string of the list replaces each string found
#[test]
fn replace_many_replaces_every_string_by_the_one_string_of_a_list_of_one() {
    assert_eq!(
        replaced(&replacing(&["ab", "a"], &words(&["-"]), &[])),
        some(&[Some("-bc"), Some("xAbcx"), Some("ABc -"), None, Some("c-b")])
    );
}

// pl.col("t").str.replace_many(["ab"], pl.lit(None, dtype=pl.List(pl.String))) gives nulls
#[test]
fn replace_many_by_a_null_list_gives_nulls() {
    let null_list = function(
        "polars.lit",
        &Arguments::new()
            .with("value", Argument::Boolean(None))
            .with(
                "dtype",
                Argument::Dtype(DataType::List(Box::new(DataType::String))),
            ),
    )
    .expect("the null builds");
    assert_eq!(
        replaced(&replacing(&["ab"], &expression_arg(null_list), &[])),
        vec![None; 5]
    );
}

// pl.col("t").str.find_many(...) is a List(UInt32), extract_many a List(String), replace_many a
// String and contains_any a Boolean
#[test]
fn each_method_gives_the_dtype_python_gives_it() {
    let patterns = words(&["ab"]);
    let dtype = |id: &str, arguments: &Arguments| {
        dtype_of(&method(id, col("s"), arguments).expect("the method builds"))
    };
    assert_eq!(
        dtype("Expr.str.contains_any", &given(&patterns, &[])),
        DataType::Boolean
    );
    assert_eq!(
        dtype("Expr.str.find_many", &given(&patterns, &[])),
        DataType::List(Box::new(DataType::UInt32))
    );
    assert_eq!(
        dtype("Expr.str.extract_many", &given(&patterns, &[])),
        DataType::List(Box::new(DataType::String))
    );
    assert_eq!(
        dtype(
            "Expr.str.replace_many",
            &replacing(&["ab"], &words(&["-"]), &[])
        ),
        DataType::String
    );
}

// pl.col("t").str.find_many(["a"], overlapping=True, leftmost=True) raises "can not match
// overlapping patterns when leftmost == True" before Polars is asked
#[test]
fn matches_that_overlap_are_not_asked_for_with_the_one_that_starts_first() {
    for id in ["Expr.str.find_many", "Expr.str.extract_many"] {
        let arguments = given(&words(&["a"]), &[("overlapping", true), ("leftmost", true)]);
        let refused = method(id, col("t"), &arguments).expect_err("Python refuses the flags");
        assert!(
            matches!(&refused, BuildError::Rejected(_))
                && format!("{refused:?}").contains("overlapping patterns when leftmost"),
            "{id}: {refused:?}"
        );
    }
    // Each alone, and the others, build.
    let built = method(
        "Expr.str.find_many",
        col("t"),
        &given(&words(&["a"]), &[("leftmost", true)]),
    );
    assert!(built.is_ok());
}
