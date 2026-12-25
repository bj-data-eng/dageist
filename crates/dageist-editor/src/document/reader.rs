//! Judging the reader of the start of a query before the engine reads by it: which file it
//! reads, and whether a rule refuses an argument of it.

use std::fmt;
use std::path::{Path, PathBuf};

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
/// the text of the path, and the arguments whose values are wrong whatever the file holds. The
/// kind of the file at the path is the engine's to judge, as is what the file holds.
///
/// # Errors
///
/// When the call gives no path, when a rule refuses the path or another argument, or when the path
/// is relative and there is no folder.
pub fn reader_file(call: &Call, folder: Option<&Path>) -> Result<PathBuf, ReaderRefusal> {
    let path = path_of(call, folder)?;
    judge_row_count(call)?;
    judge_row_index(call)?;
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

/// Refuses a negative `n_rows`.
fn judge_row_count(call: &Call) -> Result<(), ReaderRefusal> {
    match call.argument("n_rows") {
        Some(Value::Integer(n_rows)) if *n_rows < 0 => Err(ReaderRefusal::at(
            "n_rows",
            rule_refusal_because(
                Rule::RowCountIsUnsigned,
                &format_args!("`n_rows` is `{n_rows}`."),
            ),
        )),
        _ => Ok(()),
    }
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
