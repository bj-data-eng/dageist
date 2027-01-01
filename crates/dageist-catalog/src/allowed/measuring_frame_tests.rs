//! A refusal read from the tables says nothing of the frame they were measured on.
//!
//! The tables record what Polars said on a small frame of its own: its columns `a` and `b`, three
//! rows, and the strings `1d` and `2d`. A refusal the walk reads from them is shown as the refusal
//! of the person's own step, so it holds no name of a column or a series of that frame, no count of
//! its values and none of its sample values.
//!
//! The detector below is written by hand, from the names the tables' generator and the world give
//! the frame, and from the forms in which Polars writes a name. It knows nothing of the rewrites in
//! `measuring_frame.rs`, so a shape of error a refresh of the tables adds fails the test over every
//! refusal until it has a rewrite.

use std::collections;

use dageist_engine_contract::{Refusal, RefusalSource, Stage};

use super::table::Tables;
use super::{Outcome, Reason, ResultLength, count_refusal, reason_parts, recorded_refusal};

/// The names of the columns the tables were measured with, and where each comes from: `a` and `b`
/// are the receiver and the argument, `f` a Boolean column and `k` a key, in `LEFT` of
/// `crates/dageist-polars/fuzz/tests/tables/generate.rs`; `ra`, `rb`, `rf` and `rk` are the same of
/// the table a join takes, `OTHER` there; `g` and `h` are the columns of strings, `u` the column of
/// integers and `key` the join key that `side` of `tests/tables/sample.rs` adds; `n` and `m` are
/// the helpers of `HELPERS` in `crates/dageist-polars/fuzz/src/world.rs`.
const COLUMNS: &[&str] = &[
    "a", "b", "f", "k", "ra", "rb", "rf", "rk", "g", "h", "u", "key", "n", "m",
];

/// The names Polars gives a series the frame's own columns are not: `literal` and `scalar` of a
/// value written in the call (`Series::new("literal"` in `tests/tables/rebuilt.rs`), `len` and
/// `datetime` of the functions of those names, `x` of a field of the struct the world holds, the
/// names Polars makes up for a column it builds inside a plan, and no name at all.
const SERIES: &[&str] = &[
    "literal",
    "scalar",
    "len",
    "datetime",
    "x",
    "_POLARS_TMP_PHYS_",
    "_POLARS_",
    "__POLARS_HAVING_",
    "",
];

/// The forms in which Polars writes the name of a column or a series: what comes before the name
/// and what comes after it, where something does.
const FORMS: &[(&str, &str)] = &[
    ("column '", "'"),
    ("series '", "'"),
    ("series with name `", "`"),
    ("column with name '", "'"),
    ("output name '", "'"),
    ("found \"", "\""),
    ("(name: ", ","),
    (" for column ", ""),
    ("col(\"", "\")"),
    ("join keys don't match - `", "`: "),
    (" does not match `", "`: "),
];

/// The forms of a count of the frame's values and of its sample values.
const VALUES: &[&str] = &[
    " out of ",
    "values: [",
    "the input DataFrame: ",
    "BinaryOwned(",
    // The codes of a `Categorical` and an `Enum` value, with the size of the mapping of the
    // process.
    "CategoricalOwned(",
    "EnumOwned(",
    // The categories of the measured `Enum`, which hold sample strings of the frame.
    "Enum(categories=[",
];

/// Whether `error` holds `form` with `name` between its two halves, and, where nothing follows the
/// name in the form, no more of a word after it.
fn writes(error: &str, (before, after): (&str, &str), name: &str) -> bool {
    let written = format!("{before}{name}{after}");
    error.match_indices(&written).any(|(at, _)| {
        !after.is_empty()
            || error[at + written.len()..]
                .chars()
                .next()
                .is_none_or(|next| !(next.is_alphanumeric() || next == '_'))
    })
}

/// What `error` says of the frame the tables were measured on: each name of a column or a series in
/// the form it is written in, each form that writes a name this list lacks, and each count or
/// sample value. Empty where it says nothing of it.
fn names_the_frame(error: &str) -> Vec<String> {
    let mut named = Vec::new();
    for form in FORMS {
        let mut found = false;
        for name in COLUMNS.iter().chain(SERIES) {
            if writes(error, *form, name) {
                named.push(format!("{}{name}{}", form.0, form.1));
                found = true;
            }
        }
        if !found && error.contains(form.0) {
            named.push(format!("a name after `{}`", form.0));
        }
    }
    for form in VALUES {
        if error.contains(form) {
            named.push((*form).to_owned());
        }
    }
    named
}

#[test]
fn the_detector_names_each_form_in_which_polars_writes_a_name_of_the_frame() {
    for (error, expected) in [
        (
            "conversion from `str` to `f64` failed in column 'a' for 2 out of 3 values: [\"1d\", \"2d\"]",
            vec!["column 'a'", " out of ", "values: ["],
        ),
        (
            "invalid series dtype: expected `List`, got `i64` for series with name `ra`",
            vec!["series with name `ra`"],
        ),
        (
            "could not evaluate comparison between series 'a' of dtype: X and series '' of dtype: Y",
            vec!["series 'a'", "series ''"],
        ),
        (
            "'horizontal_mean' expects numeric expressions, found \"b\" (dtype=u8)",
            vec!["found \"b\""],
        ),
        (
            "concat_arr dtype mismatch: expected X or Y dtype to match dtype of first input column (name: a, dtype: Z), got W instead for column b",
            vec!["(name: a,", " for column b"],
        ),
        (
            "duplicate: column with name 'literal' has more than one occurrence",
            vec!["column with name 'literal'"],
        ),
        (
            "duplicate: projections contained duplicate output name 'f'. It's possible",
            vec!["output name 'f'"],
        ),
        (
            "datatypes of join keys don't match - `_POLARS_`: dyn int on left does not match `key`: i32 on right",
            vec![
                "join keys don't match - `_POLARS_`: ",
                " does not match `key`: ",
            ],
        ),
        (
            "arithmetic on dtypes u128 and str is not allowed (lhs: column 'a', rhs: expression `[(\"0\") + (col(\"a\"))].cast(String)`); try an explicit cast first",
            vec!["column 'a'", "col(\"a\")"],
        ),
        (
            "lengths don't match: the order by expression evaluated to a length: 2 that doesn't match the input DataFrame: 3",
            vec!["the input DataFrame: "],
        ),
        (
            "invalid dtype for `ones`; found Enum(categories=['1d', 'a'])",
            vec!["Enum(categories=["],
        ),
        // A name this list lacks is found by the form.
        (
            "invalid series dtype: expected `List`, got `i64` for series with name `zzz`",
            vec!["a name after `series with name ``"],
        ),
    ] {
        assert_eq!(names_the_frame(error), expected, "{error}");
    }
}

#[test]
fn the_detector_says_nothing_of_an_error_that_names_nothing_of_the_frame() {
    for error in [
        "`round` operation not supported for dtype `str` (expected: date/datetime)",
        "cannot cast List type (inner: 'i64', to: 'str')",
        "lengths don't match: 'new' must be a scalar value in `replace`; use a literal or an aggregation such as `.item()`, `.first()` or, for a list, `.implode()`",
        "expected List data type for list operation, got: Struct({'x': Int64, 'y': String})",
        "filter predicate must be of type `Boolean`, got `Struct({'a': Int64, 'b': Int64})`",
        "Invalid date components (1970, 1, 0) supplied",
        "casting from Date to Boolean not supported",
        "arithmetic on dtypes u128 and str is not allowed; try an explicit cast first",
    ] {
        assert_eq!(names_the_frame(error), Vec::<String>::new(), "{error}");
    }
}

/// What `recorded_refusal` makes of an error of Polars at `stage`, for the cases below.
fn read(stage: Stage, error: &str) -> String {
    let refusal = recorded_refusal(&Reason {
        stage,
        text: error.to_owned(),
    });
    assert_eq!(refusal.source(), RefusalSource::Polars(stage), "{error}");
    let parts = reason_parts(&refusal);
    assert_eq!(parts.statement(), None, "{error}");
    assert_eq!(parts.detail(), None, "{error}");
    assert_eq!(parts.polars(), Some(refusal.reason()), "{error}");
    refusal.reason().to_owned()
}

#[test]
fn each_shape_of_error_that_names_the_frame_loses_what_names_it_and_nothing_else() {
    use Stage::{Execution, SchemaResolution};
    let mut wrong = Vec::new();
    for (stage, error, expected) in [
        // The name of the series is the tail.
        (
            Execution,
            "invalid series dtype: expected `String`, got `i128` for series with name `a`",
            "invalid series dtype: expected `String`, got `i128`",
        ),
        (
            Execution,
            "invalid series dtype: expected `List`, got `array[u32, 2]` for series with name `ra`",
            "invalid series dtype: expected `List`, got `array[u32, 2]`",
        ),
        (
            Execution,
            "invalid series dtype: expected `Duration`, got `list[duration[μs]]` for series with name `_POLARS_TMP_PHYS_`",
            "invalid series dtype: expected `Duration`, got `list[duration[μs]]`",
        ),
        (
            Execution,
            "invalid series dtype: expected `Int64`, got `struct[2]` for series with name ``",
            "invalid series dtype: expected `Int64`, got `struct[2]`",
        ),
        // The two names are inside; the two dtypes and the operator stay.
        (
            Execution,
            "could not evaluate comparison between series 'a' of dtype: List(Date) and series 'b' of dtype: Float16",
            "could not evaluate comparison between series of dtype: List(Date) and series of dtype: Float16",
        ),
        (
            Execution,
            "could not evaluate '>=' comparison between series 'a' of dtype: UInt16 and series 'b' of dtype: Time",
            "could not evaluate '>=' comparison between series of dtype: UInt16 and series of dtype: Time",
        ),
        (
            Execution,
            "could not evaluate comparison between series 'a' of dtype: Datetime('μs', 'UTC') and series '' of dtype: UInt8",
            "could not evaluate comparison between series of dtype: Datetime('μs', 'UTC') and series of dtype: UInt8",
        ),
        (
            Execution,
            "cannot perform '<=' comparison between series 'a' of dtype: struct[2] and series 'a' of dtype: struct[2]",
            "cannot perform '<=' comparison between series of dtype: struct[2] and series of dtype: struct[2]",
        ),
        // The count of values and the sample values are the tail.
        (
            Execution,
            "conversion from `str` to `f64` failed in column 'a' for 2 out of 3 values: [\"1d\", \"2d\"]",
            "conversion from `str` to `f64` failed",
        ),
        (
            Execution,
            "invalid value of 'k' in top_k: BinaryOwned([49])",
            "invalid value of 'k' in top_k",
        ),
        (
            Execution,
            "invalid value of 'k' in top_k: CategoricalOwned(0, CategoricalMapping { max_categories: 4294967295, upper_bound: 2 })",
            "invalid value of 'k' in top_k",
        ),
        (
            Execution,
            "invalid value of 'n' in shift: EnumOwned(2, CategoricalMapping { max_categories: 7, upper_bound: 7 })",
            "invalid value of 'n' in shift",
        ),
        (
            SchemaResolution,
            "invalid dtype for `ones`; found Enum(categories=['1d', 'a'])",
            "invalid dtype for `ones`; found Enum([...])",
        ),
        (
            Execution,
            "conversion from `str` to `i64` failed in column '' for 3 out of 3 values: [\"a\", \"b\", \"c\"]",
            "conversion from `str` to `i64` failed",
        ),
        (
            Execution,
            "conversion from `struct[2]` to `str` failed in column 'b' for 1 out of 3 values: [{null,null}]",
            "conversion from `struct[2]` to `str` failed",
        ),
        (
            Execution,
            "conversion from `f16` to `null` failed in column 'b' for 2 out of 3 values: [1.0, 3.0]",
            "conversion from `f16` to `null` failed",
        ),
        (
            SchemaResolution,
            "conversion from `i64` to `null` failed in column 'literal' for 1 out of 1 values: [1]",
            "conversion from `i64` to `null` failed",
        ),
        (
            SchemaResolution,
            "conversion from `i32` to `null` failed in column 'scalar' for 1 out of 1 values: [0]",
            "conversion from `i32` to `null` failed",
        ),
        // The name of the column is inside; the dtype after it stays.
        (
            Execution,
            "'horizontal_mean' expects numeric expressions, found \"b\" (dtype=array[bool, 2])",
            "'horizontal_mean' expects numeric expressions, found (dtype=array[bool, 2])",
        ),
        (
            SchemaResolution,
            "concat_arr dtype mismatch: expected bool or array[bool] dtype to match dtype of first input column (name: a, dtype: array[bool, 2]), got array[date, 2] instead for column b",
            "concat_arr dtype mismatch: expected bool or array[bool] dtype to match dtype of first input column (dtype: array[bool, 2]), got array[date, 2] instead",
        ),
        // The parenthesis that names the two operands goes, with what Polars says after it.
        (
            SchemaResolution,
            "arithmetic on dtypes decimal[10,2] and str is not allowed (lhs: column 'a', rhs: column 'b'); try an explicit cast first",
            "arithmetic on dtypes decimal[10,2] and str is not allowed; try an explicit cast first",
        ),
        (
            SchemaResolution,
            "arithmetic on dtypes str and u8 is not allowed (lhs: expression `[(\"0\") + (col(\"a\"))].cast(String)`, rhs: column 'b'); try an explicit cast first",
            "arithmetic on dtypes str and u8 is not allowed; try an explicit cast first",
        ),
        (
            SchemaResolution,
            "arithmetic on dtypes str and i64 is not allowed (lhs: column 'a', rhs: expression `1000`); try an explicit cast first",
            "arithmetic on dtypes str and i64 is not allowed; try an explicit cast first",
        ),
        // The name is inside, and the rest of the message is Polars' advice.
        (
            SchemaResolution,
            "duplicate: column with name 'literal' has more than one occurrence",
            "duplicate: column has more than one occurrence",
        ),
        (
            SchemaResolution,
            "duplicate: group_by keys contained duplicate output name 'f'. It's possible that multiple expressions are returning the same default column name. If this is the case, try renaming the columns with `.alias(\"new_name\")` to avoid duplicate column names.",
            "duplicate: group_by keys contained duplicate output name. It's possible that multiple expressions are returning the same default column name. If this is the case, try renaming the columns with `.alias(\"new_name\")` to avoid duplicate column names.",
        ),
        (
            SchemaResolution,
            "duplicate: projections contained duplicate output name 'literal'. It's possible that multiple expressions are returning the same default column name. If this is the case, try renaming the columns with `.alias(\"new_name\")` to avoid duplicate column names.",
            "duplicate: projections contained duplicate output name. It's possible that multiple expressions are returning the same default column name. If this is the case, try renaming the columns with `.alias(\"new_name\")` to avoid duplicate column names.",
        ),
        (
            SchemaResolution,
            "datatypes of join keys don't match - `_POLARS_`: dyn int on left does not match `key`: i32 on right (and no other type was available to cast to)",
            "datatypes of join keys don't match - dyn int on left does not match i32 on right (and no other type was available to cast to)",
        ),
        (
            SchemaResolution,
            "datatypes of join keys don't match - `key`: i32 on left does not match `_POLARS_`: dyn int on right (and no other type was available to cast to)",
            "datatypes of join keys don't match - i32 on left does not match dyn int on right (and no other type was available to cast to)",
        ),
        // The two lengths are counts of the frame's values.
        (
            Execution,
            "lengths don't match: the order by expression evaluated to a length: 2 that doesn't match the input DataFrame: 3",
            "lengths don't match: the order by expression evaluated to a length that doesn't match the input DataFrame",
        ),
    ] {
        let said = read(stage, error);
        if said != expected {
            wrong.push(format!("{error}\n  read as {said}\n  not  as {expected}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn an_error_that_names_nothing_of_the_frame_is_read_as_it_was_recorded() {
    use Stage::{Execution, SchemaResolution};
    for (stage, error) in [
        (
            Execution,
            "`round` operation not supported for dtype `str` (expected: date/datetime)",
        ),
        (Execution, "cannot cast List type (inner: 'i64', to: 'str')"),
        (Execution, "cannot unpack series of type `str` into `i64`"),
        (Execution, "casting from Date to Boolean not supported"),
        (
            SchemaResolution,
            "lengths don't match: 'new' must be a scalar value in `replace`; use a literal or an aggregation such as `.item()`, `.first()` or, for a list, `.implode()`",
        ),
        // The dtypes of the frame are Polars' words, whatever their parameters hold.
        (
            SchemaResolution,
            "expected List data type for list operation, got: Struct({'x': Int64, 'y': String})",
        ),
        (
            SchemaResolution,
            "filter predicate must be of type `Boolean`, got `Struct({'a': Int64, 'b': Int64})`",
        ),
        (
            SchemaResolution,
            "arithmetic on dtypes u128 and str is not allowed; try an explicit cast first",
        ),
        (Execution, "Invalid date components (1970, 1, 0) supplied"),
        (
            Execution,
            "Polars panicked: assertion `left == right` failed left: 3 right: 1",
        ),
        (SchemaResolution, "not-a-rule: Int64 is looked up in Int64"),
    ] {
        assert_eq!(read(stage, error), error);
    }
}

/// What `said`, the words of a refusal read from the line of the tables that says `recorded`, may
/// be: the line itself where it names nothing of the frame, and otherwise words that name nothing
/// of it and are not the line.
pub(super) fn assert_read_without_the_frame(recorded: &str, said: &str) {
    if names_the_frame(recorded).is_empty() {
        assert_eq!(said, recorded);
    } else {
        assert_ne!(said, recorded);
        assert_eq!(names_the_frame(said), Vec::<String>::new(), "{recorded}");
    }
}

#[test]
fn no_refusal_read_from_the_committed_tables_names_the_frame_they_were_measured_on() {
    let tables = Tables::committed();
    let recorded = tables
        .dtypes
        .values()
        .chain(
            tables
                .contexts
                .values()
                .flat_map(|cell| [&cell.continues, &cell.ends]),
        )
        .chain(tables.options.outcomes());
    let mut seen = 0;
    let mut named = 0;
    let mut wrong = collections::BTreeMap::new();
    for outcome in recorded {
        let Outcome::Refused(reason) = outcome else {
            continue;
        };
        seen += 1;
        let refusal = recorded_refusal(reason);
        // A line a rule wrote is the rule's, in its own words, and names nothing of the frame.
        if !matches!(refusal.source(), RefusalSource::Polars(_)) {
            let still = names_the_frame(refusal.reason());
            if !still.is_empty() {
                *wrong
                    .entry(format!(
                        "{} is read as {}, which names {still:?}",
                        reason.text,
                        refusal.reason()
                    ))
                    .or_insert(0) += 1;
            }
            continue;
        }
        if names_the_frame(&reason.text).is_empty() {
            if refusal.reason() != reason.text {
                *wrong
                    .entry(format!(
                        "{} was changed to {}",
                        reason.text,
                        refusal.reason()
                    ))
                    .or_insert(0) += 1;
            }
        } else {
            named += 1;
            let still = names_the_frame(refusal.reason());
            if !still.is_empty() {
                *wrong
                    .entry(format!(
                        "{} is read as {}, which names {still:?}",
                        reason.text,
                        refusal.reason()
                    ))
                    .or_insert(0) += 1;
            }
        }
    }
    assert!(seen > 100_000, "{seen}");
    assert!(named > 20_000, "{named}");
    assert!(
        wrong.is_empty(),
        "{} of {named} refusals that name the frame are read as they were recorded; the first: {:#?}",
        wrong.values().sum::<usize>(),
        wrong.keys().take(5).collect::<Vec<_>>()
    );
    // The refusals of the counts read through `count_refusal`, and the words it puts before them.
    let mut counted = 0;
    for ((context, result_length), outcome) in &tables.counts {
        let (ResultLength::Counted, Outcome::Refused(reason)) = (result_length, outcome) else {
            continue;
        };
        counted += 1;
        let refusal = count_refusal(*context, ResultLength::Counted).expect("a refusal");
        let words = reason_parts(&refusal);
        assert_read_without_the_frame(&reason.text, words.polars().expect("Polars' error"));
    }
    assert!(counted > 0);
}

/// What `error` quotes of the frame outside the text of a dtype, in single quotes, double quotes or
/// backticks: each name of a column or a series of the frame, wherever it stands, after the text of
/// a `Struct({...})`, and of a `Struct([...])` as Arrow writes it, is taken out of it, which spells
/// the fields of a dtype and is Polars' own.
/// Wider than [`names_the_frame`], which knows the forms Polars writes a name in today: a form a
/// later refresh adds is found here when it quotes the name.
fn quoted_names_outside_dtypes(error: &str) -> Vec<String> {
    const STRUCT: &str = "Struct(";
    let mut outside = String::new();
    let mut rest = error;
    while let Some(at) = ["{", "["]
        .iter()
        .filter_map(|open| rest.find(&format!("{STRUCT}{open}")))
        .min()
    {
        outside.push_str(&rest[..at]);
        let (open, close) = if rest[at + STRUCT.len()..].starts_with('{') {
            ('{', '}')
        } else {
            ('[', ']')
        };
        let mut depth = 0_u32;
        let mut end = rest.len();
        for (index, character) in rest[at..].char_indices() {
            if character == open {
                depth += 1;
            } else if character == close {
                depth -= 1;
                if depth == 0 {
                    end = at + index + 1;
                    break;
                }
            }
        }
        rest = rest[end..].strip_prefix(')').unwrap_or(&rest[end..]);
    }
    outside.push_str(rest);
    // The name that Polars writes there is that of its parameter.
    if let Some((_, after)) = outside
        .strip_prefix("invalid value of '")
        .and_then(|rest| rest.split_once("' in "))
    {
        outside = after.to_owned();
    }
    if let Some(after) = outside.strip_prefix("shift value 'n' ") {
        outside = after.to_owned();
    }
    let mut found = Vec::new();
    for quote in ['\'', '"', '`'] {
        for name in COLUMNS.iter().chain(SERIES).filter(|name| !name.is_empty()) {
            let quoted = format!("{quote}{name}{quote}");
            if outside.contains(&quoted) {
                found.push(quoted);
            }
        }
    }
    found
}

#[test]
fn the_backstop_finds_a_name_of_the_frame_in_any_quotes_outside_the_text_of_a_dtype() {
    for (error, expected) in [
        (
            "could not evaluate comparison between series 'a' of dtype: X",
            vec!["'a'"],
        ),
        (
            "something about \"b\" and `literal`",
            vec!["\"b\"", "`literal`"],
        ),
        ("a call of `x` in 'f'", vec!["'f'", "`x`"]),
        // The fields of a dtype are Polars' spelling of it and stay, however deep.
        (
            "got `Struct({'a': Int64, 'b': Struct({'x': Int64})})`",
            vec![],
        ),
        (
            "cannot cast List type (inner: 'Struct({'a': Int64})', to: 'Boolean')",
            vec![],
        ),
        // A name of a parameter, an option or a dtype is no name of the frame.
        (
            "'new' must be a scalar value in `replace`; `old` is a column",
            vec![],
        ),
        ("a name is 'ab' and \"ax\"", vec![]),
        // The `n` of a shift is its parameter.
        ("shift value 'n' must not be null.", vec![]),
    ] {
        let mut found = quoted_names_outside_dtypes(error);
        found.sort();
        assert_eq!(found, expected, "{error}");
    }
}

/// The refusals the committed tables give, as the walk reads them: those of the dtype, context and
/// option tables through `recorded_refusal`, and those of the counts through `count_refusal`.
fn every_refusal_the_tables_give() -> Vec<Refusal> {
    let tables = Tables::committed();
    let mut refusals: Vec<Refusal> = tables
        .dtypes
        .values()
        .chain(
            tables
                .contexts
                .values()
                .flat_map(|cell| [&cell.continues, &cell.ends]),
        )
        .chain(tables.options.outcomes())
        .filter_map(|outcome| match outcome {
            Outcome::Refused(reason) => Some(recorded_refusal(reason)),
            Outcome::Allowed(_) => None,
        })
        .collect();
    for ((context, result_length), outcome) in &tables.counts {
        if let (ResultLength::Counted, Outcome::Refused(_)) = (result_length, outcome) {
            refusals.push(count_refusal(*context, ResultLength::Counted).expect("a refusal"));
        }
    }
    refusals
}

#[test]
fn no_refusal_read_from_the_committed_tables_quotes_a_name_of_the_frame_outside_a_dtype() {
    // Nothing is let through but what `quoted_names_outside_dtypes` leaves out: the text of a
    // `Struct({...})` dtype, and the statements of the rules.
    let mut quoted = collections::BTreeMap::new();
    let refusals = every_refusal_the_tables_give();
    for refusal in &refusals {
        // A rule's statement is dageist's own words, which give `struct.field("a")` as an example.
        if !matches!(refusal.source(), RefusalSource::Polars(_)) {
            continue;
        }
        let found = quoted_names_outside_dtypes(refusal.reason());
        if !found.is_empty() {
            *quoted
                .entry(format!("{found:?} in {}", refusal.reason()))
                .or_insert(0_usize) += 1;
        }
    }
    assert!(refusals.len() > 200_000, "{}", refusals.len());
    assert!(
        quoted.is_empty(),
        "{} refusals quote a name of the frame outside a dtype; the first: {:#?}",
        quoted.values().sum::<usize>(),
        quoted.keys().take(5).collect::<Vec<_>>()
    );
}
