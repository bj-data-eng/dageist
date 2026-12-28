//! The reader entries of the catalogue: the parameters each one offers and holds, and the rules
//! on the text of a path.

use dageist_engine_contract::{BuildError, Dtype, Rule, TimeUnit};

use crate::call::path_refused;
use crate::{
    Applies, ArgumentValue, ArgumentView, Held, Kind, LengthLimit, entries, entry,
    validate_arguments,
};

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
fn scan_csv_offers_what_reads_its_text_and_refuses_each_argument_it_holds_with_the_reason() {
    let expected = [
        "source",
        "has_header",
        "separator",
        "comment_prefix",
        "quote_char",
        "skip_rows",
        "skip_lines",
        "schema",
        "schema_overrides",
        "null_values",
        "empty_string_is_null",
        "ignore_errors",
        "infer_schema",
        "infer_schema_length",
        "n_rows",
        "encoding",
        "skip_rows_after_header",
        "row_index_name",
        "row_index_offset",
        "try_parse_dates",
        "eol_char",
        "new_columns",
        "truncate_ragged_lines",
        "raise_if_empty",
        "decimal_comma",
        "extra_columns",
        "missing_columns",
    ];
    let held = [
        ("with_column_names", Held::PythonObject),
        ("infer_schema_files", Held::SeveralFiles),
        ("low_memory", Held::RunChoice),
        ("glob", Held::SeveralFiles),
        ("storage_options", Held::Credential),
        ("credential_provider", Held::Credential),
        ("include_file_paths", Held::MachinePath),
    ];
    offers_and_holds("polars.scan_csv", &expected, &held);
}

#[test]
fn scan_ipc_offers_what_reads_its_rows_and_refuses_each_argument_it_holds_with_the_reason() {
    let expected = ["source", "n_rows", "row_index_name", "row_index_offset"];
    let held = [
        ("glob", Held::SeveralFiles),
        ("storage_options", Held::Credential),
        ("credential_provider", Held::Credential),
        ("hive_partitioning", Held::NotYetOffered),
        ("hive_schema", Held::NotYetOffered),
        ("try_parse_hive_dates", Held::NotYetOffered),
        ("include_file_paths", Held::MachinePath),
        ("_record_batch_statistics", Held::Private),
    ];
    offers_and_holds("polars.scan_ipc", &expected, &held);
}

#[test]
fn scan_lines_offers_what_reads_its_rows_and_refuses_each_argument_it_holds_with_the_reason() {
    let expected = [
        "source",
        "name",
        "n_rows",
        "row_index_name",
        "row_index_offset",
    ];
    let held = [
        ("glob", Held::SeveralFiles),
        ("storage_options", Held::Credential),
        ("credential_provider", Held::Credential),
        ("include_file_paths", Held::MachinePath),
    ];
    offers_and_holds("polars.scan_lines", &expected, &held);
}

#[test]
fn scan_ndjson_offers_what_reads_its_lines_and_refuses_each_argument_it_holds_with_the_reason() {
    let expected = [
        "source",
        "schema",
        "schema_overrides",
        "infer_schema_length",
        "n_rows",
        "row_index_name",
        "row_index_offset",
        "ignore_errors",
    ];
    let held = [
        ("batch_size", Held::RunChoice),
        ("low_memory", Held::RunChoice),
        ("storage_options", Held::Credential),
        ("credential_provider", Held::Credential),
        ("include_file_paths", Held::MachinePath),
    ];
    offers_and_holds("polars.scan_ndjson", &expected, &held);
}

/// A value of Python's `None`, which a parameter takes only where it says so.
struct PythonNone;

impl ArgumentValue for PythonNone {
    fn view(&self) -> ArgumentView<'_, Self> {
        ArgumentView::PythonNone
    }
}

/// `infer_schema_length` of `scan_csv` and of `scan_ndjson`, and `quote_char` of `scan_csv`, take
/// Python's `None` as a value of their own, and no other parameter of a reader does.
#[test]
fn a_parameter_of_a_reader_takes_none_only_where_its_entry_says_so() {
    let mut taking = Vec::new();
    for entry in entries()
        .iter()
        .filter(|entry| entry.applies() == Applies::Reader)
    {
        for parameter in entry
            .parameters()
            .iter()
            .filter(|parameter| parameter.offered())
        {
            let taken = validate_arguments(entry, &[(parameter.name(), PythonNone)]).is_ok();
            assert_eq!(taken, parameter.takes_none(), "{}", parameter.name());
            if taken {
                taking.push(format!("{} {}", entry.id().as_str(), parameter.name()));
            }
        }
    }
    assert_eq!(
        taking,
        [
            "polars.scan_csv quote_char",
            "polars.scan_csv infer_schema_length",
            "polars.scan_ndjson infer_schema_length"
        ]
    );
    let entry = entry("polars.scan_csv").expect("a reader entry");
    let refused = validate_arguments(entry, &[("n_rows", PythonNone)]).expect_err("n_rows");
    assert_eq!(
        BuildError::from(refused).to_string(),
        "`n_rows` takes an integer, not `None`"
    );
}

/// An argument of the list of dtypes that `schema_overrides` takes, or of the dict that
/// `null_values` takes, is refused as a form that dageist does not offer yet.
#[test]
fn a_form_that_is_not_offered_yet_is_refused_with_that_reason() {
    #[derive(Clone, Copy)]
    enum Form {
        Empty,
        Strings,
        Dict,
    }

    impl ArgumentValue for Form {
        fn view(&self) -> ArgumentView<'_, Self> {
            match self {
                Self::Empty => ArgumentView::Many(&[]),
                Self::Strings => ArgumentView::Many(&[]),
                Self::Dict => ArgumentView::Pairs(&[]),
            }
        }
    }

    let entry = entry("polars.scan_csv").expect("a reader entry");
    for (parameter, form, message) in [
        (
            "schema_overrides",
            Form::Empty,
            "`schema_overrides` takes a dict, not a list, which dageist does not offer yet",
        ),
        (
            "null_values",
            Form::Dict,
            "`null_values` takes a list of strings, not a dict, which dageist does not offer yet",
        ),
    ] {
        let refused = validate_arguments(entry, &[(parameter, form)]).expect_err(parameter);
        assert_eq!(BuildError::from(refused).to_string(), message);
    }
    // The other form of each parameter is offered.
    validate_arguments(entry, &[("schema_overrides", Form::Dict)]).expect("a dict");
    validate_arguments(entry, &[("null_values", Form::Strings)]).expect("a list");
}

/// The parameter `parameter` of the reader entry `id`.
fn declared(id: &str, parameter: &str) -> &'static crate::Parameter {
    entry(id)
        .expect("a reader entry")
        .parameters()
        .iter()
        .find(|declared| declared.name() == parameter)
        .expect("a parameter")
}

/// `scan_csv` bounds its `infer_schema_length`, for which Polars reserves memory, and
/// `scan_ndjson` refuses each integer below 1, as Python does.
#[test]
fn each_reader_that_infers_dtypes_says_what_it_refuses_of_the_length() {
    for (id, limit) in [
        ("polars.scan_csv", LengthLimit::Reserved),
        ("polars.scan_ndjson", LengthLimit::Positive),
    ] {
        assert_eq!(
            declared(id, "infer_schema_length").length_limit(),
            Some(limit),
            "{id}"
        );
    }
    assert_eq!(declared("polars.scan_csv", "n_rows").length_limit(), None);
}

/// The reader of JSON lines reads no string as a `Time` or a `Duration`, inside a `List` at any
/// depth either, and reads each other dtype.
#[test]
fn the_reader_of_json_lines_names_the_dtypes_that_it_parses_no_text_into() {
    let list = |dtype| Dtype::List(Box::new(dtype));
    for parameter in ["schema", "schema_overrides"] {
        let holds = |dtype: &Dtype| {
            declared("polars.scan_ndjson", parameter)
                .unread_dtypes()
                .iter()
                .any(|unread| unread.holds(dtype))
        };
        for dtype in [
            Dtype::Time,
            Dtype::Duration(TimeUnit::Nanoseconds),
            list(Dtype::Time),
            list(list(list(Dtype::Duration(TimeUnit::Milliseconds)))),
        ] {
            assert!(holds(&dtype), "{parameter} {dtype}");
        }
        for dtype in [
            Dtype::Null,
            Dtype::String,
            Dtype::Date,
            Dtype::Datetime(TimeUnit::Microseconds, None),
            list(Dtype::Null),
            list(list(Dtype::Datetime(TimeUnit::Microseconds, None))),
        ] {
            assert!(!holds(&dtype), "{parameter} {dtype}");
        }
    }
}

/// The CSV reader reads no value of `Null`, `Duration`, `Binary` and `List`, at any inner dtype,
/// and the Parquet reader reads each.
#[test]
fn the_csv_reader_names_the_dtypes_that_it_reads_no_value_of() {
    let unread = |id: &str, parameter: &str| declared(id, parameter).unread_dtypes();
    let nested = Dtype::List(Box::new(Dtype::List(Box::new(Dtype::String))));
    for parameter in ["schema", "schema_overrides"] {
        let holds = |dtype: &Dtype| {
            unread("polars.scan_csv", parameter)
                .iter()
                .any(|unread| unread.holds(dtype))
        };
        for dtype in [
            Dtype::Null,
            Dtype::Duration(TimeUnit::Milliseconds),
            Dtype::Binary,
            Dtype::List(Box::new(Dtype::Int64)),
            Dtype::List(Box::new(Dtype::Binary)),
            nested.clone(),
        ] {
            assert!(holds(&dtype), "{parameter} {dtype}");
        }
        for dtype in [
            Dtype::String,
            Dtype::Int64,
            Dtype::Date,
            Dtype::Time,
            Dtype::Datetime(TimeUnit::Microseconds, None),
        ] {
            assert!(!holds(&dtype), "{parameter} {dtype}");
        }
    }
    assert!(unread("polars.scan_parquet", "schema").is_empty());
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
