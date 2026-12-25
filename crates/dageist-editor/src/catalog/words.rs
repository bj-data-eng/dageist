//! The words the editor shows, read from a language file.
//!
//! Every word comes from the file, Polars' own names included, so that
//! renaming something for the editor, or translating the API, changes the
//! file alone and never the catalogue's identifiers or what was saved. A file
//! is TOML, keyed by entry identifier, parameter name and choice word:
//!
//! ```toml
//! changed = []                       # names deliberately not Polars' own
//!
//! [families.rows]
//! title = "Rows"
//!
//! [dtypes.numeric]
//! name = "numeric"
//! hint = "integers and floats"
//!
//! [entries."Expr.shift"]
//! name = "shift"                     # the shown name
//! hint = "values shifted by n indices"
//! # head = "Add column"              # frame steps only: the step's plain head
//!
//! [entries."Expr.shift".parameters.n]
//! name = "n"
//! hint = "number of indices to shift forward; negative shifts the other way"
//!
//! [entries."Expr.over".parameters.mapping_strategy.choices]
//! group_to_rows = "group_to_rows"    # choice word = shown word
//! ```
//!
//! `changed` names what is shown differently from Polars' name, as
//! `Entry.id`, `Entry.id#parameter` or `Entry.id#parameter#word`.
//!
//! The `summary` table holds the words a step's short summary is written
//! with, each a template whose `{name}` placeholders are filled when the
//! summary is written; see [`SummaryWord`].

use std::collections::BTreeMap;
use std::fmt;
use std::sync::OnceLock;

use dageist_catalog::{Comparison, Dtypes, EntryId, Family};
use toml::{Table, Value};

use super::comparison::comparison_phrase;

/// Why a language file could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WordsError {
    /// The file is not valid TOML.
    Syntax(String),
    /// A word the file must give is missing.
    Missing {
        /// Where, such as `entries."Expr.shift".name`.
        path: String,
    },
    /// A value is not the type the file holds there.
    WrongType {
        /// Where.
        path: String,
        /// What belongs there.
        expected: &'static str,
    },
    /// The file holds something no language file holds.
    Unknown {
        /// Where.
        path: String,
    },
    /// A summary template does not hold exactly the placeholders it is filled at.
    Placeholders {
        /// Where.
        path: String,
        /// The placeholders the template must hold, each written `{name}`.
        expected: &'static [&'static str],
    },
}

impl fmt::Display for WordsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(message) => write!(formatter, "the language file is not TOML: {message}"),
            Self::Missing { path } => write!(formatter, "the language file gives no {path}"),
            Self::WrongType { path, expected } => {
                write!(formatter, "{path} in the language file must be {expected}")
            }
            Self::Unknown { path } => write!(formatter, "the language file has an unknown {path}"),
            Self::Placeholders { path, expected } => {
                write!(
                    formatter,
                    "{path} in the language file must hold {expected:?}"
                )
            }
        }
    }
}

impl std::error::Error for WordsError {}

#[derive(Debug, Clone)]
struct ParameterWords {
    name: String,
    hint: String,
    choices: BTreeMap<String, String>,
    /// The word for `None` and its hint, for a parameter that may be given `None`.
    none: Option<(String, String)>,
}

#[derive(Debug, Clone)]
struct EntryWords {
    name: String,
    hint: String,
    head: Option<String>,
    parameters: BTreeMap<String, ParameterWords>,
}

#[derive(Debug, Clone)]
struct DtypesWords {
    name: String,
    hint: String,
}

/// A word a step's summary is written with. A language file gives each as a
/// template in its `summary` table, under [`key`](Self::key), with the
/// placeholders it is filled at, [`placeholders`](Self::placeholders), written `{name}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SummaryWord {
    /// What a list of no columns is called.
    NoColumns,
    /// A list of more columns than are named, by how many there are.
    Columns,
    /// A list of more tables than are named, by how many there are.
    Tables,
    /// What a sort orders by.
    SortedBy,
    /// What a grouping groups by.
    GroupedBy,
    /// A join: the table, and the columns that are matched.
    JoinedOn,
    /// A merge of sorted tables: the table, and the key.
    MergedBy,
    /// A pivot: the column whose values become columns.
    PivotedOn,
    /// One rename: the name it was and the name it becomes.
    Renamed,
    /// A cast of one dtype for every column: the dtype.
    EveryColumn,
    /// A comparison: the column, the sign and the value.
    Compared,
    /// A column that is not picked yet.
    Column,
    /// A new name that is not picked yet.
    Name,
    /// A value that is not picked yet.
    Value,
    /// A condition that is not picked yet.
    Condition,
    /// Conditions that must all hold, by how many there are.
    AllOf,
    /// What stands for an expression or a value computed by an expression.
    Worked,
    /// The sign of a test for equal.
    Equal,
    /// The sign of a test for not equal.
    NotEqual,
    /// The sign of a test for greater.
    Greater,
    /// The sign of a test for at least.
    AtLeast,
    /// The sign of a test for less.
    Less,
    /// What stands between the names of a list.
    Separator,
    /// The sign of a test for at most.
    AtMost,
}

impl SummaryWord {
    /// Every word, in the order a language file lists them.
    pub const ALL: [Self; 24] = [
        Self::NoColumns,
        Self::Columns,
        Self::Tables,
        Self::SortedBy,
        Self::GroupedBy,
        Self::JoinedOn,
        Self::MergedBy,
        Self::PivotedOn,
        Self::Renamed,
        Self::EveryColumn,
        Self::Compared,
        Self::Column,
        Self::Name,
        Self::Value,
        Self::Condition,
        Self::AllOf,
        Self::Worked,
        Self::Equal,
        Self::NotEqual,
        Self::Greater,
        Self::AtLeast,
        Self::Less,
        Self::AtMost,
        Self::Separator,
    ];

    /// The key the language files give the word under.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::NoColumns => "no_columns",
            Self::Columns => "columns",
            Self::Tables => "tables",
            Self::SortedBy => "sorted_by",
            Self::GroupedBy => "grouped_by",
            Self::JoinedOn => "joined_on",
            Self::MergedBy => "merged_by",
            Self::PivotedOn => "pivoted_on",
            Self::Renamed => "renamed",
            Self::EveryColumn => "every_column",
            Self::Compared => "compared",
            Self::Column => "column",
            Self::Name => "name",
            Self::Value => "value",
            Self::Condition => "condition",
            Self::AllOf => "all_of",
            Self::Worked => "worked",
            Self::Equal => "equal",
            Self::NotEqual => "not_equal",
            Self::Greater => "greater",
            Self::AtLeast => "at_least",
            Self::Less => "less",
            Self::AtMost => "at_most",
            Self::Separator => "separator",
        }
    }

    /// The placeholders the word's template is filled at, as `{name}` in it.
    #[must_use]
    pub const fn placeholders(self) -> &'static [&'static str] {
        match self {
            Self::Columns | Self::Tables | Self::AllOf => &["count"],
            Self::SortedBy | Self::GroupedBy => &["columns"],
            Self::JoinedOn | Self::MergedBy => &["table", "columns"],
            Self::PivotedOn => &["column"],
            Self::Renamed => &["from", "to"],
            Self::EveryColumn => &["dtype"],
            Self::Compared => &["column", "sign", "value"],
            Self::NoColumns
            | Self::Column
            | Self::Name
            | Self::Value
            | Self::Condition
            | Self::Worked
            | Self::Equal
            | Self::NotEqual
            | Self::Greater
            | Self::AtLeast
            | Self::Less
            | Self::AtMost
            | Self::Separator => &[],
        }
    }
}

/// A summary phrase: a [`SummaryWord`] with what fills each of its
/// placeholders. A placeholder is a field of the variant, so none can be
/// misspelled, left out or given to a word that does not have it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SummaryPhrase<'a> {
    /// See [`SummaryWord::NoColumns`].
    NoColumns,
    /// See [`SummaryWord::Columns`].
    Columns {
        /// How many columns there are.
        count: usize,
    },
    /// See [`SummaryWord::Tables`].
    Tables {
        /// How many tables there are.
        count: usize,
    },
    /// See [`SummaryWord::SortedBy`].
    SortedBy {
        /// The columns, already listed.
        columns: &'a str,
    },
    /// See [`SummaryWord::GroupedBy`].
    GroupedBy {
        /// The columns, already listed.
        columns: &'a str,
    },
    /// See [`SummaryWord::JoinedOn`].
    JoinedOn {
        /// The table that is joined.
        table: &'a str,
        /// The columns that are matched, already listed.
        columns: &'a str,
    },
    /// See [`SummaryWord::MergedBy`].
    MergedBy {
        /// The table that is merged.
        table: &'a str,
        /// The key columns, already listed.
        columns: &'a str,
    },
    /// See [`SummaryWord::PivotedOn`].
    PivotedOn {
        /// The column whose values become columns.
        column: &'a str,
    },
    /// See [`SummaryWord::Renamed`].
    Renamed {
        /// The name it was.
        from: &'a str,
        /// The name it becomes.
        to: &'a str,
    },
    /// See [`SummaryWord::EveryColumn`].
    EveryColumn {
        /// The dtype every column is cast to.
        dtype: &'a str,
    },
    /// See [`SummaryWord::Compared`].
    Compared {
        /// The column.
        column: &'a str,
        /// The sign, written.
        sign: &'a str,
        /// The value.
        value: &'a str,
    },
    /// See [`SummaryWord::Column`].
    Column,
    /// See [`SummaryWord::Name`].
    Name,
    /// See [`SummaryWord::Value`].
    Value,
    /// See [`SummaryWord::Condition`].
    Condition,
    /// See [`SummaryWord::AllOf`].
    AllOf {
        /// How many conditions.
        count: usize,
    },
    /// See [`SummaryWord::Worked`].
    Worked,
    /// See [`SummaryWord::Equal`].
    Equal,
    /// See [`SummaryWord::NotEqual`].
    NotEqual,
    /// See [`SummaryWord::Greater`].
    Greater,
    /// See [`SummaryWord::AtLeast`].
    AtLeast,
    /// See [`SummaryWord::Less`].
    Less,
    /// See [`SummaryWord::AtMost`].
    AtMost,
    /// See [`SummaryWord::Separator`].
    Separator,
}

impl SummaryPhrase<'_> {
    /// The word of the language file the phrase is written from.
    #[must_use]
    pub const fn word(self) -> SummaryWord {
        match self {
            Self::NoColumns => SummaryWord::NoColumns,
            Self::Columns { .. } => SummaryWord::Columns,
            Self::Tables { .. } => SummaryWord::Tables,
            Self::SortedBy { .. } => SummaryWord::SortedBy,
            Self::GroupedBy { .. } => SummaryWord::GroupedBy,
            Self::JoinedOn { .. } => SummaryWord::JoinedOn,
            Self::MergedBy { .. } => SummaryWord::MergedBy,
            Self::PivotedOn { .. } => SummaryWord::PivotedOn,
            Self::Renamed { .. } => SummaryWord::Renamed,
            Self::EveryColumn { .. } => SummaryWord::EveryColumn,
            Self::Compared { .. } => SummaryWord::Compared,
            Self::Column => SummaryWord::Column,
            Self::Name => SummaryWord::Name,
            Self::Value => SummaryWord::Value,
            Self::Condition => SummaryWord::Condition,
            Self::AllOf { .. } => SummaryWord::AllOf,
            Self::Worked => SummaryWord::Worked,
            Self::Equal => SummaryWord::Equal,
            Self::NotEqual => SummaryWord::NotEqual,
            Self::Greater => SummaryWord::Greater,
            Self::AtLeast => SummaryWord::AtLeast,
            Self::Less => SummaryWord::Less,
            Self::AtMost => SummaryWord::AtMost,
            Self::Separator => SummaryWord::Separator,
        }
    }

    /// What fills each placeholder of the word's template, by the placeholder's name.
    pub(super) fn fill(self) -> Vec<(&'static str, String)> {
        match self {
            Self::Columns { count } | Self::Tables { count } | Self::AllOf { count } => {
                vec![("count", count.to_string())]
            }
            Self::SortedBy { columns } | Self::GroupedBy { columns } => {
                vec![("columns", columns.to_owned())]
            }
            Self::JoinedOn { table, columns } | Self::MergedBy { table, columns } => {
                vec![("table", table.to_owned()), ("columns", columns.to_owned())]
            }
            Self::PivotedOn { column } => vec![("column", column.to_owned())],
            Self::EveryColumn { dtype } => vec![("dtype", (*dtype).to_owned())],
            Self::Renamed { from, to } => {
                vec![("from", from.to_owned()), ("to", to.to_owned())]
            }
            Self::Compared {
                column,
                sign,
                value,
            } => vec![
                ("column", column.to_owned()),
                ("sign", sign.to_owned()),
                ("value", value.to_owned()),
            ],
            Self::NoColumns
            | Self::Column
            | Self::Name
            | Self::Value
            | Self::Condition
            | Self::Worked
            | Self::Equal
            | Self::NotEqual
            | Self::Greater
            | Self::AtLeast
            | Self::Less
            | Self::AtMost
            | Self::Separator => Vec::new(),
        }
    }
}

/// `template` with each placeholder written `{name}` replaced by what `fill`
/// gives for it, in one pass over the template, so that what fills a
/// placeholder is never itself filled. A placeholder `fill` does not give is
/// left as it is written.
fn filled(template: &str, fill: &[(&str, String)]) -> String {
    let mut text = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        text.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            text.push('{');
            rest = after;
            continue;
        };
        let placeholder = &after[..close];
        match fill.iter().find(|(name, _)| *name == placeholder) {
            Some((_, value)) => text.push_str(value),
            None => {
                text.push('{');
                text.push_str(placeholder);
                text.push('}');
            }
        }
        rest = &after[close + 1..];
    }
    text.push_str(rest);
    text
}

/// The placeholders written `{name}` in `template`, in the order they appear.
fn placeholders_in(template: &str) -> Vec<&str> {
    let mut placeholders = Vec::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else { break };
        placeholders.push(&after[..close]);
        rest = &after[close + 1..];
    }
    placeholders
}

/// The words of one language.
#[derive(Debug, Clone)]
pub struct Words {
    changed: Vec<String>,
    families: BTreeMap<String, String>,
    dtypes: BTreeMap<String, DtypesWords>,
    entries: BTreeMap<String, EntryWords>,
    summary: BTreeMap<SummaryWord, String>,
}

/// The English words, from `en.toml`.
///
/// # Panics
///
/// Never in a built program: a test reads the file the same way.
#[must_use]
pub fn english() -> &'static Words {
    static ENGLISH: OnceLock<Words> = OnceLock::new();
    ENGLISH
        .get_or_init(|| Words::parse(include_str!("en.toml")).expect("en.toml is a language file"))
}

impl Words {
    /// Reads a language file.
    ///
    /// # Errors
    ///
    /// When the source is not TOML, lacks a word every file gives, holds a
    /// value of the wrong type, or holds a key no language file has.
    pub fn parse(source: &str) -> Result<Self, WordsError> {
        let root: Table = source
            .parse()
            .map_err(|error: toml::de::Error| WordsError::Syntax(error.to_string()))?;
        only(
            &root,
            &["changed", "families", "dtypes", "entries", "summary"],
            "",
        )?;
        let changed = match root.get("changed") {
            None => Vec::new(),
            Some(value) => array_of_strings(value, "changed")?,
        };
        Ok(Self {
            changed,
            families: section(&root, "", "families", |path, table| {
                only(table, &["title"], path)?;
                string(table, "title", path)
            })?,
            dtypes: section(&root, "", "dtypes", |path, table| {
                only(table, &["name", "hint"], path)?;
                Ok(DtypesWords {
                    name: string(table, "name", path)?,
                    hint: string(table, "hint", path)?,
                })
            })?,
            entries: section(&root, "", "entries", entry_words)?,
            summary: summary_words(&root)?,
        })
    }

    /// Names deliberately shown differently from Polars' own: an entry
    /// identifier, `identifier#parameter` or `identifier#parameter#word`.
    #[must_use]
    pub fn changed(&self) -> &[String] {
        &self.changed
    }

    fn entry(&self, id: EntryId) -> Option<&EntryWords> {
        self.entries.get(id.as_str())
    }

    fn parameter(&self, id: EntryId, parameter: &str) -> Option<&ParameterWords> {
        self.entry(id)?.parameters.get(parameter)
    }

    /// The shown name of an entry, such as `shift` or `dt.offset_by`.
    #[must_use]
    pub fn entry_name(&self, id: EntryId) -> Option<&str> {
        self.entry(id).map(|entry| entry.name.as_str())
    }

    /// The short plain description of an entry.
    #[must_use]
    pub fn entry_hint(&self, id: EntryId) -> Option<&str> {
        self.entry(id).map(|entry| entry.hint.as_str())
    }

    /// The plain head of a frame step, such as "Add column". Only frame
    /// steps have one.
    #[must_use]
    pub fn entry_head(&self, id: EntryId) -> Option<&str> {
        self.entry(id)?.head.as_deref()
    }

    /// The shown name of an entry's parameter.
    #[must_use]
    pub fn parameter_name(&self, id: EntryId, parameter: &str) -> Option<&str> {
        self.parameter(id, parameter)
            .map(|parameter| parameter.name.as_str())
    }

    /// The hint of an entry's parameter, shown beside its name as a note.
    #[must_use]
    pub fn parameter_hint(&self, id: EntryId, parameter: &str) -> Option<&str> {
        self.parameter(id, parameter)
            .map(|parameter| parameter.hint.as_str())
    }

    /// The word for `None` and its hint, for an entry's parameter that may be given `None`, as
    /// the time zone of `replace_time_zone` may: the time zone is then removed.
    #[must_use]
    pub fn parameter_none(&self, id: EntryId, parameter: &str) -> Option<(&str, &str)> {
        self.parameter(id, parameter)?
            .none
            .as_ref()
            .map(|(word, hint)| (word.as_str(), hint.as_str()))
    }

    /// The shown word for one choice word of an entry's parameter.
    #[must_use]
    pub fn choice_word(&self, id: EntryId, parameter: &str, word: &str) -> Option<&str> {
        self.parameter(id, parameter)?
            .choices
            .get(word)
            .map(String::as_str)
    }

    /// The summary `phrase` in this language: its word's template with each
    /// placeholder filled once. A file with no summary table gives the empty
    /// string.
    #[must_use]
    pub fn say(&self, phrase: SummaryPhrase<'_>) -> String {
        self.summary
            .get(&phrase.word())
            .map_or_else(String::new, |template| filled(template, &phrase.fill()))
    }

    /// The sign the language file gives `comparison`: a phrase of no placeholders, so what its
    /// template says. `None` where the file gives none.
    #[must_use]
    pub fn sign(&self, comparison: Comparison) -> Option<&str> {
        self.summary
            .get(&comparison_phrase(comparison).word())
            .map(String::as_str)
    }

    /// The title of a family's group in a list.
    #[must_use]
    pub fn family_title(&self, family: Family) -> Option<&str> {
        self.families.get(family.key()).map(String::as_str)
    }

    /// The shown name of a group of dtypes.
    #[must_use]
    pub fn dtypes_name(&self, dtypes: Dtypes) -> Option<&str> {
        self.dtypes
            .get(dtypes.key())
            .map(|words| words.name.as_str())
    }

    /// The short description of a group of dtypes.
    #[must_use]
    pub fn dtypes_hint(&self, dtypes: Dtypes) -> Option<&str> {
        self.dtypes
            .get(dtypes.key())
            .map(|words| words.hint.as_str())
    }

    /// Everything the file names, for checking it against the catalogue.
    #[cfg(test)]
    pub(super) fn named(&self) -> Named<'_> {
        Named {
            families: self.families.keys().map(String::as_str).collect(),
            dtypes: self.dtypes.keys().map(String::as_str).collect(),
            entries: self.entries.keys().map(String::as_str).collect(),
            parameters: self
                .entries
                .iter()
                .flat_map(|(id, entry)| {
                    entry
                        .parameters
                        .keys()
                        .map(move |parameter| (id.as_str(), parameter.as_str()))
                })
                .collect(),
            choices: self
                .entries
                .iter()
                .flat_map(|(id, entry)| {
                    entry.parameters.iter().flat_map(move |(parameter, words)| {
                        words
                            .choices
                            .keys()
                            .map(move |word| (id.as_str(), parameter.as_str(), word.as_str()))
                    })
                })
                .collect(),
        }
    }
}

/// The keys a language file names.
#[cfg(test)]
pub(super) struct Named<'a> {
    pub(super) families: Vec<&'a str>,
    pub(super) dtypes: Vec<&'a str>,
    pub(super) entries: Vec<&'a str>,
    pub(super) parameters: Vec<(&'a str, &'a str)>,
    pub(super) choices: Vec<(&'a str, &'a str, &'a str)>,
}

/// The `summary` table: every word of [`SummaryWord`], each a template that
/// holds the placeholders it is filled at and no others. A file with no table
/// gives no words, as a file with no `entries` gives no entry.
fn summary_words(root: &Table) -> Result<BTreeMap<SummaryWord, String>, WordsError> {
    let Some(value) = root.get("summary") else {
        return Ok(BTreeMap::new());
    };
    let table = as_table(value, "summary")?;
    only(table, &SummaryWord::ALL.map(SummaryWord::key), "summary")?;
    SummaryWord::ALL
        .into_iter()
        .map(|word| {
            let template = string(table, word.key(), "summary")?;
            let mut found = placeholders_in(&template);
            found.sort_unstable();
            let mut expected = word.placeholders().to_vec();
            expected.sort_unstable();
            if found != expected {
                return Err(WordsError::Placeholders {
                    path: join("summary", word.key()),
                    expected: word.placeholders(),
                });
            }
            Ok((word, template))
        })
        .collect()
}

fn join(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_owned()
    } else if !key
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        format!("{path}.\"{key}\"")
    } else {
        format!("{path}.{key}")
    }
}

fn only(table: &Table, keys: &[&str], path: &str) -> Result<(), WordsError> {
    match table.keys().find(|key| !keys.contains(&key.as_str())) {
        None => Ok(()),
        Some(key) => Err(WordsError::Unknown {
            path: join(path, key),
        }),
    }
}

fn as_table<'a>(value: &'a Value, path: &str) -> Result<&'a Table, WordsError> {
    value.as_table().ok_or_else(|| WordsError::WrongType {
        path: path.to_owned(),
        expected: "a table",
    })
}

fn as_string(value: &Value, path: &str) -> Result<String, WordsError> {
    value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| WordsError::WrongType {
            path: path.to_owned(),
            expected: "string",
        })
}

fn array_of_strings(value: &Value, path: &str) -> Result<Vec<String>, WordsError> {
    value
        .as_array()
        .ok_or_else(|| WordsError::WrongType {
            path: path.to_owned(),
            expected: "a list of strings",
        })?
        .iter()
        .map(|item| as_string(item, path))
        .collect()
}

fn string(table: &Table, key: &str, path: &str) -> Result<String, WordsError> {
    let path = join(path, key);
    as_string(
        table
            .get(key)
            .ok_or(WordsError::Missing { path: path.clone() })?,
        &path,
    )
}

/// The table at `key` of `parent`, which is at `base`, read entry by entry. A
/// missing table is an empty one.
fn section<T>(
    parent: &Table,
    base: &str,
    key: &str,
    read: impl Fn(&str, &Table) -> Result<T, WordsError>,
) -> Result<BTreeMap<String, T>, WordsError> {
    let Some(value) = parent.get(key) else {
        return Ok(BTreeMap::new());
    };
    let section_path = join(base, key);
    as_table(value, &section_path)?
        .iter()
        .map(|(name, value)| {
            let path = join(&section_path, name);
            Ok((name.clone(), read(&path, as_table(value, &path)?)?))
        })
        .collect()
}

fn entry_words(path: &str, table: &Table) -> Result<EntryWords, WordsError> {
    only(table, &["name", "hint", "head", "parameters"], path)?;
    let head = match table.get("head") {
        None => None,
        Some(value) => Some(as_string(value, &join(path, "head"))?),
    };
    Ok(EntryWords {
        name: string(table, "name", path)?,
        hint: string(table, "hint", path)?,
        head,
        parameters: section(table, path, "parameters", |parameter_path, table| {
            only(
                table,
                &["name", "hint", "choices", "none", "none_hint"],
                parameter_path,
            )?;
            let none = match (table.get("none"), table.get("none_hint")) {
                (None, None) => None,
                (Some(word), Some(hint)) => Some((
                    as_string(word, &join(parameter_path, "none"))?,
                    as_string(hint, &join(parameter_path, "none_hint"))?,
                )),
                (Some(_), None) => {
                    return Err(WordsError::Missing {
                        path: join(parameter_path, "none_hint"),
                    });
                }
                (None, Some(_)) => {
                    return Err(WordsError::Missing {
                        path: join(parameter_path, "none"),
                    });
                }
            };
            let choices = match table.get("choices") {
                None => BTreeMap::new(),
                Some(value) => {
                    let choices_path = join(parameter_path, "choices");
                    as_table(value, &choices_path)?
                        .iter()
                        .map(|(word, shown)| {
                            Ok((word.clone(), as_string(shown, &join(&choices_path, word))?))
                        })
                        .collect::<Result<_, WordsError>>()?
                }
            };
            Ok(ParameterWords {
                name: string(table, "name", parameter_path)?,
                hint: string(table, "hint", parameter_path)?,
                choices,
                none,
            })
        })?,
    })
}
