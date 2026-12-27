//! Judging the reader of the start of a query before the engine reads by it: which file it
//! reads, and whether a rule refuses an argument of it.

use std::fmt;
use std::path::{Path, PathBuf};

use dageist_catalog::allowed::{rule_refusal, rule_refusal_because};
use dageist_catalog::call::{INFER_SCHEMA_LENGTH_BOUND, path_refused};
use dageist_catalog::{DefaultValue, LengthLimit, Parameter};
use dageist_engine_contract::{BuildError, Call, Location, Refusal, Rule, Segment, Value};

/// The parameter of a reader that names its file.
const SOURCE: &str = "source";

/// Why the reader of a start cannot read, and where in the start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReaderRefusal {
    location: Location,
    refusal: Refusal,
}

impl ReaderRefusal {
    fn at_the_source(refusal: Refusal) -> Self {
        Self::at(SOURCE, refusal)
    }

    fn at(parameter: &str, refusal: Refusal) -> Self {
        Self {
            location: Location::of_start().then(Segment::Parameter(parameter.to_owned())),
            refusal,
        }
    }

    /// Where, in the start.
    #[must_use]
    pub const fn location(&self) -> &Location {
        &self.location
    }

    /// Why.
    #[must_use]
    pub const fn refusal(&self) -> &Refusal {
        &self.refusal
    }
}

impl fmt::Display for ReaderRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.location, self.refusal)
    }
}

impl std::error::Error for ReaderRefusal {}

/// The absolute path of the one file that `call`, the call of a reader, reads. A relative path is
/// inside `folder`, the folder of the workspace.
///
/// The rules on a reader are judged here and not where a document is read, so that one argument
/// that they refuse does not stop a workspace from opening. They judge what the document writes:
/// the text of the path, and arguments whose values are wrong whatever the file holds. Not each
/// such argument has a rule: the builder of the adapter alone refuses `None` for a Boolean that
/// Python takes as a `bool`, such as `has_header`, and Polars refuses `skip_rows` and
/// `skip_lines` that are both above 0. The kind of the file at the path is the engine's to judge,
/// as is what the file holds.
///
/// # Errors
///
/// When the call gives no path, when a rule refuses the path or another argument, or when the path
/// is relative and there is no folder.
pub fn reader_file(call: &Call, folder: Option<&Path>) -> Result<PathBuf, ReaderRefusal> {
    let path = named_file(call, SOURCE, folder).map_err(ReaderRefusal::at_the_source)?;
    // The arguments in the order in which Python refuses them: the bytes and the policies that
    // the wrapper of `scan_csv` checks, then the `infer_schema_length` below 1 that the wrapper
    // and then the binding of `scan_ndjson` refuse before any other argument, then the unsigned
    // integers of a binding, and then what only dageist checks. A parameter that the entry lacks
    // is not given.
    judge_byte(call, "separator", CsvByte::One)?;
    judge_byte(call, "quote_char", CsvByte::OneOrNone)?;
    judge_extra_columns(call)?;
    judge_positive_length(call)?;
    judge_counts(call)?;
    judge_row_index(call)?;
    judge_byte(call, "eol_char", CsvByte::One)?;
    judge_quote_char(call)?;
    judge_comment_prefix(call)?;
    judge_infer_schema_length(call)?;
    judge_schema(call)?;
    judge_schema_overrides(call)?;
    judge_new_columns(call)?;
    judge_new_columns_beside_schema(call)?;
    judge_dtypes(call)?;
    judge_row_index_name(call)?;
    judge_row_index_of_lines(call)?;
    Ok(path)
}

/// The absolute path that the parameter `parameter` of `call`, the call of a reader or a writer,
/// names, or the refusal of its text. A relative path is inside `folder`.
pub(super) fn named_file(
    call: &Call,
    parameter: &'static str,
    folder: Option<&Path>,
) -> Result<PathBuf, Refusal> {
    let Some(Value::Path(text)) = call.argument(parameter) else {
        let missing = BuildError::Missing {
            parameter: parameter.into(),
        };
        return Err(Refusal::structure(missing.to_string()));
    };
    let refused = |rule: Rule| {
        if text.is_empty() {
            rule_refusal(rule)
        } else {
            rule_refusal_because(rule, &format_args!("The path is `{text}`."))
        }
    };
    if let Some(rule) = path_refused(text) {
        return Err(refused(rule));
    }
    let path = Path::new(text);
    if path.is_absolute() {
        return Ok(path.to_owned());
    }
    folder
        .map(|folder| folder.join(path))
        .ok_or_else(|| refused(Rule::RelativePathNeedsAWorkspace))
}

/// How many bytes a parameter of the text of a CSV holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CsvByte {
    /// One byte.
    One,
    /// One byte, or an empty string, which turns what the byte does off.
    OneOrNone,
}

/// Refuses a string of `parameter` that is not as many bytes as `bytes` says.
fn judge_byte(call: &Call, parameter: &str, bytes: CsvByte) -> Result<(), ReaderRefusal> {
    let Some(Value::String(written)) = call.argument(parameter) else {
        return Ok(());
    };
    if written.len() == 1 || (bytes == CsvByte::OneOrNone && written.is_empty()) {
        return Ok(());
    }
    Err(ReaderRefusal::at(
        parameter,
        rule_refusal_because(
            Rule::CsvByteIsOneByte,
            &format_args!("`{parameter}` is `{written:?}`."),
        ),
    ))
}

/// Refuses a `quote_char` that is the byte of the `separator` or of the `eol_char`, as the call
/// writes them or as Polars gives them where it does not. The refusal is at `quote_char` where the
/// call writes it, and otherwise at the parameter that the call writes.
fn judge_quote_char(call: &Call) -> Result<(), ReaderRefusal> {
    let Some(quote) = string_of(call, "quote_char").filter(|quote| !quote.is_empty()) else {
        return Ok(());
    };
    for other in ["separator", "eol_char"] {
        if string_of(call, other).as_ref() != Some(&quote) {
            continue;
        }
        let at = if call.argument("quote_char").is_some() {
            "quote_char"
        } else {
            other
        };
        return Err(ReaderRefusal::at(
            at,
            rule_refusal_because(
                Rule::QuoteCharDiffers,
                &format_args!("`quote_char` and `{other}` are both `{quote:?}`."),
            ),
        ));
    }
    Ok(())
}

/// The parameter `parameter` of the entry that `call` calls, or `None` where the entry has no
/// such parameter.
fn declared_of(call: &Call, parameter: &str) -> Option<&'static Parameter> {
    dageist_catalog::entry(call.entry_id())?
        .parameters()
        .iter()
        .find(|declared| declared.name() == parameter)
}

/// The string of `parameter` as the call writes it, or else the default of the parameter of the
/// entry that the call calls. `None` where the call gives `None`, or the entry has no such
/// parameter.
fn string_of(call: &Call, parameter: &str) -> Option<String> {
    match call.argument(parameter) {
        Some(Value::String(written)) => return Some(written.clone()),
        Some(Value::None) => return None,
        _ => {}
    }
    match declared_of(call, parameter)?.default().value() {
        DefaultValue::String(default) => Some(default),
        _ => None,
    }
}

/// Refuses an empty `comment_prefix`.
fn judge_comment_prefix(call: &Call) -> Result<(), ReaderRefusal> {
    match call.argument("comment_prefix") {
        Some(Value::String(prefix)) if prefix.is_empty() => Err(ReaderRefusal::at(
            "comment_prefix",
            rule_refusal(Rule::CommentPrefixIsNotEmpty),
        )),
        _ => Ok(()),
    }
}

/// The parameters of a reader that count rows or lines, in the order of the binding of
/// `scan_csv`, which takes each as an unsigned integer. The other readers have at most one of them
/// that a negative integer reaches here.
const COUNTS: [&str; 5] = [
    "skip_rows",
    "skip_lines",
    "n_rows",
    "infer_schema_length",
    "skip_rows_after_header",
];

/// Whether `call` infers dtypes from the rows: Python reads an `infer_schema` of `False` or
/// `None` as an `infer_schema_length` of 0, whatever the call gives as the length.
fn infers_dtypes(call: &Call) -> bool {
    !matches!(
        call.argument("infer_schema"),
        Some(Value::Boolean(Some(false) | None))
    )
}

/// The parameter of a reader that says how many rows Polars infers dtypes from.
const INFER_SCHEMA_LENGTH: &str = "infer_schema_length";

/// Whether the reader that `call` calls refuses what `limit` names of its
/// `infer_schema_length`.
fn limits_its_length(call: &Call, limit: LengthLimit) -> bool {
    declared_of(call, INFER_SCHEMA_LENGTH).and_then(Parameter::length_limit) == Some(limit)
}

/// Refuses an `infer_schema_length` below 1 of a reader for which Python refuses it.
fn judge_positive_length(call: &Call) -> Result<(), ReaderRefusal> {
    match call.argument(INFER_SCHEMA_LENGTH) {
        Some(Value::Integer(length))
            if *length < 1 && limits_its_length(call, LengthLimit::Positive) =>
        {
            Err(ReaderRefusal::at(
                INFER_SCHEMA_LENGTH,
                rule_refusal_because(
                    Rule::InferSchemaLengthIsPositive,
                    &format_args!("`infer_schema_length` is `{length}`."),
                ),
            ))
        }
        _ => Ok(()),
    }
}

/// Refuses a negative count.
fn judge_counts(call: &Call) -> Result<(), ReaderRefusal> {
    for parameter in COUNTS {
        if parameter == INFER_SCHEMA_LENGTH && !infers_dtypes(call) {
            continue;
        }
        if let Some(Value::Integer(count)) = call.argument(parameter)
            && *count < 0
        {
            return Err(ReaderRefusal::at(
                parameter,
                rule_refusal_because(
                    Rule::RowCountIsUnsigned,
                    &format_args!("`{parameter}` is `{count}`."),
                ),
            ));
        }
    }
    Ok(())
}

/// Refuses an `infer_schema_length` past the bound where Polars reserves memory for that many
/// rows: where the call of such a reader infers dtypes and gives no `schema`.
fn judge_infer_schema_length(call: &Call) -> Result<(), ReaderRefusal> {
    match call.argument(INFER_SCHEMA_LENGTH) {
        Some(Value::Integer(length))
            if *length > INFER_SCHEMA_LENGTH_BOUND
                && limits_its_length(call, LengthLimit::Reserved)
                && infers_dtypes(call)
                && call.argument("schema").is_none() =>
        {
            Err(ReaderRefusal::at(
                INFER_SCHEMA_LENGTH,
                rule_refusal_because(
                    Rule::InferSchemaLengthIsBounded,
                    &format_args!("`infer_schema_length` is `{length}`."),
                ),
            ))
        }
        _ => Ok(()),
    }
}

/// Refuses `extra_columns` at `ignore` beside `truncate_ragged_lines` at `False`.
fn judge_extra_columns(call: &Call) -> Result<(), ReaderRefusal> {
    let ignored = matches!(
        call.argument("extra_columns"),
        Some(Value::Choice(word)) if word == "ignore"
    );
    if ignored
        && matches!(
            call.argument("truncate_ragged_lines"),
            Some(Value::Boolean(Some(false)))
        )
    {
        return Err(ReaderRefusal::at(
            "truncate_ragged_lines",
            rule_refusal(Rule::IgnoredExtraColumnsAreTruncated),
        ));
    }
    Ok(())
}

/// Refuses a `row_index_offset` out of the range of the row index. Without a `row_index_name`
/// there is no row index, and the offset is not read.
fn judge_row_index(call: &Call) -> Result<(), ReaderRefusal> {
    match call.argument("row_index_offset") {
        Some(Value::Integer(offset))
            if call.argument("row_index_name").is_some() && u32::try_from(*offset).is_err() =>
        {
            Err(ReaderRefusal::at(
                "row_index_offset",
                rule_refusal_because(
                    Rule::RowIndexOffsetFitsTheIndex,
                    &format_args!("`row_index_offset` is `{offset}`."),
                ),
            ))
        }
        _ => Ok(()),
    }
}

/// The pairs of the columns and dtypes that `parameter` gives, such as `schema`: each with its
/// index among the pairs and the name of its column.
fn columns_of<'a>(call: &'a Call, parameter: &str) -> Vec<(usize, &'a str, &'a Value)> {
    let Some(Value::Pairs(pairs)) = call.argument(parameter) else {
        return Vec::new();
    };
    pairs
        .iter()
        .enumerate()
        .filter_map(|(at, (key, value))| match key {
            Value::Columns(names) => match names.as_slice() {
                [name] => Some((at, name.as_str(), value)),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// The refusal of a column that `parameter` names again at `at`.
fn named_twice(rule: Rule, parameter: &str, at: Segment, name: &str) -> ReaderRefusal {
    let mut refusal = ReaderRefusal::at(
        parameter,
        rule_refusal_because(rule, &format_args!("`{parameter}` names `{name}` twice.")),
    );
    refusal.location = refusal.location.then(at);
    refusal
}

/// Refuses a `parameter` of columns and dtypes that names a column twice.
fn judge_columns_once(call: &Call, parameter: &str) -> Result<(), ReaderRefusal> {
    let columns = columns_of(call, parameter);
    for (position, (at, name, _)) in columns.iter().enumerate() {
        if columns[..position]
            .iter()
            .any(|(_, before, _)| before == name)
        {
            return Err(named_twice(
                Rule::SchemaColumnsAreNamedOnce,
                parameter,
                Segment::Key(*at),
                name,
            ));
        }
    }
    Ok(())
}

/// Refuses a `schema` that names a column twice.
fn judge_schema(call: &Call) -> Result<(), ReaderRefusal> {
    judge_columns_once(call, "schema")
}

/// Refuses a `schema_overrides` that names a column twice, or that stands beside `schema`.
fn judge_schema_overrides(call: &Call) -> Result<(), ReaderRefusal> {
    judge_columns_once(call, "schema_overrides")?;
    if call.argument("schema").is_some() && call.argument("schema_overrides").is_some() {
        return Err(ReaderRefusal::at(
            "schema_overrides",
            rule_refusal_because(
                Rule::SchemaOverridesStandWithoutSchema,
                &format_args!("The call gives both `schema` and `schema_overrides`."),
            ),
        ));
    }
    Ok(())
}

/// Refuses a `new_columns` that names a column twice.
fn judge_new_columns(call: &Call) -> Result<(), ReaderRefusal> {
    let Some(Value::List(names)) = call.argument("new_columns") else {
        return Ok(());
    };
    for (at, name) in names.iter().enumerate() {
        if let Value::String(written) = name
            && names[..at].contains(name)
        {
            return Err(named_twice(
                Rule::NewColumnsAreNamedOnce,
                "new_columns",
                Segment::Item(at),
                written,
            ));
        }
    }
    Ok(())
}

/// Refuses a `new_columns` that holds a name beside `schema` where `has_header` is `False`: Polars
/// names the columns by `schema` there.
fn judge_new_columns_beside_schema(call: &Call) -> Result<(), ReaderRefusal> {
    let names = matches!(
        call.argument("new_columns"),
        Some(Value::List(names)) if !names.is_empty()
    );
    let headerless = matches!(
        call.argument("has_header"),
        Some(Value::Boolean(Some(false)))
    );
    if names && headerless && call.argument("schema").is_some() {
        return Err(ReaderRefusal::at(
            "new_columns",
            rule_refusal_because(
                Rule::NewColumnsBesideSchemaNeedAHeader,
                &format_args!(
                    "The call gives both `new_columns` and `schema`, and `has_header` is `False`."
                ),
            ),
        ));
    }
    Ok(())
}

/// Refuses a dtype of `schema` or `schema_overrides` into which the reader parses no text of its
/// file, as the parameter of its entry says.
fn judge_dtypes(call: &Call) -> Result<(), ReaderRefusal> {
    let reader = call.entry_id().rsplit('.').next().unwrap_or_default();
    for parameter in ["schema", "schema_overrides"] {
        let Some(declared) = declared_of(call, parameter) else {
            continue;
        };
        for (at, name, value) in columns_of(call, parameter) {
            let Value::Dtype(dtype) = value else {
                continue;
            };
            if declared
                .unread_dtypes()
                .iter()
                .any(|unread| unread.holds(dtype.as_dtype()))
            {
                let mut refusal = ReaderRefusal::at(
                    parameter,
                    rule_refusal_because(
                        Rule::ReaderReadsTheDtype,
                        &format_args!(
                            "`{parameter}` of `{reader}` gives `{name}` the dtype `{dtype}`."
                        ),
                    ),
                );
                refusal.location = refusal.location.then(Segment::Value(at));
                return Err(refusal);
            }
        }
    }
    Ok(())
}

/// Refuses a `row_index_name` that is a column of `schema`.
fn judge_row_index_name(call: &Call) -> Result<(), ReaderRefusal> {
    match call.argument("row_index_name") {
        Some(Value::String(index))
            if columns_of(call, "schema")
                .iter()
                .any(|(_, name, _)| name == index) =>
        {
            Err(ReaderRefusal::at(
                "row_index_name",
                rule_refusal_because(
                    Rule::RowIndexNameIsNoSchemaColumn,
                    &format_args!("`schema` has the column `{index}`."),
                ),
            ))
        }
        _ => Ok(()),
    }
}

/// Refuses a `row_index_name` that is the `name` of the column of the lines, which `name` gives
/// by default where the call does not write it.
fn judge_row_index_of_lines(call: &Call) -> Result<(), ReaderRefusal> {
    match (call.argument("row_index_name"), string_of(call, "name")) {
        (Some(Value::String(index)), Some(name)) if *index == name => Err(ReaderRefusal::at(
            "row_index_name",
            rule_refusal_because(
                Rule::RowIndexNameIsNoLineColumn,
                &format_args!("`row_index_name` and `name` are both `{name:?}`."),
            ),
        )),
        _ => Ok(()),
    }
}
