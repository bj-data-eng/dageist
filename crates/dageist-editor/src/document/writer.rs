//! Judging the writer of a query before the engine writes by it: which file it writes, and
//! whether a rule refuses an argument of it or the table that it writes.

use std::fmt;
use std::path::{Path, PathBuf};

use dageist_catalog::DefaultValue;
use dageist_catalog::allowed::{
    forbids_written, forbids_written_without_a_column, rule_refusal_because,
};
use dageist_engine_contract::{Call, Location, Refusal, Rule, Schema, Segment, Value};

use super::reader::named_file;

mod csv;

/// The parameter of a writer that names its file.
const PATH: &str = "path";

/// The `compression` of a writer and its level.
const COMPRESSION: &str = "compression";
const LEVEL: &str = "compression_level";

/// The writer entries of an IPC file and of a file of JSON lines.
const IPC: &str = "LazyFrame.sink_ipc";
const NDJSON: &str = "LazyFrame.sink_ndjson";

/// Why a writer cannot write, and where in the writer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriterRefusal {
    location: Location,
    refusal: Refusal,
}

impl WriterRefusal {
    fn at(path: impl IntoIterator<Item = Segment>, refusal: Refusal) -> Self {
        Self {
            location: path.into_iter().fold(Location::of_writer(), Location::then),
            refusal,
        }
    }

    fn at_parameter(parameter: &str, refusal: Refusal) -> Self {
        Self::at([Segment::Parameter(parameter.to_owned())], refusal)
    }

    /// Where, in the writer.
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

impl fmt::Display for WriterRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.location, self.refusal)
    }
}

impl std::error::Error for WriterRefusal {}

/// The absolute path of the one file that `call`, the call of a writer, writes, where no rule
/// refuses the call or `table`, the columns and dtypes of the table that it writes. A relative
/// path is inside `folder`, the folder of the workspace. `table` is `None` where the steps of the
/// query give no table, and the rules on the table are then not judged.
///
/// The rules on a writer are judged here and not where a document is read, so that one argument
/// that they refuse does not stop a workspace from opening. The rules on the arguments judge what
/// the document writes. Not each argument that Python refuses has a rule: the builder of the
/// adapter alone refuses `None` for a Boolean of a writer, as Python does.
/// Whether the path can be written is not judged here.
///
/// The rules answer in an order of dageist's own. For a CSV file it is the path, its ending, the
/// level of the codec, `float_precision`, the characters and the formats, `decimal_comma` and
/// the table. For a file of JSON lines it is the path, its ending, the level and the table, and
/// for an IPC file the path, `record_batch_size` and the table. For a Parquet file it is the path,
/// the level, `row_group_size`, `data_page_size`, `metadata` and the table: Python's binding
/// refuses a negative `row_group_size` or `data_page_size` before the codec checks the range of
/// its level, so of a call that has both faults, dageist names the level and Python the size.
///
/// # Errors
///
/// When the call gives no path, when a rule refuses the path, another argument or a column of the
/// table, or when the path is relative and there is no folder.
pub fn writer_file(
    call: &Call,
    table: Option<&Schema>,
    folder: Option<&Path>,
) -> Result<PathBuf, WriterRefusal> {
    let path = named_file(call, PATH, folder)
        .map_err(|refusal| WriterRefusal::at_parameter(PATH, refusal))?;
    match call.entry_id() {
        csv::ENTRY => csv::judge(call, &path)?,
        NDJSON => judge_external_compression(call, &path)?,
        IPC => judge_size_in_rows(call, "record_batch_size")?,
        _ => {
            judge_level(call)?;
            judge_size_in_rows(call, "row_group_size")?;
            judge_data_page_size(call)?;
            judge_metadata(call)?;
        }
    }
    if let Some(table) = table {
        judge_table(call, table)?;
    }
    Ok(path)
}

/// Refuses a `compression_level` out of the range of the `compression` of the call, or, for a
/// `compression` that takes no level, out of the range of an `Int32`, as Python takes it.
fn judge_level(call: &Call) -> Result<(), WriterRefusal> {
    let Some(Value::Integer(level)) = call.argument(LEVEL) else {
        return Ok(());
    };
    let Some(word) = word_of(call, COMPRESSION) else {
        return Ok(());
    };
    let range = match word.as_str() {
        "gzip" => 0..=9,
        "brotli" => 0..=11,
        "zstd" => 1..=22,
        _ => i64::from(i32::MIN)..=i64::from(i32::MAX),
    };
    if range.contains(level) {
        return Ok(());
    }
    Err(WriterRefusal::at_parameter(
        LEVEL,
        rule_refusal_because(
            Rule::CompressionLevelFitsTheCompression,
            &format_args!("`compression_level` is `{level}`, with `compression` `\"{word}\"`."),
        ),
    ))
}

/// The word of the choice `parameter` as the call writes it, or else the default of the parameter
/// of the entry that the call calls.
fn word_of(call: &Call, parameter: &str) -> Option<String> {
    if let Some(Value::Choice(word)) = call.argument(parameter) {
        return Some(word.clone());
    }
    let declared = dageist_catalog::entry(call.entry_id())?
        .parameters()
        .iter()
        .find(|declared| declared.name() == parameter)?;
    match declared.default().value() {
        DefaultValue::String(word) => Some(word),
        _ => None,
    }
}

/// Refuses a size in rows of `parameter` out of the range of the row index.
fn judge_size_in_rows(call: &Call, parameter: &str) -> Result<(), WriterRefusal> {
    judge_integer(call, parameter, Rule::SizeInRowsFitsTheIndex, |size| {
        u32::try_from(size).is_ok()
    })
}

/// Refuses, of a writer whose file Polars compresses as a whole, where `path` names its file: the
/// ending of the path where `check_extension` is not `False`, as Polars judges a path that it
/// opens, and then the level of the codec.
fn judge_external_compression(call: &Call, path: &Path) -> Result<(), WriterRefusal> {
    judge_extension(call, path)?;
    judge_external_level(call)
}

/// Refuses, where `check_extension` is not `False`, the ending of `path` that does not fit
/// `compression`.
fn judge_extension(call: &Call, path: &Path) -> Result<(), WriterRefusal> {
    if matches!(
        call.argument("check_extension"),
        Some(Value::Boolean(Some(false) | None))
    ) {
        return Ok(());
    }
    let Some(word) = word_of(call, COMPRESSION) else {
        return Ok(());
    };
    let ending = path.extension().and_then(std::ffi::OsStr::to_str);
    let fits = match word.as_str() {
        "gzip" => ending.is_none_or(|ending| ending == "gz"),
        "zstd" => ending.is_none_or(|ending| ending == "zst"),
        _ => !matches!(ending, Some("gz" | "zst" | "zstd")),
    };
    if fits {
        return Ok(());
    }
    let written = match call.argument(PATH) {
        Some(Value::Path(text)) => text,
        _ => "",
    };
    Err(WriterRefusal::at_parameter(
        PATH,
        rule_refusal_because(
            Rule::ExtensionFitsTheCompression,
            &format_args!("The path is `{written}`, with `compression` `\"{word}\"`."),
        ),
    ))
}

/// Refuses a `compression_level` out of `0..=9` for `gzip`, or else out of the range of a
/// `UInt32`, as Python takes it.
fn judge_external_level(call: &Call) -> Result<(), WriterRefusal> {
    let Some(Value::Integer(level)) = call.argument(LEVEL) else {
        return Ok(());
    };
    let Some(word) = word_of(call, COMPRESSION) else {
        return Ok(());
    };
    let fits = if word == "gzip" {
        (0..=9).contains(level)
    } else {
        u32::try_from(*level).is_ok()
    };
    if fits {
        return Ok(());
    }
    Err(WriterRefusal::at_parameter(
        LEVEL,
        rule_refusal_because(
            Rule::ExternalCompressionLevelFitsTheCompression,
            &format_args!("`compression_level` is `{level}`, with `compression` `\"{word}\"`."),
        ),
    ))
}

/// Refuses a negative `data_page_size`.
fn judge_data_page_size(call: &Call) -> Result<(), WriterRefusal> {
    judge_integer(
        call,
        "data_page_size",
        Rule::DataPageSizeIsUnsigned,
        |size| size >= 0,
    )
}

/// Refuses by `rule` an integer of `parameter` that `fits` does not take.
fn judge_integer(
    call: &Call,
    parameter: &str,
    rule: Rule,
    fits: impl Fn(i64) -> bool,
) -> Result<(), WriterRefusal> {
    match call.argument(parameter) {
        Some(Value::Integer(value)) if !fits(*value) => Err(WriterRefusal::at_parameter(
            parameter,
            rule_refusal_because(rule, &format_args!("`{parameter}` is `{value}`.")),
        )),
        _ => Ok(()),
    }
}

/// Refuses `metadata` that holds a key twice, or the key `ARROW:schema`.
fn judge_metadata(call: &Call) -> Result<(), WriterRefusal> {
    const METADATA: &str = "metadata";
    let Some(Value::Pairs(pairs)) = call.argument(METADATA) else {
        return Ok(());
    };
    let refused = |at: usize, rule: Rule, key: &str| {
        WriterRefusal::at(
            [Segment::Parameter(METADATA.to_owned()), Segment::Key(at)],
            rule_refusal_because(rule, &format_args!("The key is `{key}`.")),
        )
    };
    let mut keys = Vec::with_capacity(pairs.len());
    for (at, (key, _)) in pairs.iter().enumerate() {
        let Value::String(key) = key else {
            continue;
        };
        if keys.contains(&key) {
            return Err(refused(at, Rule::MetadataKeysAreNamedOnce, key));
        }
        if key == "ARROW:schema" {
            return Err(refused(at, Rule::MetadataKeepsArrowSchema, key));
        }
        keys.push(key);
    }
    Ok(())
}

/// Refuses a `table` of zero columns, or else the first column of it, that the writer cannot
/// write.
fn judge_table(call: &Call, table: &Schema) -> Result<(), WriterRefusal> {
    if table.columns().is_empty()
        && let Some(rule) = forbids_written_without_a_column(call.entry_id())
    {
        return Err(WriterRefusal::at(
            [],
            rule_refusal_because(rule, &"The table has zero columns."),
        ));
    }
    for column in table.columns() {
        if let Some((rule, words)) = forbids_written(call.entry_id(), column.name(), column.dtype())
        {
            return Err(WriterRefusal::at([], rule_refusal_because(rule, &words)));
        }
    }
    Ok(())
}
