//! The grids of this file hold `Expr.alias` and the methods of `Expr.name` to Polars. They check
//! that the walk and Polars both allow or both refuse the step of each cell. They also compare the
//! name and the dtype that each method resolves to.
//!
//! What Python does before it asks Polars, as `expr/expr.py` and `expr/name.py` of the release
//! read:
//!
//! - `alias(name)` is the native `alias` of the string, and every method of `name` but two is the
//!   native method of the same name: `keep`, `prefix`, `suffix`, `to_lowercase`, `to_uppercase`,
//!   `replace(pattern, value, literal)`, `prefix_fields` and `suffix_fields`. `strip_prefix` and
//!   `strip_suffix` are `name.map` of a function that calls `str.removeprefix` or
//!   `str.removesuffix` on the root name, which a document holds as the same function in Rust;
//! - Polars gives each column an expression writes the name of its first column read, or the name
//!   of the literal or the count it begins with, then what a `name` method or `alias` does to it,
//!   where the method that came last decides: `col("a").alias("b").name.prefix("p_")` is `p_b`,
//!   `col("a").name.prefix("p_").alias("b")` is `b`, and `name.keep` writes the name of the first
//!   column the expression reads, which it refuses to find in an expression that reads no column.
//!
//! What the grids cross:
//!
//! - every method on a column of every class, with the strings that read the name of the column
//!   (none, the prefix of it, a string it does not hold), on three tables (three rows with a null
//!   among them, zero rows, every column all null), in the in-memory and the streaming engine,
//!   holding the names and the dtype in full that the walk gives to what Polars resolves;
//! - every method with every string, on a column of integers and on a struct, which holds the
//!   strings that meet the characters of a name, a regular expression and a replacement, with the
//!   Boolean parameter `literal` unset, true and false;
//! - `replace` with patterns that match no character, the name, a part of it, every character, a
//!   group and a pattern Polars cannot parse, and values that name a group, a number of one, a
//!   dollar sign;
//! - every method after a base expression that gives one column, several (names, a name and
//!   `more_names`, a name written twice, a pattern that selects one, several and none), a literal,
//!   a count and a call that names its result (`polars.struct`, a range, a read of a field of a
//!   struct, an unnest), and after each base expression whose first column read depends on the
//!   order Polars reads an expression in: a condition with the column in its value, its other
//!   value, its predicate and its last predicate, one whose predicate is a constraint, a sum, a
//!   coalesce, a maximum, a duration, a datetime and a window with their keywords written out of
//!   the order the catalogue declares them in, and a call given two names of one `col`, where the
//!   calls that make one function of every column they are given (the horizontal ones, `coalesce`,
//!   the concatenations and `struct`) write one column and the others, an operator, an angle, a
//!   correlation and a format, write each; the base expressions of a filter by a keyword constraint
//!   are in the axis too, which the walk refuses, so they are held to that and no name of them is
//!   compared;
//! - a `name` method followed by another call, by a `name` method and by `alias`, and `alias`
//!   followed by each of them, with `keep` among them; a strip after a name that holds the string
//!   it removes twice, and a change of case after an alias of a letter that changes with it (a
//!   sharp s, a capital sigma that ends a word and a capital i with a dot), on a column of integers
//!   and a struct;
//! - every method in every context: a select, a filter, a sort, a join's key, the key and the
//!   aggregates of a group by, a `having`, and inside another expression, on a column of integers
//!   and a struct, the names compared in each of them;
//! - `alias` and the methods of `name` in a join's key, on the left, on the right, on both and in
//!   `on`, after a base expression, after a `name` method, before one and inside a longer
//!   expression, on a column of integers, one of strings and a struct, where the walk's refusal of
//!   an alias is held to be the rule `alias-is-no-join-key`'s, and a key repeated by every base
//!   expression, which Polars refuses as a pair made twice;
//! - `prefix_fields` and `suffix_fields` of a struct of one field of every class, of two and of a
//!   struct that holds a struct, followed by the read of a field, the old and the new name;
//! - two items of a select that write one name, which stays with #161, and the same two items with
//!   different names and with an alias that removes the repeat.
//!
//! What the axes leave out, and why, each on its axis and named in the tally:
//!
//! - `name.map` and `name.map_fields` take a Python function, so a document holds neither;
//! - `polars.all`, `first`, `last` and `exclude` are no entries of the catalogue, so no base
//!   expression gives every column of a table, and no selector of columns by their dtype does
//!   either;
//! - a quick run keeps one column of each group of classes for the grids that cross the classes,
//!   which holds where the time unit, time zone, precision or scale of a column changes nothing a
//!   `name` method does: it reads the name and, of the dtype, the fields of a struct, which the
//!   grids that cross a struct cross it with every class of field;
//! - the context `join_right` is left out of the grid of the contexts, where a join's left key
//!   stands on both sides: the grid of a join's keys holds a key in `right_on` alone;
//! - the names a step writes are compared for the expressions of each context, a select, a filter,
//!   a sort, a join's key, a group's key and its aggregates and `having`, as the walk and Polars
//!   give them to the expression apart from the name a step gives its item; a step that keeps the
//!   columns it is given, or writes a group's keys beside its aggregates, is held to what it allows
//!   and refuses, and to the names each expression gives after its base expression and after each
//!   method.

use dageist_catalog::allowed::{Context, Outer, Representative};
use dageist_engine_contract::{RefusalSource, Rule};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{
    boolean, call, column, column_call, column_then, columns, dtype, expression_from,
    integer_literal, many, named, pattern, string,
};
use dageist_polars_fuzz::judge::{Case, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::world::{Column, World, values_of};
use polars::prelude::{DataFrame, DataType, Engine, IntoSeries, NamedFrom, Series, StructChunked};
use serde_json::{Value, json};

use super::rolling::{NO_CLASS, known_unbuildable};

/// A string a call is given, as it stands to the name of the column it meets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StringArgument {
    Empty,
    /// The first two characters of the name, which are its prefix.
    StartOfName,
    /// The last character of the name, which is its suffix.
    EndOfName,
    /// The whole name.
    WholeName,
    /// A string the name does not hold.
    NotInName,
    /// A letter that is no ASCII, which changes with the case.
    NonAscii,
    /// A dollar sign and a digit, which a replacement reads as a group.
    Dollar,
    /// A dot and a star, which a pattern reads as every character.
    Dot,
    /// A sharp s, which is two letters in upper case.
    SharpS,
    /// A capital sigma that ends a word, which is a final sigma in lower case.
    FinalSigma,
    /// A capital I with a dot above, which is two characters in lower case.
    DottedI,
}

impl StringArgument {
    fn of(self, name: &str) -> String {
        match self {
            Self::Empty => String::new(),
            Self::StartOfName => name.chars().take(2).collect(),
            Self::EndOfName => name.chars().last().map(String::from).unwrap_or_default(),
            Self::WholeName => name.to_owned(),
            Self::NotInName => "zz".to_owned(),
            Self::NonAscii => "É".to_owned(),
            Self::Dollar => "$1".to_owned(),
            Self::Dot => ".*".to_owned(),
            Self::SharpS => "ß".to_owned(),
            Self::FinalSigma => "ΑΣ".to_owned(),
            Self::DottedI => "İ".to_owned(),
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Empty => "no text",
            Self::StartOfName => "the start of the name",
            Self::EndOfName => "the end of the name",
            Self::WholeName => "the whole name",
            Self::NotInName => "a string the name does not hold",
            Self::NonAscii => "a letter that is no ASCII",
            Self::Dollar => "a dollar sign and a digit",
            Self::Dot => "a dot and a star",
            Self::SharpS => "a sharp s",
            Self::FinalSigma => "a capital sigma that ends a word",
            Self::DottedI => "a capital i with a dot",
        }
    }
}

/// How the pattern of `replace` is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Patterned {
    /// A string as it is, where it is a pattern and where it is a literal string.
    String(StringArgument),
    /// A pattern that Polars cannot parse.
    Unclosed,
    /// A group around every character, which a value reads back.
    Group,
    /// The characters of a name, not a letter or a digit, matched whatever they are.
    Anything,
}

impl Patterned {
    fn of(self, name: &str) -> String {
        match self {
            Self::String(string) => string.of(name),
            Self::Unclosed => "(".to_owned(),
            Self::Group => "(.)(.)".to_owned(),
            Self::Anything => ".".to_owned(),
        }
    }

    fn label(self) -> String {
        match self {
            Self::String(string) => string.label().to_owned(),
            Self::Unclosed => "a group that is not closed".to_owned(),
            Self::Group => "two groups of one character".to_owned(),
            Self::Anything => "any one character".to_owned(),
        }
    }
}

/// How the value `replace` writes in place of a match is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Written {
    String(StringArgument),
    /// The second group and the first, `$2$1`.
    Groups,
}

impl Written {
    fn of(self, name: &str) -> String {
        match self {
            Self::String(string) => string.of(name),
            Self::Groups => "$2$1".to_owned(),
        }
    }

    fn label(self) -> String {
        match self {
            Self::String(string) => string.label().to_owned(),
            Self::Groups => "the second group, then the first".to_owned(),
        }
    }
}

/// A call of `alias` or of a method of `name`, with its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Naming {
    Alias(StringArgument),
    Keep,
    Prefix(StringArgument),
    Suffix(StringArgument),
    StripPrefix(StringArgument),
    StripSuffix(StringArgument),
    ToLowercase,
    ToUppercase,
    Replace {
        pattern: Patterned,
        value: Written,
        literal: Option<bool>,
    },
    PrefixFields(StringArgument),
    SuffixFields(StringArgument),
}

impl Naming {
    fn entry(&self) -> &'static str {
        match self {
            Self::Alias(_) => "Expr.alias",
            Self::Keep => "Expr.name.keep",
            Self::Prefix(_) => "Expr.name.prefix",
            Self::Suffix(_) => "Expr.name.suffix",
            Self::StripPrefix(_) => "Expr.name.strip_prefix",
            Self::StripSuffix(_) => "Expr.name.strip_suffix",
            Self::ToLowercase => "Expr.name.to_lowercase",
            Self::ToUppercase => "Expr.name.to_uppercase",
            Self::Replace { .. } => "Expr.name.replace",
            Self::PrefixFields(_) => "Expr.name.prefix_fields",
            Self::SuffixFields(_) => "Expr.name.suffix_fields",
        }
    }

    /// The call, with the strings that read `name`.
    fn call(&self, name: &str) -> Value {
        let arguments = match self {
            Self::Alias(string_argument) => json!({ "name": string(&string_argument.of(name)) }),
            Self::Keep | Self::ToLowercase | Self::ToUppercase => json!({}),
            Self::Prefix(string_argument)
            | Self::StripPrefix(string_argument)
            | Self::PrefixFields(string_argument) => {
                json!({ "prefix": string(&string_argument.of(name)) })
            }
            Self::Suffix(string_argument)
            | Self::StripSuffix(string_argument)
            | Self::SuffixFields(string_argument) => {
                json!({ "suffix": string(&string_argument.of(name)) })
            }
            Self::Replace {
                pattern: int64_literal,
                value,
                literal,
            } => {
                let mut arguments = json!({
                    "pattern": pattern(&int64_literal.of(name)),
                    "value": string(&value.of(name)),
                });
                if let Some(literal) = literal {
                    arguments["literal"] = boolean(*literal);
                }
                arguments
            }
        };
        call(self.entry(), arguments)
    }

    fn label(&self) -> String {
        let method = self.entry().trim_start_matches("Expr.");
        match self {
            Self::Alias(string_argument)
            | Self::Prefix(string_argument)
            | Self::Suffix(string_argument)
            | Self::StripPrefix(string_argument)
            | Self::StripSuffix(string_argument)
            | Self::PrefixFields(string_argument)
            | Self::SuffixFields(string_argument) => {
                format!("{method} of {}", string_argument.label())
            }
            Self::Keep | Self::ToLowercase | Self::ToUppercase => method.to_owned(),
            Self::Replace {
                pattern,
                value,
                literal,
            } => format!(
                "{method} of {} by {}{}",
                pattern.label(),
                value.label(),
                match literal {
                    None => ", literal unset",
                    Some(true) => ", literal true",
                    Some(false) => ", literal false",
                }
            ),
        }
    }

    /// Whether the call follows only a struct.
    const fn of_fields(&self) -> bool {
        matches!(self, Self::PrefixFields(_) | Self::SuffixFields(_))
    }
}

/// The methods of `name`, each with the strings `strings`, and `alias` with them.
fn namings(strings: &[StringArgument], with_replace: bool) -> Vec<Naming> {
    let mut calls = vec![Naming::Keep, Naming::ToLowercase, Naming::ToUppercase];
    for string_argument in strings {
        calls.extend([
            Naming::Alias(*string_argument),
            Naming::Prefix(*string_argument),
            Naming::Suffix(*string_argument),
            Naming::StripPrefix(*string_argument),
            Naming::StripSuffix(*string_argument),
            Naming::PrefixFields(*string_argument),
            Naming::SuffixFields(*string_argument),
        ]);
        if with_replace {
            calls.push(Naming::Replace {
                pattern: Patterned::String(*string_argument),
                value: Written::String(StringArgument::NotInName),
                literal: None,
            });
        }
    }
    calls
}

fn calls_axis(name: &'static str, calls: Vec<Naming>) -> Choices<Naming> {
    Choices::of(name, calls.into_iter().map(|call| (call.label(), call)))
}

/// The table a cell runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Table {
    Rows,
    NoRows,
    AllNull,
}

fn tables() -> Choices<Table> {
    Choices::of(
        "table",
        [
            ("three rows, a null among them", Table::Rows),
            ("no rows", Table::NoRows),
            ("every column all null", Table::AllNull),
        ],
    )
}

fn shaped(frame: &DataFrame, table: Table) -> DataFrame {
    match table {
        Table::Rows => frame.clone(),
        Table::NoRows => frame.clear(),
        Table::AllNull => {
            let nulls: Vec<_> = frame
                .columns()
                .iter()
                .map(|held| Series::full_null(held.name().clone(), held.len(), held.dtype()).into())
                .collect();
            DataFrame::new(frame.height(), nulls).expect("columns of one height")
        }
    }
}

fn engines() -> Choices<Engine> {
    Choices::of(
        "engine",
        [
            ("the one Polars picks", Engine::Auto),
            ("in memory", Engine::InMemory),
            ("streaming", Engine::Streaming),
        ],
    )
}

/// The base expression of a cell.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Receiver {
    /// The column of the cell.
    Column,
    /// The column of the cell and the helper `k`, as two names.
    TwoNames,
    /// The column of the cell, and the helper `k` as `more_names`.
    MoreNames,
    /// A pattern that selects the column of the cell and no other.
    PatternOfOne,
    /// A pattern that selects the column of the cell and the helper `k`.
    PatternOfSeveral,
    /// A pattern that selects no column.
    PatternOfNoColumn,
    /// A numeric literal.
    Literal,
    /// A string literal.
    LiteralString,
    /// The count of the rows.
    Len,
    /// The integers from 0 to 3.
    Range,
    /// A struct of the column of the cell and of `k`.
    Struct,
    /// A struct of the column of the cell, which a pair names `named`.
    NamedStruct,
    /// The field `x` of a struct column.
    FieldOfAStruct,
    /// The fields of a struct column, as columns.
    UnnestOfAStruct,
    /// `when(f).then(column).otherwise(1)`: the column is the first value.
    ThenColumn,
    /// `when(f).then(1).otherwise(column)`: the column is the other value.
    OtherwiseColumn,
    /// `when(column.is_null()).then(1).otherwise(2)`: the column is read by the predicate only.
    PredicateColumn,
    /// `when(f).then(1).when(column.is_null()).then(2).otherwise(3)`: the column is read by the
    /// last predicate, which Polars reads before the first.
    LastPredicateColumn,
    /// `when(n=1).then(1).otherwise(2)`: the column read is the key of a constraint.
    ConstraintOnly,
    /// `when(f, n=1).then(1).otherwise(2)`: a Boolean beside a constraint.
    PredicateAndConstraint,
    /// `lit(1).filter(true, m=1)`: the key of a constraint is the only column read.
    LiteralFilteredByConstraint,
    /// `lit(1).filter(f, m=1)`: a Boolean beside a constraint.
    LiteralFilteredByPredicateAndConstraint,
    /// `column.filter(true, m=1)`: the column filtered.
    ColumnFilteredByConstraint,
    /// `m + column`: the left side is read first.
    ColumnAddedToAnother,
    /// `1 + column`: a number on the left reads no column.
    ColumnAddedToALiteral,
    /// `coalesce(m, column)` with its arguments written the other way round.
    CoalesceOutOfOrder,
    /// `max_horizontal(m, column)`.
    MaxOfTwo,
    /// `duration(weeks=column, hours=n)` with the keywords written the other way round.
    DurationOutOfOrder,
    /// `datetime(year=column, month=1, day=n)` with the keywords written the other way round.
    DatetimeOutOfOrder,
    /// `lit(1).over(partition_by=column, order_by=m)` with the keywords written the other way
    /// round.
    WindowOutOfOrder,
    /// `col(column, column)`: Polars drops the name it has met.
    RepeatedName,
    /// `col(column, k, column)`: the repeat is dropped where others stand between.
    RepeatedAmongOthers,
    /// A call given `col(column, partner)` as an input.
    Nested(Nest),
    /// `Expr.list.concat`, which makes one function of the columns it is given, with the list of
    /// the cell and two lists of its dtype beside it standing where the shape says.
    ConcatLists(ConcatShape),
}

/// Where the several columns of a list concatenation stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConcatShape {
    /// `col(a, b).list.concat(col(c))`: the receiver names two columns.
    ReceiverOfTwo,
    /// `col(c).list.concat(col(a, b))`: the argument names two.
    ArgumentOfTwo,
    /// `lit(1).implode().list.concat(col(a, b))`: a receiver that reads no column.
    ListOfALiteral,
    /// `when(m).then(col(a, b)).otherwise(col(c)).list.concat(col(c))`: a condition of two names.
    ListOfACondition,
}

impl ConcatShape {
    const ALL: [(&'static str, Self); 4] = [
        (
            "a list concatenation whose receiver is two names",
            Self::ReceiverOfTwo,
        ),
        (
            "a list concatenation whose argument is two names",
            Self::ArgumentOfTwo,
        ),
        (
            "a list concatenation of a literal and two names",
            Self::ListOfALiteral,
        ),
        (
            "a list concatenation after a condition of two names",
            Self::ListOfACondition,
        ),
    ];

    /// The names of the two lists beside the list of the cell, which names the third.
    fn names_of(held: &Column) -> (String, String, String) {
        (
            format!("first_of_{}", held.name),
            format!("second_of_{}", held.name),
            held.name.clone(),
        )
    }

    fn receiver(self, held: &Column) -> (Value, Vec<Value>) {
        let (short, middle, long) = Self::names_of(held);
        let two = || {
            expression_from(
                call("polars.col", json!({ "name": columns(&[&short, &middle]) })),
                Vec::new(),
            )
        };
        let concat = |other: Value| call("Expr.list.concat", json!({ "other": many(vec![other]) }));
        match self {
            Self::ReceiverOfTwo => (
                call("polars.col", json!({ "name": columns(&[&short, &middle]) })),
                vec![concat(column(&long))],
            ),
            Self::ArgumentOfTwo => (column_call(&long), vec![concat(two())]),
            Self::ListOfALiteral => (
                int64_literal_call(1),
                vec![call("Expr.implode", json!({})), concat(two())],
            ),
            Self::ListOfACondition => (
                when(vec![is_null("m")]),
                vec![
                    then_of(two()),
                    otherwise_of(column(&long)),
                    concat(column(&long)),
                ],
            ),
        }
    }
}

/// A call given the several columns of a `col` as an input. The calls of the first group make one
/// function of every column their inputs expand into, so they write one column, as Polars'
/// `function_input_wildcard_expansion` says; the calls of the second are made again for each column
/// an input expands into, so they write as many.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Nest {
    SumHorizontal,
    MinHorizontal,
    MaxHorizontal,
    MeanHorizontal,
    AllHorizontal,
    AnyHorizontal,
    CumSumHorizontal,
    Coalesce,
    ConcatStr,
    ConcatList,
    ConcatArr,
    Struct,
    Add,
    Arctan2,
    Corr,
    Format,
}

impl Receiver {
    const ALL: [(&'static str, Self); 48] = [
        ("a column", Self::Column),
        ("two names", Self::TwoNames),
        ("a name and more names", Self::MoreNames),
        ("a pattern that picks one column", Self::PatternOfOne),
        (
            "a pattern that picks several columns",
            Self::PatternOfSeveral,
        ),
        ("a pattern that picks no column", Self::PatternOfNoColumn),
        ("a numeric literal", Self::Literal),
        ("a string literal", Self::LiteralString),
        ("the count of the rows", Self::Len),
        ("a range", Self::Range),
        ("a struct of two columns", Self::Struct),
        ("a struct whose field is named", Self::NamedStruct),
        ("a field of a struct", Self::FieldOfAStruct),
        ("the fields of a struct, unnested", Self::UnnestOfAStruct),
        ("a condition whose value is the column", Self::ThenColumn),
        (
            "a condition whose otherwise is the column",
            Self::OtherwiseColumn,
        ),
        (
            "a condition whose predicate reads the column",
            Self::PredicateColumn,
        ),
        (
            "two conditions, the column in the last",
            Self::LastPredicateColumn,
        ),
        ("a condition on a constraint", Self::ConstraintOnly),
        (
            "a condition on a flag and a constraint",
            Self::PredicateAndConstraint,
        ),
        (
            "a number filtered by a constraint",
            Self::LiteralFilteredByConstraint,
        ),
        (
            "a number filtered by a flag and a constraint",
            Self::LiteralFilteredByPredicateAndConstraint,
        ),
        (
            "the column filtered by a constraint",
            Self::ColumnFilteredByConstraint,
        ),
        ("a column added to the column", Self::ColumnAddedToAnother),
        ("a number added to the column", Self::ColumnAddedToALiteral),
        ("a coalesce written out of order", Self::CoalesceOutOfOrder),
        ("a maximum of two columns", Self::MaxOfTwo),
        ("a duration written out of order", Self::DurationOutOfOrder),
        ("a datetime written out of order", Self::DatetimeOutOfOrder),
        ("a window written out of order", Self::WindowOutOfOrder),
        ("a name written twice", Self::RepeatedName),
        (
            "a name written twice with another between",
            Self::RepeatedAmongOthers,
        ),
        ("a sum across two names", Self::Nested(Nest::SumHorizontal)),
        (
            "a minimum across two names",
            Self::Nested(Nest::MinHorizontal),
        ),
        (
            "a maximum across two names",
            Self::Nested(Nest::MaxHorizontal),
        ),
        (
            "a mean across two names",
            Self::Nested(Nest::MeanHorizontal),
        ),
        ("all of two names", Self::Nested(Nest::AllHorizontal)),
        ("any of two names", Self::Nested(Nest::AnyHorizontal)),
        (
            "running sums across two names",
            Self::Nested(Nest::CumSumHorizontal),
        ),
        ("a coalesce of two names", Self::Nested(Nest::Coalesce)),
        (
            "a string joined of two names",
            Self::Nested(Nest::ConcatStr),
        ),
        ("a list joined of two names", Self::Nested(Nest::ConcatList)),
        (
            "an array joined of two names",
            Self::Nested(Nest::ConcatArr),
        ),
        ("a struct of two names", Self::Nested(Nest::Struct)),
        ("a number added to two names", Self::Nested(Nest::Add)),
        ("an angle of two names", Self::Nested(Nest::Arctan2)),
        ("a correlation of two names", Self::Nested(Nest::Corr)),
        ("a text formatted of two names", Self::Nested(Nest::Format)),
    ];

    /// The base expression and the methods that follow it.
    fn receiver(&self, held: &Column) -> (Value, Vec<Value>) {
        let name = held.name.as_str();
        match self {
            Self::Column => (column_call(name), Vec::new()),
            Self::TwoNames => (
                call("polars.col", json!({ "name": columns(&[name, "k"]) })),
                Vec::new(),
            ),
            Self::MoreNames => (
                call(
                    "polars.col",
                    json!({ "name": columns(&[name]), "more_names": many(vec![columns(&["k"])]) }),
                ),
                Vec::new(),
            ),
            Self::PatternOfOne => (
                call(
                    "polars.col",
                    json!({ "name": columns(&[&format!("^{}$", regex_escape(name))]) }),
                ),
                Vec::new(),
            ),
            Self::PatternOfSeveral => (
                call(
                    "polars.col",
                    json!({ "name": columns(&[&format!("^({}|k)$", regex_escape(name))]) }),
                ),
                Vec::new(),
            ),
            Self::PatternOfNoColumn => (
                call("polars.col", json!({ "name": columns(&["^zzz$"]) })),
                Vec::new(),
            ),
            Self::Literal => (
                call("polars.lit", json!({ "value": { "integer": 1 } })),
                Vec::new(),
            ),
            Self::LiteralString => (
                call("polars.lit", json!({ "value": { "string": "a" } })),
                Vec::new(),
            ),
            Self::Len => (call("polars.len", json!({})), Vec::new()),
            Self::Range => (
                call(
                    "polars.int_range",
                    json!({ "start": integer_literal(0), "end": integer_literal(3) }),
                ),
                Vec::new(),
            ),
            Self::Struct => (
                call(
                    "polars.struct",
                    json!({ "exprs": many(vec![column(name), column("k")]) }),
                ),
                Vec::new(),
            ),
            Self::NamedStruct => (
                call(
                    "polars.struct",
                    json!({
                        "exprs": many(Vec::new()),
                        "named_exprs": json!({ "pairs": [[{ "columns": ["x"] }, column(name)]] }),
                    }),
                ),
                Vec::new(),
            ),
            Self::FieldOfAStruct => (
                column_call("s"),
                vec![call(
                    "Expr.struct.field",
                    json!({ "name": { "field": "x" } }),
                )],
            ),
            Self::UnnestOfAStruct => (
                column_call("s"),
                vec![call("Expr.struct.unnest", json!({}))],
            ),
            Self::ThenColumn => (
                when(vec![column("f")]),
                vec![then_of(column(name)), otherwise_of(int64_literal(1))],
            ),
            Self::OtherwiseColumn => (
                when(vec![column("f")]),
                vec![then_of(int64_literal(1)), otherwise_of(column(name))],
            ),
            Self::PredicateColumn => (
                when(vec![is_null(name)]),
                vec![then_of(int64_literal(1)), otherwise_of(int64_literal(2))],
            ),
            Self::LastPredicateColumn => (
                when(vec![column("f")]),
                vec![
                    then_of(int64_literal(1)),
                    call(
                        "Then.when",
                        json!({ "predicates": many(vec![is_null(name)]) }),
                    ),
                    call("ChainedWhen.then", json!({ "statement": int64_literal(2) })),
                    call(
                        "ChainedThen.otherwise",
                        json!({ "statement": int64_literal(3) }),
                    ),
                ],
            ),
            Self::ConstraintOnly => (
                when_by(Vec::new(), vec![("n", int64_literal(1))]),
                vec![then_of(int64_literal(1)), otherwise_of(int64_literal(2))],
            ),
            Self::PredicateAndConstraint => (
                when_by(vec![column("f")], vec![("n", int64_literal(1))]),
                vec![then_of(int64_literal(1)), otherwise_of(int64_literal(2))],
            ),
            Self::LiteralFilteredByConstraint => (
                int64_literal_call(1),
                vec![filter_by(
                    vec![true_literal()],
                    vec![("m", int64_literal(1))],
                )],
            ),
            Self::LiteralFilteredByPredicateAndConstraint => (
                int64_literal_call(1),
                vec![filter_by(vec![column("f")], vec![("m", int64_literal(1))])],
            ),
            Self::ColumnFilteredByConstraint => (
                column_call(name),
                vec![filter_by(
                    vec![true_literal()],
                    vec![("m", int64_literal(1))],
                )],
            ),
            Self::ColumnAddedToAnother => (
                column_call("m"),
                vec![call("Expr.add", json!({ "other": column(name) }))],
            ),
            Self::ColumnAddedToALiteral => (
                int64_literal_call(1),
                vec![call("Expr.add", json!({ "other": column(name) }))],
            ),
            Self::CoalesceOutOfOrder => (
                call(
                    "polars.coalesce",
                    json!({ "more_exprs": many(vec![column(name)]), "exprs": column("m") }),
                ),
                Vec::new(),
            ),
            Self::MaxOfTwo => (
                call(
                    "polars.max_horizontal",
                    json!({ "exprs": many(vec![column("m"), column(name)]) }),
                ),
                Vec::new(),
            ),
            Self::DurationOutOfOrder => (
                call(
                    "polars.duration",
                    json!({ "hours": column("n"), "weeks": column(name) }),
                ),
                Vec::new(),
            ),
            Self::DatetimeOutOfOrder => (
                call(
                    "polars.datetime",
                    json!({ "day": column("n"), "month": int64_literal(1), "year": column(name) }),
                ),
                Vec::new(),
            ),
            Self::RepeatedName => (
                call("polars.col", json!({ "name": columns(&[name, name]) })),
                Vec::new(),
            ),
            Self::RepeatedAmongOthers => (
                call("polars.col", json!({ "name": columns(&[name, "k", name]) })),
                Vec::new(),
            ),
            Self::Nested(nest) => nest.receiver(name),
            Self::ConcatLists(shape) => shape.receiver(held),
            Self::WindowOutOfOrder => (
                int64_literal_call(1),
                vec![call(
                    "Expr.over",
                    json!({
                        "order_by": many(vec![column("m")]),
                        "partition_by": many(vec![column(name)]),
                    }),
                )],
            ),
        }
    }
}

impl Nest {
    /// The column read beside the column of the cell in the one `col`, which a dtype of its own
    /// that the call accepts beside the first: an integer for the numeric calls, a Boolean for
    /// `all` and `any`, and a string for the two calls that write one, where the pair of a number
    /// and a string is the case they are held for.
    const fn partner(self) -> &'static str {
        match self {
            Self::AllHorizontal | Self::AnyHorizontal => "f",
            Self::ConcatStr | Self::Format => "k",
            _ => "m",
        }
    }

    /// The call, given the column of the cell and its partner as the several columns of one `col`.
    fn receiver(self, name: &str) -> (Value, Vec<Value>) {
        let two = || {
            expression_from(
                call(
                    "polars.col",
                    json!({ "name": columns(&[name, self.partner()]) }),
                ),
                Vec::new(),
            )
        };
        let starred = |entry: &str| {
            (
                call(entry, json!({ "exprs": many(vec![two()]) })),
                Vec::new(),
            )
        };
        let first = |entry: &str| (call(entry, json!({ "exprs": two() })), Vec::new());
        match self {
            Self::SumHorizontal => starred("polars.sum_horizontal"),
            Self::MinHorizontal => starred("polars.min_horizontal"),
            Self::MaxHorizontal => starred("polars.max_horizontal"),
            Self::MeanHorizontal => starred("polars.mean_horizontal"),
            Self::AllHorizontal => starred("polars.all_horizontal"),
            Self::AnyHorizontal => starred("polars.any_horizontal"),
            Self::CumSumHorizontal => starred("polars.cum_sum_horizontal"),
            Self::Struct => starred("polars.struct"),
            Self::Coalesce => first("polars.coalesce"),
            Self::ConcatStr => first("polars.concat_str"),
            Self::ConcatList => first("polars.concat_list"),
            Self::ConcatArr => first("polars.concat_arr"),
            Self::Add => (
                int64_literal_call(1),
                vec![call("Expr.add", json!({ "other": two() }))],
            ),
            Self::Arctan2 => (
                call("polars.arctan2", json!({ "y": two(), "x": column("m") })),
                Vec::new(),
            ),
            Self::Corr => (
                call("polars.corr", json!({ "a": two(), "b": column("m") })),
                Vec::new(),
            ),
            Self::Format => (
                call(
                    "polars.format",
                    json!({ "f_string": { "string": "{}" }, "args": many(vec![two()]) }),
                ),
                Vec::new(),
            ),
        }
    }
}

/// `when` of predicates.
fn when(predicates: Vec<Value>) -> Value {
    call("polars.when", json!({ "predicates": many(predicates) }))
}

/// `when` of predicates and of constraints, each a column and the value it must equal.
fn when_by(predicates: Vec<Value>, constraints: Vec<(&str, Value)>) -> Value {
    let mut arguments = json!({ "constraints": named(constraints) });
    if !predicates.is_empty() {
        arguments["predicates"] = many(predicates);
    }
    call("polars.when", arguments)
}

/// An `Int64` literal, whose dtype the walk knows.
fn int64_literal(number: i64) -> Value {
    expression_from(int64_literal_call(number), Vec::new())
}

fn int64_literal_call(number: i64) -> Value {
    call(
        "polars.lit",
        json!({ "value": { "integer": number }, "dtype": dtype("Int64") }),
    )
}

fn then_of(statement: Value) -> Value {
    call("When.then", json!({ "statement": statement }))
}

fn otherwise_of(statement: Value) -> Value {
    call("Then.otherwise", json!({ "statement": statement }))
}

/// `filter` of predicates and of constraints.
fn filter_by(predicates: Vec<Value>, constraints: Vec<(&str, Value)>) -> Value {
    call(
        "Expr.filter",
        json!({ "predicates": many(predicates), "constraints": named(constraints) }),
    )
}

fn is_null(name: &str) -> Value {
    column_then(name, vec![call("Expr.is_null", json!({}))])
}

/// The Boolean literal `true`.
fn true_literal() -> Value {
    expression_from(
        call("polars.lit", json!({ "value": { "boolean": true } })),
        Vec::new(),
    )
}

fn regex_escape(name: &str) -> String {
    name.chars()
        .flat_map(|character| {
            if character.is_ascii_alphanumeric() || character == '_' {
                vec![character]
            } else {
                vec!['\\', character]
            }
        })
        .collect()
}

fn receivers() -> Choices<Receiver> {
    Choices::of("receiver", Receiver::ALL.iter().cloned())
}

/// What a cell holds besides the calls of a name.
#[derive(Default, Clone)]
struct Point {
    column: Option<Column>,
    /// The table before it is given its rows.
    base: Option<DataFrame>,
    receiver: Option<Receiver>,
    calls: Vec<Naming>,
    /// What follows the calls, as a method of the catalogue's.
    after: Vec<Value>,
    table: Option<Table>,
    engine: Option<Engine>,
    context: Option<Context>,
    /// Why the cell cannot be made, where an axis could not build its part.
    unbuildable: Option<String>,
}

fn working_of(point: &Point) -> Result<DataFrame, String> {
    let table = point.table.unwrap_or(Table::Rows);
    let base = point.base.as_ref().ok_or("no table to start from")?;
    Ok(shaped(base, table))
}

fn expression(point: &Point) -> Result<Value, String> {
    let held = point.column.as_ref().ok_or("no column")?;
    let (receiver, mut methods) = point.receiver.as_ref().map_or_else(
        || (column_call(&held.name), Vec::new()),
        |receiver| receiver.receiver(held),
    );
    methods.extend(point.calls.iter().map(|naming| naming.call(&held.name)));
    methods.extend(point.after.iter().cloned());
    Ok(expression_from(receiver, methods))
}

fn case(point: &Point) -> Result<Case, String> {
    if let Some(reason) = &point.unbuildable {
        return Err(reason.clone());
    }
    let expression = expression(point)?;
    let context = point
        .context
        .unwrap_or_else(|| Context::step(Outer::Select));
    for naming in &point.calls {
        dageist_catalog::entry(naming.entry())
            .ok_or_else(|| format!("the catalogue holds no entry {}", naming.entry()))?;
    }
    contexts::at(context, expression, working_of(point)?)
}

fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_dtypes()
        .with_names()
        .cannot_tell(|_| true)
}

fn question_of(point: &Point) -> Question {
    point
        .engine
        .map_or_else(question, |engine| question().on(engine))
}

/// Judges the cell, and holds the dtype in full that the walk gives to what Polars resolves where
/// the expression stands in a select and both allow it.
fn judged(point: &Point) -> Judged<Outcome> {
    let built = case(point);
    let select = point
        .context
        .is_none_or(|context| context == Context::step(Outer::Select));
    let in_full = built
        .as_ref()
        .ok()
        .filter(|_| select)
        .map(dageist_polars_fuzz::judge::exact_end_dtype_difference);
    let judged = question_of(point).judge(built);
    match (judged.outcome(), in_full.flatten()) {
        (Outcome::BothAllow, Some(difference)) => Judged::new(Outcome::DtypeDiffers(difference)),
        _ => judged,
    }
}

fn classes() -> Choices<Column> {
    World::get().columns_of_run("column")
}

fn set_column(point: &mut Point, held: &Column) {
    point.column = Some(held.clone());
    point.base = Some(World::get().of(&[held.label.as_str()]));
}

// ---------------------------------------------------------------------------
// every method on every class

fn class_verdicts() -> Verdicts<Outcome> {
    let calls = namings(
        &[
            StringArgument::Empty,
            StringArgument::StartOfName,
            StringArgument::NotInName,
        ],
        false,
    )
    .into_iter()
    .chain(std::iter::once(Naming::Replace {
        pattern: Patterned::String(StringArgument::StartOfName),
        value: Written::String(StringArgument::NotInName),
        literal: Some(true),
    }))
    .chain(std::iter::once(Naming::Replace {
        pattern: Patterned::Group,
        value: Written::Groups,
        literal: Some(false),
    }))
    .collect();
    Grid::<Point>::new("output-names-classes")
        .axis(classes(), set_column)
        .axis(calls_axis("call", calls), |point, naming| {
            point.calls = vec![naming.clone()];
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn every_method_of_a_name_on_a_column_of_every_class_is_what_polars_says() {
    class_verdicts().assert_agree(&known_regular_expressions(), 1_000);
}

// ---------------------------------------------------------------------------
// every string

/// Whether the column is the struct of the world, whose label is the dtype it holds.
fn is_a_struct(held: &Column) -> bool {
    held.class == Some(Representative::Struct)
}

/// The column of integers and the struct of the world.
fn integers_and_a_struct(name: &'static str, reason: &'static str) -> Choices<Column> {
    World::get().columns(name).keep_unless(|label, held| {
        (label != "Int64" && !is_a_struct(held)).then(|| reason.to_owned())
    })
}

fn two_columns() -> Choices<Column> {
    World::get().columns("column").keep_unless(|label, held| {
        (label != "Int64" && !is_a_struct(held)).then(|| {
            "the strings are crossed with a column of integers, which every method takes, and with \
             a struct, which the methods of fields take: the other classes read the name alone"
                .to_owned()
        })
    })
}

fn string_verdicts() -> Verdicts<Outcome> {
    let strings = [
        StringArgument::Empty,
        StringArgument::StartOfName,
        StringArgument::EndOfName,
        StringArgument::WholeName,
        StringArgument::NotInName,
        StringArgument::NonAscii,
        StringArgument::Dollar,
        StringArgument::Dot,
    ];
    let mut calls = namings(&strings, false);
    for string_argument in strings {
        for literal in [None, Some(true), Some(false)] {
            calls.push(Naming::Replace {
                pattern: Patterned::String(string_argument),
                value: Written::String(StringArgument::NotInName),
                literal,
            });
        }
    }
    Grid::<Point>::new("output-names-strings")
        .axis(two_columns(), set_column)
        .axis(calls_axis("call", calls), |point, naming| {
            point.calls = vec![naming.clone()];
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn every_string_of_every_method_of_a_name_is_what_polars_says() {
    string_verdicts().assert_agree(&known_regular_expressions_of_strings(), 240);
}

// ---------------------------------------------------------------------------
// replace

fn replace_verdicts() -> Verdicts<Outcome> {
    let mut calls = Vec::new();
    for pattern in [
        Patterned::String(StringArgument::Empty),
        Patterned::String(StringArgument::StartOfName),
        Patterned::String(StringArgument::WholeName),
        Patterned::String(StringArgument::NotInName),
        Patterned::String(StringArgument::Dollar),
        Patterned::Unclosed,
        Patterned::Group,
        Patterned::Anything,
    ] {
        for value in [
            Written::String(StringArgument::Empty),
            Written::String(StringArgument::NotInName),
            Written::String(StringArgument::Dollar),
            Written::Groups,
        ] {
            for literal in [None, Some(true), Some(false)] {
                calls.push(Naming::Replace {
                    pattern,
                    value,
                    literal,
                });
            }
        }
    }
    Grid::<Point>::new("output-names-replace")
        .axis(
            World::get()
                .columns("column")
                .keep_unless(|label, _| (label != "Int64").then(|| {
                    "the pattern reads the name of the column, so one column stands for every class".to_owned()
                })),
            set_column,
        )
        .axis(calls_axis("call", calls), |point, naming| {
            point.calls = vec![naming.clone()];
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .judge(judged)
}

#[test]
fn replace_of_a_pattern_and_a_value_is_what_polars_says() {
    replace_verdicts().assert_agree(&known_regular_expressions(), 280);
}

// ---------------------------------------------------------------------------
// the base expressions

fn receiver_verdicts() -> Verdicts<Outcome> {
    let calls = namings(
        &[StringArgument::StartOfName, StringArgument::NotInName],
        false,
    )
    .into_iter()
    .chain(std::iter::once(Naming::Replace {
        pattern: Patterned::String(StringArgument::StartOfName),
        value: Written::String(StringArgument::NotInName),
        literal: None,
    }))
    .collect();
    Grid::<Point>::new("output-names-receivers")
        .axis(
            World::get()
                .columns("column")
                .keep_unless(|label, _| (label != "Int64").then(|| {
                    "the base expression decides the name and the columns, and the class of the column stands in for the others".to_owned()
                })),
            |point, held| {
                point.column = Some(held.clone());
                point.base = Some(with_a_struct(held));
            },
        )
        .axis(receivers(), |point, receiver| point.receiver = Some(receiver.clone()))
        .axis(calls_axis("call", calls), |point, naming| {
            point.calls = vec![naming.clone()];
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .judge(judged)
}

/// The calls after a list concatenation: the name it keeps and what is made of it.
fn concat_calls() -> Vec<Naming> {
    namings(&[StringArgument::StartOfName], false)
}

/// A concatenation of lists, where the columns of the receiver or of the argument are several:
/// Polars makes one column of them, named for the first, which `keep` goes back to.
fn concat_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("output-names-concat-methods")
        .axis(list_classes(), |point, held| {
            point.column = Some(held.clone());
            point.base = Some(with_two_lists_beside(held));
        })
        .axis(
            Choices::of(
                "receiver",
                ConcatShape::ALL
                    .iter()
                    .map(|(label, shape)| (*label, Receiver::ConcatLists(*shape))),
            ),
            |point, receiver| point.receiver = Some(receiver.clone()),
        )
        .axis(calls_axis("call", concat_calls()), |point, naming| {
            point.calls = vec![naming.clone()];
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .judge(judged)
}

#[test]
fn a_list_concatenation_of_several_columns_is_named_as_polars_names_it() {
    concat_verdicts().assert_agree(&known_concat_calls(), 100);
}

/// The lists and the arrays of the world, each of which stands for the columns of its dtype in a
/// concatenation. No list or array of the world is left out: a cell compares the names of the
/// columns, which do not depend on the inner dtype, and the walk gives the concatenation of several
/// columns no dtype. Polars 2.2.0 resolves the receiver, argument and condition shapes for every
/// one of them. It refuses the literal shape, `lit(1).implode().list.concat(col(a, b))` with the
/// literal an `Int64`, wherever it finds no supertype of the literal's dtype and what the columns
/// hold, which is so of every array and of no list of the world. It refuses `prefix_fields` and
/// `suffix_fields` in every shape, as a concatenation gives no struct. A cell Polars refuses is
/// "the walk cannot tell, Polars refuses" and compares no name. A column that is neither a list nor
/// an array has no list for the call to concatenate.
fn list_classes() -> Choices<Column> {
    World::get()
        .columns_of_run("column")
        .keep_unless(|_, held| match held.dtype {
            DataType::List(_) | DataType::Array(..) => None,
            _ => Some(
                "`Expr.list.concat` concatenates the lists of its receiver and its argument, and \
                 a column that holds no list or array has none"
                    .to_owned(),
            ),
        })
}

/// The column of the cell, a list or an array, beside the helpers, and after it two copies of it,
/// named `first_of_<name>` and `second_of_<name>`. The three lists of a cell share one dtype: a mix
/// of inner dtypes changes the dtype Polars gives the concatenation, or has Polars refuse it where
/// it finds no supertype of the dtypes or cannot cast one list to the dtype of another, and never
/// changes a name, and the walk gives the concatenation of several columns no dtype (#419), so the
/// grid loses no judgement.
fn with_two_lists_beside(held: &Column) -> DataFrame {
    let (first, second, _) = ConcatShape::names_of(held);
    let mut frame = World::get().of(&[held.label.as_str()]);
    for name in [first, second] {
        let mut copy = frame
            .column(held.name.as_str())
            .expect("the column of the cell")
            .clone();
        copy.rename(name.into());
        frame.with_column(copy).expect("a column of three rows");
    }
    frame
}

/// The column of the cell and the struct `s` of the fields `x` and `y`, beside the helpers.
fn with_a_struct(held: &Column) -> DataFrame {
    let mut frame = World::get().of(&[held.label.as_str()]);
    let fields = [
        Series::new("x".into(), [Some(1_i64), None, Some(3)]),
        Series::new("y".into(), [Some("a"), None, Some("c")]),
    ];
    let structs = StructChunked::from_series("s".into(), 3, fields.iter())
        .expect("a struct of three rows")
        .into_series();
    frame
        .with_column(structs.into())
        .expect("a column of three rows");
    frame
}

#[test]
fn every_base_expression_is_named_as_polars_names_it() {
    receiver_verdicts().assert_agree(&known_receivers_without_a_dtype(), 400);
}

// ---------------------------------------------------------------------------
// a call after

/// What follows a call of a name: another call, or no call.
fn followers() -> Choices<Vec<Naming>> {
    let some = [StringArgument::StartOfName, StringArgument::NotInName];
    let mut axis: Vec<(String, Vec<Naming>)> = vec![("nothing".to_owned(), Vec::new())];
    for string_argument in some {
        axis.push((
            format!("alias of {}", string_argument.label()),
            vec![Naming::Alias(string_argument)],
        ));
        axis.push((
            format!("prefix of {}", string_argument.label()),
            vec![Naming::Prefix(string_argument)],
        ));
        axis.push((
            format!("replace of {}", string_argument.label()),
            vec![Naming::Replace {
                pattern: Patterned::String(string_argument),
                value: Written::String(StringArgument::NotInName),
                literal: None,
            }],
        ));
    }
    axis.push(("keep".to_owned(), vec![Naming::Keep]));
    axis.push(("to_uppercase".to_owned(), vec![Naming::ToUppercase]));
    // A string a name holds twice loses it once to a strip, and a letter that changes with the case
    // changes it by the characters, not by the bytes, in the name an alias wrote.
    axis.push((
        "strip_prefix of the start of the name".to_owned(),
        vec![Naming::StripPrefix(StringArgument::StartOfName)],
    ));
    axis.push((
        "strip_suffix of the end of the name".to_owned(),
        vec![Naming::StripSuffix(StringArgument::EndOfName)],
    ));
    for string_argument in [
        StringArgument::SharpS,
        StringArgument::FinalSigma,
        StringArgument::DottedI,
    ] {
        for (word, change) in [
            ("to_lowercase", Naming::ToLowercase),
            ("to_uppercase", Naming::ToUppercase),
        ] {
            axis.push((
                format!("alias of {}, then {word}", string_argument.label()),
                vec![Naming::Alias(string_argument), change],
            ));
        }
    }
    Choices::of("then", axis)
}

/// The calls that go on from a name's, which meet the value the expression gives.
fn goes_on() -> Choices<Vec<Value>> {
    Choices::of(
        "after",
        [
            ("nothing", Vec::new()),
            (
                "a cast to text",
                vec![call("Expr.cast", json!({ "dtype": { "dtype": "String" } }))],
            ),
            ("is_null", vec![call("Expr.is_null", json!({}))]),
            ("first", vec![call("Expr.first", json!({}))]),
            ("reverse", vec![call("Expr.reverse", json!({}))]),
        ],
    )
}

fn expression_verdicts() -> Verdicts<Outcome> {
    let calls = namings(
        &[StringArgument::StartOfName, StringArgument::NotInName],
        false,
    );
    Grid::<Point>::new("output-names-expressions")
        .axis(
            integers_and_a_struct(
                "column",
                "the expression reads the name and the dtype of a column of integers, and the fields of a struct",
            ),
            set_column,
        )
        .axis(calls_axis("call", calls), |point, naming| {
            point.calls = vec![naming.clone()];
        })
        .axis(followers(), |point, then| point.calls.extend(then.clone()))
        .axis(goes_on(), |point, after| point.after = after.clone())
        .judge(judged)
}

#[test]
fn a_call_after_a_name_method_is_named_as_polars_names_it() {
    expression_verdicts().assert_agree(&known(), 400);
}

// ---------------------------------------------------------------------------
// the context an expression stands in

fn context_verdicts() -> Verdicts<Outcome> {
    let calls = namings(&[StringArgument::StartOfName], false);
    Grid::<Point>::new("output-names-contexts")
        .axis(
            integers_and_a_struct(
                "column",
                "the context an expression stands in is decided by its dtype and the calls, and a column of integers and a struct hold both",
            ),
            set_column,
        )
        .axis(calls_axis("call", calls), |point, naming| {
            point.calls = vec![naming.clone()];
        })
        .axis(contexts::contexts("context"), |point, context| point.context = Some(*context))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn a_name_method_in_every_context_is_what_polars_says() {
    context_verdicts().assert_agree(&known(), 400);
}

// ---------------------------------------------------------------------------
// the fields of a struct

/// What a struct column is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// One field of the class of the cell.
    OneField,
    /// The field of the class of the cell and a string field.
    TwoFields,
    /// A struct of the one field.
    Nested,
}

fn shapes() -> Choices<Shape> {
    Choices::of(
        "struct",
        [
            ("a struct of one field", Shape::OneField),
            ("a struct of two fields", Shape::TwoFields),
            ("a struct that holds a struct", Shape::Nested),
        ],
    )
}

fn struct_of(held: &Column, shape: Shape) -> Result<DataFrame, String> {
    let field = match held.class {
        Some(class) => values_of(class, "x"),
        None => World::get().frame().column(&held.name).ok().map(|series| {
            series
                .as_materialized_series()
                .clone()
                .with_name("x".into())
        }),
    }
    .ok_or_else(|| format!("no struct of a field of {} can be made", held.label))?;
    let one = StructChunked::from_series("s".into(), 3, [field.clone()].iter())
        .map_err(|error| error.to_string())?
        .into_series();
    let built = match shape {
        Shape::OneField => one,
        Shape::TwoFields => {
            let strings = Series::new("y".into(), [Some("a"), None, Some("c")]);
            StructChunked::from_series("s".into(), 3, [field, strings].iter())
                .map_err(|error| error.to_string())?
                .into_series()
        }
        Shape::Nested => {
            let inner = one.with_name("x".into());
            StructChunked::from_series("s".into(), 3, [inner].iter())
                .map_err(|error| error.to_string())?
                .into_series()
        }
    };
    let mut frame = World::get().of(&[]);
    frame
        .with_column(built.into())
        .map_err(|error| error.to_string())?;
    Ok(frame)
}

fn field_followers() -> Choices<Vec<Value>> {
    Choices::of(
        "after",
        [
            ("nothing", Vec::new()),
            (
                "the field x read",
                vec![call(
                    "Expr.struct.field",
                    json!({ "name": { "field": "x" } }),
                )],
            ),
            (
                "the field p_x read",
                vec![call(
                    "Expr.struct.field",
                    json!({ "name": { "field": "p_x" } }),
                )],
            ),
            (
                "the fields unnested",
                vec![call("Expr.struct.unnest", json!({}))],
            ),
            (
                "the fields renamed",
                vec![call(
                    "Expr.struct.rename_fields",
                    json!({ "names": { "list": [string("a")] } }),
                )],
            ),
        ],
    )
}

fn field_verdicts() -> Verdicts<Outcome> {
    let calls: Vec<Naming> = namings(
        &[
            StringArgument::StartOfName,
            StringArgument::NotInName,
            StringArgument::Empty,
        ],
        false,
    )
    .into_iter()
    .filter(Naming::of_fields)
    .map(|naming| match naming {
        Naming::PrefixFields(StringArgument::StartOfName) => {
            Naming::PrefixFields(StringArgument::NonAscii)
        }
        other => other,
    })
    .collect();
    Grid::<Point>::new("output-names-fields")
        .axis(World::get().columns_of_run("field"), |point, held| {
            point.column = Some(held.clone());
        })
        .axis(shapes(), |point, shape| {
            let held = point.column.clone().expect("a column");
            match struct_of(&held, *shape) {
                Ok(frame) => point.base = Some(frame),
                Err(reason) => point.unbuildable = Some(reason),
            }
            point.receiver = Some(Receiver::UnnestOfAStruct);
        })
        .axis(calls_axis("call", calls), |point, naming| {
            point.calls = vec![naming.clone()];
        })
        .axis(field_followers(), |point, after| {
            point.after = after.clone()
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .judge(judged_struct)
}

/// Judges a cell whose expression begins with the struct column `s`: the unnest the base expression
/// stands for is left out, and a `name` method follows the column.
fn judged_struct(point: &Point) -> Judged<Outcome> {
    let mut point = point.clone();
    point.receiver = None;
    let held = point.column.clone().expect("a column");
    let mut shaped = point.clone();
    shaped.column = Some(Column {
        name: "s".to_owned(),
        ..held
    });
    judged(&shaped)
}

#[test]
fn the_fields_of_a_struct_of_every_class_are_named_as_polars_names_them() {
    field_verdicts().assert_agree(&known(), 400);
}

// ---------------------------------------------------------------------------
// two items that write one name

/// What the second item of a select is made of, beside the first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Second {
    /// The same column and the same call, which writes the name of the first.
    Same,
    /// The call, and an alias after it that writes another name than the first's.
    ThenAnAlias,
    /// Another column with the same call.
    AnotherColumn,
}

fn seconds() -> Choices<Second> {
    Choices::of(
        "second item",
        [
            ("the same call on the same column", Second::Same),
            ("the call, then an alias", Second::ThenAnAlias),
            ("the call on another column", Second::AnotherColumn),
        ],
    )
}

#[derive(Default, Clone)]
struct Pair {
    point: Point,
    second: Option<Second>,
}

fn duplicate_verdicts() -> Verdicts<Outcome> {
    let calls = [
        Naming::Alias(StringArgument::NotInName),
        Naming::Prefix(StringArgument::Empty),
        Naming::Keep,
        Naming::ToLowercase,
    ];
    Grid::<Pair>::new("output-names-duplicates")
        .axis(
            Choices::of("column", [("a column of integers", ())]),
            |pair, ()| {
                let held = World::get().column("Int64").clone();
                set_column(&mut pair.point, &held);
            },
        )
        .axis(calls_axis("call", calls.to_vec()), |pair, naming| {
            pair.point.calls = vec![naming.clone()]
        })
        .axis(seconds(), |pair, second| pair.second = Some(*second))
        .judge(|pair| {
            let point = &pair.point;
            let held = point.column.clone().expect("a column");
            let item = |name: &str, more: Option<Naming>| {
                let mut methods: Vec<Value> = point.calls.iter().map(|n| n.call(name)).collect();
                methods.extend(more.map(|naming| naming.call(name)));
                expression_from(column_call(name), methods)
            };
            let first = item(&held.name, None);
            let second = match pair.second.expect("a second item") {
                Second::Same => item(&held.name, None),
                Second::ThenAnAlias => {
                    item(&held.name, Some(Naming::Alias(StringArgument::StartOfName)))
                }
                Second::AnotherColumn => item("k", None),
            };
            let built = Case::of_step(
                "LazyFrame.select",
                json!({ "exprs": many(vec![first, second]) }),
                point.base.clone().expect("a table"),
                dageist_polars_fuzz::judge::Connections::new(),
            );
            question().judge(built)
        })
}

#[test]
fn two_items_that_write_one_name_are_what_polars_says() {
    duplicate_verdicts().assert_agree(&known_duplicates(), 12);
}

// ---------------------------------------------------------------------------
// a join's keys

/// A call a key of a join holds, after its base expression.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Method {
    Name(Naming),
    Plain(Value),
}

impl Method {
    fn call(&self, name: &str) -> Value {
        match self {
            Self::Name(naming) => naming.call(name),
            Self::Plain(value) => value.clone(),
        }
    }

    const fn is_an_alias(&self) -> bool {
        matches!(self, Self::Name(Naming::Alias(_)))
    }
}

/// The calls a key holds after its base expression.
#[derive(Debug, Clone, PartialEq, Eq)]
struct KeyShape(Vec<Method>);

impl KeyShape {
    fn has_an_alias(&self) -> bool {
        self.0.iter().any(Method::is_an_alias)
    }
}

/// Where the keys of a join are given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Keys {
    /// The shape stands in `left_on` and in `right_on`.
    BothSides,
    /// The shape stands in `left_on`, and `right_on` is the column.
    LeftOnly,
    /// The shape stands in `right_on`, and `left_on` is the column.
    RightOnly,
    /// The shape stands in `on`, which pairs a key with itself.
    On,
}

fn key_parameters() -> Choices<Keys> {
    Choices::of(
        "keys",
        [
            ("left_on and right_on", Keys::BothSides),
            ("left_on only", Keys::LeftOnly),
            ("right_on only", Keys::RightOnly),
            ("on", Keys::On),
        ],
    )
}

fn key_shapes() -> Choices<KeyShape> {
    let named = Method::Name;
    let plain = |entry: &str| Method::Plain(call(entry, json!({})));
    let shapes: [(&str, Vec<Method>); 11] = [
        (
            "alias",
            vec![named(Naming::Alias(StringArgument::NotInName))],
        ),
        (
            "name.prefix, then alias",
            vec![
                named(Naming::Prefix(StringArgument::StartOfName)),
                named(Naming::Alias(StringArgument::NotInName)),
            ],
        ),
        (
            "alias, then name.prefix",
            vec![
                named(Naming::Alias(StringArgument::NotInName)),
                named(Naming::Prefix(StringArgument::StartOfName)),
            ],
        ),
        (
            "alias, then name.keep",
            vec![
                named(Naming::Alias(StringArgument::NotInName)),
                named(Naming::Keep),
            ],
        ),
        (
            "alias, then is_null",
            vec![
                named(Naming::Alias(StringArgument::NotInName)),
                plain("Expr.is_null"),
            ],
        ),
        (
            "is_null, then alias",
            vec![
                plain("Expr.is_null"),
                named(Naming::Alias(StringArgument::NotInName)),
            ],
        ),
        (
            "is_null, then alias, then not_",
            vec![
                plain("Expr.is_null"),
                named(Naming::Alias(StringArgument::NotInName)),
                plain("Expr.not_"),
            ],
        ),
        ("nothing", Vec::new()),
        (
            "name.prefix",
            vec![named(Naming::Prefix(StringArgument::StartOfName))],
        ),
        ("name.keep", vec![named(Naming::Keep)]),
        (
            "name.to_uppercase, then name.suffix",
            vec![
                named(Naming::ToUppercase),
                named(Naming::Suffix(StringArgument::NotInName)),
            ],
        ),
    ];
    Choices::of(
        "key",
        shapes
            .into_iter()
            .map(|(label, methods)| (label, KeyShape(methods))),
    )
}

/// What a cell of the grids of a join's keys holds.
#[derive(Default, Clone)]
struct JoinPoint {
    column: Option<Column>,
    base: Option<DataFrame>,
    shape: Option<KeyShape>,
    keys: Option<Keys>,
    /// The base expression of the second key of a pair, where the cell holds two.
    receiver: Option<Receiver>,
    /// What follows the second key's base expression.
    after: Vec<Method>,
}

/// The column of the cell and its shape as a key.
fn key_of(held: &Column, shape: &KeyShape) -> Value {
    expression_from(
        column_call(&held.name),
        shape
            .0
            .iter()
            .map(|method| method.call(&held.name))
            .collect(),
    )
}

/// The join of the table with itself, which both sides hold the columns of, on the keys of the
/// cell.
fn join_case(base: &DataFrame, arguments: serde_json::Map<String, Value>) -> Result<Case, String> {
    let mut arguments = arguments;
    arguments.insert("other".to_owned(), json!({ "table": "other" }));
    Case::of_step(
        "LazyFrame.join",
        Value::Object(arguments),
        base.clone(),
        dageist_polars_fuzz::judge::Connections::new().table("other", base.clone()),
    )
}

fn join_of_a_shape(point: &JoinPoint) -> Result<Case, String> {
    let held = point.column.as_ref().ok_or("no column")?;
    let base = point.base.as_ref().ok_or("no table")?;
    let shape = point.shape.as_ref().ok_or("no key")?;
    let keyed = key_of(held, shape);
    let plain = column(&held.name);
    let mut arguments = serde_json::Map::new();
    match point.keys.ok_or("no context of the keys")? {
        Keys::BothSides => {
            arguments.insert("left_on".to_owned(), many(vec![keyed.clone()]));
            arguments.insert("right_on".to_owned(), many(vec![keyed]));
        }
        Keys::LeftOnly => {
            arguments.insert("left_on".to_owned(), many(vec![keyed]));
            arguments.insert("right_on".to_owned(), many(vec![plain]));
        }
        Keys::RightOnly => {
            arguments.insert("left_on".to_owned(), many(vec![plain]));
            arguments.insert("right_on".to_owned(), many(vec![keyed]));
        }
        Keys::On => {
            arguments.insert("on".to_owned(), many(vec![keyed]));
        }
    }
    join_case(base, arguments)
}

/// Where a key holds an alias, the walk's refusal is to be the rule's: the tables measured `alias`
/// in each key, and Polars refuses it whatever it follows, so a walk with no rule refuses the same
/// cells by the tables, and a grid that counted any refusal would not tell the two apart.
fn refused_by_the_rule_of_alias() -> Question {
    Question {
        walk_counts: |refusal| {
            matches!(
                refusal.refusal().source(),
                RefusalSource::Rule(Rule::AliasIsNoJoinKey)
            )
        },
        ..question()
    }
}

fn join_key_verdicts() -> Verdicts<Outcome> {
    Grid::<JoinPoint>::new("output-names-join-keys")
        .axis(
            Choices::of(
                "column",
                [
                    ("Int64", World::get().column("Int64").clone()),
                    ("String", World::get().column("String").clone()),
                    (
                        "a struct",
                        World::get()
                            .columns("c")
                            .iter()
                            .find(|(_, held)| is_a_struct(held))
                            .map(|(_, held)| held.clone())
                            .expect("the world holds a struct"),
                    ),
                ],
            )
            .leave_out(
                "every other class",
                "a key is a name and calls that no class changes; the classes a join can pair and \
                 whose refusals differ are a number, a string and a struct, and the grids of the \
                 join keys hold the rest",
            ),
            |point, held| {
                point.column = Some(held.clone());
                point.base = Some(World::get().of(&[held.label.as_str()]));
            },
        )
        .axis(key_shapes(), |point, shape| {
            point.shape = Some(shape.clone())
        })
        .axis(key_parameters(), |point, keys| point.keys = Some(*keys))
        .judge(|point| {
            let alias = point.shape.as_ref().is_some_and(KeyShape::has_an_alias);
            let question = if alias {
                refused_by_the_rule_of_alias()
            } else {
                question()
            };
            question.judge(join_of_a_shape(point))
        })
}

#[test]
fn an_alias_in_a_join_key_is_refused_by_its_rule_and_a_name_method_is_not() {
    join_key_verdicts().assert_agree(&known(), 100);
}

fn join_pair_verdicts() -> Verdicts<Outcome> {
    Grid::<JoinPoint>::new("output-names-join-pairs")
        .axis(
            Choices::of("column", [("Int64", World::get().column("Int64").clone())]),
            |point, held| {
                point.column = Some(held.clone());
                point.base = Some(World::get().of(&[held.label.as_str()]));
            },
        )
        .axis(
            receivers().keep_unless(|label, _| {
                (label == "a string literal").then(|| {
                    "its key is a string where the key it is paired with is an integer, which \
                     Polars refuses as a join of two dtypes whatever the names, and this grid \
                     holds the names of the keys"
                        .to_owned()
                })
            }),
            |point, receiver| point.receiver = Some(receiver.clone()),
        )
        .axis(
            Choices::of(
                "then",
                [
                    ("name.keep", vec![Method::Name(Naming::Keep)]),
                    (
                        "name.prefix of no text",
                        vec![Method::Name(Naming::Prefix(StringArgument::Empty))],
                    ),
                ],
            ),
            |point, after| point.after = after.clone(),
        )
        .judge(|point| question().judge(join_pair_case(point)))
}

/// The join whose second pair is a key of the base expression and what follows it, against the
/// column.
fn join_pair_case(point: &JoinPoint) -> Result<Case, String> {
    let held = point.column.clone().ok_or("no column")?;
    let base = point.base.as_ref().ok_or("no table")?;
    let receiver = point.receiver.as_ref().ok_or("no receiver")?;
    let (first, mut methods) = receiver.receiver(&held);
    methods.extend(point.after.iter().map(|method| method.call(&held.name)));
    // The first pair is the column and the column; the second pair repeats it where the key that
    // follows is named for the same column, and Polars refuses a pair made twice.
    let mut arguments = serde_json::Map::new();
    arguments.insert(
        "left_on".to_owned(),
        many(vec![column(&held.name), expression_from(first, methods)]),
    );
    arguments.insert(
        "right_on".to_owned(),
        many(vec![column(&held.name), column(&held.name)]),
    );
    join_case(base, arguments)
}

#[test]
fn a_key_named_by_the_first_column_it_reads_repeats_a_pair_as_polars_says() {
    join_pair_verdicts().assert_agree(&known(), 30);
}

// ---------------------------------------------------------------------------
// what the walk and Polars say apart

fn known() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.extend([Known::new(
        Kind::CannotTellPolarsAllows,
        Pattern::new().one_of("column", NO_CLASS),
        "the tables have no class for Binary, Categorical or Enum, so the walk cannot tell what a \
         call on one of them gives, where Polars allows the calls it can make on them (#237)",
    )
    .saying("is not known")
    .shared()]);
    known
}

/// The calls of `replace` whose pattern is a regular expression or whose value names a group.
fn known_regular_expressions() -> Vec<Known<Kind>> {
    let mut known = known();
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .starts("call", "name.replace")
                .contains_one_of(
                    "call",
                    [
                        "a dollar sign and a digit",
                        "a dot and a star",
                        "any one character",
                        "two groups of one character",
                        "the second group, then the first",
                    ],
                )
                .contains_one_of("call", [", literal unset", ", literal false"]),
            "`replace` reads its pattern as a regular expression unless `literal` is set, and a \
             dollar sign in its value names a group the pattern captured; the walk matches \
             neither, so it gives no name to what follows, where Polars names it (#420)",
        )
        .saying("the names the expression gives are not known"),
    );
    known
}

/// The calls of `replace` of the strings, where the column that stands in is a struct, whose name
/// holds a character the walk does not take as a literal string.
fn known_regular_expressions_of_strings() -> Vec<Known<Kind>> {
    let mut known = known_regular_expressions();
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .starts("call", "name.replace")
                .contains_one_of("call", ["the whole name"])
                .contains_one_of("call", [", literal unset", ", literal false"])
                .one_of("column", ["Struct(x: Int64, y: String)"]),
            "the name of the column of structs holds a colon, which the walk does not read as a \
             literal string in a pattern, so it gives no name to what follows a `replace` of the \
             whole of it, where Polars names it (#420)",
        )
        .saying("the names the expression gives are not known"),
    );
    known
}

/// The base expressions that name several columns, which the walk gives no dtype.
fn known_several_columns() -> Vec<Known<Kind>> {
    let mut known = known();
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of(
                "receiver",
                [
                    "two names",
                    "a name and more names",
                    "a name written twice with another between",
                    "the fields of a struct, unnested",
                ],
            ),
            "a base expression that names several columns or unnests the fields of a struct gives \
             the walk each name, which the grid holds to the names Polars resolves, and no dtype, \
             so it asks no method from there on, where Polars resolves the method on each column \
             it gives (#419)",
        )
        .saying("the dtype of the expression before"),
    );
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of(
                "receiver",
                [
                    "a coalesce of two names",
                    "a list joined of two names",
                    "a struct of two names",
                    "a sum across two names",
                    "a text formatted of two names",
                    "a string joined of two names",
                    "an angle of two names",
                    "a minimum across two names",
                    "a maximum across two names",
                    "a mean across two names",
                    "all of two names",
                    "any of two names",
                    "running sums across two names",
                    "an array joined of two names",
                    "a correlation of two names",
                    "a number added to two names",
                ],
            ),
            "a call given the several columns of one `col` as an input has no dtype for that input \
             in the walk, which names what it gives where it can and asks no question of the call \
             from there on, where Polars resolves the call, which it makes of every column the \
             input expands into or of all of them at once (#419)",
        )
        .saying_one_of(&[
            "the dtype of an argument",
            "the names the expression gives are not known",
        ]),
    );
    known
}

/// The base expressions that give no dtype to a method that follows them.
fn known_receivers_without_a_dtype() -> Vec<Known<Kind>> {
    let mut known = known_several_columns();
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of(
                "receiver",
                [
                    "a pattern that picks no column",
                    "a pattern that picks one column",
                    "a pattern that picks several columns",
                ],
            ),
            "a base expression that selects columns by a pattern gives the walk no names and no \
             dtype, for it reads no pattern against the columns of a table, so it asks no method \
             from there on, where Polars resolves the method on each column the pattern selects \
             (#419)",
        )
        .saying("the names the expression gives are not known"),
    );
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of(
                "receiver",
                [
                    "a number filtered by a constraint",
                    "a number filtered by a flag and a constraint",
                    "the column filtered by a constraint",
                ],
            ),
            "the tables hold lines for `Expr.filter` given predicates only, none given a keyword \
             constraint, whose value no context names, so the walk refuses the base expression by \
             its structure and compares no name of it, where Polars allows it (#179)",
        )
        .saying("`Expr.filter` is not supported"),
    );
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("receiver", "a struct whose field is named"),
            "the tables hold no line for `polars.struct` given named inputs, so the walk refuses \
             the base expression by its structure, where Polars allows it (#211)",
        )
        .saying("`polars.struct` is not supported"),
    );
    known
}

/// The concatenations of lists whose receiver, argument or condition names several columns.
fn known_concat_calls() -> Vec<Known<Kind>> {
    let mut known = known();
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is(
                "receiver",
                "a list concatenation whose receiver is two names",
            ),
            "the walk names what the concatenation gives, which the grid holds to the names Polars \
             resolves, and has no dtype before `Expr.list.concat` for a receiver of several \
             columns, so it asks no question of the methods after it, where Polars makes the \
             concatenation once of all the columns and resolves what follows on its one column \
             (#419)",
        )
        .saying("the dtype of the expression before"),
    );
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of(
                "receiver",
                [
                    "a list concatenation whose argument is two names",
                    "a list concatenation of a literal and two names",
                    "a list concatenation after a condition of two names",
                ],
            ),
            "a concatenation given an input that names several columns, as one `col` or as the \
             value of a condition, has no dtype for that input in the walk, which names what it \
             gives where it can, gives no dtype of the concatenation and asks no question of the \
             methods after it, where Polars resolves the concatenation, which it makes once of all \
             of them (#419)",
        )
        .saying_one_of(&[
            "the dtype of an argument",
            "the names the expression gives are not known",
        ]),
    );
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is(
                "receiver",
                "a list concatenation after a condition of two names",
            ),
            "a value of a condition that names several columns has no dtype in the walk, which \
             cannot tell whether the expression may end there, where Polars makes the \
             concatenation once, of all the columns the value names (#419)",
        )
        .saying("the dtype of the root of the expression is not known"),
    );
    known
}

/// Two items that write one name.
fn known_duplicates() -> Vec<Known<Kind>> {
    let mut known = known();
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(
                "second item",
                [
                    "the same call on the same column",
                    "the call on another column",
                ],
            ),
            "the walk checks the names a step writes only where a field of a struct writes one, so \
             it allows two items of a select that write one name, which Polars refuses (#161)",
        )
        .saying("duplicate output name"),
    );
    known
}
