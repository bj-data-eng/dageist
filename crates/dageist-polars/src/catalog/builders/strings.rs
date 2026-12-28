//! Builders of the methods of the `str` namespace.

use super::super::refusals::zfill_width;
use super::super::{Arguments, BuildError, PatternMeans, backend_error};
use super::reading::{
    TransferEncoding, index, integer, one_character, pattern_with_literal, transfer_encoding,
};
use dageist_catalog::choices::UNICODE_FORM;
use polars::prelude::{Expr, NULL, PolarsError, UnicodeForm, lit};

/// The characters a trim takes off, which Python makes the null literal where none are given, and
/// then Polars trims whitespace.
pub(super) fn characters(arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(arguments
        .expression("characters")?
        .unwrap_or_else(|| lit(NULL)))
}

pub(super) fn str_strip_chars(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.str().strip_chars(characters(arguments)?))
}

pub(super) fn str_strip_chars_start(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.str().strip_chars_start(characters(arguments)?))
}

pub(super) fn str_strip_chars_end(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.str().strip_chars_end(characters(arguments)?))
}

pub(super) fn str_strip_prefix(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .str()
        .strip_prefix(arguments.required_expression("prefix")?))
}

pub(super) fn str_strip_suffix(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .str()
        .strip_suffix(arguments.required_expression("suffix")?))
}

pub(super) fn str_starts_with(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .str()
        .starts_with(arguments.required_expression("prefix")?))
}

pub(super) fn str_ends_with(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .str()
        .ends_with(arguments.required_expression("suffix")?))
}

/// As Python's `slice` takes its arguments: a length that is not given is the null literal, which
/// is the rest of the string.
pub(super) fn str_slice(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.str().slice(
        arguments.required_expression("offset")?,
        arguments.expression("length")?.unwrap_or_else(|| lit(NULL)),
    ))
}

pub(super) fn str_head(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.str().head(arguments.required_expression("n")?))
}

pub(super) fn str_tail(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.str().tail(arguments.required_expression("n")?))
}

pub(super) fn str_pad_start(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.str().pad_start(
        arguments.required_expression("length")?,
        one_character(arguments, "fill_char", ' ')?,
    ))
}

pub(super) fn str_pad_end(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.str().pad_end(
        arguments.required_expression("length")?,
        one_character(arguments, "fill_char", ' ')?,
    ))
}

pub(super) fn str_zfill(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .str()
        .zfill(zfill_width(arguments.required_expression("length")?)?))
}

/// As Python's `split` takes its arguments: by a literal string where `literal` is true, and
/// otherwise by a pattern, which Polars splits at each match. `strict` is for a pattern: it decides
/// whether an invalid pattern is refused at execution or gives a null, so beside a literal string
/// it changes nothing.
pub(super) fn str_split(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let by = arguments.required_expression("by")?;
    let inclusive = arguments.boolean("inclusive", false)?;
    Ok(if arguments.boolean("literal", true)? {
        if inclusive {
            expr.str().split_inclusive(by)
        } else {
            expr.str().split(by)
        }
    } else {
        let strict = arguments.boolean("strict", true)?;
        if inclusive {
            expr.str().split_regex_inclusive(by, strict)
        } else {
            expr.str().split_regex(by, strict)
        }
    })
}

/// One string, as Python's `join` gives it: every value of the column joined by the delimiter,
/// a null being skipped unless it is asked to make the whole a null.
pub(super) fn str_join(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let delimiter = arguments.string("delimiter")?.unwrap_or_default();
    Ok(expr
        .str()
        .join(&delimiter, arguments.boolean("ignore_nulls", true)?))
}

pub(super) fn str_contains(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let (pattern, literal) = pattern_with_literal(arguments)?;
    // `strict` is for a pattern, as `literal` true takes a literal string that is never refused.
    Ok(if literal {
        expr.str().contains_literal(pattern)
    } else {
        expr.str()
            .contains(pattern, arguments.boolean("strict", true)?)
    })
}

pub(super) fn str_contains_any(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.str().contains_any(
        arguments.required_expression("patterns")?,
        arguments.boolean("ascii_case_insensitive", false)?,
    ))
}

/// The Booleans `str.extract_many`, `str.find_many` and `bin.find_many` are given, which Python
/// refuses to read where overlapping matches are asked of the match that starts first, before it
/// asks Polars.
pub(super) fn match_parameters(arguments: &Arguments) -> Result<(bool, bool, bool), BuildError> {
    let ascii_case_insensitive = arguments.boolean("ascii_case_insensitive", false)?;
    let overlapping = arguments.boolean("overlapping", false)?;
    let leftmost = arguments.boolean("leftmost", false)?;
    if overlapping && leftmost {
        return Err(backend_error(PolarsError::InvalidOperation(
            "can not match overlapping patterns when leftmost == True".into(),
        )));
    }
    Ok((ascii_case_insensitive, overlapping, leftmost))
}

pub(super) fn str_extract_many(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let (ascii_case_insensitive, overlapping, leftmost) = match_parameters(arguments)?;
    Ok(expr.str().extract_many(
        arguments.required_expression("patterns")?,
        ascii_case_insensitive,
        overlapping,
        leftmost,
    ))
}

pub(super) fn str_find_many(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let (ascii_case_insensitive, overlapping, leftmost) = match_parameters(arguments)?;
    Ok(expr.str().find_many(
        arguments.required_expression("patterns")?,
        ascii_case_insensitive,
        overlapping,
        leftmost,
    ))
}

pub(super) fn str_replace_many(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.str().replace_many(
        arguments.required_expression("patterns")?,
        arguments.required_expression("replace_with")?,
        arguments.boolean("ascii_case_insensitive", false)?,
        arguments.boolean("leftmost", false)?,
    ))
}

pub(super) fn str_count_matches(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let (pattern, literal) = pattern_with_literal(arguments)?;
    Ok(expr.str().count_matches(pattern, literal))
}

pub(super) fn str_find(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let (pattern, literal) = pattern_with_literal(arguments)?;
    Ok(if literal {
        expr.str().find_literal(pattern)
    } else {
        expr.str().find(pattern, arguments.boolean("strict", true)?)
    })
}

/// As Python's `replace` takes its arguments: the first `n` matches are replaced, and all of them
/// where `n` is negative.
pub(super) fn str_replace(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let (pattern, literal) = pattern_with_literal(arguments)?;
    Ok(expr.str().replace_n(
        pattern,
        arguments.required_expression("value")?,
        literal,
        integer(arguments, "n", 1)?,
    ))
}

pub(super) fn str_replace_all(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let (pattern, literal) = pattern_with_literal(arguments)?;
    Ok(expr
        .str()
        .replace_all(pattern, arguments.required_expression("value")?, literal))
}

pub(super) fn str_extract(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.str().extract(
        lit(arguments.pattern("pattern", PatternMeans::RegularExpression)?),
        index(arguments, "group_index", 1)?,
    ))
}

pub(super) fn str_extract_all(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.str().extract_all(lit(
        arguments.pattern("pattern", PatternMeans::RegularExpression)?
    )))
}

pub(super) fn str_extract_groups(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let pattern = arguments.pattern("pattern", PatternMeans::RegularExpression)?;
    expr.str().extract_groups(&pattern).map_err(backend_error)
}

pub(super) fn str_escape_regex(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.str().escape_regex())
}

/// The Unicode normal form named by Python's `form`, `NFC` where none is given.
pub(super) fn str_normalize(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let form = match arguments.choice("form", UNICODE_FORM, "NFC")? {
        "NFKC" => UnicodeForm::NFKC,
        "NFD" => UnicodeForm::NFD,
        "NFKD" => UnicodeForm::NFKD,
        _ => UnicodeForm::NFC,
    };
    Ok(expr.str().normalize(form))
}

/// Python's `encode`, which dispatches on its required `encoding` to the method of Polars that
/// writes hexadecimal or base64, and refuses any other word before it asks Polars.
pub(super) fn str_encode(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(match transfer_encoding(arguments)? {
        TransferEncoding::Base64 => expr.str().base64_encode(),
        TransferEncoding::Hex => expr.str().hex_encode(),
    })
}

/// As Python's `decode` takes its arguments: `strict`, which refuses a value that the encoding
/// does not read where it is true, is true where it is not given.
pub(super) fn str_decode(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let strict = arguments.boolean("strict", true)?;
    Ok(match transfer_encoding(arguments)? {
        TransferEncoding::Base64 => expr.str().base64_decode(strict),
        TransferEncoding::Hex => expr.str().hex_decode(strict),
    })
}

/// The value at the path, a string literal, as Python's `json_path_match` takes it.
pub(super) fn str_json_path_match(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let path = arguments
        .string("json_path")?
        .ok_or_else(|| BuildError::Missing {
            parameter: "json_path".into(),
        })?;
    Ok(expr.str().json_path_match(lit(path)))
}
