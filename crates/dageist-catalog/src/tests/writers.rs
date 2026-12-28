//! The writer entries of the catalogue: the parameters each one offers and holds, and what their
//! arguments are refused for.

use dageist_engine_contract::{
    BuildError, Categories, Dtype, EnumCategories, Field, Rule, TimeUnit,
};

use crate::allowed::{forbids_written, forbids_written_without_a_column};
use crate::{Applies, ArgumentValue, ArgumentView, Held, Kind, entry, validate_arguments};

/// An argument of any kind, which a held parameter refuses before it reads it.
struct Given;

impl ArgumentValue for Given {
    fn view(&self) -> ArgumentView<'_, Self> {
        ArgumentView::Boolean
    }
}

#[test]
fn sink_parquet_offers_what_writes_its_file_and_refuses_each_argument_it_holds_with_the_reason() {
    let expected = [
        "path",
        "compression",
        "compression_level",
        "statistics",
        "row_group_size",
        "data_page_size",
        "maintain_order",
        "metadata",
        "mkdir",
    ];
    let held = [
        ("storage_options", Held::WriteCredential),
        ("credential_provider", Held::WriteCredential),
        ("sync_on_close", Held::WriteChoice),
        ("arrow_schema", Held::PythonObject),
        ("encryption", Held::PythonObject),
        ("lazy", Held::WriteChoice),
        ("engine", Held::WriteChoice),
        ("optimizations", Held::WriteChoice),
        ("sinked_paths_callback", Held::PythonObject),
    ];
    let entry = entry("LazyFrame.sink_parquet").expect("a writer entry");
    assert_eq!(entry.applies(), Applies::Writer);
    let offered: Vec<&str> = entry
        .parameters()
        .iter()
        .filter(|parameter| parameter.offered())
        .map(crate::Parameter::name)
        .collect();
    assert_eq!(offered, expected);
    assert_eq!(entry.parameters().len(), expected.len() + held.len());
    for (name, why) in held {
        let refused = validate_arguments(entry, &[(name, Given)]).expect_err(name);
        let error = BuildError::from(refused);
        assert!(
            matches!(&error, BuildError::Held { parameter, reason }
                if parameter.as_ref() == name && reason.as_ref() == why.reason()),
            "{name}: {error}"
        );
    }
}

/// The reasons of the parameters that a writer holds speak of a writer.
#[test]
fn a_parameter_that_a_writer_holds_is_refused_with_the_reason_of_a_writer() {
    let entry = entry("LazyFrame.sink_parquet").expect("a writer entry");
    for (parameter, message) in [
        (
            "storage_options",
            "`storage_options` stays at its default: it connects to cloud storage, and a writer \
             writes a local file. Remove the argument",
        ),
        (
            "engine",
            "`engine` stays at its default: the run chooses how it writes the file. Remove the \
             argument",
        ),
    ] {
        let refused = validate_arguments(entry, &[(parameter, Given)]).expect_err(parameter);
        assert_eq!(BuildError::from(refused).to_string(), message);
    }
}

/// `statistics` takes a Boolean; Python's `"full"` and its dict are refused as forms that dageist
/// does not offer yet.
#[test]
fn statistics_by_name_is_refused_as_a_form_that_is_not_offered_yet() {
    #[derive(Clone, Copy)]
    enum Form {
        Full,
        Dict,
    }

    impl ArgumentValue for Form {
        fn view(&self) -> ArgumentView<'_, Self> {
            match self {
                Self::Full => ArgumentView::String,
                Self::Dict => ArgumentView::Pairs(&[]),
            }
        }
    }

    let entry = entry("LazyFrame.sink_parquet").expect("a writer entry");
    for form in [Form::Full, Form::Dict] {
        let refused = validate_arguments(entry, &[("statistics", form)]).expect_err("statistics");
        assert_eq!(
            BuildError::from(refused).to_string(),
            "`statistics` takes a Boolean, not a string or a dict, which dageist does not offer yet"
        );
    }
}

/// Each writer parameter that dageist offers holds a literal or a path, which names no column and
/// no table.
#[test]
fn each_parameter_a_writer_entry_offers_takes_a_literal() {
    for entry in crate::entries()
        .iter()
        .filter(|entry| entry.applies() == Applies::Writer)
    {
        for parameter in entry.parameters().iter().filter(|p| p.offered()) {
            assert!(
                matches!(
                    parameter.kind(),
                    Kind::Path
                        | Kind::Boolean
                        | Kind::Choice(_)
                        | Kind::Value(_)
                        | Kind::Pairs(&Kind::Value(_), &Kind::Value(_))
                ),
                "{} {}",
                entry.id().as_str(),
                parameter.name()
            );
        }
    }
}

/// A Parquet file holds no `Struct` with no field, at any depth of a `List`, an `Array` or a
/// `Struct`.
#[test]
fn sink_parquet_refuses_a_struct_of_no_field_at_any_depth() {
    let empty = Dtype::Struct(Vec::new());
    let list = |dtype| Dtype::List(Box::new(dtype));
    let array = |dtype| Dtype::Array(Box::new(dtype), 1);
    let fields = |dtype| Dtype::Struct(vec![Field::new("x", dtype)]);
    for dtype in [
        empty.clone(),
        list(empty.clone()),
        array(empty.clone()),
        fields(empty.clone()),
        list(array(fields(empty.clone()))),
        Dtype::Struct(vec![
            Field::new("a", Dtype::Int64),
            Field::new("b", list(empty.clone())),
        ]),
    ] {
        assert_eq!(
            forbids_written("LazyFrame.sink_parquet", "s", &dtype).map(|(rule, _)| rule),
            Some(Rule::ParquetStructHasAField),
            "{dtype}"
        );
    }
    for dtype in [
        Dtype::Int64,
        list(Dtype::Int64),
        array(fields(Dtype::String)),
        fields(list(fields(Dtype::Null))),
    ] {
        assert_eq!(
            forbids_written("LazyFrame.sink_parquet", "s", &dtype),
            None,
            "{dtype}"
        );
    }
}

#[test]
fn sink_csv_offers_what_writes_its_file_and_refuses_each_argument_it_holds_with_the_reason() {
    let expected = [
        "path",
        "include_bom",
        "compression",
        "compression_level",
        "check_extension",
        "include_header",
        "separator",
        "line_terminator",
        "quote_char",
        "datetime_format",
        "date_format",
        "time_format",
        "float_scientific",
        "float_precision",
        "decimal_comma",
        "null_value",
        "quote_style",
        "maintain_order",
        "mkdir",
    ];
    let held = [
        ("batch_size", Held::WriteChoice),
        ("storage_options", Held::WriteCredential),
        ("credential_provider", Held::WriteCredential),
        ("sync_on_close", Held::WriteChoice),
        ("lazy", Held::WriteChoice),
        ("engine", Held::WriteChoice),
        ("optimizations", Held::WriteChoice),
    ];
    let entry = entry("LazyFrame.sink_csv").expect("a writer entry");
    assert_eq!(entry.applies(), Applies::Writer);
    let offered: Vec<&str> = entry
        .parameters()
        .iter()
        .filter(|parameter| parameter.offered())
        .map(crate::Parameter::name)
        .collect();
    assert_eq!(offered, expected);
    assert_eq!(entry.parameters().len(), expected.len() + held.len());
    for (name, why) in held {
        let refused = validate_arguments(entry, &[(name, Given)]).expect_err(name);
        let error = BuildError::from(refused);
        assert!(
            matches!(&error, BuildError::Held { parameter, reason }
                if parameter.as_ref() == name && reason.as_ref() == why.reason()),
            "{name}: {error}"
        );
    }
}

/// A CSV file holds no `List`, `Array`, `Struct`, `Duration` or `Binary`, and no dtype that the
/// contract does not name.
#[test]
fn sink_csv_refuses_each_dtype_that_polars_writes_no_value_of() {
    let unnamed = |name: &str| Dtype::Unclassified {
        name: name.to_owned(),
        display: name.to_owned(),
    };
    let rule =
        |dtype: &Dtype| forbids_written("LazyFrame.sink_csv", "c", dtype).map(|(rule, _)| rule);
    for dtype in [
        Dtype::List(Box::new(Dtype::Int64)),
        Dtype::Array(Box::new(Dtype::Int64), 2),
        Dtype::Array(Box::new(Dtype::Int64), 0),
        Dtype::Struct(Vec::new()),
        Dtype::Struct(vec![Field::new("x", Dtype::Int64)]),
        Dtype::Duration(TimeUnit::Microseconds),
        Dtype::Binary,
        unnamed("BinaryOffset"),
        unnamed("Map"),
        unnamed("Extension"),
        unnamed("Object"),
    ] {
        assert_eq!(rule(&dtype), Some(Rule::CsvColumnDtypeIsWritten), "{dtype}");
    }
    for dtype in [
        Dtype::Int8,
        Dtype::UInt128,
        Dtype::Float16,
        Dtype::Decimal(10, 2),
        Dtype::String,
        Dtype::Boolean,
        Dtype::Null,
        Dtype::Date,
        Dtype::Time,
        Dtype::Datetime(TimeUnit::Nanoseconds, Some("UTC".to_owned())),
        Dtype::Categorical(Categories::global()),
        Dtype::Enum(EnumCategories::listed_of(vec!["a".to_owned()])),
    ] {
        assert_eq!(rule(&dtype), None, "{dtype}");
    }
    // A table of zero columns is refused too, and by no other writer.
    assert_eq!(
        forbids_written_without_a_column("LazyFrame.sink_csv"),
        Some(Rule::CsvTableHasAColumn)
    );
    assert_eq!(
        forbids_written_without_a_column("LazyFrame.sink_parquet"),
        None
    );
}

/// The offered parameters of the writer entry `id` are `offered`, and each of `held` is refused
/// with its reason.
fn offers(id: &str, offered: &[&str], held: &[(&str, Held)]) {
    let entry = entry(id).expect("a writer entry");
    assert_eq!(entry.applies(), Applies::Writer);
    let listed: Vec<&str> = entry
        .parameters()
        .iter()
        .filter(|parameter| parameter.offered())
        .map(crate::Parameter::name)
        .collect();
    assert_eq!(listed, offered);
    assert_eq!(entry.parameters().len(), offered.len() + held.len());
    for (name, why) in held {
        let refused = validate_arguments(entry, &[(*name, Given)]).expect_err(name);
        let error = BuildError::from(refused);
        assert!(
            matches!(&error, BuildError::Held { parameter, reason }
                if parameter.as_ref() == *name && reason.as_ref() == why.reason()),
            "{name}: {error}"
        );
    }
}

#[test]
fn sink_ipc_offers_what_writes_its_file_and_refuses_each_argument_it_holds_with_the_reason() {
    offers(
        "LazyFrame.sink_ipc",
        &[
            "path",
            "compression",
            "record_batch_size",
            "maintain_order",
            "mkdir",
        ],
        &[
            ("compat_level", Held::PythonObject),
            ("storage_options", Held::WriteCredential),
            ("credential_provider", Held::WriteCredential),
            ("sync_on_close", Held::WriteChoice),
            ("lazy", Held::WriteChoice),
            ("engine", Held::WriteChoice),
            ("optimizations", Held::WriteChoice),
            ("_record_batch_statistics", Held::Private),
            ("sinked_paths_callback", Held::PythonObject),
        ],
    );
}

#[test]
fn sink_ndjson_offers_what_writes_its_file_and_refuses_each_argument_it_holds_with_the_reason() {
    offers(
        "LazyFrame.sink_ndjson",
        &[
            "path",
            "compression",
            "compression_level",
            "check_extension",
            "maintain_order",
            "mkdir",
        ],
        &[
            ("storage_options", Held::WriteCredential),
            ("credential_provider", Held::WriteCredential),
            ("sync_on_close", Held::WriteChoice),
            ("lazy", Held::WriteChoice),
            ("engine", Held::WriteChoice),
            ("optimizations", Held::WriteChoice),
        ],
    );
}

/// A file of JSON lines holds no `Binary`, at any depth, and no dtype whose inner dtypes are not
/// seen, which may hold one. An IPC file holds every dtype.
#[test]
fn sink_ndjson_refuses_each_dtype_that_holds_or_may_hold_binary() {
    let unnamed = |name: &str| Dtype::Unclassified {
        name: name.to_owned(),
        display: name.to_owned(),
    };
    let rule =
        |dtype: &Dtype| forbids_written("LazyFrame.sink_ndjson", "c", dtype).map(|(rule, _)| rule);
    let binary = Dtype::Binary;
    let list = |dtype| Dtype::List(Box::new(dtype));
    let fields = |dtype| Dtype::Struct(vec![Field::new("x", dtype)]);
    for dtype in [
        binary.clone(),
        list(binary.clone()),
        Dtype::Array(Box::new(binary.clone()), 0),
        list(fields(binary.clone())),
        unnamed("BinaryOffset"),
        unnamed("Map"),
        unnamed("Extension"),
        unnamed("Object"),
        fields(unnamed("Map")),
    ] {
        assert_eq!(rule(&dtype), Some(Rule::JsonLinesHoldNoBinary), "{dtype}");
        assert_eq!(forbids_written("LazyFrame.sink_ipc", "c", &dtype), None);
    }
    for dtype in [
        Dtype::Int64,
        Dtype::String,
        Dtype::Decimal(10, 2),
        Dtype::Duration(TimeUnit::Milliseconds),
        Dtype::Categorical(Categories::global()),
        list(Dtype::Enum(EnumCategories::listed_of(vec!["a".to_owned()]))),
        list(fields(Dtype::Float64)),
        Dtype::Struct(Vec::new()),
        Dtype::Array(Box::new(Dtype::Int64), 0),
    ] {
        assert_eq!(rule(&dtype), None, "{dtype}");
    }
    for entry in ["LazyFrame.sink_ipc", "LazyFrame.sink_ndjson"] {
        assert_eq!(forbids_written_without_a_column(entry), None, "{entry}");
    }
}
