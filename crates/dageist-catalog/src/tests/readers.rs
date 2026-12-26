//! The reader entries of the catalogue: the parameters each one offers and holds, and the rules
//! on the text of a path.

use dageist_engine_contract::{BuildError, Rule};

use crate::call::path_refused;
use crate::{Applies, ArgumentValue, ArgumentView, Held, Kind, entries, entry, validate_arguments};

/// An argument of any kind, which a held parameter refuses before it reads it.
struct Given;

impl ArgumentValue for Given {
    fn view(&self) -> ArgumentView<'_, Self> {
        ArgumentView::Boolean
    }
}

/// Whether a value of `kind` is a literal, which names no column of the step's input, no table and
/// no other input. The keys of a `schema` name columns of the file that the reader reads.
fn is_a_literal(kind: Kind) -> bool {
    match kind {
        Kind::Value(_)
        | Kind::Boolean
        | Kind::Choice(_)
        | Kind::Dtype
        | Kind::Duration
        | Kind::Pattern
        | Kind::TimeZone
        | Kind::Path => true,
        Kind::Pairs(Kind::Column, value) => is_a_literal(*value),
        Kind::Pairs(key, value) => is_a_literal(*key) && is_a_literal(*value),
        Kind::Expression(_)
        | Kind::Column
        | Kind::Field
        | Kind::Table
        | Kind::ColumnDtypes
        | Kind::Held(_) => false,
    }
}

#[test]
fn each_parameter_a_reader_entry_offers_takes_a_literal() {
    for entry in entries()
        .iter()
        .filter(|entry| entry.applies() == Applies::Reader)
    {
        for parameter in entry.parameters() {
            assert_eq!(
                parameter.offered(),
                is_a_literal(parameter.kind()),
                "{} {}",
                entry.id().as_str(),
                parameter.name()
            );
        }
    }
}

#[test]
fn scan_parquet_offers_what_it_reads_and_refuses_each_argument_it_holds_with_the_reason() {
    let expected = [
        "source",
        "n_rows",
        "row_index_name",
        "row_index_offset",
        "schema",
        "missing_columns",
        "extra_columns",
    ];
    let held = [
        ("parallel", Held::RunChoice),
        ("use_statistics", Held::RunChoice),
        ("hive_partitioning", Held::NotYetOffered),
        ("glob", Held::SeveralFiles),
        ("hidden_file_prefix", Held::SeveralFiles),
        ("hive_schema", Held::NotYetOffered),
        ("try_parse_hive_dates", Held::NotYetOffered),
        ("low_memory", Held::RunChoice),
        ("cache", Held::RunChoice),
        ("storage_options", Held::Credential),
        ("credential_provider", Held::Credential),
        ("include_file_paths", Held::MachinePath),
        ("cast_options", Held::PythonObject),
        ("decryption", Held::PythonObject),
        ("_expand_paths", Held::Private),
        ("_column_mapping", Held::Private),
        ("_default_values", Held::Private),
        ("_deletion_files", Held::Private),
        ("_table_statistics", Held::Private),
        ("_table_statistics_tight", Held::Private),
        ("_hive_partitions", Held::Private),
        ("_row_count", Held::Private),
        ("_source_sizes", Held::Private),
        ("_resolve_heavy_sources", Held::Private),
    ];
    offers_and_holds("polars.scan_parquet", &expected, &held);
}

#[test]
fn scan_csv_offers_what_splits_its_text_and_refuses_each_argument_it_holds_with_the_reason() {
    let expected = [
        "source",
        "has_header",
        "separator",
        "comment_prefix",
        "quote_char",
        "skip_rows",
        "skip_lines",
        "ignore_errors",
        "n_rows",
        "encoding",
        "skip_rows_after_header",
        "row_index_name",
        "row_index_offset",
        "eol_char",
        "truncate_ragged_lines",
        "raise_if_empty",
    ];
    let held = [
        ("schema", Held::NotYetOffered),
        ("schema_overrides", Held::NotYetOffered),
        ("null_values", Held::NotYetOffered),
        ("empty_string_is_null", Held::NotYetOffered),
        ("with_column_names", Held::PythonObject),
        ("infer_schema", Held::NotYetOffered),
        ("infer_schema_length", Held::NotYetOffered),
        ("infer_schema_files", Held::SeveralFiles),
        ("low_memory", Held::RunChoice),
        ("try_parse_dates", Held::NotYetOffered),
        ("new_columns", Held::NotYetOffered),
        ("decimal_comma", Held::NotYetOffered),
        ("glob", Held::SeveralFiles),
        ("storage_options", Held::Credential),
        ("credential_provider", Held::Credential),
        ("include_file_paths", Held::MachinePath),
        ("extra_columns", Held::NotYetOffered),
        ("missing_columns", Held::NotYetOffered),
    ];
    offers_and_holds("polars.scan_csv", &expected, &held);
}

/// Holds the reader entry `id` to the parameters that it offers, in the order of Python's
/// signature, and to those that it holds, each refused with its reason.
fn offers_and_holds(id: &str, expected: &[&str], held: &[(&str, Held)]) {
    let entry = entry(id).expect("a reader entry");
    let offered: Vec<&str> = entry
        .parameters()
        .iter()
        .filter(|parameter| parameter.offered())
        .map(crate::Parameter::name)
        .collect();
    assert_eq!(offered, expected);
    assert_eq!(entry.parameters().len(), expected.len() + held.len());
    for &(name, why) in held {
        let refused = validate_arguments(entry, &[(name, Given)]).expect_err(name);
        let error = BuildError::from(refused);
        assert!(
            matches!(&error, BuildError::Held { parameter, reason }
                if parameter.as_ref() == name && reason.as_ref() == why.reason()),
            "{name}: {error}"
        );
    }
}

#[test]
fn a_path_is_refused_by_the_first_rule_that_its_text_breaks() {
    use Rule::{
        PathDoesNotBeginWithATilde, PathHasNoParentPart, PathIsNotAUrl, PathIsNotEmpty,
        RelativePathHasPlainParts,
    };
    for (text, rule) in [
        ("", Some(PathIsNotEmpty)),
        ("s3://bucket/a.parquet", Some(PathIsNotAUrl)),
        ("file:/data/a.parquet", Some(PathIsNotAUrl)),
        ("hf://datasets/a.parquet", Some(PathIsNotAUrl)),
        ("c+d.e-1:a", Some(PathIsNotAUrl)),
        ("~/a.parquet", Some(PathDoesNotBeginWithATilde)),
        ("~other/a.parquet", Some(PathDoesNotBeginWithATilde)),
        ("..", Some(PathHasNoParentPart)),
        ("data/../a.parquet", Some(PathHasNoParentPart)),
        ("/data/../a.parquet", Some(PathHasNoParentPart)),
        ("./a.parquet", Some(RelativePathHasPlainParts)),
        ("data//a.parquet", Some(RelativePathHasPlainParts)),
        ("data/", Some(RelativePathHasPlainParts)),
        ("data/a.parquet", None),
        ("a.parquet", None),
        // A drive letter is one letter, and a colon after a `/` begins no scheme.
        ("c:a.parquet", None),
        ("data/at 10:30.parquet", None),
        ("2024:a.parquet", None),
        ("a..parquet", None),
        ("$HOME/a.parquet", None),
        ("a*?[1]{2}.parquet", None),
        ("data/~a.parquet", None),
        // An absolute path may have a `.` part or an empty part.
        ("/data/./a.parquet", None),
        ("/data//a.parquet", None),
    ] {
        assert_eq!(path_refused(text), rule, "{text:?}");
    }
}
