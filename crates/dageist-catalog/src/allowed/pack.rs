//! Packing the committed text of the tables into the copy that the library embeds, and taking
//! its digest. The build script does both, so a text that does not read fails the build with its
//! file and line. [`packed`](super::packed) gives the layout and reads it.

use std::collections::{BTreeMap, HashMap};

use dageist_engine_contract::Rule;
use dageist_engine_contract::wire::{CompatibilityDigest, CompatibilityDomain, CompatibilityEntry};

use super::context::Context;
use super::dtype::Representative;
use super::packed::{
    CLASS_COLUMNS, CONTEXT_BLOCKS, CONTEXT_CELLS, CONTEXT_ROWS, COUNT_CELLS, DTYPE_BLOCKS,
    DTYPE_ROWS, NOTHING, OPTION_GROUPS, OPTION_LISTS, OUTCOMES, SECTIONS, STRINGS, column,
};
use super::spelling::{ExpressionEnd, Outcome, ResultLength, split_options};
use super::text_form::{self, NO_CLASS, Table, TextError};

/// Each value once, in the order it was first asked for, and its index.
#[derive(Default)]
struct Pool<T> {
    indices: HashMap<T, usize>,
    values: Vec<T>,
}

impl<T: Clone + Eq + std::hash::Hash> Pool<T> {
    fn index(&mut self, value: T) -> usize {
        if let Some(&index) = self.indices.get(&value) {
            return index;
        }
        let index = self.values.len();
        self.indices.insert(value.clone(), index);
        self.values.push(value);
        index
    }
}

fn push_u16(bytes: &mut Vec<u8>, value: usize) {
    let value = u16::try_from(value).expect("a number of two bytes");
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(bytes: &mut Vec<u8>, value: usize) {
    let value = u32::try_from(value).expect("a number of four bytes");
    bytes.extend_from_slice(&value.to_le_bytes());
}

/// The strings and outcomes of the tables, each once.
#[derive(Default)]
struct Words {
    strings: Pool<String>,
    outcomes: Pool<usize>,
    /// The outcomes that are known to read.
    read: HashMap<String, usize>,
}

impl Words {
    fn string(&mut self, text: &str) -> usize {
        self.strings.index(text.to_owned())
    }

    /// The index of the outcome `text`, which must read.
    fn outcome(&mut self, text: &str) -> Result<usize, String> {
        if let Some(&index) = self.read.get(text) {
            return Ok(index);
        }
        Outcome::parse(text)?;
        let string = self.string(text);
        let index = self.outcomes.index(string);
        if index >= usize::from(NOTHING) {
            return Err(format!(
                "the tables hold {NOTHING} distinct outcomes or more"
            ));
        }
        self.read.insert(text.to_owned(), index);
        Ok(index)
    }
}

fn class(name: &str, classes: &HashMap<&str, usize>) -> Result<usize, String> {
    classes
        .get(name)
        .copied()
        .ok_or_else(|| format!("{name:?} is not a representative dtype"))
}

fn fields<const N: usize>(line: &str) -> Result<[&str; N], String> {
    let fields: Vec<&str> = line.splitn(N, " | ").collect();
    fields
        .try_into()
        .map_err(|_| format!("expected {N} fields separated by \" | \""))
}

fn context_index(name: &str) -> Result<usize, String> {
    let context = Context::from_name(name).ok_or_else(|| format!("{name:?} is not a context"))?;
    Ok(Context::all()
        .iter()
        .position(|other| *other == context)
        .expect("a context is one of the contexts"))
}

/// The options that a field writes, each of which must be a name and a word.
fn checked_options(field: &str) -> Result<(), String> {
    split_options(field)
        .into_iter()
        .find(|option| !option.contains('='))
        .map_or(Ok(()), |option| {
            Err(format!("{option:?} is not name=value"))
        })
}

fn set_once(cell: &mut u16, outcome: usize, line: &str) -> Result<(), String> {
    if *cell != NOTHING {
        return Err(format!("another line holds this combination: {line}"));
    }
    *cell = u16::try_from(outcome).expect("an outcome is under the bound");
    Ok(())
}

/// The two ends of an entry in a context, as far as they have been read.
struct HalfCell {
    continues: u16,
    ends: u16,
    rules: usize,
    /// Where its first line is.
    at: (String, usize),
}

/// The combinations of the tables, gathered for their sections.
#[derive(Default)]
struct Gathered<'a> {
    words: Words,
    dtypes: BTreeMap<(usize, usize), Vec<Option<Vec<u16>>>>,
    contexts: BTreeMap<usize, BTreeMap<usize, HalfCell>>,
    options: BTreeMap<(usize, usize), BTreeMap<usize, usize>>,
    counts: BTreeMap<(usize, usize), usize>,
    classes: HashMap<&'a str, usize>,
}

impl Gathered<'_> {
    fn add(&mut self, table: Table, line: &str, at: (&str, usize)) -> Result<(), String> {
        match table {
            Table::Dtypes => {
                let [entry, parameter, receiver, argument, outcome] = fields(line)?;
                let receiver = class(receiver, &self.classes)?;
                let argument = class(argument, &self.classes)?;
                let outcome = self.words.outcome(outcome)?;
                let key = (self.words.string(entry), self.words.string(parameter));
                let rows = self
                    .dtypes
                    .entry(key)
                    .or_insert_with(|| vec![None; CLASS_COLUMNS]);
                let row = rows[receiver].get_or_insert_with(|| vec![NOTHING; CLASS_COLUMNS]);
                set_once(&mut row[argument], outcome, line)
            }
            Table::Contexts => {
                let [entry, context, end, receiver, argument, rules, outcome] = fields(line)?;
                if let Some((_, form)) = entry.split_once('[') {
                    checked_options(
                        form.strip_suffix(']')
                            .ok_or_else(|| format!("{entry:?} does not close its form"))?,
                    )?;
                }
                let context = context_index(context)?;
                let end = ExpressionEnd::from_name(end)?;
                class(receiver, &self.classes)?;
                class(argument, &self.classes)?;
                if rules != NO_CLASS
                    && let Some(name) = rules
                        .split(',')
                        .find(|name| Rule::from_name(name).is_none())
                {
                    return Err(format!("{name:?} is not a rule"));
                }
                let outcome = self.words.outcome(outcome)?;
                let entry = self.words.string(entry);
                let rules = self.words.string(rules);
                let cell = self
                    .contexts
                    .entry(entry)
                    .or_default()
                    .entry(context)
                    .or_insert_with(|| HalfCell {
                        continues: NOTHING,
                        ends: NOTHING,
                        rules,
                        at: (at.0.to_owned(), at.1),
                    });
                if cell.rules != rules {
                    return Err(format!(
                        "the two lines of this entry and context name other rules: {line}"
                    ));
                }
                let slot = match end {
                    ExpressionEnd::Continues => &mut cell.continues,
                    ExpressionEnd::Ends => &mut cell.ends,
                };
                set_once(slot, outcome, line)
            }
            Table::Options => {
                let [entry, receiver, options, outcome] = fields(line)?;
                let receiver = class(receiver, &self.classes)?;
                checked_options(options)?;
                let outcome = self.words.outcome(outcome)?;
                let key = (self.words.string(entry), receiver);
                let options = self.words.string(options);
                match self
                    .options
                    .entry(key)
                    .or_default()
                    .insert(options, outcome)
                {
                    None => Ok(()),
                    Some(_) => Err(format!("another line holds this combination: {line}")),
                }
            }
            Table::Counts => {
                let [context, length, outcome] = fields(line)?;
                let context = context_index(context)?;
                let length = ResultLength::from_name(length)
                    .and_then(|length| ResultLength::ALL.iter().position(|other| *other == length))
                    .ok_or_else(|| format!("{length:?} is not a result length"))?;
                let outcome = self.words.outcome(outcome)?;
                match self.counts.insert((context, length), outcome) {
                    None => Ok(()),
                    Some(_) => Err(format!("another line holds this combination: {line}")),
                }
            }
        }
    }

    fn sections(self) -> Result<Vec<Vec<u8>>, TextError> {
        let mut sections = vec![Vec::new(); SECTIONS];

        let mut rows: Pool<Vec<u16>> = Pool::default();
        for (&(entry, parameter), receivers) in &self.dtypes {
            let block = &mut sections[DTYPE_BLOCKS];
            push_u32(block, entry);
            push_u32(block, parameter);
            for row in receivers {
                let row = row
                    .as_ref()
                    .map_or(usize::from(NOTHING), |row| rows.index(row.clone()));
                push_u16(block, row);
            }
        }
        assert!(
            rows.values.len() < usize::from(NOTHING),
            "the dtype table holds {NOTHING} distinct rows or more"
        );
        for row in &rows.values {
            for &cell in row {
                push_u16(&mut sections[DTYPE_ROWS], usize::from(cell));
            }
        }

        let contexts = Context::all();
        let mut cells: Pool<(usize, u16, u16)> = Pool::default();
        let mut rows: Pool<Vec<u16>> = Pool::default();
        for (&entry, held) in &self.contexts {
            let mut row = vec![NOTHING; contexts.len()];
            for (&context, cell) in held {
                if cell.continues == NOTHING || cell.ends == NOTHING {
                    return Err(TextError {
                        file: cell.at.0.clone(),
                        line: cell.at.1,
                        problem: format!(
                            "{} in {} lacks a line that continues or ends",
                            self.words.strings.values[entry], contexts[context]
                        ),
                    });
                }
                let index = cells.index((cell.rules, cell.continues, cell.ends));
                assert!(
                    index < usize::from(NOTHING),
                    "the context table holds {NOTHING} distinct cells or more"
                );
                row[context] = u16::try_from(index).expect("an index under the bound");
            }
            push_u32(&mut sections[CONTEXT_BLOCKS], entry);
            push_u32(&mut sections[CONTEXT_BLOCKS], rows.index(row));
        }
        for &(rules, continues, ends) in &cells.values {
            let section = &mut sections[CONTEXT_CELLS];
            push_u32(section, rules);
            push_u16(section, usize::from(continues));
            push_u16(section, usize::from(ends));
        }
        for row in &rows.values {
            for &cell in row {
                push_u16(&mut sections[CONTEXT_ROWS], usize::from(cell));
            }
        }

        let mut lists: Pool<Vec<(usize, usize)>> = Pool::default();
        for (&(entry, receiver), options) in &self.options {
            let list = options
                .iter()
                .map(|(&set, &outcome)| (set, outcome))
                .collect();
            let section = &mut sections[OPTION_GROUPS];
            push_u32(section, entry);
            push_u32(section, receiver);
            push_u32(section, lists.index(list));
        }
        // The count of lists, where each starts among the options that follow and where the last
        // ends, and then those options.
        let section = &mut sections[OPTION_LISTS];
        push_u32(section, lists.values.len());
        let mut start = 0;
        push_u32(section, start);
        for list in &lists.values {
            start += list.len();
            push_u32(section, start);
        }
        for &(set, outcome) in lists.values.iter().flatten() {
            push_u32(section, set);
            push_u16(section, outcome);
        }

        for (&(context, length), &outcome) in &self.counts {
            let section = &mut sections[COUNT_CELLS];
            push_u16(section, context);
            push_u16(section, length);
            push_u32(section, outcome);
        }

        for &string in &self.words.outcomes.values {
            push_u32(&mut sections[OUTCOMES], string);
        }
        // The count of strings, where each ends among the bytes that follow, and then the bytes.
        let strings = &self.words.strings.values;
        let section = &mut sections[STRINGS];
        push_u32(section, strings.len());
        let mut end = 0;
        for string in strings {
            end += string.len();
            push_u32(section, end);
        }
        for string in strings {
            section.extend_from_slice(string.as_bytes());
        }
        Ok(sections)
    }
}

/// The packed copy of the tables whose files are `files`, by their path in the folder of the
/// tables.
///
/// # Errors
///
/// The file and the line where the text does not read, or where it holds a combination that
/// another line holds, or one end of an entry in a context without the other.
pub(crate) fn pack(files: &BTreeMap<String, String>) -> Result<Vec<u8>, TextError> {
    let names: Vec<(&str, usize)> = std::iter::once((NO_CLASS, column(None)))
        .chain(
            Representative::ALL
                .into_iter()
                .map(|class| (class.name(), column(Some(class)))),
        )
        .collect();
    let mut gathered = Gathered {
        classes: names.into_iter().collect(),
        ..Gathered::default()
    };
    for combination in text_form::combinations(files)? {
        let at = (combination.file, combination.line);
        gathered
            .add(combination.table, &combination.text, at)
            .map_err(|problem| TextError {
                file: combination.file.to_owned(),
                line: combination.line,
                problem,
            })?;
    }
    let sections = gathered.sections()?;
    let mut bytes = Vec::new();
    push_u32(&mut bytes, sections.len());
    let mut offset = 4 + 8 * sections.len();
    for section in &sections {
        push_u32(&mut bytes, offset);
        push_u32(&mut bytes, section.len());
        offset += section.len();
    }
    for section in sections {
        bytes.extend(section);
    }
    Ok(bytes)
}

/// The digest of the files of the tables: of the path and the text of each.
pub(crate) fn digest(files: &BTreeMap<String, String>) -> [u8; 32] {
    let tables = files.iter().map(|(path, text)| {
        CompatibilityEntry::new(CompatibilityDomain::Tables, path, text.as_bytes())
    });
    // A manifest of the wire holds each domain, so the others stand here with no contents.
    let others = [
        CompatibilityDomain::Wire,
        CompatibilityDomain::Contract,
        CompatibilityDomain::Catalogue,
        CompatibilityDomain::Rules,
    ]
    .into_iter()
    .map(|domain| CompatibilityEntry::new(domain, "none", b""));
    let entries: Vec<CompatibilityEntry<'_>> = tables
        .chain(others)
        .collect::<Result<_, _>>()
        .expect("each input has a name");
    *CompatibilityDigest::calculate(&entries)
        .expect("the folder holds files, each under its own path")
        .as_bytes()
}
