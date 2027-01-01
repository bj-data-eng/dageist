//! The tables of allowed combinations: their lines, and looking them up.
//!
//! The committed text of the tables, under `api/catalogue/`, is of the form that
//! [`text_form`](super::text_form) reads. The build script packs it into the copy that the
//! library embeds, so answering reads no file and runs no Polars. A combination is one line of
//! text whose fields are separated by ` | `, the last of them free text, so a reason may hold any
//! character.
//!
//! A dtype has three spellings. The tables write `Datetime(us, UTC)`, and this module reads and
//! writes that spelling. A display uses `Dtype`, and a document uses `DocumentDtype`.

use std::collections::HashMap;
use std::fmt;
use std::sync::{LazyLock, OnceLock};

use dageist_engine_contract::{Dtype, Field, Rule};

use crate::{self as catalog, Applies};

use super::context::Context;
use super::dtype::{Inner, Representative, ResultDtype};

use super::packed::{Packed, column};
use super::spelling::split_options;
use super::text_form::Table;

pub use super::dtype::CORE_NESTED;
pub use super::spelling::{
    ExpressionEnd, Outcome, Produces, Reason, ResultLength, dtype_name, unknown_dtype,
};

/// What stands between a rule's name and its clause in the reason of a line of the tables, as in
/// `is-in-takes-a-list: `other` `Int64``: the format of the tables, which the `tables` target of
/// `dageist-polars-fuzz` writes and [`recorded_refusal`](super::recorded_refusal) reads, and not
/// how a reason joins a rule's statement and its clause.
pub const TABLE_NAME_BEFORE_CLAUSE: &str = ": ";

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

/// The key of a line of the option table: the entry, the dtype of the value a method
/// follows (`None` for a step), and the options set.
pub type OptionKey = (&'static str, Option<Representative>, Vec<OptionValue>);

/// The packed copy of the tables, which the build script makes from `api/catalogue/`. It is one
/// `static`, so that the program holds it once.
pub(super) static PACKED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/tables.bin"));

/// The packed tables, with each of their outcomes read when it is first asked for.
struct Loaded {
    packed: Packed<'static>,
    outcomes: Box<[OnceLock<Outcome>]>,
}

impl fmt::Debug for Loaded {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Loaded").finish_non_exhaustive()
    }
}

impl Loaded {
    /// The tables of `packed`, of which no outcome is read yet.
    fn new(packed: Packed<'static>) -> Self {
        Self {
            packed,
            outcomes: (0..packed.outcomes()).map(|_| OnceLock::new()).collect(),
        }
    }

    fn outcome(&self, outcome: usize) -> &Outcome {
        self.outcomes[outcome].get_or_init(|| {
            Outcome::parse(self.packed.outcome(outcome))
                .expect("the build script read each outcome")
        })
    }
}

/// A name in the lines of `entry` in `table` that the catalogue does not know, which is a defect of
/// the repository. The build does not check these names, so the file is named here, and a test of
/// every combination names the line too.
fn known<T>(table: Table, entry: &str, read: Result<T, String>) -> T {
    read.unwrap_or_else(|problem| {
        panic!(
            "api/catalogue/{} does not read: {problem}",
            table.file_of(entry)
        )
    })
}

/// The classes of the columns of a row of the dtype table, in their order.
fn columns() -> impl Iterator<Item = Option<Representative>> {
    std::iter::once(None).chain(Representative::ALL.into_iter().map(Some))
}

/// The class of the column `of`.
fn class_of_column(of: usize) -> Option<Representative> {
    columns().nth(of).expect("a column of the classes")
}

/// The dtype table: what Polars does with each entry and parameter, for a receiver and an
/// argument.
#[derive(Debug)]
pub struct DtypeTable {
    loaded: &'static Loaded,
    blocks: HashMap<(&'static str, Option<&'static str>), usize>,
}

impl DtypeTable {
    fn load(loaded: &'static Loaded) -> Self {
        let blocks = (0..loaded.packed.dtype_blocks())
            .map(|block| {
                let held = loaded.packed.dtype_block(block);
                let known_in = |read| known(Table::Dtypes, held.entry, read);
                let entry = known(Table::Dtypes, held.entry, entry_named(held.entry));
                let parameter = known_in(optional(held.parameter, |name| {
                    parameter_named(entry, name)
                }));
                ((entry.id().as_str(), parameter), block)
            })
            .collect();
        Self { loaded, blocks }
    }

    /// What the table says of the combination `key`, if it holds it.
    #[must_use]
    pub fn get(&self, key: &DtypeKey) -> Option<&Outcome> {
        let &(entry, parameter, receiver, argument) = key;
        let packed = self.loaded.packed;
        let block = packed.dtype_block(*self.blocks.get(&(entry, parameter))?);
        let row = block.row(column(receiver))?;
        let outcome = packed.dtype_cell(row, column(argument))?;
        Some(self.loaded.outcome(outcome))
    }

    /// Each combination, with the index of its outcome.
    fn cells(&self) -> impl Iterator<Item = (DtypeKey, usize)> {
        let packed = self.loaded.packed;
        self.blocks
            .iter()
            .flat_map(move |(&(entry, parameter), &block)| {
                let block = packed.dtype_block(block);
                columns().flat_map(move |receiver| {
                    block
                        .row(column(receiver))
                        .into_iter()
                        .flat_map(move |row| {
                            columns().filter_map(move |argument| {
                                packed.dtype_cell(row, column(argument)).map(|outcome| {
                                    ((entry, parameter, receiver, argument), outcome)
                                })
                            })
                        })
                })
            })
    }

    /// Each combination and what the table says of it, in no order.
    pub fn iter(&self) -> impl Iterator<Item = (DtypeKey, &Outcome)> {
        self.cells()
            .map(|(key, outcome)| (key, self.loaded.outcome(outcome)))
    }

    /// What the table says of each combination, in no order.
    pub fn values(&self) -> impl Iterator<Item = &Outcome> {
        self.iter().map(|(_, outcome)| outcome)
    }

    /// How many combinations the table holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.cells().count()
    }

    /// Whether the table holds no combination.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }
}

/// The context table: whether an entry may stand in a context, and end an expression there.
#[derive(Debug)]
pub struct ContextTable {
    loaded: &'static Loaded,
    /// For each entry, each form of it and the row of its cells.
    blocks: HashMap<&'static str, Vec<(Vec<OptionValue>, usize)>>,
    contexts: Vec<Context>,
    cells: Box<[OnceLock<ContextCell>]>,
}

impl ContextTable {
    fn load(loaded: &'static Loaded) -> Self {
        let mut blocks: HashMap<&'static str, Vec<(Vec<OptionValue>, usize)>> = HashMap::new();
        for block in 0..loaded.packed.context_blocks() {
            let (field, row) = loaded.packed.context_block(block);
            let name = field.split_once('[').map_or(field, |(name, _)| name);
            let (entry, form) = known(Table::Contexts, name, entry_and_form(field));
            blocks
                .entry(entry.id().as_str())
                .or_default()
                .push((form, row));
        }
        Self {
            loaded,
            blocks,
            contexts: Context::all(),
            cells: (0..loaded.packed.context_cells())
                .map(|_| OnceLock::new())
                .collect(),
        }
    }

    fn cell(&self, cell: usize) -> &ContextCell {
        self.cells[cell].get_or_init(|| {
            let ends = self.loaded.packed.context_ends(cell);
            let rules = self.loaded.packed.string(ends.rules);
            let rules = if rules == "-" {
                Vec::new()
            } else {
                rules
                    .split(',')
                    .map(|name| Rule::from_name(name).expect("the build script read each rule"))
                    .collect()
            };
            ContextCell {
                continues: self.loaded.outcome(ends.continues).clone(),
                ends: self.loaded.outcome(ends.ends).clone(),
                rules,
            }
        })
    }

    /// What the table says of the entry, in its form, in the context that `key` names, if it
    /// holds it.
    #[must_use]
    pub fn get(&self, key: &ContextKey) -> Option<&ContextCell> {
        let (entry, form, context) = key;
        let &(_, row) = self
            .blocks
            .get(entry)?
            .iter()
            .find(|(held, _)| held == form)?;
        let context = self.contexts.iter().position(|held| held == context)?;
        let cell = self.loaded.packed.context_cell(row, context)?;
        Some(self.cell(cell))
    }

    /// Each entry, form and context, with the index of its cell.
    fn cells(&self) -> impl Iterator<Item = (&'static str, &Vec<OptionValue>, Context, usize)> {
        self.blocks.iter().flat_map(move |(&entry, forms)| {
            forms.iter().flat_map(move |(form, row)| {
                self.contexts
                    .iter()
                    .enumerate()
                    .filter_map(move |(at, &context)| {
                        self.loaded
                            .packed
                            .context_cell(*row, at)
                            .map(|cell| (entry, form, context, cell))
                    })
            })
        })
    }

    /// Each entry in a form in a context, and what the table says of it, in no order.
    pub fn iter(&self) -> impl Iterator<Item = (ContextKey, &ContextCell)> {
        self.cells()
            .map(|(entry, form, context, cell)| ((entry, form.clone(), context), self.cell(cell)))
    }

    /// What the table says of each entry in a context, in no order.
    pub fn values(&self) -> impl Iterator<Item = &ContextCell> {
        self.cells().map(|(.., cell)| self.cell(cell))
    }

    /// How many entries in a form and a context the table holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.cells().count()
    }

    /// Whether the table holds nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }
}

/// The lines of the option table for one entry on one receiver: the index of the outcome of each
/// setting of its options.
type OptionGroup = HashMap<Vec<OptionValue>, usize>;

/// The option table, grouped by the entry and the receiver it was measured on.
///
/// A lookup of the options of one entry on one receiver, which is what every reader asks, reads
/// only the settings of that group and not every line of the table. The lines of a group have no
/// order: no reader depends on one.
#[derive(Debug)]
pub struct OptionTable {
    loaded: &'static Loaded,
    /// The number of each group among those of the packed tables.
    groups: HashMap<(&'static str, Option<Representative>), usize>,
    /// The settings of each group, read when it is first asked for.
    settings: Box<[OnceLock<OptionGroup>]>,
}

impl OptionTable {
    fn load(loaded: &'static Loaded) -> Self {
        let count = loaded.packed.option_groups();
        let groups = (0..count)
            .map(|group| {
                let (entry, receiver, _) = loaded.packed.option_group(group);
                let entry = known(Table::Options, entry, entry_named(entry))
                    .id()
                    .as_str();
                ((entry, class_of_column(receiver)), group)
            })
            .collect();
        Self {
            loaded,
            groups,
            settings: (0..count).map(|_| OnceLock::new()).collect(),
        }
    }

    fn group(&self, group: usize) -> &OptionGroup {
        self.settings[group].get_or_init(|| {
            let (name, _, list) = self.loaded.packed.option_group(group);
            let entry = known(Table::Options, name, entry_named(name));
            self.loaded
                .packed
                .option_list(list)
                .map(|(options, outcome)| {
                    let options = split_options(options)
                        .into_iter()
                        .map(|option| {
                            let (name, word) = option
                                .split_once('=')
                                .expect("the build script read each option");
                            let parameter = parameter_named(entry, name);
                            let parameter = known(Table::Options, entry.id().as_str(), parameter);
                            (parameter, word.to_owned())
                        })
                        .collect();
                    (options, outcome)
                })
                .collect()
        })
    }

    /// What the table says of the options `key.2` of the entry `key.0` on the receiver `key.1`.
    #[must_use]
    pub fn get(&self, key: &OptionKey) -> Option<&Outcome> {
        let &group = self.groups.get(&(key.0, key.1))?;
        let &outcome = self.group(group).get(key.2.as_slice())?;
        Some(self.loaded.outcome(outcome))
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
            .flat_map(|&group| self.group(group))
            .map(|(options, &outcome)| (options, self.loaded.outcome(outcome)))
    }

    /// Each combination and what the table says of it, in no order.
    pub fn iter(&self) -> impl Iterator<Item = (OptionKey, &Outcome)> {
        self.groups.keys().flat_map(move |&(entry, receiver)| {
            self.of(entry, receiver)
                .map(move |(options, outcome)| ((entry, receiver, options.clone()), outcome))
        })
    }

    /// What every line of the table says, in no order.
    #[cfg(test)]
    pub(crate) fn outcomes(&self) -> impl Iterator<Item = &Outcome> {
        self.iter().map(|(_, outcome)| outcome)
    }

    /// How many lines the table holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.groups
            .values()
            .map(|&group| {
                let (.., list) = self.loaded.packed.option_group(group);
                self.loaded.packed.option_list(list).count()
            })
            .sum()
    }

    /// Whether the table has no lines.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }
}

/// The committed tables.
#[derive(Debug)]
pub struct Tables {
    pub dtypes: DtypeTable,
    pub contexts: ContextTable,
    pub options: OptionTable,
    pub counts: HashMap<(Context, ResultLength), Outcome>,
}

impl Tables {
    fn load(loaded: &'static Loaded) -> Self {
        let contexts = Context::all();
        let counts = loaded
            .packed
            .counts()
            .map(|(context, length, outcome)| {
                (
                    (contexts[context], ResultLength::ALL[length]),
                    loaded.outcome(outcome).clone(),
                )
            })
            .collect();
        Self {
            dtypes: DtypeTable::load(loaded),
            contexts: ContextTable::load(loaded),
            options: OptionTable::load(loaded),
            counts,
        }
    }

    /// The committed tables. A committed table that does not read is a defect of the
    /// repository: its build fails, or a test of every combination reports it.
    ///
    /// # Panics
    ///
    /// Where the library holds no tables, as it does in the build that refreshes a text that
    /// does not read.
    #[must_use]
    pub fn committed() -> &'static Self {
        static LOADED: LazyLock<Loaded> = LazyLock::new(|| {
            let packed = Packed::new(PACKED);
            // The refresh of a text that does not read builds the library with no tables. No
            // part of it looks a combination up, and one that did would take each for missing.
            assert!(
                packed.dtype_blocks() > 0,
                "the library holds no tables, for api/catalogue did not read when it was built: \
                 refresh the tables"
            );
            Loaded::new(packed)
        });
        static TABLES: LazyLock<Tables> = LazyLock::new(|| Tables::load(&LOADED));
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
/// of any other inner dtype. So is `bin.find_many`, whose patterns are a list of `Binary` or of
/// `String`. A test that runs Polars on every class holds this list to the methods
/// that need it: a method that is not here judges a list or an array as the class that stands for
/// it does, and one that is here is measured on [`CORE_NESTED`] as well.
pub const SENSITIVE: [&str; 50] = [
    "Expr.add",
    "Expr.and_",
    "Expr.append",
    "Expr.approx_quantile",
    "Expr.bin.find_many",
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

/// The classes a method that [depends on the inner dtype](SENSITIVE) is measured on.
const MEASURED_AND_CORE: [Representative; 46] = {
    let mut all = [Representative::Int8; 46];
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

/// The classes of [`Representative::MEASURED`] and the lists and arrays of `Struct`.
const MEASURED_AND_STRUCT_LISTS: [Representative; 31] = {
    let mut all = [Representative::Int8; 31];
    let mut at = 0;
    while at < Representative::MEASURED.len() {
        all[at] = Representative::MEASURED[at];
        at += 1;
    }
    all[at] = Representative::List(Inner::Struct);
    all[at + 1] = Representative::Array(Inner::Struct);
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
    } else if entry == "Expr.shift" {
        // The fill of a `shift` is of the dtype of what it shifts, which no number stands for in
        // a list or an array of `Struct`, so the shift is measured on them.
        &MEASURED_AND_STRUCT_LISTS
    } else {
        &Representative::MEASURED
    }
}

/// The classes whose dtypes the options of a parameter of `entry` that holds a dtype are measured
/// on, those of them that a document writes. `bin.reinterpret` is measured on every class, since
/// Polars refuses it a `List` of every inner dtype and the walk reads a dtype word by its own
/// class. `cat.to` is measured on `Categorical` and `Enum` alone, which it takes. A cast is
/// measured on the lists of `Categorical` and of `Enum` as well, which Polars takes of a list and
/// of no scalar, and whose categories are those the cast is given.
#[must_use]
pub fn option_classes(entry: &str) -> &'static [Representative] {
    match entry {
        "Expr.bin.reinterpret" => &Representative::ALL,
        "Expr.cat.to" => &[Representative::Categorical, Representative::Enum],
        "Expr.cast" => &MEASURED_AND_LISTS_OF_CATEGORIES,
        _ => &Representative::MEASURED,
    }
}

/// The classes of [`Representative::MEASURED`] and the lists of `Categorical` and of `Enum`.
const MEASURED_AND_LISTS_OF_CATEGORIES: [Representative; 31] = {
    let mut all = [Representative::Int8; 31];
    let mut at = 0;
    while at < Representative::MEASURED.len() {
        all[at] = Representative::MEASURED[at];
        at += 1;
    }
    all[at] = Representative::List(Inner::Categorical);
    all[at + 1] = Representative::List(Inner::Enum);
    all
};

/// The classes of the values that the options of the method `entry` are measured after: those it
/// is [measured on](measured_classes), but that a cast is measured after no `List` and no `Array`
/// of `Struct`. The rule `nested-struct-casts-to-strings` judges a cast of such a value.
#[must_use]
pub fn option_receivers(entry: &str) -> Vec<Representative> {
    measured_classes(entry)
        .iter()
        .copied()
        .filter(|class| !(entry == "Expr.cast" && class.is_of_structs()))
        .collect()
}

/// Whether the line that `receiver` and `argument` are read by says nothing of them: one of the
/// two is a `List` or an `Array` of `Struct` that `entry` is measured on, and the other a `List`
/// or an `Array` of `Null` or `String` that it is not measured on, which is read as a list of
/// numbers. Polars casts the nulls to the structs and the structs to strings, and refuses numbers
/// beside them. A [sensitive](SENSITIVE) method reads no class for another.
#[must_use]
pub fn is_read_apart_from_structs(
    entry: &str,
    receiver: Representative,
    argument: Representative,
) -> bool {
    let measured = measured_classes(entry);
    let apart = |structs: Representative, other: Representative| {
        structs.is_of_structs()
            && matches!(
                other,
                Representative::List(Inner::Null | Inner::String)
                    | Representative::Array(Inner::Null | Inner::String)
            )
            && measured.contains(&structs)
            && !measured.contains(&other)
    };
    !SENSITIVE.contains(&entry) && (apart(receiver, argument) || apart(argument, receiver))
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
        // A list or an array of structs that is read as another holds its own `Struct` wherever
        // the result holds the class read, as the `List` that `implode` gives does.
        if asked != read && asked.is_of_structs() && *dtype != read_dtype {
            let held = substituted(dtype, &read_dtype, &asked_dtype);
            if held != *dtype {
                return Outcome::Allowed(Some(Produces {
                    result: ResultDtype::of_dtype(held),
                    result_length: produces.result_length,
                }));
            }
        }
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
/// `null_on_oob` is set, and so do `list.gather`, `list.get`, `arr.get` and `bin.get`, for the
/// lists and the binary values of the sample are shorter than some indices. `as_array` of
/// `arr.head`, `arr.tail` and `arr.slice` makes an array of a width that the integer literals and
/// the width of the array decide, which Polars takes from the expressions as written, refuses a
/// column for and panics on where one is a calculation, so the rule `array-cut-is-of-a-constant`
/// refuses those. `strict` of the methods that parse a string as a temporal value or an integer is
/// whether a string that does not parse is refused or is a null, which the strings of the rows
/// decide: the tables measure those methods with it unset, as they measure the strings of the
/// sample, which parse as none of them. `method` and `propagate_nans` of `corr` are read with the
/// pair it is given: the tables measure an option of a function that coerces its expressions beside
/// the first's own dtype, which says nothing of a first beside another, so the walk reads the
/// pairs, and for `spearman`, which ranks each expression, lifts what only a pair of `pearson`
/// refuses. `week_mask` of the business-day calls is a list of seven Booleans, not one Boolean: it
/// is no option of the table, and the walk reads it. `roll` of `add_business_days` is what a `Date`
/// that is no business day gives, and `raise` refuses it at execution: a date of the sample is a
/// Sunday, so the tables measure the call with `forward`, which the dates do not decide.
/// `with_replacement` of `sample` and of `list.sample` is set where the tables measure the call, as
/// a table of no rows has no value for a sample without replacement to take, which Polars refuses;
/// the walk allows the call either way, and the rows decide which a count is.
pub const NOT_MEASURED: [(&str, &str); 22] = [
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
    ("Expr.bin.get", "null_on_oob"),
    ("Expr.arr.head", "as_array"),
    ("Expr.arr.slice", "as_array"),
    ("Expr.arr.tail", "as_array"),
    ("Expr.dt.add_business_days", "roll"),
    ("Expr.dt.add_business_days", "week_mask"),
    ("Expr.dt.is_business_day", "week_mask"),
    ("polars.business_day_count", "week_mask"),
];

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::allowed::pack;
    use crate::allowed::text_form::{CLASSES_FILE, Lists};
    use dageist_engine_contract::Stage;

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

    /// The build does not check the names of entries and parameters, so the first load of the
    /// tables does, and it names the file.
    #[test]
    fn a_name_that_the_catalogue_does_not_know_is_refused_at_the_load_by_its_file() {
        for (path, text) in [
            ("dtypes/Expr.gone.txt", "= - | - | -\n- | - | allowed -\n"),
            ("dtypes/Expr.abs.txt", "= gone | - | -\n- | - | allowed -\n"),
            (
                "contexts/Expr.gone.txt",
                "= Expr.gone | - | - | select\n* | both | - | allowed -\n",
            ),
            ("options/Expr.gone.txt", "= -\n- | a=true | allowed -\n"),
        ] {
            let lists = (CLASSES_FILE.to_owned(), Lists::of_the_catalogue().render());
            let files = BTreeMap::from([lists, (path.to_owned(), text.to_owned())]);
            let bytes = pack::pack(&files).expect("the text has its form").leak();
            let loaded: &'static Loaded = Box::leak(Box::new(Loaded::new(Packed::new(bytes))));
            let panic = std::panic::catch_unwind(|| Tables::load(loaded)).expect_err(path);
            let said = panic.downcast_ref::<String>().expect("a message");
            assert!(
                said.starts_with(&format!("api/catalogue/{path} does not read: ")),
                "{said}"
            );
        }
    }
}
