//! The tables of allowed combinations as text: their lines, and reading them.
//!
//! Each table is a plain text artifact under `api/catalogue/`, one combination
//! to a line, sorted, with `#` lines of header above. A line's fields are
//! separated by ` | `, and the last field is free text, so a reason may hold
//! any character. The catalogue embeds the committed files at build time, so answering
//! reads no data and runs no Polars.
//!
//! A dtype has three spellings. The tables write `Datetime(us, UTC)`, and this module reads and
//! writes that spelling. A display uses `Dtype`, and a document uses `DocumentDtype`.

use std::collections::HashMap;
use std::fmt;
use std::sync::LazyLock;

use dageist_engine_contract::{Dtype, Field, Rule, Stage, TimeUnit};

use crate::{self as catalog, Applies};

use super::context::Context;
use super::dtype::{Inner, Representative, ResultDtype};

/// The committed dtype table.
pub const DTYPES: &str = include_str!("../../../../api/catalogue/dtypes.txt");
/// The committed context table.
pub const CONTEXTS: &str = include_str!("../../../../api/catalogue/contexts.txt");
/// The committed option table.
pub const OPTIONS: &str = include_str!("../../../../api/catalogue/options.txt");
/// The committed table of counts.
pub const COUNTS: &str = include_str!("../../../../api/catalogue/counts.txt");

/// How many values an expression gives for the values of one group, or of the whole
/// table: measured on three rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResultLength {
    /// A scalar: the expression is an aggregation.
    Scalar,
    /// A value for every row: as many values as the table, or the group, has rows.
    FrameLength,
    /// Another number of values, which the data or the arguments decide: the rows that pass a
    /// filter, the first `n` of them, the values of a range. It is neither a scalar nor one
    /// value per row, so a context that takes only those refuses it. [`Count`](super::Count) says
    /// what is known of the number.
    Counted,
}

impl ResultLength {
    /// Every result length.
    pub const ALL: [Self; 3] = [Self::Scalar, Self::FrameLength, Self::Counted];

    /// The word the tables use.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Scalar => "one",
            Self::FrameLength => "many",
            Self::Counted => "counted",
        }
    }

    /// The result length the tables write as `word`.
    #[must_use]
    pub fn from_name(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|result_length| result_length.name() == word)
    }
}

/// What an allowed combination gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Produces {
    /// The dtype of the value.
    pub result: ResultDtype,
    /// How many values it is.
    pub result_length: ResultLength,
}

/// What stands between a rule's name and its clause in the reason of a line of the tables, as in
/// `is-in-takes-a-list: `other` `Int64``: the format of the tables, which the `tables` target of
/// `dageist-polars-fuzz` writes and [`recorded_refusal`](super::recorded_refusal) reads, and not
/// how a reason joins a rule's statement and its clause.
pub const TABLE_NAME_BEFORE_CLAUSE: &str = ": ";

/// Why Polars refused a combination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reason {
    /// Where Polars refused it.
    pub stage: Stage,
    /// Polars' message, with its context removed and the whitespace of its
    /// lines made single spaces.
    pub text: String,
}

/// What Polars did with a combination, built on a few rows including a null
/// and on an empty table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Schema resolution and execution succeeded. A step gives no single
    /// value, so it produces nothing.
    Allowed(Option<Produces>),
    /// Polars refused it.
    Refused(Reason),
}

impl fmt::Display for Outcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Allowed(None) => formatter.write_str("allowed -"),
            Self::Allowed(Some(produces)) => write!(
                formatter,
                "allowed {} {}",
                produces.result,
                produces.result_length.name()
            ),
            Self::Refused(reason) => {
                write!(
                    formatter,
                    "refused {}: {}",
                    reason.stage.name(),
                    reason.text
                )
            }
        }
    }
}

impl Outcome {
    fn parse(text: &str) -> Result<Self, String> {
        if let Some(rest) = text.strip_prefix("allowed ") {
            if rest == "-" {
                return Ok(Self::Allowed(None));
            }
            let (result, result_length) = rest
                .rsplit_once(' ')
                .ok_or_else(|| format!("{text:?} gives no result length"))?;
            let result_length = ResultLength::from_name(result_length)
                .ok_or_else(|| format!("{result_length:?} is not a result length"))?;
            let result = if result == STRUCT_OF_UNKNOWN_FIELDS {
                Some(ResultDtype::struct_of_unknown_fields())
            } else {
                read_dtype(result).map(ResultDtype::of_dtype)
            }
            .ok_or_else(|| format!("{result:?} is not a dtype the tables write"))?;
            return Ok(Self::Allowed(Some(Produces {
                result,
                result_length,
            })));
        }
        let rest = text
            .strip_prefix("refused ")
            .ok_or_else(|| format!("{text:?} is neither allowed nor refused"))?;
        let (stage, reason) = rest
            .split_once(": ")
            .ok_or_else(|| format!("{text:?} gives no reason"))?;
        let stage = match stage {
            "schema" => Stage::SchemaResolution,
            "rows" => Stage::Execution,
            "empty" => Stage::EmptyExecution,
            other => return Err(format!("{other:?} is not a stage")),
        };
        Ok(Self::Refused(Reason {
            stage,
            text: reason.to_owned(),
        }))
    }
}

/// An entry and parameter of the catalogue, as `&'static str`s.
fn entry_named(name: &str) -> Result<&'static catalog::Entry, String> {
    catalog::entry(name).ok_or_else(|| format!("{name:?} is not an entry of the catalogue"))
}

fn parameter_named(entry: &'static catalog::Entry, name: &str) -> Result<&'static str, String> {
    entry
        .parameters()
        .iter()
        .find(|parameter| parameter.name() == name)
        .map(catalog::Parameter::name)
        .ok_or_else(|| format!("{name:?} is not a parameter of {}", entry.id().as_str()))
}

/// What follows an entry on a line of the context table where it was measured in the
/// form that an option gives, such as `[strategy=forward]`.
fn render_form(form: &[OptionValue]) -> String {
    if form.is_empty() {
        return String::new();
    }
    let options: Vec<String> = form
        .iter()
        .map(|(name, word)| format!("{name}={word}"))
        .collect();
    format!("[{}]", options.join(", "))
}

/// An entry and the form it was measured in, as the first field of a line of the context table
/// writes them: `Expr.fill_null`, or `Expr.fill_null[strategy=forward]`.
fn entry_and_form(field: &str) -> Result<(&'static catalog::Entry, Vec<OptionValue>), String> {
    let Some((name, rest)) = field.split_once('[') else {
        return Ok((entry_named(field)?, Vec::new()));
    };
    let entry = entry_named(name)?;
    let options = rest
        .strip_suffix(']')
        .ok_or_else(|| format!("{field:?} does not close its form"))?;
    let form = split_options(options)
        .into_iter()
        .map(|option| {
            let (name, word) = option
                .split_once('=')
                .ok_or_else(|| format!("{option:?} is not name=value"))?;
            Ok((parameter_named(entry, name)?, word.to_owned()))
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok((entry, form))
}

/// The options a field writes, each as `name=word`, apart. A word may hold a comma, as the name
/// of a dtype does (`Datetime(us, UTC)`), so a comma separates two options only where what
/// follows it is the name of one, written `name=`.
fn split_options(field: &str) -> Vec<&str> {
    let mut options = Vec::new();
    let mut start = 0;
    let bytes = field.as_bytes();
    for at in 0..bytes.len() {
        if !field[at..].starts_with(", ") {
            continue;
        }
        let rest = &field[at + 2..];
        let name = rest.find('=').is_some_and(|end| {
            end > 0
                && rest[..end]
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b == b'_')
        });
        if name {
            options.push(&field[start..at]);
            start = at + 2;
        }
    }
    options.push(&field[start..]);
    options
}

fn class_named(name: &str) -> Result<Representative, String> {
    Representative::from_name(name).ok_or_else(|| format!("{name:?} is not a representative dtype"))
}

fn optional<T>(
    field: &str,
    read: impl FnOnce(&str) -> Result<T, String>,
) -> Result<Option<T>, String> {
    if field == "-" {
        Ok(None)
    } else {
        read(field).map(Some)
    }
}

/// The fields of a line of `count` fields, the last of them free text.
fn fields(line: &str, count: usize) -> Result<Vec<&str>, String> {
    let fields: Vec<&str> = line.splitn(count, " | ").collect();
    if fields.len() == count {
        Ok(fields)
    } else {
        Err(format!("expected {count} fields separated by \" | \""))
    }
}

/// One line of the dtype table: an expression entry with an expression
/// parameter given an argument of one dtype (or none), on a receiver of one
/// dtype. A root function has no receiver, and the line
/// writes none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DtypeLine {
    pub entry: &'static str,
    pub parameter: Option<&'static str>,
    pub receiver: Option<Representative>,
    pub argument: Option<Representative>,
    pub outcome: Outcome,
}

impl DtypeLine {
    pub fn render(&self) -> String {
        format!(
            "{} | {} | {} | {} | {}",
            self.entry,
            self.parameter.unwrap_or("-"),
            self.receiver
                .map_or_else(|| "-".to_owned(), |dtype| dtype.to_string()),
            self.argument
                .map_or_else(|| "-".to_owned(), |dtype| dtype.to_string()),
            self.outcome
        )
    }

    pub fn parse(line: &str) -> Result<Self, String> {
        let fields = fields(line, 5)?;
        let entry = entry_named(fields[0])?;
        Ok(Self {
            entry: entry.id().as_str(),
            parameter: optional(fields[1], |name| parameter_named(entry, name))?,
            receiver: optional(fields[2], class_named)?,
            argument: optional(fields[3], class_named)?,
            outcome: Outcome::parse(fields[4])?,
        })
    }
}

/// What a line of the context table measured of an entry in a context.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ExpressionEnd {
    /// The expression goes on from the entry, with the neutral continuation the
    /// context needs: a test for a value where a `Boolean` is required, a
    /// cast to the key's dtype in a join key, the first value of a group in a
    /// pivot's aggregate. Whether the entry may stand there at all.
    Continues,
    /// The expression ends at the entry, as it is. Whether the entry may end an
    /// expression there.
    Ends,
}

impl ExpressionEnd {
    /// Both measurements, in the order the tables list them.
    pub const ALL: [Self; 2] = [Self::Continues, Self::Ends];

    /// The word the tables use.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Continues => "continues",
            Self::Ends => "ends",
        }
    }

    fn from_name(name: &str) -> Result<Self, String> {
        Self::ALL
            .into_iter()
            .find(|expression_end| expression_end.name() == name)
            .ok_or_else(|| format!("{name:?} is neither continues nor ends"))
    }
}

/// One line of the context table: an entry standing in a context, with the
/// expression continued or ended there, on the receiver and with the arguments it
/// was measured with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextLine {
    pub entry: &'static str,
    /// The option given in place of another parameter that the line was measured with, such as
    /// the strategy a fill takes instead of a value: empty for an entry measured as it is.
    pub form: Vec<OptionValue>,
    pub context: Context,
    pub expression_end: ExpressionEnd,
    pub receiver: Option<Representative>,
    pub argument: Option<Representative>,
    pub rules: Vec<Rule>,
    pub outcome: Outcome,
}

impl ContextLine {
    pub fn render(&self) -> String {
        let rules = if self.rules.is_empty() {
            "-".to_owned()
        } else {
            self.rules
                .iter()
                .map(|rule| rule.name())
                .collect::<Vec<_>>()
                .join(",")
        };
        format!(
            "{}{} | {} | {} | {} | {} | {} | {}",
            self.entry,
            render_form(&self.form),
            self.context,
            self.expression_end.name(),
            self.receiver
                .map_or_else(|| "-".to_owned(), |dtype| dtype.to_string()),
            self.argument
                .map_or_else(|| "-".to_owned(), |dtype| dtype.to_string()),
            rules,
            self.outcome
        )
    }

    pub fn parse(line: &str) -> Result<Self, String> {
        let fields = fields(line, 7)?;
        let (entry, form) = entry_and_form(fields[0])?;
        let rules = if fields[5] == "-" {
            Vec::new()
        } else {
            fields[5]
                .split(',')
                .map(|name| Rule::from_name(name).ok_or_else(|| format!("{name:?} is not a rule")))
                .collect::<Result<_, _>>()?
        };
        Ok(Self {
            entry: entry.id().as_str(),
            form,
            context: Context::from_name(fields[1])
                .ok_or_else(|| format!("{:?} is not a context", fields[1]))?,
            expression_end: ExpressionEnd::from_name(fields[2])?,
            receiver: optional(fields[3], class_named)?,
            argument: optional(fields[4], class_named)?,
            rules,
            outcome: Outcome::parse(fields[6])?,
        })
    }
}

/// One option of an entry set to one of its values.
pub type OptionValue = (&'static str, String);

/// One line of the option table: an entry with one option, or two, set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionLine {
    pub entry: &'static str,
    pub receiver: Option<Representative>,
    pub options: Vec<OptionValue>,
    pub outcome: Outcome,
}

impl OptionLine {
    pub fn render(&self) -> String {
        let options: Vec<String> = self
            .options
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        format!(
            "{} | {} | {} | {}",
            self.entry,
            self.receiver
                .map_or_else(|| "-".to_owned(), |dtype| dtype.to_string()),
            options.join(", "),
            self.outcome
        )
    }

    pub fn parse(line: &str) -> Result<Self, String> {
        let fields = fields(line, 4)?;
        let entry = entry_named(fields[0])?;
        let options = split_options(fields[2])
            .into_iter()
            .map(|option| {
                let (name, value) = option
                    .split_once('=')
                    .ok_or_else(|| format!("{option:?} is not name=value"))?;
                Ok((parameter_named(entry, name)?, value.to_owned()))
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(Self {
            entry: entry.id().as_str(),
            receiver: optional(fields[1], class_named)?,
            options,
            outcome: Outcome::parse(fields[3])?,
        })
    }
}

/// One line of the table of counts: an expression of a [`ResultLength`] standing in a context, with
/// the expression ending there.
///
/// The context table measures each entry as the entry gives it. How many values an expression
/// gives is not the entry's alone, since a method that follows a count keeps it, so this table
/// measures the counts themselves: a scalar expression, one of one value per row and one of
/// another number of values, in each context, where Polars takes a scalar or one value per row and
/// refuses the rest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CountLine {
    pub context: Context,
    pub result_length: ResultLength,
    pub outcome: Outcome,
}

impl CountLine {
    pub fn render(&self) -> String {
        format!(
            "{} | {} | {}",
            self.context,
            self.result_length.name(),
            self.outcome
        )
    }

    pub fn parse(line: &str) -> Result<Self, String> {
        let fields = fields(line, 3)?;
        Ok(Self {
            context: Context::from_name(fields[0])
                .ok_or_else(|| format!("{:?} is not a context", fields[0]))?,
            result_length: ResultLength::from_name(fields[1])
                .ok_or_else(|| format!("{:?} is not a result length", fields[1]))?,
            outcome: Outcome::parse(fields[2])?,
        })
    }
}

/// The lines of a committed table, header and blank lines left out, each with
/// its number in the file.
fn numbered<T>(
    text: &'static str,
    parse: impl Fn(&str) -> Result<T, String>,
) -> Result<Vec<(usize, T)>, TableError> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.is_empty() && !line.starts_with('#'))
        .map(|(at, line)| {
            parse(line)
                .map(|parsed| (at + 1, parsed))
                .map_err(|problem| TableError {
                    line: at + 1,
                    problem,
                })
        })
        .collect()
}

/// The lines of a committed table, header and blank lines left out.
pub fn lines<T>(
    text: &'static str,
    parse: impl Fn(&str) -> Result<T, String>,
) -> Result<Vec<T>, TableError> {
    numbered(text, parse).map(|numbered| numbered.into_iter().map(|(_, line)| line).collect())
}

/// A committed table that does not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableError {
    line: usize,
    problem: String,
}

impl fmt::Display for TableError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "line {}: {}", self.line, self.problem)
    }
}

impl std::error::Error for TableError {}

/// The key of a line of the dtype table.
pub type DtypeKey = (
    &'static str,
    Option<&'static str>,
    Option<Representative>,
    Option<Representative>,
);

/// What the context table says of an entry in a context: whether the expression
/// may go on from it, and whether it may end there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextCell {
    pub continues: Outcome,
    pub ends: Outcome,
    pub rules: Vec<Rule>,
}

/// The key of the cell of the context table for an entry in a form, in a context.
pub type ContextKey = (&'static str, Vec<OptionValue>, Context);

/// The two lines of the context table for an entry in a context, as far as
/// they have been read.
#[derive(Default)]
struct HalfCell {
    continues: Option<Outcome>,
    ends: Option<Outcome>,
    rules: Vec<Rule>,
}

/// The cells of the lines of the context table: each entry in each context
/// has a line for each [`ExpressionEnd`], and the rules that govern the two agree.
fn cells(lines: Vec<(usize, ContextLine)>) -> Result<HashMap<ContextKey, ContextCell>, TableError> {
    let mut halves: HashMap<ContextKey, (usize, HalfCell)> = HashMap::new();
    for (at, line) in lines {
        let key = (line.entry, line.form.clone(), line.context);
        let (first, half) = halves.entry(key).or_insert_with(|| {
            (
                at,
                HalfCell {
                    rules: line.rules.clone(),
                    ..HalfCell::default()
                },
            )
        });
        let slot = match line.expression_end {
            ExpressionEnd::Continues => &mut half.continues,
            ExpressionEnd::Ends => &mut half.ends,
        };
        let problem = |problem: String| TableError { line: at, problem };
        if slot.replace(line.outcome).is_some() {
            return Err(problem(format!(
                "{} in {} has two lines that {}",
                line.entry,
                line.context,
                line.expression_end.name()
            )));
        }
        if half.rules != line.rules {
            return Err(problem(format!(
                "{} in {} names other rules than its line at {first}",
                line.entry, line.context
            )));
        }
    }
    halves
        .into_iter()
        .map(
            |((entry, form, context), (at, half))| match (half.continues, half.ends) {
                (Some(continues), Some(ends)) => Ok((
                    (entry, form, context),
                    ContextCell {
                        continues,
                        ends,
                        rules: half.rules,
                    },
                )),
                _ => Err(TableError {
                    line: at,
                    problem: format!("{entry} in {context} lacks a line that continues or ends"),
                }),
            },
        )
        .collect()
}

/// The key of a line of the option table: the entry, the dtype of the value a method
/// follows (`None` for a step), and the options set.
pub type OptionKey = (&'static str, Option<Representative>, Vec<OptionValue>);

/// The lines of the option table for one entry on one receiver: what each setting of its options
/// says.
type OptionGroup = HashMap<Vec<OptionValue>, Outcome>;

/// The lines of the option table, grouped by the entry and the receiver they were measured on.
///
/// A lookup of the options of one entry on one receiver, which is what every reader asks, reads
/// only the lines of that group and not every line of the table. The lines of a group have no
/// order: no reader depends on one.
#[derive(Debug, Default)]
pub struct OptionTable {
    groups: HashMap<(&'static str, Option<Representative>), OptionGroup>,
}

impl OptionTable {
    /// How many lines the table holds.
    pub fn len(&self) -> usize {
        self.groups.values().map(HashMap::len).sum()
    }

    /// Whether the table has no lines.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    /// The line for the options `key.2` of the entry `key.0` on the receiver `key.1`.
    pub fn get(&self, key: &OptionKey) -> Option<&Outcome> {
        self.groups.get(&(key.0, key.1))?.get(key.2.as_slice())
    }

    /// What every line of the table says, in no order.
    #[cfg(test)]
    pub(crate) fn outcomes(&self) -> impl Iterator<Item = &Outcome> {
        self.groups.values().flat_map(HashMap::values)
    }

    /// The lines for `entry` on `receiver`, each as the options it sets and what it says.
    pub fn of(
        &self,
        entry: &'static str,
        receiver: Option<Representative>,
    ) -> impl Iterator<Item = (&Vec<OptionValue>, &Outcome)> {
        self.groups
            .get(&(entry, receiver))
            .into_iter()
            .flat_map(HashMap::iter)
    }
}

impl FromIterator<(OptionKey, Outcome)> for OptionTable {
    fn from_iter<I: IntoIterator<Item = (OptionKey, Outcome)>>(lines: I) -> Self {
        let mut table = Self::default();
        for ((entry, receiver, options), outcome) in lines {
            table
                .groups
                .entry((entry, receiver))
                .or_default()
                .insert(options, outcome);
        }
        table
    }
}

/// The committed tables, read.
#[derive(Debug)]
pub struct Tables {
    pub dtypes: HashMap<DtypeKey, Outcome>,
    pub contexts: HashMap<ContextKey, ContextCell>,
    pub options: OptionTable,
    pub counts: HashMap<(Context, ResultLength), Outcome>,
}

impl Tables {
    pub fn read(
        dtypes: &'static str,
        contexts: &'static str,
        options: &'static str,
        counts: &'static str,
    ) -> Result<Self, (&'static str, TableError)> {
        let named = |table: &'static str| move |error| (table, error);
        let dtypes = lines(dtypes, DtypeLine::parse)
            .map_err(named("dtypes.txt"))?
            .into_iter()
            .map(|line| {
                (
                    (line.entry, line.parameter, line.receiver, line.argument),
                    line.outcome,
                )
            })
            .collect();
        let contexts = numbered(contexts, ContextLine::parse)
            .and_then(cells)
            .map_err(named("contexts.txt"))?;
        let options = lines(options, OptionLine::parse)
            .map_err(named("options.txt"))?
            .into_iter()
            .map(|line| ((line.entry, line.receiver, line.options), line.outcome))
            .collect();
        let counts = lines(counts, CountLine::parse)
            .map_err(named("counts.txt"))?
            .into_iter()
            .map(|line| ((line.context, line.result_length), line.outcome))
            .collect();
        Ok(Self {
            dtypes,
            contexts,
            options,
            counts,
        })
    }

    /// The committed tables. A committed table that does not read is a defect
    /// of the repository, which a test of every table reports.
    pub fn committed() -> &'static Self {
        static TABLES: LazyLock<Tables> =
            LazyLock::new(|| match Tables::read(DTYPES, CONTEXTS, OPTIONS, COUNTS) {
                Ok(tables) => tables,
                Err((table, error)) => {
                    panic!("api/catalogue/{table} does not read, {error}")
                }
            });
        &TABLES
    }
}

/// Whether the entry takes an expression as the value it follows: a method of
/// an expression.
pub fn is_method(entry: &catalog::Entry) -> bool {
    entry.applies() == Applies::Expression
}

/// The entry whose lines of the context table say where `entry` stands: `polars.all` and
/// `polars.exclude` take columns of the table as `polars.col` does, and the measuring frame cannot
/// make `all()` take one column alone, so they stand where `col` stands.
#[must_use]
pub fn stands_as(entry: &str) -> &str {
    match entry {
        "polars.all" | "polars.exclude" => "polars.col",
        other => other,
    }
}

/// Whether the entry is measured on a dtype that its call is given: a method, on the value it
/// follows, and a root function that takes expressions, on the first of
/// them, which is its subject. The options of such an entry are measured on each dtype.
pub fn has_a_subject(entry: &catalog::Entry) -> bool {
    is_method(entry) || subject_of(entry).is_some()
}

/// The methods whose answer depends on the inner dtype of a list or an array, where Polars coerces
/// it with another operand or fills, orders or compares by it: arithmetic finds the supertype of
/// the inner dtype and the other operand, a comparison of lists compares elements that may have no
/// common supertype, and a fill, a replacement, a search and a shift broadcast the value they are
/// given to the elements. `to_physical` gives the elements of a list or an array the dtype Polars
/// stores them as, which is another for a `Date` or a `Datetime` than for an integer. The
/// business-day calls are here too: their holidays are a list of dates, and Polars refuses a list
/// of any other inner dtype. A test that runs Polars on every class holds this list to the methods
/// that need it: a method that is not here judges a list or an array as the class that stands for
/// it does, and one that is here is measured on [`CORE_NESTED`] as well.
pub const SENSITIVE: [&str; 49] = [
    "Expr.add",
    "Expr.and_",
    "Expr.append",
    "Expr.approx_quantile",
    "Expr.cast",
    "Expr.diff",
    "Expr.dt.add_business_days",
    "Expr.dt.is_business_day",
    "Expr.eq",
    "Expr.eq_missing",
    "Expr.ewm_std",
    "Expr.ewm_var",
    "Expr.extend_constant",
    "Expr.fill_nan",
    "Expr.fill_null",
    "Expr.floordiv",
    "Expr.index_of",
    "Expr.is_close",
    "Expr.mod",
    "Expr.mul",
    "Expr.ne",
    "Expr.ne_missing",
    "Expr.or_",
    "Expr.replace",
    "Expr.replace_strict",
    "Expr.reverse",
    "Expr.rolling_std",
    "Expr.rolling_std_by",
    "Expr.rolling_var",
    "Expr.rolling_var_by",
    "Expr.search_sorted",
    "Expr.sub",
    "Expr.to_physical",
    "Expr.truediv",
    "Expr.truncdiv",
    "Expr.xor",
    "polars.business_day_count",
    "polars.coalesce",
    "polars.concat_arr",
    "polars.concat_list",
    "polars.corr",
    "polars.cov",
    "polars.list",
    "polars.max_horizontal",
    "polars.mean_horizontal",
    "polars.min_horizontal",
    "polars.rolling_corr",
    "polars.rolling_cov",
    "polars.sum_horizontal",
];

/// The root functions from several expressions that Polars coerces in one dtype
/// before it combines them: the values of a row of a table are compared, summed, joined, filled
/// from one another, gathered into a list or an array, or summed up to each, and what comes of a
/// pair of dtypes is not what each gives alone, as an integer beside a float is a float and a
/// string beside an integer is refused by a sum. The tables hold their lines for the first
/// expression alone, with no receiver, and for each pair of dtypes, the dtype of the first as the
/// receiver and that of the second as the argument. A call of more than two is judged only of
/// expressions of one class, as a pair of it: Polars coerces three or more by the supertype of one
/// after another, to which it casts each, which the pairs do not say.
pub const COERCING: [&str; 17] = [
    "polars.all_horizontal",
    "polars.any_horizontal",
    "polars.arctan2",
    "polars.coalesce",
    "polars.concat_arr",
    "polars.concat_list",
    "polars.concat_str",
    "polars.corr",
    "polars.cov",
    "polars.cum_sum_horizontal",
    "polars.list",
    "polars.max_horizontal",
    "polars.mean_horizontal",
    "polars.min_horizontal",
    "polars.rolling_corr",
    "polars.rolling_cov",
    "polars.sum_horizontal",
];

/// Whether the function `entry` coerces the expressions it is given in one dtype, as [`COERCING`]
/// says.
#[must_use]
pub fn coerces(entry: &str) -> bool {
    COERCING.contains(&entry)
}

/// Whether the function `entry` that [coerces](COERCING) its expressions finds no supertype of
/// `Datetime`s in two time zones: `min_horizontal`, `max_horizontal`, `sum_horizontal`,
/// `mean_horizontal`, `coalesce`, `concat_list` and `list`, which Polars casts to the supertype of
/// their dtypes, `rolling_corr` and `rolling_cov`, which it casts to a supertype before it slides
/// the window, and `concat_arr`, which it takes of one dtype alone. `all_horizontal` and
/// `any_horizontal` cast to `Boolean` and `concat_str` to `String`, and `Datetime`s of any time
/// zones are cast to either as they are.
#[must_use]
pub fn coerces_to_supertype(entry: &str) -> bool {
    matches!(
        entry,
        "polars.coalesce"
            | "polars.concat_arr"
            | "polars.concat_list"
            | "polars.list"
            | "polars.max_horizontal"
            | "polars.mean_horizontal"
            | "polars.min_horizontal"
            | "polars.rolling_corr"
            | "polars.rolling_cov"
            | "polars.sum_horizontal"
    )
}

/// The parameter that holds the expressions after the first of a function that [coerces](COERCING)
/// them: the second expression parameter where Python gives the first a parameter of its own, as
/// `coalesce` and `concat_str` do, and the only one where all of them are Python's `*exprs`.
#[must_use]
pub fn later_expressions_of(entry: &catalog::Entry) -> Option<&'static str> {
    if !coerces(entry.id().as_str()) {
        return None;
    }
    let mut expressions = entry
        .parameters()
        .iter()
        .filter(|parameter| matches!(parameter.kind(), catalog::Kind::Expression(_)))
        .map(catalog::Parameter::name);
    let first = expressions.next()?;
    Some(expressions.next().unwrap_or(first))
}

/// The lists and arrays of the core inner dtypes besides those the tables hold lines for: an
/// integer, a float, `String`, `Binary`, `Boolean`, `Date` and `Datetime`. A method that
/// [depends on the inner dtype](SENSITIVE) is measured on them, and a call that follows another
/// list or array is not judged.
pub const CORE_NESTED: [Representative; 11] = [
    Representative::List(Inner::Float64),
    Representative::List(Inner::Binary),
    Representative::List(Inner::Boolean),
    Representative::List(Inner::Date),
    Representative::List(Inner::Datetime),
    Representative::Array(Inner::Float64),
    Representative::Array(Inner::String),
    Representative::Array(Inner::Binary),
    Representative::Array(Inner::Boolean),
    Representative::Array(Inner::Date),
    Representative::Array(Inner::Datetime),
];

/// The classes a method that [depends on the inner dtype](SENSITIVE) is measured on.
const MEASURED_AND_CORE: [Representative; 38] = {
    let mut all = [Representative::Int8; 38];
    let mut at = 0;
    while at < Representative::MEASURED.len() {
        all[at] = Representative::MEASURED[at];
        at += 1;
    }
    let mut core = 0;
    while core < CORE_NESTED.len() {
        all[at] = CORE_NESTED[core];
        at += 1;
        core += 1;
    }
    all
};

/// The classes the tables hold lines for `entry` on, as the receiver and as an argument.
pub fn measured_classes(entry: &str) -> &'static [Representative] {
    // `is_in` looks a value up in a list or an array of an inner dtype that fits it, which each
    // class has its own of, so it is measured on every class beside the methods of lists. So are
    // `struct.json_encode`, which a rule refuses a list or an array of `Binary`, and `from_epoch`,
    // which Polars refuses a list of `Binary` at schema resolution and the list that stands for it
    // at execution.
    if is_of_nested_dtypes(entry)
        || matches!(
            entry,
            "Expr.is_in" | "Expr.struct.json_encode" | "polars.from_epoch"
        )
    {
        &Representative::ALL
    } else if SENSITIVE.contains(&entry) {
        &MEASURED_AND_CORE
    } else {
        &Representative::MEASURED
    }
}

/// How a class is read in the tables for an entry: the class whose lines say what the entry does
/// of it, or `None` where the tables do not judge it.
///
/// An entry has lines for the classes it is measured on. A list or an array of another inner
/// dtype is judged as the class that stands for it, [`Representative::sibling`], where the method
/// does not tell them apart, and is not judged where it does.
pub fn measured_as(entry: &str, class: Representative) -> Option<Representative> {
    if measured_classes(entry).contains(&class) {
        Some(class)
    } else if SENSITIVE.contains(&entry) {
        None
    } else {
        Some(class.sibling())
    }
}

/// Whether the entry is a method of the `list` or the `arr` namespace, `Expr.explode` or
/// `Expr.reshape`, which the tables measure on every class: what each does depends on the inner
/// dtype. `Expr.explode` is the native call that `Expr.list.explode` is, which gives the elements
/// of a list or an array and a column that is neither as it is, and `Expr.reshape` gives the values
/// inside every list and array, so a class that stands for another inner dtype would give the
/// wrong one.
pub fn is_of_nested_dtypes(entry: &str) -> bool {
    entry.starts_with("Expr.list.")
        || entry.starts_with("Expr.arr.")
        || matches!(entry, "Expr.explode" | "Expr.reshape")
}

/// What a line of a table says, written for the class that was read in place of the one asked.
///
/// A result that is the class read is the class asked: a list of `Int64` that a method gives back
/// is a list of `Float64` where the list that was asked is one.
pub fn restored(
    outcome: &Outcome,
    asked: &[Option<Representative>],
    read: &[Option<Representative>],
) -> Outcome {
    if let Outcome::Refused(reason) = outcome {
        // Polars' words name the dtype of the class that was read, which is not the one asked.
        let mut text = reason.text.clone();
        for (asked, read) in asked.iter().zip(read) {
            if let (Some(asked), Some(read)) = (asked, read)
                && asked != read
            {
                text = text
                    .replace(
                        &read.example_dtype().to_string(),
                        &asked.example_dtype().to_string(),
                    )
                    .replace(read.name(), asked.name());
            }
        }
        return Outcome::Refused(Reason {
            stage: reason.stage,
            text,
        });
    }
    let Outcome::Allowed(Some(produces)) = outcome else {
        return outcome.clone();
    };
    for (asked, read) in asked.iter().zip(read) {
        let (Some(asked), Some(read)) = (asked, read) else {
            continue;
        };
        let Some(dtype) = produces.result.dtype() else {
            continue;
        };
        let (read_dtype, asked_dtype) = (read.example_dtype(), asked.example_dtype());
        if *dtype == read_dtype {
            return Outcome::Allowed(Some(Produces {
                result: ResultDtype::of_class(*asked),
                result_length: produces.result_length,
            }));
        }
        // A struct that holds the class read, as the counts of values do, holds the one asked.
        if asked != read && produces.result.class() == Some(Representative::Struct) {
            let held = substituted(dtype, &read_dtype, &asked_dtype);
            if held != *dtype {
                return Outcome::Allowed(Some(Produces {
                    result: ResultDtype::of_dtype(held),
                    result_length: produces.result_length,
                }));
            }
        }
    }
    outcome.clone()
}

/// `dtype` with each dtype that is `from`, held in it at any depth, replaced by `to`.
fn substituted(dtype: &Dtype, from: &Dtype, to: &Dtype) -> Dtype {
    if dtype == from {
        return to.clone();
    }
    let within = |inner: &Dtype| Box::new(substituted(inner, from, to));
    match dtype {
        Dtype::List(inner) => Dtype::List(within(inner)),
        Dtype::Array(inner, width) => Dtype::Array(within(inner), *width),
        Dtype::Struct(fields) => Dtype::Struct(
            fields
                .iter()
                .map(|field| Field::new(field.name(), substituted(field.dtype(), from, to)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// What the dtype table says of a call, read for the classes it was asked of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Looked {
    /// The tables do not judge a class of the call: nothing is said of it.
    NotJudged,
    /// The tables hold no line for the call.
    Missing,
    /// The line, written for the classes asked.
    Line(Outcome),
}

impl Tables {
    /// What the dtype table says of `entry` with `parameter` given an argument of the class
    /// `argument`, on a receiver of the class `receiver`: the line of the class that stands for
    /// each where the tables hold none of its own, with a result written for the class asked.
    pub fn dtype(
        &self,
        entry: &'static str,
        parameter: Option<&'static str>,
        receiver: Option<Representative>,
        argument: Option<Representative>,
    ) -> Looked {
        let read = |class: Option<Representative>| match class {
            None => Some(None),
            Some(class) => measured_as(entry, class).map(Some),
        };
        let (Some(read_receiver), Some(read_argument)) = (read(receiver), read(argument)) else {
            return Looked::NotJudged;
        };
        match self
            .dtypes
            .get(&(entry, parameter, read_receiver, read_argument))
        {
            None => Looked::Missing,
            Some(outcome) => Looked::Line(restored(
                outcome,
                &[receiver, argument],
                &[read_receiver, read_argument],
            )),
        }
    }
}

/// The first expression parameter of a root function, which what the
/// options of the function are measured on, if it has one.
pub fn subject_of(entry: &catalog::Entry) -> Option<&'static str> {
    (entry.applies() == Applies::Function)
        .then(|| {
            entry
                .parameters()
                .iter()
                .find(|parameter| matches!(parameter.kind(), catalog::Kind::Expression(_)))
                .map(catalog::Parameter::name)
        })
        .flatten()
}

/// The options that no line of the option table is measured for, because what Polars does with
/// them is for the data to say, or for the walk to refuse: `gather` and `get` refuse an index out
/// of bounds of what they follow, which a table of no rows has for every index, unless
/// `null_on_oob` is set, and so do `list.gather`, `list.get` and `arr.get`, for the lists of the
/// sample are shorter than some indices. `as_array` of `arr.head`, `arr.tail` and `arr.slice`
/// makes an array of a width that the integer literals and the width of the array decide, which
/// Polars takes from the expressions as written, refuses a column for and panics on where one is a
/// calculation, so the rule `array-cut-is-of-a-constant` refuses those. `strict` of the methods
/// that parse a string as a temporal value or an integer is whether a string that does not parse
/// is refused or is a null, which the strings of the rows decide: the tables measure those methods
/// with it unset, as they measure the strings of the sample, which parse as none of them. `method`
/// and `propagate_nans` of `corr` are read with the pair it is given: the tables measure an option
/// of a function that coerces its expressions beside the first's own dtype, which says nothing of a
/// first beside another, so the walk reads the pairs, and for `spearman`, which ranks each
/// expression, lifts what only a pair of `pearson` refuses. `week_mask` of the business-day calls
/// is a list of seven Booleans, not one Boolean: it is no option of the table, and the walk reads
/// it. `roll` of `add_business_days` is what a `Date` that is no business day gives, and `raise`
/// refuses it at execution: a date of the sample is a Sunday, so the tables measure the call with
/// `forward`, which the dates do not decide. `with_replacement` of `sample` and of `list.sample`
/// is set where the tables measure the call, as a table of no rows has no value for a sample
/// without replacement to take, which Polars refuses; the walk allows the call either way, and the
/// rows decide which a count is.
pub const NOT_MEASURED: [(&str, &str); 21] = [
    ("Expr.sample", "with_replacement"),
    ("Expr.list.sample", "with_replacement"),
    ("polars.corr", "method"),
    ("polars.corr", "propagate_nans"),
    ("Expr.str.strptime", "strict"),
    ("Expr.str.to_date", "strict"),
    ("Expr.str.to_datetime", "strict"),
    ("Expr.str.to_integer", "strict"),
    ("Expr.str.to_time", "strict"),
    ("Expr.gather", "null_on_oob"),
    ("Expr.get", "null_on_oob"),
    ("Expr.list.gather", "null_on_oob"),
    ("Expr.list.get", "null_on_oob"),
    ("Expr.arr.get", "null_on_oob"),
    ("Expr.arr.head", "as_array"),
    ("Expr.arr.slice", "as_array"),
    ("Expr.arr.tail", "as_array"),
    ("Expr.dt.add_business_days", "roll"),
    ("Expr.dt.add_business_days", "week_mask"),
    ("Expr.dt.is_business_day", "week_mask"),
    ("polars.business_day_count", "week_mask"),
];

// How the tables write a dtype. This is the one place that writes or reads it: Polars' own name,
// with the parameters spelled out and no symbol outside ASCII, such as `Datetime(us, UTC)`,
// `Duration(ns)`, `List(Int64)`, `Array(Int64, 2)` and `Struct(x: Int64, y: String)`. A dtype the
// walk does not know is written `?`, a struct whose fields it does not know `Struct`, and a dtype
// the backend names and the catalogue has no class for by that name alone, such as `Categorical`.
// A field's name is written as it is, unless it holds the `: ` that ends it, or starts with a
// quotation mark: then it is quoted, and a quotation mark or a backslash in it is escaped with a
// backslash. Execution's diagnostics spell a dtype as `Dtype`'s display does, and a document as
// the contract's document dtype does; neither is read or written here.

impl Inner {
    /// The name of the list of it that the tables write.
    const fn list_name(self) -> &'static str {
        match self {
            Self::Int8 => "List(Int8)",
            Self::Int16 => "List(Int16)",
            Self::Int32 => "List(Int32)",
            Self::Int64 => "List(Int64)",
            Self::Int128 => "List(Int128)",
            Self::UInt8 => "List(UInt8)",
            Self::UInt16 => "List(UInt16)",
            Self::UInt32 => "List(UInt32)",
            Self::UInt64 => "List(UInt64)",
            Self::UInt128 => "List(UInt128)",
            Self::Float16 => "List(Float16)",
            Self::Float32 => "List(Float32)",
            Self::Float64 => "List(Float64)",
            Self::String => "List(String)",
            Self::Binary => "List(Binary)",
            Self::Boolean => "List(Boolean)",
            Self::Date => "List(Date)",
            Self::Time => "List(Time)",
            Self::Datetime => "List(Datetime(us))",
            Self::DatetimeZoned => "List(Datetime(us, UTC))",
            Self::Duration => "List(Duration(us))",
            Self::Null => "List(Null)",
            Self::Decimal => "List(Decimal(10, 2))",
        }
    }

    /// The name of the array of it, of the width the tables measured arrays at, that they write.
    const fn array_name(self) -> &'static str {
        match self {
            Self::Int8 => "Array(Int8, 2)",
            Self::Int16 => "Array(Int16, 2)",
            Self::Int32 => "Array(Int32, 2)",
            Self::Int64 => "Array(Int64, 2)",
            Self::Int128 => "Array(Int128, 2)",
            Self::UInt8 => "Array(UInt8, 2)",
            Self::UInt16 => "Array(UInt16, 2)",
            Self::UInt32 => "Array(UInt32, 2)",
            Self::UInt64 => "Array(UInt64, 2)",
            Self::UInt128 => "Array(UInt128, 2)",
            Self::Float16 => "Array(Float16, 2)",
            Self::Float32 => "Array(Float32, 2)",
            Self::Float64 => "Array(Float64, 2)",
            Self::String => "Array(String, 2)",
            Self::Binary => "Array(Binary, 2)",
            Self::Boolean => "Array(Boolean, 2)",
            Self::Date => "Array(Date, 2)",
            Self::Time => "Array(Time, 2)",
            Self::Datetime => "Array(Datetime(us), 2)",
            Self::DatetimeZoned => "Array(Datetime(us, UTC), 2)",
            Self::Duration => "Array(Duration(us), 2)",
            Self::Null => "Array(Null, 2)",
            Self::Decimal => "Array(Decimal(10, 2), 2)",
        }
    }
}

impl Representative {
    /// The dtype as the tables write it. A parameterised dtype is written as
    /// the one the tables were measured on, an array of the width they measured arrays at.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Int8 => "Int8",
            Self::Int16 => "Int16",
            Self::Int32 => "Int32",
            Self::Int64 => "Int64",
            Self::Int128 => "Int128",
            Self::UInt8 => "UInt8",
            Self::UInt16 => "UInt16",
            Self::UInt32 => "UInt32",
            Self::UInt64 => "UInt64",
            Self::UInt128 => "UInt128",
            Self::Float16 => "Float16",
            Self::Float32 => "Float32",
            Self::Float64 => "Float64",
            Self::String => "String",
            Self::Binary => "Binary",
            Self::Boolean => "Boolean",
            Self::Date => "Date",
            Self::Time => "Time",
            Self::Datetime => "Datetime(us)",
            Self::DatetimeZoned => "Datetime(us, UTC)",
            Self::Duration => "Duration(us)",
            Self::Null => "Null",
            Self::Struct => "Struct(x: Int64, y: String)",
            Self::Decimal => "Decimal(10, 2)",
            Self::List(inner) => inner.list_name(),
            Self::Array(inner) => inner.array_name(),
        }
    }

    /// The representative dtype whose name is `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|dtype| dtype.name() == name)
    }

    /// The class of the dtype written `name` the way [`dtype_name`] writes it,
    /// such as `Datetime(ns)`, if it is one of the representative classes. A struct whose fields
    /// are not known is written `Struct`, and is of its class however the fields are written,
    /// even by the name of a dtype no class has. That dtype has no class of its own, and nor has
    /// a list or an array of it.
    #[must_use]
    pub fn of_name(name: &str) -> Option<Self> {
        if name == STRUCT_OF_UNKNOWN_FIELDS {
            return Some(Self::Struct);
        }
        Self::of(&read_named_dtype(name)?)
    }
}

impl fmt::Display for Representative {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

impl fmt::Display for ResultDtype {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.dtype() {
            Some(dtype) => formatter.write_str(&dtype_name(dtype)),
            None => match self.class() {
                Some(class) if class != Representative::Struct => formatter.write_str(class.name()),
                _ => formatter.write_str(STRUCT_OF_UNKNOWN_FIELDS),
            },
        }
    }
}

// How a refusal writes a class of dtypes where it holds no dtype of the class in full. This is not
// how the tables write a dtype, which is above: a class stands for every dtype it holds, so it is
// written with no parameter that a dtype of it has.

impl Inner {
    /// The name of the class of it that a refusal writes: Polars' name for the dtype, with no
    /// time unit, time zone, precision or scale that the class does not say.
    const fn class_name(self) -> &'static str {
        match self {
            Self::Datetime | Self::DatetimeZoned => "Datetime",
            Self::Duration => "Duration",
            Self::Decimal => "Decimal",
            scalar => scalar.class().name(),
        }
    }
}

impl Representative {
    /// The class as a refusal writes it where it holds no dtype of the class in full: Polars' name
    /// for the dtype with no time unit, time zone, precision, scale, field or width that the class
    /// does not say, such as `Datetime`, `Duration`, `Decimal`, `Struct`, `List(Datetime)` and
    /// `Array(Int64)`; the caller sets it in code font. A class that is one dtype is written as
    /// that dtype, such as `Int64`, `String` and `Date`. [`name`](Self::name) writes the one
    /// example of the class that the tables were measured on, which is the key of a line of the
    /// tables and no dtype that a case was given.
    #[must_use]
    pub fn class_name(self) -> String {
        match self {
            Self::Datetime | Self::DatetimeZoned => "Datetime".to_owned(),
            Self::Duration => "Duration".to_owned(),
            Self::Decimal => "Decimal".to_owned(),
            Self::Struct => "Struct".to_owned(),
            Self::List(inner) => format!("List({})", inner.class_name()),
            Self::Array(inner) => format!("Array({})", inner.class_name()),
            scalar => scalar.name().to_owned(),
        }
    }
}

/// How the tables write a struct whose fields are not known.
const STRUCT_OF_UNKNOWN_FIELDS: &str = "Struct";

/// How the tables write a dtype the walk does not know.
const UNKNOWN_DTYPE: &str = "?";

/// The dtype a field of a struct is when the walk does not know it, which the tables write `?`.
#[must_use]
pub fn unknown_dtype() -> Dtype {
    Dtype::Unclassified {
        name: UNKNOWN_DTYPE.to_owned(),
        display: UNKNOWN_DTYPE.to_owned(),
    }
}

/// How the tables write `dtype`: Polars' own name, with the parameters
/// spelled out and no symbol outside ASCII, such as `Datetime(us, UTC)`,
/// `Duration(ns)`, `List(Int64)` and `Array(Int64, 2)`.
#[must_use]
pub fn dtype_name(dtype: &Dtype) -> String {
    match dtype {
        Dtype::Datetime(unit, None) => format!("Datetime({})", unit.to_ascii()),
        Dtype::Datetime(unit, Some(zone)) => {
            format!("Datetime({}, {zone})", unit.to_ascii())
        }
        Dtype::Duration(unit) => format!("Duration({})", unit.to_ascii()),
        Dtype::List(inner) => format!("List({})", dtype_name(inner)),
        Dtype::Array(inner, width) => format!("Array({}, {width})", dtype_name(inner)),
        Dtype::Decimal(precision, scale) => format!("Decimal({precision}, {scale})"),
        Dtype::Struct(fields) => {
            let fields: Vec<String> = fields
                .iter()
                .map(|field| {
                    format!(
                        "{}: {}",
                        field_name(field.name()),
                        dtype_name(field.dtype())
                    )
                })
                .collect();
            format!("Struct({})", fields.join(", "))
        }
        Dtype::Unclassified { name, .. } => name.clone(),
        scalar => Representative::of(scalar)
            .expect("an unparameterized runtime dtype has a representative class")
            .name()
            .to_owned(),
    }
}

/// How a struct's field name is written: as it is, unless reading it back would end it too soon
/// or take it for quoted.
fn field_name(name: &str) -> String {
    if !name.contains(FIELD_END) && !name.starts_with('"') {
        return name.to_owned();
    }
    let mut quoted = String::with_capacity(name.len() + 2);
    quoted.push('"');
    for letter in name.chars() {
        if matches!(letter, '"' | '\\') {
            quoted.push('\\');
        }
        quoted.push(letter);
    }
    quoted.push('"');
    quoted
}

/// What ends a field's name in a struct's dtype.
const FIELD_END: &str = ": ";

/// Which words a dtype's name may be made of.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Words {
    /// Those the catalogue knows: the classes' own.
    Measured,
    /// Any, where the backend names a dtype the catalogue has no class for: it is
    /// [`Dtype::Unclassified`], for the walk, and for the display, by that name.
    Named,
}

/// The name of Polars' `Categorical`, which no class stands for.
const CATEGORICAL: &str = "Categorical";

/// The dtype the tables write as `text`, as [`dtype_name`] writes it, if there is one, and the
/// walk's words are the catalogue's.
///
/// What is read is what [`dtype_name`] writes of the dtype read: a name that no such dtype is
/// written as is `None`.
fn read_dtype(text: &str) -> Option<Dtype> {
    read_dtype_of(text, Words::Measured)
}

/// The dtype that `text` is the name of, as [`dtype_name`] writes it, if there is one: any word is
/// the name of a dtype, which is [`Dtype::Unclassified`] where no class has it.
fn read_named_dtype(text: &str) -> Option<Dtype> {
    read_dtype_of(text, Words::Named)
}

fn read_dtype_of(text: &str, words: Words) -> Option<Dtype> {
    let mut reader = Reader { rest: text, words };
    let dtype = reader.dtype()?;
    (reader.rest.is_empty() && dtype_name(&dtype) == text).then_some(dtype)
}

/// What is left to read of a dtype's name.
struct Reader<'a> {
    rest: &'a str,
    words: Words,
}

impl<'a> Reader<'a> {
    /// Takes `prefix` off what is left, where what is left begins with it.
    fn eat(&mut self, prefix: &str) -> Option<()> {
        self.rest = self.rest.strip_prefix(prefix)?;
        Some(())
    }

    /// Takes the string up to, and not including, the first `end`, which must be there.
    fn up_to(&mut self, end: &str) -> Option<&'a str> {
        let at = self.rest.find(end)?;
        let (text, rest) = self.rest.split_at(at);
        self.rest = rest;
        Some(text)
    }

    /// Takes the letters and digits that begin what is left.
    fn word(&mut self) -> &'a str {
        let end = self
            .rest
            .find(|letter: char| !letter.is_ascii_alphanumeric())
            .unwrap_or(self.rest.len());
        let (word, rest) = self.rest.split_at(end);
        self.rest = rest;
        word
    }

    fn integer(&mut self) -> Option<usize> {
        let digits = self.word();
        // An integer is written as it is counted, with no sign and no leading zero.
        digits
            .bytes()
            .all(|digit| digit.is_ascii_digit())
            .then(|| digits.parse().ok())
            .flatten()
    }

    fn unit(&mut self) -> Option<TimeUnit> {
        TimeUnit::from_ascii(self.word())
    }

    /// Takes a field's name, as [`field_name`] writes it.
    fn field_name(&mut self) -> Option<String> {
        if self.eat("\"").is_none() {
            return self.up_to(FIELD_END).map(str::to_owned);
        }
        let mut name = String::new();
        let mut letters = self.rest.char_indices();
        while let Some((at, letter)) = letters.next() {
            match letter {
                '"' => {
                    self.rest = &self.rest[at + 1..];
                    return Some(name);
                }
                '\\' => name.push(letters.next().map(|(_, escaped)| escaped)?),
                letter => name.push(letter),
            }
        }
        None
    }

    /// Takes the dtype of a field of a struct, which may be the one dtype without a class that
    /// Polars' results hold as a field, the `Categorical` of the bins of `hist`.
    fn field_dtype(&mut self) -> Option<Dtype> {
        if self.words == Words::Measured
            && let Some(rest) = self.rest.strip_prefix(CATEGORICAL)
            && rest.starts_with([',', ')'])
        {
            self.rest = rest;
            return Some(Dtype::Unclassified {
                name: CATEGORICAL.to_owned(),
                display: "cat".to_owned(),
            });
        }
        self.dtype()
    }

    fn dtype(&mut self) -> Option<Dtype> {
        if self.eat(UNKNOWN_DTYPE).is_some() {
            return Some(unknown_dtype());
        }
        let word = self.word();
        if self.eat("(").is_none() {
            // The classes written with no parameter are the scalar ones, and a word is one of
            // them, or the name of a dtype no class has.
            return Representative::ALL
                .into_iter()
                .find(|class| class.name() == word)
                .map(Representative::example_dtype)
                .or_else(|| {
                    (self.words == Words::Named && !word.is_empty()).then(|| Dtype::Unclassified {
                        name: word.to_owned(),
                        display: word.to_owned(),
                    })
                });
        }
        let dtype = match word {
            "Datetime" => {
                let unit = self.unit()?;
                let zone = self
                    .eat(", ")
                    .and_then(|()| self.up_to(")"))
                    .map(str::to_owned);
                Dtype::Datetime(unit, zone)
            }
            "Duration" => Dtype::Duration(self.unit()?),
            "Decimal" => {
                let precision = self.integer()?;
                self.eat(", ")?;
                Dtype::Decimal(precision, self.integer()?)
            }
            "List" => Dtype::List(Box::new(self.dtype()?)),
            "Array" => {
                let inner = self.dtype()?;
                self.eat(", ")?;
                Dtype::Array(Box::new(inner), self.integer()?)
            }
            "Struct" => {
                let mut fields = Vec::new();
                while self.eat(")").is_none() {
                    if !fields.is_empty() {
                        self.eat(", ")?;
                    }
                    let name = self.field_name()?;
                    self.eat(FIELD_END)?;
                    fields.push(Field::new(name, self.field_dtype()?));
                }
                return Some(Dtype::Struct(fields));
            }
            _ => return None,
        };
        self.eat(")")?;
        Some(dtype)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Dtype {
        read_dtype(text).unwrap_or_else(|| panic!("{text} is a dtype the tables write"))
    }

    #[test]
    fn a_dtype_the_tables_write_is_parsed_into_its_parts() {
        assert_eq!(
            read("Datetime(ns, Europe/Berlin)"),
            Dtype::Datetime(TimeUnit::Nanoseconds, Some("Europe/Berlin".to_owned()))
        );
        assert_eq!(
            read("Datetime(ms)"),
            Dtype::Datetime(TimeUnit::Milliseconds, None)
        );
        assert_eq!(
            read("Duration(us)"),
            Dtype::Duration(TimeUnit::Microseconds)
        );
        assert_eq!(read("Decimal(38, 2)"), Dtype::Decimal(38, 2));
        assert_eq!(
            read("List(Array(Decimal(10, 2), 3))"),
            Dtype::List(Box::new(Dtype::Array(Box::new(Dtype::Decimal(10, 2)), 3)))
        );
        assert_eq!(
            read("Struct(a: Int64, b: List(String), c: ?)"),
            Dtype::Struct(vec![
                Field::new("a", Dtype::Int64),
                Field::new("b", Dtype::List(Box::new(Dtype::String))),
                Field::new("c", unknown_dtype()),
            ])
        );
        assert_eq!(read("Struct()"), Dtype::Struct(Vec::new()));
        assert_eq!(read("UInt128"), Dtype::UInt128);
    }

    #[test]
    fn a_dtype_is_read_only_as_it_is_written() {
        for text in [
            "",
            "Struct",
            "int64",
            "Categorical",
            "Datetime(foo)",
            "Datetime(us",
            "Datetime(us) ",
            "Decimal(010, 2)",
            "Decimal(10)",
            "Array(Int64)",
            "Array(Int64, -2)",
            "List(Int64",
            "List()",
            "Struct(a Int64)",
            "Struct(a: Int64,b: String)",
        ] {
            assert_eq!(read_dtype(text), None, "{text:?}");
        }
    }

    #[test]
    fn every_dtype_written_is_read_back_as_the_dtype() {
        for class in Representative::ALL {
            let dtype = class.example_dtype();
            assert_eq!(read_dtype(&dtype_name(&dtype)), Some(dtype), "{class:?}");
        }
        let dtype = Dtype::Struct(vec![
            Field::new(
                "zone",
                Dtype::Datetime(TimeUnit::Milliseconds, Some("Etc/GMT+3".to_owned())),
            ),
            Field::new(
                "bins",
                Dtype::Array(Box::new(Dtype::List(Box::new(Dtype::Float16))), 4),
            ),
        ]);
        assert_eq!(read_dtype(&dtype_name(&dtype)), Some(dtype));
    }

    #[test]
    fn the_class_of_a_name_is_that_of_the_dtype_it_writes() {
        assert_eq!(
            Representative::of_name("Datetime(ns)"),
            Some(Representative::Datetime)
        );
        assert_eq!(
            Representative::of_name("Datetime(ms, UTC)"),
            Some(Representative::DatetimeZoned)
        );
        assert_eq!(
            Representative::of_name("Array(Int64, 7)"),
            Some(Representative::Array(Inner::Int64))
        );
        // The view shows a struct whose fields are not all known, or not at all, as the walk
        // writes it.
        assert_eq!(
            Representative::of_name("Struct(a: ?, b: Int64)"),
            Some(Representative::Struct)
        );
        assert_eq!(
            Representative::of_name(&ResultDtype::struct_of_unknown_fields().to_string()),
            Some(Representative::Struct)
        );
        assert_eq!(Representative::of_name("?"), None);
        assert_eq!(Representative::of_name("Categorical"), None);
    }

    fn unclassified(name: &str) -> Dtype {
        Dtype::Unclassified {
            name: name.to_owned(),
            display: name.to_owned(),
        }
    }

    #[test]
    fn display_spelling_does_not_classify_unclassified_dtypes() {
        let named = unclassified("Int64");
        assert_eq!(dtype_name(&named), "Int64");
        assert_eq!(Representative::of(&named), None);

        let array = Dtype::Array(Box::new(named), 3);
        assert_eq!(dtype_name(&array), "Array(Int64, 3)");
        assert_eq!(Representative::of(&array), None);
    }

    #[test]
    fn parameterized_names_preserve_nested_types_and_field_order() {
        let dtype = Dtype::Struct(vec![
            Field::new(
                "zone",
                Dtype::Datetime(TimeUnit::Milliseconds, Some("Europe/Berlin".to_owned())),
            ),
            Field::new(
                "bins",
                Dtype::Array(
                    Box::new(Dtype::List(Box::new(Dtype::Duration(
                        TimeUnit::Nanoseconds,
                    )))),
                    4,
                ),
            ),
            Field::new("total", Dtype::Decimal(12, 4)),
        ]);
        assert_eq!(
            dtype_name(&dtype),
            "Struct(zone: Datetime(ms, Europe/Berlin), bins: Array(List(Duration(ns)), 4), total: Decimal(12, 4))",
        );
    }

    #[test]
    fn a_field_name_is_quoted_where_it_holds_what_ends_it() {
        let written = |name: &str| dtype_name(&Dtype::Struct(vec![Field::new(name, Dtype::Int64)]));
        assert_eq!(written("a"), "Struct(a: Int64)");
        assert_eq!(written("a:b"), "Struct(a:b: Int64)");
        assert_eq!(written("a, b"), "Struct(a, b: Int64)");
        assert_eq!(written("a)"), "Struct(a): Int64)");
        assert_eq!(written(""), "Struct(: Int64)");
        assert_eq!(written("a: b"), "Struct(\"a: b\": Int64)");
        assert_eq!(written("\"a"), "Struct(\"\\\"a\": Int64)");
        assert_eq!(written("x: \\"), "Struct(\"x: \\\\\": Int64)");
    }

    #[test]
    fn a_dtype_is_read_back_as_written_with_the_names_of_dtypes_that_have_no_class() {
        let read_named = |text: &str| {
            read_named_dtype(text).unwrap_or_else(|| panic!("{text} is the name of a dtype"))
        };
        for dtype in [
            unclassified("Categorical"),
            unclassified(UNKNOWN_DTYPE),
            Dtype::List(Box::new(unclassified("Object"))),
            Dtype::Array(Box::new(unclassified("Object")), 3),
            Dtype::Struct(vec![
                Field::new("a", unclassified("Categorical")),
                Field::new("b", Dtype::List(Box::new(unclassified("Object")))),
                Field::new("c", Dtype::Int64),
                Field::new("d", unknown_dtype()),
            ]),
            Dtype::Struct(vec![
                Field::new("a: b", Dtype::Int64),
                Field::new("\"c\", d: ", unclassified("Object")),
                Field::new(
                    "e",
                    Dtype::Struct(vec![Field::new("f: g", unclassified("Object"))]),
                ),
            ]),
        ] {
            let name = dtype_name(&dtype);
            assert_eq!(read_named(&name), dtype, "{name}");
            assert_eq!(dtype_name(&read_named(&name)), name);
        }
        // A word the classes have is parsed as the class, so that a name is the name of one dtype.
        assert_eq!(read_named("Int64"), Dtype::Int64);
        // A name is written one way only.
        for text in [
            "",
            "Object(",
            "Object)",
            "Struct(a: )",
            "Struct(\"a: Int64)",
            "List(Int64",
        ] {
            assert_eq!(read_named_dtype(text), None, "{text:?}");
        }
        // The tables' results are of the words the catalogue knows alone.
        assert_eq!(read_dtype("Categorical"), None);
        assert_eq!(read_dtype("Struct(a: Object)"), None);
        // A field may be a `Categorical`, which the bins of `hist` are written as, with the display
        // that Polars gives it.
        let binned = read_dtype("Struct(category: Categorical, count: UInt32)");
        assert_eq!(
            binned,
            Some(Dtype::Struct(vec![
                Field::new(
                    "category",
                    Dtype::Unclassified {
                        name: "Categorical".to_owned(),
                        display: "cat".to_owned(),
                    }
                ),
                Field::new("count", Dtype::UInt32),
            ]))
        );
    }

    #[test]
    fn what_an_outcome_is_written_as_is_read_back_as_the_outcome() {
        for result in [
            ResultDtype::of_class(Representative::Int64),
            ResultDtype::of_class(Representative::Struct),
            ResultDtype::of_class(Representative::Array(Inner::Duration)),
            ResultDtype::struct_of_unknown_fields(),
            ResultDtype::of_dtype(Dtype::Struct(vec![
                Field::new("a: b", Dtype::Datetime(TimeUnit::Nanoseconds, None)),
                Field::new("c", unknown_dtype()),
            ])),
        ] {
            let outcome = Outcome::Allowed(Some(Produces {
                result,
                result_length: ResultLength::Counted,
            }));
            let written = outcome.to_string();
            assert_eq!(Outcome::parse(&written).as_ref(), Ok(&outcome), "{written}");
        }
        assert!(Outcome::parse("allowed Categorical many").is_err());
    }

    #[test]
    fn a_struct_is_a_struct_whatever_the_dtypes_of_its_fields_are() {
        // The host writes the dtype of a column as `dtype_name` does, a field the catalogue has no
        // class for by its own name, and asks the class of what it wrote.
        for dtype in [
            Dtype::Struct(vec![Field::new("a", unclassified("Categorical"))]),
            Dtype::Struct(vec![
                Field::new("a", unclassified("Object")),
                Field::new("b", Dtype::Int64),
            ]),
            Dtype::Struct(vec![Field::new(
                "a",
                Dtype::List(Box::new(unclassified("Object"))),
            )]),
            Dtype::Struct(vec![Field::new(
                "inner",
                Dtype::Struct(vec![Field::new("a", unclassified("Object"))]),
            )]),
        ] {
            let name = dtype_name(&dtype);
            assert_eq!(
                Representative::of_name(&name),
                Some(Representative::Struct),
                "{name}"
            );
        }
    }

    #[test]
    fn a_dtype_that_has_no_class_has_none_where_it_stands_alone_or_is_nested() {
        assert_eq!(Representative::of_name("List(Object)"), None);
        assert_eq!(Representative::of_name("Array(Categorical, 2)"), None);
        assert_eq!(Representative::of_name("Object"), None);
        assert_eq!(Representative::of_name("Categorical"), None);
    }

    #[test]
    fn a_struct_whose_field_name_holds_the_separator_is_still_a_struct() {
        for field in ["a: b", "a: Int64, b", "x: ", ": y", "q\"", "\"a: b\""] {
            let dtype = Dtype::Struct(vec![
                Field::new(field, Dtype::Int64),
                Field::new("z", Dtype::String),
            ]);
            let name = dtype_name(&dtype);
            assert_eq!(
                Representative::of_name(&name),
                Some(Representative::Struct),
                "{name}"
            );
        }
    }

    #[test]
    fn a_result_is_written_as_the_tables_write_its_dtype() {
        for class in Representative::ALL {
            assert_eq!(ResultDtype::of_class(class).to_string(), class.name());
        }
        assert_eq!(
            ResultDtype::of_dtype(Dtype::Struct(vec![Field::new("a", unknown_dtype())]))
                .to_string(),
            "Struct(a: ?)"
        );
        assert_eq!(
            ResultDtype::struct_of_unknown_fields().to_string(),
            "Struct"
        );
    }

    fn allowed(dtype: Dtype) -> Outcome {
        Outcome::Allowed(Some(Produces {
            result: ResultDtype::of_dtype(dtype),
            result_length: ResultLength::FrameLength,
        }))
    }

    #[test]
    fn a_result_that_is_the_class_read_is_the_class_asked() {
        let restored = restored(
            &allowed(Dtype::List(Box::new(Dtype::Int64))),
            &[Some(Representative::List(Inner::Int8))],
            &[Some(Representative::List(Inner::Int64))],
        );
        assert_eq!(restored, allowed(Dtype::List(Box::new(Dtype::Int8))));
    }

    #[test]
    fn a_struct_that_holds_the_class_read_holds_the_class_asked_and_no_other_dtype() {
        let held = Dtype::Struct(vec![
            Field::new("a", Dtype::Int64),
            Field::new("b", Dtype::List(Box::new(Dtype::Int64))),
            // A dtype that only spells itself with the words of the class read is another.
            Field::new("c", Dtype::UInt64),
        ]);
        let restored = restored(
            &allowed(held),
            &[Some(Representative::Int8)],
            &[Some(Representative::Int64)],
        );
        assert_eq!(
            restored,
            allowed(Dtype::Struct(vec![
                Field::new("a", Dtype::Int8),
                Field::new("b", Dtype::List(Box::new(Dtype::Int8))),
                Field::new("c", Dtype::UInt64),
            ]))
        );
    }

    #[test]
    fn the_words_of_a_refusal_name_the_class_asked_by_both_its_spellings() {
        let refused = Outcome::Refused(Reason {
            stage: Stage::SchemaResolution,
            text: "cannot add i64 and String: Int64 is not accepted here".to_owned(),
        });
        let Outcome::Refused(reason) = restored(
            &refused,
            &[Some(Representative::UInt8)],
            &[Some(Representative::Int64)],
        ) else {
            panic!("a refusal stays one");
        };
        assert_eq!(
            reason.text,
            "cannot add u8 and String: UInt8 is not accepted here"
        );
    }
}
