//! The rules on the arguments of `LazyFrame.sink_csv`: the characters that can write a file
//! whose rows and fields cannot be told apart, the sizes that Polars cannot hold and the ending
//! of the path against `compression`.

use std::path::Path;

use dageist_catalog::allowed::rule_refusal_because;
use dageist_catalog::temporal_format::literal_text;
use dageist_engine_contract::{Call, Rule, Value};

use super::{COMPRESSION, LEVEL, PATH, WriterRefusal, judge_integer, word_of};

/// The writer entry of a CSV file.
pub(super) const ENTRY: &str = "LazyFrame.sink_csv";

const SEPARATOR: &str = "separator";
const QUOTE_CHAR: &str = "quote_char";
const LINE_TERMINATOR: &str = "line_terminator";
const NULL_VALUE: &str = "null_value";
const QUOTE_STYLE: &str = "quote_style";

/// The parameters that hold a format of temporal values, in the order of the signature.
const FORMATS: [&str; 3] = ["datetime_format", "date_format", "time_format"];

/// The string of `parameter` as the call writes it.
fn written<'a>(call: &'a Call, parameter: &str) -> Option<&'a str> {
    match call.argument(parameter) {
        Some(Value::String(written)) => Some(written),
        _ => None,
    }
}

/// The characters of a call that the file is split by, each as the call writes it or else as
/// Python gives it by default.
struct Characters<'a> {
    separator: &'a str,
    quote_char: &'a str,
    line_terminator: &'a str,
}

impl<'a> Characters<'a> {
    fn of(call: &'a Call) -> Self {
        Self {
            separator: written(call, SEPARATOR).unwrap_or(","),
            quote_char: written(call, QUOTE_CHAR).unwrap_or("\""),
            line_terminator: written(call, LINE_TERMINATOR).unwrap_or("\n"),
        }
    }

    /// Whether `text` holds a character that ends a line: `\n`, `\r` or one of
    /// `line_terminator`, as Polars quotes a string that holds one.
    fn holds_a_line_end(&self, text: &str) -> bool {
        text.contains(['\n', '\r']) || text.chars().any(|c| self.line_terminator.contains(c))
    }
}

/// Refuses the first argument of `call` that a rule refuses, where its path `path` names a file:
/// the ending of the path, the level of the codec, `float_precision`, `separator`, `quote_char`,
/// `line_terminator`, `null_value`, the formats and `decimal_comma`, in that order.
pub(super) fn judge(call: &Call, path: &Path) -> Result<(), WriterRefusal> {
    judge_extension(call, path)?;
    judge_level(call)?;
    judge_integer(call, "float_precision", Rule::FloatPrecisionFits, |n| {
        u16::try_from(n).is_ok()
    })?;
    let decimal_comma = is_set(call, "decimal_comma");
    judge_byte(call, SEPARATOR, false)?;
    judge_byte(call, QUOTE_CHAR, decimal_comma)?;
    let characters = Characters::of(call);
    judge_quote_char(call, &characters)?;
    judge_line_terminator(&characters, decimal_comma)?;
    judge_null_value(call, &characters)?;
    judge_formats(call, &characters)?;
    judge_scientific_decimal_comma(call)
}

/// Whether `call` gives the Boolean `parameter` as `True`.
fn is_set(call: &Call, parameter: &str) -> bool {
    matches!(call.argument(parameter), Some(Value::Boolean(Some(true))))
}

/// Whether values or the ends of lines are written with `character`: an ASCII letter or digit,
/// `+`, `-`, `.`, or `,` where `comma` says that a numeric value writes it.
fn is_written_by_a_value(character: char, comma: bool) -> bool {
    character.is_ascii_alphanumeric()
        || matches!(character, '+' | '-' | '.')
        || (comma && character == ',')
}

fn refused(parameter: &str, rule: Rule, words: &std::fmt::Arguments<'_>) -> WriterRefusal {
    WriterRefusal::at_parameter(parameter, rule_refusal_because(rule, words))
}

/// Refuses, where `check_extension` is not `False`, the ending of `path` that does not fit
/// `compression`, as Polars judges a path that it opens.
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
    Err(refused(
        PATH,
        Rule::ExtensionFitsTheCompression,
        &format_args!(
            "The path is `{}`, with `compression` `\"{word}\"`.",
            written_path(call)
        ),
    ))
}

/// The path as the call writes it.
fn written_path(call: &Call) -> &str {
    match call.argument(PATH) {
        Some(Value::Path(text)) => text,
        _ => "",
    }
}

/// Refuses a `compression_level` out of `0..=9` for `gzip`, or else out of the range of a
/// `UInt32`, as Python takes it.
fn judge_level(call: &Call) -> Result<(), WriterRefusal> {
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
    Err(refused(
        LEVEL,
        Rule::CsvCompressionLevelFitsTheCompression,
        &format_args!("`compression_level` is `{level}`, with `compression` `\"{word}\"`."),
    ))
}

/// Refuses a `separator` or `quote_char` that is not one byte, or that values or the ends of
/// lines are written with. `comma` says that a numeric value writes a `,` that the parameter must
/// not be, as `decimal_comma` does for `quote_char`.
fn judge_byte(call: &Call, parameter: &str, comma: bool) -> Result<(), WriterRefusal> {
    let Some(text) = written(call, parameter) else {
        return Ok(());
    };
    let &[byte] = text.as_bytes() else {
        return Err(refused(
            parameter,
            Rule::CsvWriterByteIsOneByte,
            &format_args!("`{parameter}` is `{text:?}`."),
        ));
    };
    let byte = char::from(byte);
    if matches!(byte, '\n' | '\r') || is_written_by_a_value(byte, comma) {
        return Err(refused(
            parameter,
            Rule::CsvByteStandsApartFromValues,
            &format_args!("`{parameter}` is `{text:?}`."),
        ));
    }
    Ok(())
}

/// Refuses a `quote_char` that is the `separator`. The refusal is at `quote_char` where the call
/// writes it, and otherwise at `separator`.
fn judge_quote_char(call: &Call, characters: &Characters<'_>) -> Result<(), WriterRefusal> {
    if characters.quote_char != characters.separator {
        return Ok(());
    }
    let at = if call.argument(QUOTE_CHAR).is_some() {
        QUOTE_CHAR
    } else {
        SEPARATOR
    };
    Err(refused(
        at,
        Rule::CsvWriterQuoteCharDiffers,
        &format_args!(
            "`quote_char` and `separator` are both `{:?}`.",
            characters.quote_char
        ),
    ))
}

/// Refuses a `line_terminator` that holds the `separator` or the `quote_char`, or no character
/// apart from those that values are written with, the empty string among them. `comma` says that
/// a numeric value writes a `,`, as `decimal_comma` makes it.
fn judge_line_terminator(characters: &Characters<'_>, comma: bool) -> Result<(), WriterRefusal> {
    let terminator = characters.line_terminator;
    if !terminator.contains(characters.separator)
        && !terminator.contains(characters.quote_char)
        && !terminator
            .chars()
            .all(|character| is_written_by_a_value(character, comma))
    {
        return Ok(());
    }
    Err(refused(
        LINE_TERMINATOR,
        Rule::LineTerminatorEndsARow,
        &format_args!("`line_terminator` is `{terminator:?}`."),
    ))
}

/// Whether the `quote_style` of the call leaves a value that is no string as it is written:
/// `"necessary"`, which Python gives where the call gives none, or `"never"`.
fn quotes_no_temporal_value(call: &Call) -> bool {
    matches!(
        word_of(call, QUOTE_STYLE).as_deref(),
        None | Some("necessary" | "never")
    )
}

/// Refuses a `null_value` that holds the `quote_char`, or, under another `quote_style` than
/// `"always"`, the `separator` or a line end.
fn judge_null_value(call: &Call, characters: &Characters<'_>) -> Result<(), WriterRefusal> {
    let Some(null) = written(call, NULL_VALUE) else {
        return Ok(());
    };
    let quoted = word_of(call, QUOTE_STYLE).as_deref() == Some("always");
    if !null.contains(characters.quote_char)
        && (quoted || (!null.contains(characters.separator) && !characters.holds_a_line_end(null)))
    {
        return Ok(());
    }
    Err(refused(
        NULL_VALUE,
        Rule::NullValueNeedsNoQuotes,
        &format_args!("`null_value` is `{null:?}`."),
    ))
}

/// Refuses a format whose text holds the `quote_char`, or, where temporal values are not quoted,
/// the `separator` or a line end.
fn judge_formats(call: &Call, characters: &Characters<'_>) -> Result<(), WriterRefusal> {
    let unquoted = quotes_no_temporal_value(call);
    for parameter in FORMATS {
        let Some(format) = written(call, parameter) else {
            continue;
        };
        let text = literal_text(format);
        if text.contains(characters.quote_char)
            || (unquoted
                && (text.contains(characters.separator) || characters.holds_a_line_end(&text)))
        {
            return Err(refused(
                parameter,
                Rule::TemporalFormatNeedsNoQuotes,
                &format_args!("`{parameter}` is `{format:?}`."),
            ));
        }
    }
    Ok(())
}

/// Refuses `decimal_comma` and `float_scientific` at `True` with no `float_precision`.
fn judge_scientific_decimal_comma(call: &Call) -> Result<(), WriterRefusal> {
    if is_set(call, "decimal_comma")
        && is_set(call, "float_scientific")
        && !matches!(call.argument("float_precision"), Some(Value::Integer(_)))
    {
        return Err(refused(
            "float_scientific",
            Rule::ScientificDecimalCommaNeedsAPrecision,
            &format_args!("`float_precision` is not set."),
        ));
    }
    Ok(())
}
