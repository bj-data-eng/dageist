//! `alias` and the methods of `name` built through the catalogue and run on small tables, against
//! the names and dtypes that Python Polars 2.2.0 gives the same calls, which are written here by
//! hand from running them there.

use polars::prelude::{DataFrame, DataType, Field, IntoLazy, StructChunked, col, df, lit};
use polars::prelude::{NamedFrom, Series};
use polars::series::IntoSeries;

use crate::catalog::{Argument, Arguments};
use dageist_engine_contract::BuildError;

use super::build::{boolean, method, no_arguments, run, schema, string};

fn given(name: &'static str, argument: Argument) -> Arguments {
    Arguments::new().with(name, argument)
}

/// The names of the columns the method `id`, given `arguments`, writes of the column `Ab`.
fn written(id: &str, arguments: &Arguments) -> Vec<String> {
    let frame = df!("Ab" => [1_i64, 2], "k" => [3_i64, 4]).unwrap();
    let expr = method(id, col("Ab"), arguments).expect("the method builds");
    super::build::names(frame.lazy().select([expr]))
}

fn named(id: &str, arguments: &Arguments) -> String {
    let names = written(id, arguments);
    assert_eq!(names.len(), 1, "{id} writes one column");
    names.into_iter().next().unwrap()
}

#[test]
fn alias_names_the_column_it_is_given_and_keeps_its_values() {
    let frame = df!("Ab" => [1_i64, 2]).unwrap();
    let expr = method("Expr.alias", col("Ab"), &given("name", string("q"))).unwrap();
    let out = run(frame.lazy().select([expr]));
    let names: Vec<&str> = out
        .get_column_names()
        .iter()
        .map(|name| name.as_str())
        .collect();
    assert_eq!(names, ["q"]);
    assert_eq!(
        out.column("q")
            .unwrap()
            .i64()
            .unwrap()
            .iter()
            .collect::<Vec<_>>(),
        [Some(1), Some(2)]
    );
    assert_eq!(named("Expr.alias", &given("name", string(""))), "");
}

#[test]
fn a_prefix_and_a_suffix_are_added_to_the_name() {
    assert_eq!(
        named("Expr.name.prefix", &given("prefix", string("p_"))),
        "p_Ab"
    );
    assert_eq!(
        named("Expr.name.suffix", &given("suffix", string("_s"))),
        "Ab_s"
    );
    assert_eq!(
        named("Expr.name.prefix", &given("prefix", string(""))),
        "Ab"
    );
}

#[test]
fn a_prefix_and_a_suffix_are_taken_off_once_and_only_where_the_name_has_them() {
    let strip_prefix =
        |prefix: &str| named("Expr.name.strip_prefix", &given("prefix", string(prefix)));
    let strip_suffix =
        |suffix: &str| named("Expr.name.strip_suffix", &given("suffix", string(suffix)));
    assert_eq!(strip_prefix("A"), "b");
    assert_eq!(strip_prefix(""), "Ab");
    assert_eq!(strip_prefix("Ab"), "");
    assert_eq!(strip_prefix("Abc"), "Ab");
    assert_eq!(strip_prefix("b"), "Ab");
    assert_eq!(strip_suffix("b"), "A");
    assert_eq!(strip_suffix(""), "Ab");
    assert_eq!(strip_suffix("Ab"), "");
    assert_eq!(strip_suffix("A"), "Ab");
}

#[test]
fn a_prefix_and_a_suffix_that_a_name_repeats_are_taken_off_once() {
    // The name is the column `Ab` aliased to a name that holds the affix twice: it goes once.
    let stripped = |id: &str, parameter: &'static str, string_given: &str, alias: &str| {
        let frame = df!("Ab" => [1_i64]).unwrap();
        let aliased = method("Expr.alias", col("Ab"), &given("name", string(alias))).unwrap();
        let expr = method(id, aliased, &given(parameter, string(string_given))).unwrap();
        let names = super::build::names(frame.lazy().select([expr]));
        assert_eq!(names.len(), 1, "{id} writes one column");
        names.into_iter().next().unwrap()
    };
    assert_eq!(
        stripped("Expr.name.strip_prefix", "prefix", "A", "AAb"),
        "Ab"
    );
    assert_eq!(
        stripped("Expr.name.strip_prefix", "prefix", "aa", "aaaab"),
        "aab"
    );
    assert_eq!(
        stripped("Expr.name.strip_suffix", "suffix", "b", "Abb"),
        "Ab"
    );
    assert_eq!(
        stripped("Expr.name.strip_suffix", "suffix", "bb", "Abbbb"),
        "Abb"
    );
}

#[test]
fn a_name_changes_its_case_by_characters_and_not_by_bytes() {
    let frame = df!("x" => [1_i64]).unwrap();
    let case = |id: &str| {
        let renamed = col("x").alias("ßÄ");
        let expr = method(id, renamed, &no_arguments()).unwrap();
        super::build::names(frame.clone().lazy().select([expr]))
    };
    assert_eq!(case("Expr.name.to_lowercase"), ["ßä"]);
    assert_eq!(case("Expr.name.to_uppercase"), ["SSÄ"]);
    assert_eq!(named("Expr.name.to_uppercase", &no_arguments()), "AB");
    assert_eq!(named("Expr.name.to_lowercase", &no_arguments()), "ab");
}

#[test]
fn keep_gives_the_name_of_the_first_column_the_expression_reads() {
    let frame = df!("Ab" => [1_i64], "k" => [3_i64]).unwrap();
    let names = |expr| super::build::names(frame.clone().lazy().select([expr]));
    let keep = |expr| method("Expr.name.keep", expr, &no_arguments()).unwrap();
    assert_eq!(names(keep(col("Ab").alias("z"))), ["Ab"]);
    assert_eq!(names(keep((lit(1) + col("k")).alias("z"))), ["k"]);
    assert_eq!(names(keep(col("Ab") + col("k"))), ["Ab"]);
    // Whatever stands before, what is kept is the column's, and a later name is the later one.
    let prefixed = method(
        "Expr.name.prefix",
        col("Ab"),
        &given("prefix", string("p_")),
    )
    .unwrap();
    assert_eq!(names(keep(prefixed)), ["Ab"]);
    let kept = method(
        "Expr.name.prefix",
        keep(col("Ab").alias("z")),
        &given("prefix", string("p_")),
    );
    assert_eq!(names(kept.unwrap()), ["p_Ab"]);
}

#[test]
fn replace_replaces_every_match_of_a_pattern_or_of_a_string() {
    let replace = |pattern: &str, value: &str, literal: Option<bool>| {
        let mut arguments = Arguments::new()
            .with("pattern", Argument::Pattern(pattern.to_owned()))
            .with("value", string(value));
        if let Some(literal) = literal {
            arguments = arguments.with("literal", boolean(literal));
        }
        named("Expr.name.replace", &arguments)
    };
    assert_eq!(replace("(A)(b)", "$2$1", None), "bA");
    assert_eq!(replace("(?P<q>A)", "${q}${q}", None), "AAb");
    assert_eq!(replace("b|A", "-", None), "--");
    assert_eq!(replace("", "-", None), "-A-b-");
    assert_eq!(replace("", "-", Some(true)), "-A-b-");
    // A dollar sign names a group where the pattern is one, and is a dollar sign where it is a
    // literal string.
    assert_eq!(replace("A", "$1x", None), "b");
    assert_eq!(replace("A", "$$x", None), "$xb");
    assert_eq!(replace("A", "$1x", Some(true)), "$1xb");
    assert_eq!(replace("A", "", Some(true)), "b");
    assert_eq!(replace("Ab", "", Some(true)), "");
    // A string that is no pattern is no problem as a literal string.
    assert_eq!(replace("(", "x", Some(true)), "Ab");
    assert_eq!(replace("z", "x", None), "Ab");
}

#[test]
fn a_pattern_that_is_no_regular_expression_is_refused_where_the_call_is_built() {
    let arguments = Arguments::new()
        .with("pattern", Argument::Pattern("(".to_owned()))
        .with("value", string("x"));
    let refused = method("Expr.name.replace", col("Ab"), &arguments);
    assert!(
        matches!(refused, Err(BuildError::NotAPattern { .. })),
        "{refused:?}"
    );
}

#[test]
fn a_call_that_is_not_given_its_string_does_not_build() {
    for (id, parameter) in [
        ("Expr.alias", "name"),
        ("Expr.name.prefix", "prefix"),
        ("Expr.name.suffix", "suffix"),
        ("Expr.name.strip_prefix", "prefix"),
        ("Expr.name.strip_suffix", "suffix"),
        ("Expr.name.prefix_fields", "prefix"),
        ("Expr.name.suffix_fields", "suffix"),
    ] {
        let refused = method(id, col("Ab"), &no_arguments());
        assert!(
            matches!(&refused, Err(BuildError::Missing { parameter: missing }) if missing == parameter),
            "{id}: {refused:?}"
        );
    }
}

fn structs() -> DataFrame {
    let fields = [
        Series::new("a".into(), [Some(1_i64), None]),
        Series::new("B".into(), [Some("x"), Some("y")]),
    ];
    let column = StructChunked::from_series("s".into(), 2, fields.iter())
        .unwrap()
        .into_series();
    DataFrame::new(2, vec![column.into()]).unwrap()
}

#[test]
fn the_fields_of_a_struct_are_given_a_prefix_or_a_suffix_and_the_column_keeps_its_name() {
    let fields = |id: &str, parameter: &'static str, word: &str| {
        let expr = method(id, col("s"), &given(parameter, string(word))).unwrap();
        let schema = schema(structs().lazy().select([expr]));
        assert_eq!(
            schema
                .iter_names()
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
            ["s"]
        );
        schema.get("s").unwrap().clone()
    };
    let expected = |names: [&str; 2]| {
        DataType::Struct(vec![
            Field::new(names[0].into(), DataType::Int64),
            Field::new(names[1].into(), DataType::String),
        ])
    };
    assert_eq!(
        fields("Expr.name.prefix_fields", "prefix", "p_"),
        expected(["p_a", "p_B"])
    );
    assert_eq!(
        fields("Expr.name.suffix_fields", "suffix", "_s"),
        expected(["a_s", "B_s"])
    );
    assert_eq!(
        fields("Expr.name.prefix_fields", "prefix", ""),
        expected(["a", "B"])
    );
}

#[test]
fn the_fields_of_a_struct_that_holds_a_struct_are_named_at_the_top_only() {
    let inner =
        StructChunked::from_series("n".into(), 1, [Series::new("Ab".into(), [1_i64])].iter())
            .unwrap()
            .into_series();
    let outer = StructChunked::from_series("s".into(), 1, [inner].iter())
        .unwrap()
        .into_series();
    let frame = DataFrame::new(1, vec![outer.into()]).unwrap();
    let expr = method(
        "Expr.name.prefix_fields",
        col("s"),
        &given("prefix", string("p_")),
    )
    .unwrap();
    assert_eq!(
        schema(frame.lazy().select([expr]))
            .get("s")
            .unwrap()
            .clone(),
        DataType::Struct(vec![Field::new(
            "p_n".into(),
            DataType::Struct(vec![Field::new("Ab".into(), DataType::Int64)])
        )])
    );
}

#[test]
fn the_method_that_comes_last_decides_the_name() {
    let step = |expr: polars::prelude::Expr, id: &str, arguments: &Arguments| {
        method(id, expr, arguments).unwrap()
    };
    let frame = df!("Ab" => [1_i64]).unwrap();
    let names = |expr| super::build::names(frame.clone().lazy().select([expr]));
    let aliased = step(col("Ab"), "Expr.alias", &given("name", string("w")));
    let both = step(
        aliased.clone(),
        "Expr.name.prefix",
        &given("prefix", string("p_")),
    );
    assert_eq!(names(both), ["p_w"]);
    let prefixed = step(
        col("Ab"),
        "Expr.name.prefix",
        &given("prefix", string("p_")),
    );
    let renamed = step(prefixed, "Expr.alias", &given("name", string("w")));
    assert_eq!(names(renamed), ["w"]);
}
