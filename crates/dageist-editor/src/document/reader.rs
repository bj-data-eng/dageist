//! Judging the reader of the start of a query before the engine reads by it: which file it
//! reads, and whether a rule refuses an argument of it.

use std::fmt;
use std::path::{Path, PathBuf};

use dageist_catalog::DefaultValue;
use dageist_catalog::allowed::{rule_refusal, rule_refusal_because};
use dageist_catalog::call::path_refused;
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
/// such argument has a rule: the builder of the adapter alone refuses `None` for `has_header` or
/// `ignore_errors`, and Polars refuses `skip_rows` and `skip_lines` that are both above 0. The
/// kind of the file at the path is the engine's to judge, as is what the file holds.
///
/// # Errors
///
/// When the call gives no path, when a rule refuses the path or another argument, or when the path
/// is relative and there is no folder.
pub fn reader_file(call: &Call, folder: Option<&Path>) -> Result<PathBuf, ReaderRefusal> {
    let path = path_of(call, folder)?;
    // The arguments in the order in which Python refuses them: the bytes that the wrapper of
    // `scan_csv` checks, then the unsigned integers of the binding, and then what only dageist
    // checks. A parameter that the entry lacks is not given.
    judge_byte(call, "separator", CsvByte::One)?;
    judge_byte(call, "quote_char", CsvByte::OneOrNone)?;
    judge_counts(call)?;
    judge_row_index(call)?;
    judge_byte(call, "eol_char", CsvByte::One)?;
    judge_quote_char(call)?;
    judge_comment_prefix(call)?;
    judge_schema(call)?;
    Ok(path)
}

/// The absolute path that `source` names, or the refusal of its text.
fn path_of(call: &Call, folder: Option<&Path>) -> Result<PathBuf, ReaderRefusal> {
    let Some(Value::Path(text)) = call.argument(SOURCE) else {
        let missing = BuildError::Missing {
            parameter: SOURCE.into(),
        };
        return Err(ReaderRefusal::at_the_source(Refusal::structure(
            missing.to_string(),
        )));
    };
    let refused = |rule: Rule| {
        ReaderRefusal::at_the_source(if text.is_empty() {
            rule_refusal(rule)
        } else {
            rule_refusal_because(rule, &format_args!("The path is `{text}`."))
        })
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
    let Some(quote) = byte_of(call, "quote_char").filter(|quote| !quote.is_empty()) else {
        return Ok(());
    };
    for other in ["separator", "eol_char"] {
        if byte_of(call, other).as_ref() != Some(&quote) {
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

/// The string of `parameter` as the call writes it, or else the default of the parameter of the
/// entry that the call calls; `None` where the entry has no such parameter.
fn byte_of(call: &Call, parameter: &str) -> Option<String> {
    if let Some(Value::String(written)) = call.argument(parameter) {
        return Some(written.clone());
    }
    let declared = dageist_catalog::entry(call.entry_id())?
        .parameters()
        .iter()
        .find(|declared| declared.name() == parameter)?;
    match declared.default().value() {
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

/// The parameters of a reader that count rows or lines, in the order of Python's binding, which
/// takes each as an unsigned integer.
const COUNTS: [&str; 4] = [
    "skip_rows",
    "skip_lines",
    "n_rows",
    "skip_rows_after_header",
];

/// Refuses a negative count.
fn judge_counts(call: &Call) -> Result<(), ReaderRefusal> {
    for parameter in COUNTS {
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

/// Refuses a `schema` that names a column twice, and a `row_index_name` that is a column of it.
fn judge_schema(call: &Call) -> Result<(), ReaderRefusal> {
    let Some(Value::Pairs(pairs)) = call.argument("schema") else {
        return Ok(());
    };
    let names: Vec<&str> = pairs
        .iter()
        .filter_map(|(key, _)| match key {
            Value::Columns(names) => match names.as_slice() {
                [name] => Some(name.as_str()),
                _ => None,
            },
            _ => None,
        })
        .collect();
    for (at, (key, _)) in pairs.iter().enumerate() {
        if pairs[..at].iter().any(|(before, _)| before == key) {
            let Value::Columns(name) = key else {
                continue;
            };
            let mut refusal = ReaderRefusal::at(
                "schema",
                rule_refusal_because(
                    Rule::SchemaColumnsAreNamedOnce,
                    &format_args!("`schema` names `{}` twice.", name.join(", ")),
                ),
            );
            refusal.location = refusal.location.then(Segment::Key(at));
            return Err(refusal);
        }
    }
    match call.argument("row_index_name") {
        Some(Value::String(index)) if names.contains(&index.as_str()) => Err(ReaderRefusal::at(
            "row_index_name",
            rule_refusal_because(
                Rule::RowIndexNameIsNoSchemaColumn,
                &format_args!("`schema` has the column `{index}`."),
            ),
        )),
        _ => Ok(()),
    }
}
