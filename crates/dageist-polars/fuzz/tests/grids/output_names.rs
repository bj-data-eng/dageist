//! `Expr.alias` and the methods of `Expr.name`, held to Polars over grids, both ways, with the
//! names and dtypes each plans.
//!
//! What Python does before it asks Polars, as `expr/expr.py` and `expr/name.py` of the release read:
//!
//! - `alias(name)` is the native `alias` of the text, and every method of `name` but two is the
//!   native method of the same name: `keep`, `prefix`, `suffix`, `to_lowercase`, `to_uppercase`,
//!   `replace(pattern, value, literal)`, `prefix_fields` and `suffix_fields`. `strip_prefix` and
//!   `strip_suffix` are `name.map` of a function that calls `str.removeprefix` or
//!   `str.removesuffix` on the root name, which a document holds as the same function in Rust;
//! - Polars gives each column an expression writes the name its first column read, or the name of
//!   the literal or the count it starts from, then what a name method or `alias` does to it, where
//!   the method that came last decides: `col("a").alias("b").name.prefix("p_")` is `p_b`,
//!   `col("a").name.prefix("p_").alias("b")` is `b`, and `name.keep` writes the name of the first
//!   column the expression reads, which it refuses to find in an expression that reads none.
//!
//! What the grids cross:
//!
//! - every method on a column of every class, with the texts that read the name of the column (none,
//!   the start of it, a text it does not hold), on three tables (three rows with a null among them,
//!   no rows, every column all null), in each of Polars' engines, holding the names and the dtype in
//!   full that the walk gives to what Polars plans;
//! - every method with every text, on a column of whole numbers and on a struct, which holds the
//!   texts that meet the characters of a name, a regular expression and a replacement, with the
//!   flag `literal` unset, true and false;
//! - `replace` with patterns that match nothing, the name, a part of it, every character, a group and
//!   a pattern Polars cannot read, and values that name a group, a number of one, a dollar sign;
//! - every method at the start of an expression that gives one column, several (names, a name and
//!   `more_names`, a pattern that picks one, several and none), a literal, a count and a call that
//!   names its result (`polars.struct`, a range, a reading of a field of a struct, an unnest);
//! - a name method followed by another call, by a name method and by `alias`, and `alias` followed
//!   by each of them, with `keep` among them;
//! - every method in every place an expression stands: a select, a filter, a sort, a join's key,
//!   the key and the aggregates of a group by, a `having`, and inside another expression;
//! - `prefix_fields` and `suffix_fields` of a struct of one field of every class, of two and of a
//!   struct that holds a struct, followed by the read of a field, the old and the new name;
//! - two items of a select that write one name, which stays with #161.
//!
//! What the axes leave out, and why, each on its axis and named in the tally:
//!
//! - `name.map` and `name.map_fields` take a Python function, so a document holds neither;
//! - `polars.all`, `first`, `last` and `exclude` are no entries of the catalogue, so no start gives
//!   every column of a table, and a selector of columns by their dtype is none either;
//! - a quick run keeps one column of each kind of class for the grids that cross the classes, which
//!   holds where the unit, zone, precision or scale of a column changes nothing a name method does:
//!   it reads the name and, of the dtype, the fields of a struct, which the grid of structs crosses
//!   with every class of field;
//! - the names a step writes are compared for a select, whose schema is the names of its items;
//!   a step that keeps the columns it is given, or writes a group's keys beside its aggregates, is
//!   held to what it allows and refuses, and to the names of each expression a chain gives at its
//!   start and after each link.

use dageist_catalog::allowed::{Context, Outer, Representative};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::doc::{call, chain, column, column_call, columns, flag, many, pattern, string, whole};
use dageist_polars_fuzz::judge::{Case, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::places;
use dageist_polars_fuzz::world::{Column, World, values_of};
use polars::prelude::{
    DataFrame, Engine, IntoSeries, NamedFrom, Series, StructChunked,
};
use serde_json::{Value, json};

use super::rolling::{NO_CLASS, known_unbuildable};

/// A text a call is given, as it stands to the name of the column it meets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Text {
    Empty,
    /// The first two characters of the name, which the name starts with.
    StartOfName,
    /// The last character of the name, which the name ends with.
    EndOfName,
    /// The whole name.
    WholeName,
    /// A text the name does not hold.
    NotInName,
    /// A letter that is no ASCII, which changes with the case.
    NonAscii,
    /// A dollar sign and a digit, which a replacement reads as a group.
    Dollar,
    /// A dot and a star, which a pattern reads as every character.
    Dot,
}

impl Text {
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
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Empty => "no text",
            Self::StartOfName => "the start of the name",
            Self::EndOfName => "the end of the name",
            Self::WholeName => "the whole name",
            Self::NotInName => "a text the name does not hold",
            Self::NonAscii => "a letter that is no ASCII",
            Self::Dollar => "a dollar sign and a digit",
            Self::Dot => "a dot and a star",
        }
    }
}

/// How the pattern of `replace` is typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Patterned {
    /// A text as it is, where it is a pattern and where it is plain text.
    Text(Text),
    /// A pattern that Polars cannot read.
    Unclosed,
    /// A group around every character, which a value reads back.
    Group,
    /// The characters of a name, not a letter or a digit, matched whatever they are.
    Anything,
}

impl Patterned {
    fn of(self, name: &str) -> String {
        match self {
            Self::Text(text) => text.of(name),
            Self::Unclosed => "(".to_owned(),
            Self::Group => "(.)(.)".to_owned(),
            Self::Anything => ".".to_owned(),
        }
    }

    fn label(self) -> String {
        match self {
            Self::Text(text) => text.label().to_owned(),
            Self::Unclosed => "a group that is not closed".to_owned(),
            Self::Group => "two groups of one character".to_owned(),
            Self::Anything => "any one character".to_owned(),
        }
    }
}

/// How the value `replace` writes in place of a match is typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Written {
    Text(Text),
    /// The second group and the first, `$2$1`.
    Groups,
}

impl Written {
    fn of(self, name: &str) -> String {
        match self {
            Self::Text(text) => text.of(name),
            Self::Groups => "$2$1".to_owned(),
        }
    }

    fn label(self) -> String {
        match self {
            Self::Text(text) => text.label().to_owned(),
            Self::Groups => "the second group, then the first".to_owned(),
        }
    }
}

/// A call of `alias` or of a method of `name`, with its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Naming {
    Alias(Text),
    Keep,
    Prefix(Text),
    Suffix(Text),
    StripPrefix(Text),
    StripSuffix(Text),
    ToLowercase,
    ToUppercase,
    Replace {
        pattern: Patterned,
        value: Written,
        literal: Option<bool>,
    },
    PrefixFields(Text),
    SuffixFields(Text),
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

    /// The call, with the texts that read `name`.
    fn call(&self, name: &str) -> Value {
        let arguments = match self {
            Self::Alias(text) => json!({ "name": string(&text.of(name)) }),
            Self::Keep | Self::ToLowercase | Self::ToUppercase => json!({}),
            Self::Prefix(text) | Self::StripPrefix(text) | Self::PrefixFields(text) => {
                json!({ "prefix": string(&text.of(name)) })
            }
            Self::Suffix(text) | Self::StripSuffix(text) | Self::SuffixFields(text) => {
                json!({ "suffix": string(&text.of(name)) })
            }
            Self::Replace {
                pattern: typed,
                value,
                literal,
            } => {
                let mut arguments = json!({
                    "pattern": pattern(&typed.of(name)),
                    "value": string(&value.of(name)),
                });
                if let Some(literal) = literal {
                    arguments["literal"] = flag(*literal);
                }
                arguments
            }
        };
        call(self.entry(), arguments)
    }

    fn label(&self) -> String {
        let method = self.entry().trim_start_matches("Expr.");
        match self {
            Self::Alias(text)
            | Self::Prefix(text)
            | Self::Suffix(text)
            | Self::StripPrefix(text)
            | Self::StripSuffix(text)
            | Self::PrefixFields(text)
            | Self::SuffixFields(text) => format!("{method} of {}", text.label()),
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
                    None => "",
                    Some(true) => ", literal",
                    Some(false) => ", not literal",
                }
            ),
        }
    }

    /// Whether the call follows only a struct.
    const fn of_fields(&self) -> bool {
        matches!(self, Self::PrefixFields(_) | Self::SuffixFields(_))
    }
}

/// The methods of `name`, each with the texts `texts`, and `alias` with them.
fn namings(texts: &[Text], with_replace: bool) -> Vec<Naming> {
    let mut calls = vec![Naming::Keep, Naming::ToLowercase, Naming::ToUppercase];
    for text in texts {
        calls.extend([
            Naming::Alias(*text),
            Naming::Prefix(*text),
            Naming::Suffix(*text),
            Naming::StripPrefix(*text),
            Naming::StripSuffix(*text),
            Naming::PrefixFields(*text),
            Naming::SuffixFields(*text),
        ]);
        if with_replace {
            calls.push(Naming::Replace {
                pattern: Patterned::Text(*text),
                value: Written::Text(Text::NotInName),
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

/// Where the chain of a cell starts.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Start {
    /// The column of the cell.
    Column,
    /// The column of the cell and the helper `k`, as two names.
    TwoNames,
    /// The column of the cell, and the helper `k` as `more_names`.
    MoreNames,
    /// A pattern that picks the column of the cell and no other.
    PatternOfOne,
    /// A pattern that picks the column of the cell and the helper `k`.
    PatternOfSeveral,
    /// A pattern that picks no column.
    PatternOfNone,
    /// A number typed in.
    Literal,
    /// A text typed in.
    LiteralText,
    /// The count of the rows.
    Len,
    /// The whole numbers from 0 to 3.
    Range,
    /// A struct of the column of the cell and of `k`.
    Struct,
    /// A struct of the column of the cell, which a pair names `named`.
    NamedStruct,
    /// The field `x` of a struct column.
    FieldOfAStruct,
    /// The fields of a struct column, as columns.
    UnnestOfAStruct,
}

impl Start {
    const ALL: [(&'static str, Self); 14] = [
        ("a column", Self::Column),
        ("two names", Self::TwoNames),
        ("a name and more names", Self::MoreNames),
        ("a pattern that picks one column", Self::PatternOfOne),
        ("a pattern that picks several columns", Self::PatternOfSeveral),
        ("a pattern that picks no column", Self::PatternOfNone),
        ("a number typed in", Self::Literal),
        ("a text typed in", Self::LiteralText),
        ("the count of the rows", Self::Len),
        ("a range", Self::Range),
        ("a struct of two columns", Self::Struct),
        ("a struct whose field is named", Self::NamedStruct),
        ("a field of a struct", Self::FieldOfAStruct),
        ("the fields of a struct, unnested", Self::UnnestOfAStruct),
    ];

    /// The start and the links that follow it.
    fn start(&self, held: &Column) -> (Value, Vec<Value>) {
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
            Self::PatternOfNone => (
                call("polars.col", json!({ "name": columns(&["^zzz$"]) })),
                Vec::new(),
            ),
            Self::Literal => (call("polars.lit", json!({ "value": { "integer": 1 } })), Vec::new()),
            Self::LiteralText => (
                call("polars.lit", json!({ "value": { "string": "a" } })),
                Vec::new(),
            ),
            Self::Len => (call("polars.len", json!({})), Vec::new()),
            Self::Range => (
                call(
                    "polars.int_range",
                    json!({ "start": whole(0), "end": whole(3) }),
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
            Self::UnnestOfAStruct => (column_call("s"), vec![call("Expr.struct.unnest", json!({}))]),
        }
    }

    /// Whether the start reads the struct column `s`.
    const fn reads_a_struct(&self) -> bool {
        matches!(self, Self::FieldOfAStruct | Self::UnnestOfAStruct)
    }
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

fn starts() -> Choices<Start> {
    Choices::of("start", Start::ALL.iter().cloned())
}

/// What a cell holds besides the calls of a name.
#[derive(Default, Clone)]
struct Point {
    column: Option<Column>,
    /// The table before it is given its rows.
    base: Option<DataFrame>,
    start: Option<Start>,
    calls: Vec<Naming>,
    /// What follows the calls, as a link of the catalogue's.
    after: Vec<Value>,
    table: Option<Table>,
    engine: Option<Engine>,
    place: Option<Context>,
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
    let (start, mut links) = point
        .start
        .as_ref()
        .map_or_else(|| (column_call(&held.name), Vec::new()), |start| start.start(held));
    links.extend(point.calls.iter().map(|naming| naming.call(&held.name)));
    links.extend(point.after.iter().cloned());
    Ok(chain(start, links))
}

fn case(point: &Point) -> Result<Case, String> {
    if let Some(reason) = &point.unbuildable {
        return Err(reason.clone());
    }
    let expression = expression(point)?;
    let place = point.place.unwrap_or_else(|| Context::step(Outer::Select));
    for naming in &point.calls {
        dageist_catalog::entry(naming.entry())
            .ok_or_else(|| format!("the catalogue holds no entry {}", naming.entry()))?;
    }
    places::at(place, expression, working_of(point)?)
}

fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Rows)
        .with_dtypes()
        .with_names()
        .cannot_tell(|_| true)
}

fn question_of(point: &Point) -> Question {
    point
        .engine
        .map_or_else(question, |engine| question().on(engine))
}

/// Judges the cell, and holds the dtype in full that the walk gives to what Polars plans where the
/// expression stands in a select and both allow it.
fn judged(point: &Point) -> Judged<Outcome> {
    let built = case(point);
    let select = point
        .place
        .is_none_or(|place| place == Context::step(Outer::Select));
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
    let calls = namings(&[Text::Empty, Text::StartOfName, Text::NotInName], false)
        .into_iter()
        .chain(std::iter::once(Naming::Replace {
            pattern: Patterned::Text(Text::StartOfName),
            value: Written::Text(Text::NotInName),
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
    class_verdicts().assert_agree(&known(), 1_000);
}

// ---------------------------------------------------------------------------
// every text

fn two_columns() -> Choices<Column> {
    World::get()
        .columns("column")
        .keep_unless(|label, _| (label != "Int64" && label != "Struct").then(|| {
            "the texts are crossed with a column of whole numbers, which every method takes, and \
             with a struct, which the methods of fields take: the other classes read the name alone"
                .to_owned()
        }))
}

fn text_verdicts() -> Verdicts<Outcome> {
    let texts = [
        Text::Empty,
        Text::StartOfName,
        Text::EndOfName,
        Text::WholeName,
        Text::NotInName,
        Text::NonAscii,
        Text::Dollar,
        Text::Dot,
    ];
    let mut calls = namings(&texts, false);
    for text in texts {
        for literal in [None, Some(true), Some(false)] {
            calls.push(Naming::Replace {
                pattern: Patterned::Text(text),
                value: Written::Text(Text::NotInName),
                literal,
            });
        }
    }
    Grid::<Point>::new("output-names-texts")
        .axis(two_columns(), set_column)
        .axis(calls_axis("call", calls), |point, naming| {
            point.calls = vec![naming.clone()];
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn every_text_of_every_method_of_a_name_is_what_polars_says() {
    text_verdicts().assert_agree(&known(), 1_000);
}

// ---------------------------------------------------------------------------
// replace

fn replace_verdicts() -> Verdicts<Outcome> {
    let mut calls = Vec::new();
    for pattern in [
        Patterned::Text(Text::Empty),
        Patterned::Text(Text::StartOfName),
        Patterned::Text(Text::WholeName),
        Patterned::Text(Text::NotInName),
        Patterned::Text(Text::Dollar),
        Patterned::Unclosed,
        Patterned::Group,
        Patterned::Anything,
    ] {
        for value in [
            Written::Text(Text::Empty),
            Written::Text(Text::NotInName),
            Written::Text(Text::Dollar),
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
    replace_verdicts().assert_agree(&known(), 400);
}

// ---------------------------------------------------------------------------
// the starts

fn start_verdicts() -> Verdicts<Outcome> {
    let calls = namings(&[Text::StartOfName, Text::NotInName], false)
        .into_iter()
        .chain(std::iter::once(Naming::Replace {
            pattern: Patterned::Text(Text::StartOfName),
            value: Written::Text(Text::NotInName),
            literal: None,
        }))
        .collect();
    Grid::<Point>::new("output-names-starts")
        .axis(
            World::get()
                .columns("column")
                .keep_unless(|label, _| (label != "Int64").then(|| {
                    "the start decides the name and the columns, and the class of the column stands in for the others".to_owned()
                })),
            |point, held| {
                point.column = Some(held.clone());
                point.base = Some(with_a_struct(held));
            },
        )
        .axis(starts(), |point, start| point.start = Some(start.clone()))
        .axis(calls_axis("call", calls), |point, naming| {
            point.calls = vec![naming.clone()];
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .judge(judged)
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
fn every_start_of_an_expression_is_named_as_polars_names_it() {
    start_verdicts().assert_agree(&known(), 400);
}

// ---------------------------------------------------------------------------
// a call after

/// What follows a call of a name: another call, or none.
fn followers() -> Choices<Vec<Naming>> {
    let some = [Text::StartOfName, Text::NotInName];
    let mut axis: Vec<(String, Vec<Naming>)> = vec![("nothing".to_owned(), Vec::new())];
    for text in some {
        axis.push((
            format!("alias of {}", text.label()),
            vec![Naming::Alias(text)],
        ));
        axis.push((
            format!("prefix of {}", text.label()),
            vec![Naming::Prefix(text)],
        ));
        axis.push((
            format!("replace of {}", text.label()),
            vec![Naming::Replace {
                pattern: Patterned::Text(text),
                value: Written::Text(Text::NotInName),
                literal: None,
            }],
        ));
    }
    axis.push(("keep".to_owned(), vec![Naming::Keep]));
    axis.push(("to_uppercase".to_owned(), vec![Naming::ToUppercase]));
    axis.push((
        "strip_suffix of the end of the name".to_owned(),
        vec![Naming::StripSuffix(Text::EndOfName)],
    ));
    Choices::of("then", axis)
}

/// The calls that go on from a name's, which meet the value the chain gives.
fn goes_on() -> Choices<Vec<Value>> {
    Choices::of(
        "after",
        [
            ("nothing", Vec::new()),
            ("a cast to text", vec![call("Expr.cast", json!({ "dtype": { "dtype": "String" } }))]),
            ("is_null", vec![call("Expr.is_null", json!({}))]),
            ("first", vec![call("Expr.first", json!({}))]),
            ("reverse", vec![call("Expr.reverse", json!({}))]),
        ],
    )
}

fn chain_verdicts() -> Verdicts<Outcome> {
    let calls = namings(&[Text::StartOfName, Text::NotInName], false);
    Grid::<Point>::new("output-names-chains")
        .axis(
            World::get()
                .columns("column")
                .keep_unless(|label, _| (label != "Int64" && label != "Struct").then(|| {
                    "the chain reads the name and the dtype of a column of whole numbers, and the fields of a struct".to_owned()
                })),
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
    chain_verdicts().assert_agree(&known(), 400);
}

// ---------------------------------------------------------------------------
// where an expression stands

fn place_verdicts() -> Verdicts<Outcome> {
    let calls = namings(&[Text::StartOfName], false);
    Grid::<Point>::new("output-names-places")
        .axis(
            World::get()
                .columns("column")
                .keep_unless(|label, _| (label != "Int64" && label != "Struct").then(|| {
                    "where an expression stands is decided by its dtype and the calls, and a column of whole numbers and a struct hold both".to_owned()
                })),
            set_column,
        )
        .axis(calls_axis("call", calls), |point, naming| {
            point.calls = vec![naming.clone()];
        })
        .axis(places::places("place"), |point, place| point.place = Some(*place))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn a_name_method_in_every_place_an_expression_stands_is_what_polars_says() {
    place_verdicts().assert_agree(&known(), 400);
}

// ---------------------------------------------------------------------------
// the fields of a struct

/// What a struct column is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// One field of the class of the cell.
    OneField,
    /// The field of the class of the cell and a text.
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
        None => World::get()
            .frame()
            .column(&held.name)
            .ok()
            .map(|series| series.as_materialized_series().clone().with_name("x".into())),
    }
    .ok_or_else(|| format!("no struct of a field of {} can be made", held.label))?;
    let one = StructChunked::from_series("s".into(), 3, [field.clone()].iter())
        .map_err(|error| error.to_string())?
        .into_series();
    let built = match shape {
        Shape::OneField => one,
        Shape::TwoFields => {
            let text = Series::new("y".into(), [Some("a"), None, Some("c")]);
            StructChunked::from_series("s".into(), 3, [field, text].iter())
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
    frame.with_column(built.into()).map_err(|error| error.to_string())?;
    Ok(frame)
}

fn field_followers() -> Choices<Vec<Value>> {
    Choices::of(
        "after",
        [
            ("nothing", Vec::new()),
            (
                "the field x read",
                vec![call("Expr.struct.field", json!({ "name": { "field": "x" } }))],
            ),
            (
                "the field p_x read",
                vec![call("Expr.struct.field", json!({ "name": { "field": "p_x" } }))],
            ),
            (
                "the fields unnested",
                vec![call("Expr.struct.unnest", json!({}))],
            ),
            (
                "the fields renamed",
                vec![call(
                    "Expr.struct.rename_fields",
                    json!({ "names": { "many": [string("a")] } }),
                )],
            ),
        ],
    )
}

fn field_verdicts() -> Verdicts<Outcome> {
    let calls: Vec<Naming> = namings(&[Text::StartOfName, Text::NotInName, Text::Empty], false)
        .into_iter()
        .filter(Naming::of_fields)
        .map(|naming| match naming {
            Naming::PrefixFields(Text::StartOfName) => Naming::PrefixFields(Text::NonAscii),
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
            point.start = Some(Start::UnnestOfAStruct);
        })
        .axis(calls_axis("call", calls), |point, naming| {
            point.calls = vec![naming.clone()];
        })
        .axis(field_followers(), |point, after| point.after = after.clone())
        .axis(tables(), |point, table| point.table = Some(*table))
        .judge(judged_struct)
}

/// Judges a cell whose chain starts at the struct column `s`: the unnest the start stands for is
/// left out, and a name method follows the column.
fn judged_struct(point: &Point) -> Judged<Outcome> {
    let mut point = point.clone();
    point.start = None;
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

fn duplicate_verdicts() -> Verdicts<Outcome> {
    let calls = [
        Naming::Alias(Text::NotInName),
        Naming::Prefix(Text::Empty),
        Naming::Keep,
        Naming::ToLowercase,
    ];
    Grid::<Point>::new("output-names-duplicates")
        .axis(
            Choices::of("column", [("a column of whole numbers", ())]),
            |point, ()| {
                let held = World::get().column("Int64").clone();
                set_column(point, &held);
            },
        )
        .axis(
            calls_axis("call", calls.to_vec()),
            |point, naming| point.calls = vec![naming.clone()],
        )
        .judge(|point| {
            let held = point.column.clone().expect("a column");
            let item = |name: &str| chain(column_call(name), point.calls.iter().map(|n| n.call(name)).collect());
            let built = Case::of_step(
                "LazyFrame.select",
                json!({ "exprs": many(vec![item(&held.name), item(&held.name)]) }),
                point.base.clone().expect("a table"),
                dageist_polars_fuzz::judge::Connections::new(),
            );
            question().judge(built)
        })
}

#[test]
fn two_items_that_write_one_name_are_what_polars_says() {
    duplicate_verdicts().assert_agree(&known(), 4);
}

// ---------------------------------------------------------------------------
// what the walk and Polars say apart

fn known() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.extend([Known::new(
        Kind::CannotTellPolarsAllows,
        Pattern::new().one_of("column", NO_CLASS),
        "the tables have no class for Binary, Categorical or Enum, so the walk cannot tell what a \
         call on one of them gives, where Polars allows the calls it can make of them (#237)",
    )
    .saying("is not known")
    .shared()]);
    let _ = Representative::Int64;
    known
}
