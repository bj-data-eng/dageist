//! The committed text of the tables of allowed combinations, read.
//!
//! The folder `api/catalogue/` holds one small file for each entry and table, in the folders
//! `dtypes/`, `contexts/` and `options/`, the table of counts in `counts.txt`, the lists of
//! classes and of contexts that those files name in `classes.txt` and the description of the form
//! in `format.txt`. A line of an entry's file names a set of classes or of contexts and one
//! outcome, so it stands for many combinations. This module reads the folder into its combinations,
//! one line of text for each, as `format.txt` describes them. The `tables` target of
//! `dageist-polars-fuzz` writes the files and reads them back with it.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

use super::context::Context;
use super::dtype::{CORE_NESTED, Representative};

/// The file that describes the form of the others.
pub const FORMAT_FILE: &str = "format.txt";

/// The file that lists the classes of each list that the head of a block may name, and the
/// contexts.
pub const CLASSES_FILE: &str = "classes.txt";

/// The file of the table of counts, which has one line for each combination.
pub const COUNTS_FILE: &str = "counts.txt";

/// What a set of classes writes for no class: the receiver of a root function or of a step, and the
/// argument of a call that is given none.
pub const NO_CLASS: &str = "-";

/// What stands in a template for the receiver's class as the tables write it.
pub const RECEIVER_PLACEHOLDER: &str = "{R}";
/// What stands in a template for the argument's class as the tables write it.
pub const ARGUMENT_PLACEHOLDER: &str = "{A}";
/// What stands in a template for the receiver's class as Polars' messages write it.
pub const RECEIVER_IN_POLARS_PLACEHOLDER: &str = "{r}";
/// What stands in a template for the argument's class as Polars' messages write it.
pub const ARGUMENT_IN_POLARS_PLACEHOLDER: &str = "{a}";

/// One of the four tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Table {
    /// The dtype table.
    Dtypes,
    /// The context table.
    Contexts,
    /// The option table.
    Options,
    /// The table of counts.
    Counts,
}

impl Table {
    /// Every table.
    pub const ALL: [Self; 4] = [Self::Dtypes, Self::Contexts, Self::Options, Self::Counts];

    /// The name of the table, and of the folder that holds the files of its entries.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Dtypes => "dtypes",
            Self::Contexts => "contexts",
            Self::Options => "options",
            Self::Counts => "counts",
        }
    }

    /// The path, in the folder of the tables, of the file that holds the lines of `entry`. The
    /// table of counts has one file, whatever the entry.
    #[must_use]
    pub fn file_of(self, entry: &str) -> String {
        match self {
            Self::Counts => COUNTS_FILE.to_owned(),
            table => format!("{}/{entry}.txt", table.name()),
        }
    }

    /// The table that the file `path` of the folder holds lines of, and the entry whose lines
    /// they are.
    fn of_file(path: &str) -> Option<(Self, &str)> {
        if path == COUNTS_FILE {
            return Some((Self::Counts, ""));
        }
        let (folder, name) = path.split_once('/')?;
        let entry = name.strip_suffix(".txt")?;
        let table = [Self::Dtypes, Self::Contexts, Self::Options]
            .into_iter()
            .find(|table| table.name() == folder)?;
        Some((table, entry))
    }
}

/// A file of the tables that does not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextError {
    /// The path of the file in the folder of the tables.
    pub file: String,
    /// The number of the line in the file.
    pub line: usize,
    /// What the line lacks.
    pub problem: String,
}

impl fmt::Display for TextError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "api/catalogue/{}, line {}: {}",
            self.file, self.line, self.problem
        )
    }
}

impl std::error::Error for TextError {}

/// The name of a class in a set of classes: its name in the tables without its parameters, which
/// holds no space, such as `Int64`, `DatetimeZoned` and `List(Decimal)`.
#[must_use]
pub fn short_name(class: Representative) -> String {
    match class {
        Representative::Datetime => "Datetime".to_owned(),
        Representative::DatetimeZoned => "DatetimeZoned".to_owned(),
        Representative::Duration => "Duration".to_owned(),
        Representative::Decimal => "Decimal".to_owned(),
        Representative::Struct => "Struct".to_owned(),
        Representative::List(inner) => format!("List({})", short_name(inner.class())),
        Representative::Array(inner) => format!("Array({})", short_name(inner.class())),
        scalar => scalar.name().to_owned(),
    }
}

/// The name of a class as Polars' messages write the dtype it was measured on, such as `i64`.
#[must_use]
pub fn name_in_polars(class: Representative) -> String {
    class.example_dtype().to_string()
}

/// The position of a class in [`Representative::ALL`], with [`NO_CLASS`] before every class: the
/// order in which a set names its classes.
#[must_use]
pub fn class_order(class: Option<Representative>) -> usize {
    class.map_or(0, |class| {
        1 + Representative::ALL
            .iter()
            .position(|other| *other == class)
            .expect("every class is one of the classes")
    })
}

/// What the folder records of the sets that its files name: the lists of classes that the head of
/// a block may name, each by its name and in the order of the classes, and the contexts.
///
/// The folder records them in [`CLASSES_FILE`], so that its files say the same combinations
/// whatever the catalogue measures when they are read. A new class or context joins a list there,
/// and changes no head of a block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lists {
    classes: Vec<(String, Vec<Representative>)>,
    contexts: Vec<String>,
}

/// The name of the list of every class, which a set over no other list is read from.
const EVERY_CLASS: &str = "all";

/// The name of the line that lists the contexts.
const CONTEXTS: &str = "contexts";

impl Lists {
    /// The lists as the catalogue measures now: of the classes `measured`, those a method is
    /// measured on, `measured+core`, those and the lists and arrays of the core inner dtypes, and
    /// `all`; and every context.
    #[must_use]
    pub fn of_the_catalogue() -> Self {
        let ordered = |name: &str, mut classes: Vec<Representative>| {
            classes.sort_by_key(|class| class_order(Some(*class)));
            (name.to_owned(), classes)
        };
        let core = Representative::MEASURED
            .into_iter()
            .chain(CORE_NESTED)
            .collect();
        Self {
            classes: vec![
                ordered("measured", Representative::MEASURED.to_vec()),
                ordered("measured+core", core),
                ordered(EVERY_CLASS, Representative::ALL.to_vec()),
            ],
            contexts: Context::all().iter().map(Context::name).collect(),
        }
    }

    /// Each list of classes, by its name.
    pub fn class_lists(&self) -> impl Iterator<Item = (&str, &[Representative])> {
        self.classes
            .iter()
            .map(|(name, classes)| (name.as_str(), classes.as_slice()))
    }

    /// The classes of the list `name`, if there is one.
    #[must_use]
    pub fn classes(&self, name: &str) -> Option<&[Representative]> {
        self.class_lists()
            .find(|(held, _)| *held == name)
            .map(|(_, classes)| classes)
    }

    /// The names of the contexts, in their order.
    #[must_use]
    pub fn contexts(&self) -> &[String] {
        &self.contexts
    }

    /// The text of [`CLASSES_FILE`] that records these lists.
    #[must_use]
    pub fn render(&self) -> String {
        let mut text = format!(
            "# The lists of classes and of contexts that the blocks of the files name: {FORMAT_FILE}.\n"
        );
        for (name, classes) in self.class_lists() {
            let classes: Vec<String> = classes.iter().copied().map(short_name).collect();
            text.push_str(&format!("{name} = {}\n", classes.join(" ")));
        }
        text.push_str(&format!("{CONTEXTS} = {}\n", self.contexts.join("; ")));
        text
    }

    /// The lists that the text of [`CLASSES_FILE`] records, as far as it reads: a line that is
    /// not of the form and a name that is no class are left out and added to `unread`.
    fn read(text: &str, unread: &mut Vec<TextError>) -> Self {
        let named: Vec<(String, Representative)> = Representative::ALL
            .into_iter()
            .map(|class| (short_name(class), class))
            .collect();
        let mut lists = Self {
            classes: Vec::new(),
            contexts: Vec::new(),
        };
        for (at, line) in held_lines(text) {
            let mut problem = |problem: String| {
                unread.push(TextError {
                    file: CLASSES_FILE.to_owned(),
                    line: at,
                    problem,
                });
            };
            let Some((name, held)) = line.split_once(" = ") else {
                problem("expected a name, ` = ` and what it lists".to_owned());
                continue;
            };
            if name == CONTEXTS {
                lists.contexts = held.split("; ").map(str::to_owned).collect();
                continue;
            }
            let mut classes = Vec::new();
            for word in held.split(' ') {
                match named.iter().find(|(held, _)| held == word) {
                    Some((_, class)) => classes.push(*class),
                    None => problem(format!("{word:?} is no class")),
                }
            }
            lists.classes.push((name.to_owned(), classes));
        }
        lists
    }
}

/// The lines of a file that hold something, each with its number: those that are neither empty
/// nor a comment.
fn held_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.is_empty() && !line.starts_with('#'))
        .map(|(at, line)| (at + 1, line))
}

/// The names that stand for several classes in a set, each with its classes, those of the most
/// classes first. A name stands for those of its classes that the list of its block holds.
#[must_use]
pub fn class_groups() -> Vec<(String, Vec<Representative>)> {
    let named = |name: String, accepts: &dyn Fn(Representative) -> bool| {
        let classes: Vec<Representative> = Representative::ALL
            .into_iter()
            .filter(|class| accepts(*class))
            .collect();
        (name, classes)
    };
    // The integers of one sign and the floats are written as a stem and a width.
    let of_stem = |class: Representative, stem: &str| {
        class
            .name()
            .strip_prefix(stem)
            .is_some_and(|width| !width.is_empty() && width.bytes().all(|b| b.is_ascii_digit()))
    };
    let mut groups = Vec::new();
    for stem in ["Int", "UInt", "Float"] {
        groups.push(named(format!("{stem}*"), &|class| of_stem(class, stem)));
        groups.push(named(
            format!("List({stem}*)"),
            &|class| matches!(class, Representative::List(inner) if of_stem(inner.class(), stem)),
        ));
        groups.push(named(
            format!("Array({stem}*)"),
            &|class| matches!(class, Representative::Array(inner) if of_stem(inner.class(), stem)),
        ));
    }
    groups.push(named("List(*)".to_owned(), &|class| {
        matches!(class, Representative::List(_))
    }));
    groups.push(named("Array(*)".to_owned(), &|class| {
        matches!(class, Representative::Array(_))
    }));
    groups.sort_by_key(|(_, classes)| std::cmp::Reverse(classes.len()));
    groups
}

/// The template `template` written for a receiver and an argument, each as the tables write its
/// class, or [`NO_CLASS`]. A placeholder of a class that the call has none of stays as it is.
#[must_use]
pub fn fill(
    template: &str,
    receiver: Option<Representative>,
    argument: Option<Representative>,
) -> String {
    if !template.contains('{') {
        return template.to_owned();
    }
    let mut text = template.to_owned();
    for (placeholder, in_polars, class) in [
        (
            RECEIVER_PLACEHOLDER,
            RECEIVER_IN_POLARS_PLACEHOLDER,
            receiver,
        ),
        (
            ARGUMENT_PLACEHOLDER,
            ARGUMENT_IN_POLARS_PLACEHOLDER,
            argument,
        ),
    ] {
        let Some(class) = class else { continue };
        if text.contains(placeholder) {
            text = text.replace(placeholder, class.name());
        }
        if text.contains(in_polars) {
            text = text.replace(in_polars, &name_in_polars(class));
        }
    }
    text
}

/// What the sets of an entry's file are read with.
///
/// A name that a set cannot hold is left out of the set and added to the `unknown` that the
/// reader of the set is given, so that the rest of the line is read.
struct Names<'a> {
    lists: &'a Lists,
    groups: Vec<(String, Vec<Representative>)>,
    /// Each name of a class of the folder, and of no class.
    classes: Vec<(String, Option<Representative>)>,
}

impl<'a> Names<'a> {
    fn new(lists: &'a Lists) -> Self {
        let every = lists.classes(EVERY_CLASS).unwrap_or_default();
        let classes = std::iter::once((NO_CLASS.to_owned(), None))
            .chain(every.iter().map(|&class| (short_name(class), Some(class))))
            .collect();
        Self {
            lists,
            groups: class_groups(),
            classes,
        }
    }

    /// The classes a set names, of those of `universe`: `*` for all of them, `* - ` for all but
    /// those that follow, and otherwise the names of classes and of groups, a space between two.
    fn set(
        &self,
        text: &str,
        universe: &[Option<Representative>],
        unknown: &mut Vec<String>,
    ) -> Vec<Option<Representative>> {
        if text == "*" {
            return universe.to_vec();
        }
        let (but, text) = match text.strip_prefix("* - ") {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        let mut named = Vec::new();
        for word in text.split(' ') {
            if let Some((_, group)) = self.groups.iter().find(|(name, _)| name == word) {
                named.extend(
                    universe
                        .iter()
                        .copied()
                        .filter(|class| class.is_some_and(|class| group.contains(&class))),
                );
                continue;
            }
            match self.classes.iter().find(|(name, _)| name == word) {
                None => unknown.push(format!("{word:?} is no class and no group of classes")),
                Some((_, class)) if !universe.contains(class) => {
                    unknown.push(format!("{word:?} is not in the list of its block"));
                }
                Some((_, class)) => named.push(*class),
            }
        }
        if but {
            universe
                .iter()
                .copied()
                .filter(|class| !named.contains(class))
                .collect()
        } else {
            named
        }
    }

    /// The list of classes that the head of a block names: `-`, one of the lists of the folder,
    /// with `-, ` before it where the block has lines with no class too, or else a set of the
    /// classes.
    fn universe(&self, text: &str, unknown: &mut Vec<String>) -> Vec<Option<Representative>> {
        let (none, rest) = match text.strip_prefix("-, ") {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        if let Some(classes) = self.lists.classes(rest) {
            let none = none.then_some(None);
            return none
                .into_iter()
                .chain(classes.iter().copied().map(Some))
                .collect();
        }
        let every: Vec<Option<Representative>> =
            self.classes.iter().map(|(_, class)| *class).collect();
        self.set(text, &every, unknown)
    }
}

/// The contexts a set names, of those of `universe`, with `; ` between two names. A name that is
/// not of the universe is left out and added to `unknown`.
fn contexts_of<'a>(text: &'a str, universe: &[&'a str], unknown: &mut Vec<String>) -> Vec<&'a str> {
    if text == "*" {
        return universe.to_vec();
    }
    let (but, text) = match text.strip_prefix("* - ") {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (named, others): (Vec<&str>, Vec<&str>) =
        text.split("; ").partition(|name| universe.contains(name));
    unknown.extend(
        others
            .into_iter()
            .map(|name| format!("{name:?} is not a context of its block")),
    );
    if but {
        universe
            .iter()
            .copied()
            .filter(|name| !named.contains(name))
            .collect()
    } else {
        named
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

fn written(class: Option<Representative>) -> &'static str {
    class.map_or(NO_CLASS, Representative::name)
}

/// The block of an entry's file that the lines after its head belong to.
enum Block<'a> {
    Dtypes {
        parameter: &'a str,
        receivers: Vec<Option<Representative>>,
        arguments: Vec<Option<Representative>>,
    },
    Contexts {
        entry: &'a str,
        receiver: &'a str,
        argument: &'a str,
        contexts: Vec<&'a str>,
    },
    Options {
        receivers: Vec<Option<Representative>>,
    },
}

/// The head of a block, which follows `= `.
fn head<'a>(
    table: Table,
    entry: &str,
    text: &'a str,
    names: &Names<'a>,
    unknown: &mut Vec<String>,
) -> Result<Block<'a>, String> {
    Ok(match table {
        Table::Dtypes => {
            let fields = fields(text, 3)?;
            Block::Dtypes {
                parameter: fields[0],
                receivers: names.universe(fields[1], unknown),
                arguments: names.universe(fields[2], unknown),
            }
        }
        Table::Contexts => {
            let fields = fields(text, 4)?;
            let form = fields[0]
                .strip_prefix(entry)
                .filter(|form| form.is_empty() || form.starts_with('['));
            if form.is_none() {
                return Err(format!("{:?} is not a form of {entry}", fields[0]));
            }
            let every: Vec<&str> = names.lists.contexts().iter().map(String::as_str).collect();
            if every.is_empty() {
                return Err(format!("{CLASSES_FILE} lists no contexts"));
            }
            Block::Contexts {
                entry: fields[0],
                receiver: fields[1],
                argument: fields[2],
                contexts: contexts_of(fields[3], &every, unknown),
            }
        }
        Table::Options => Block::Options {
            receivers: names.universe(text, unknown),
        },
        Table::Counts => return Err("the table of counts has no blocks".to_owned()),
    })
}

/// Adds the combinations that the line `line` of the block `block` stands for.
fn expand(
    entry: &str,
    block: &Block<'_>,
    line: &str,
    names: &Names<'_>,
    unknown: &mut Vec<String>,
    mut add: impl FnMut(String),
) -> Result<(), String> {
    match block {
        Block::Dtypes {
            parameter,
            receivers,
            arguments,
        } => {
            let fields = fields(line, 3)?;
            let arguments = names.set(fields[1], arguments, unknown);
            for receiver in names.set(fields[0], receivers, unknown) {
                for &argument in &arguments {
                    add(format!(
                        "{entry} | {parameter} | {} | {} | {}",
                        written(receiver),
                        written(argument),
                        fill(fields[2], receiver, argument)
                    ));
                }
            }
        }
        Block::Contexts {
            entry,
            receiver,
            argument,
            contexts,
        } => {
            let fields = fields(line, 4)?;
            let ends: &[&str] = match fields[1] {
                "continues" => &["continues"],
                "ends" => &["ends"],
                "both" => &["continues", "ends"],
                other => return Err(format!("{other:?} is not continues, ends or both")),
            };
            for context in contexts_of(fields[0], contexts, unknown) {
                for end in ends {
                    add(format!(
                        "{entry} | {context} | {end} | {receiver} | {argument} | {} | {}",
                        fields[2], fields[3]
                    ));
                }
            }
        }
        Block::Options { receivers } => {
            let fields = fields(line, 3)?;
            for receiver in names.set(fields[0], receivers, unknown) {
                add(format!(
                    "{entry} | {} | {} | {}",
                    written(receiver),
                    fields[1],
                    fill(fields[2], receiver, None)
                ));
            }
        }
    }
    Ok(())
}

/// The combinations that the file `path`, a file of the entry `entry` or the table of counts,
/// holds in its text `text`, as far as it reads: one line of text for each, with the number of the
/// line of the file that holds it.
///
/// What does not read is added to `unread`: a name that a set cannot hold, which leaves the rest of
/// its line, a line that is not of the form, and a head that is not, with its block.
fn file_lines(
    names: &Names<'_>,
    table: Table,
    entry: &str,
    path: &str,
    text: &str,
    unread: &mut Vec<TextError>,
) -> Vec<(usize, String)> {
    let mut combinations = Vec::new();
    if table == Table::Counts {
        combinations.extend(held_lines(text).map(|(at, line)| (at, line.to_owned())));
        return combinations;
    }
    let mut unknown = Vec::new();
    // Whether a head has been seen, and the block it heads where it reads.
    let mut block: Option<Option<Block<'_>>> = None;
    for (at, line) in held_lines(text) {
        let read = if let Some(text) = line.strip_prefix("= ") {
            let (held, read) = match head(table, entry, text, names, &mut unknown) {
                Ok(held) => (Some(held), Ok(())),
                Err(problem) => (None, Err(problem)),
            };
            block = Some(held);
            read
        } else {
            match &block {
                Some(Some(block)) => expand(entry, block, line, names, &mut unknown, |held| {
                    combinations.push((at, held));
                }),
                // The head of the block does not read, which is said at the head.
                Some(None) => Ok(()),
                None => Err("no head of a block is above this line".to_owned()),
            }
        };
        unread.extend(
            unknown
                .drain(..)
                .chain(read.err())
                .map(|problem| TextError {
                    file: path.to_owned(),
                    line: at,
                    problem,
                }),
        );
    }
    combinations
}

/// A combination that a file of the tables holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Combination<'a> {
    /// The table it is of.
    pub table: Table,
    /// The path of the file in the folder of the tables.
    pub file: &'a str,
    /// The number of the line of the file that holds it.
    pub line: usize,
    /// Its line of text, with the fields that `format.txt` gives for its table.
    pub text: String,
}

/// What the files of the folder of the tables hold, as far as they read.
#[derive(Debug)]
pub struct Reading<'a> {
    /// The combinations that read, in the order of the files and of their lines.
    pub combinations: Vec<Combination<'a>>,
    /// Each place of the files that does not read, in the order in which they were met.
    pub unread: Vec<TextError>,
}

/// Reads the files of the folder of the tables, `files` by their path in the folder, as far as
/// they read. A refresh of the tables reads the committed files so, to compare each combination
/// that still reads.
///
/// The description of the form and the lists of classes and contexts hold no combination. Where
/// the file of the lists is missing, the sets are read with those that the catalogue measures now,
/// and the file is named as unread.
#[must_use]
pub fn read(files: &BTreeMap<String, String>) -> Reading<'_> {
    let mut unread = Vec::new();
    let lists = match files.get(CLASSES_FILE) {
        Some(text) => Lists::read(text, &mut unread),
        None => {
            if files
                .keys()
                .filter_map(|path| Table::of_file(path))
                .any(|(table, _)| table != Table::Counts)
            {
                unread.push(TextError {
                    file: CLASSES_FILE.to_owned(),
                    line: 1,
                    problem: "the file is missing, so the sets are read with the lists that the \
                              catalogue measures now"
                        .to_owned(),
                });
            }
            Lists::of_the_catalogue()
        }
    };
    let names = Names::new(&lists);
    let mut combinations = Vec::new();
    for (path, text) in files {
        let problem = |line: usize, problem: &str| TextError {
            file: path.clone(),
            line,
            problem: problem.to_owned(),
        };
        if path == CLASSES_FILE {
            continue;
        }
        if path == FORMAT_FILE {
            unread.extend(
                held_lines(text)
                    .next()
                    .map(|(at, _)| problem(at, "a description holds comments only")),
            );
            continue;
        }
        let Some((table, entry)) = Table::of_file(path) else {
            unread.push(problem(1, "this is no file of the tables"));
            continue;
        };
        let lines = file_lines(&names, table, entry, path, text, &mut unread);
        combinations.extend(lines.into_iter().map(|(line, text)| Combination {
            table,
            file: path,
            line,
            text,
        }));
    }
    Reading {
        combinations,
        unread,
    }
}

/// The combinations that the files of the folder of the tables hold, `files` by their path in the
/// folder, in the order of the files and of their lines, where every file reads.
///
/// # Errors
///
/// The file and the line of the first place that is not of the form.
pub fn combinations(files: &BTreeMap<String, String>) -> Result<Vec<Combination<'_>>, TextError> {
    let reading = read(files);
    match reading.unread.into_iter().next() {
        Some(error) => Err(error),
        None => Ok(reading.combinations),
    }
}

/// The text of each file of the folder `folder` of the tables, by its path in the folder with `/`
/// between its parts. A name that starts with a full stop is left out, as the file that macOS
/// keeps in a folder is.
///
/// # Errors
///
/// A file or a folder that cannot be read, or whose name or text is not UTF-8.
pub fn read_folder(folder: &Path) -> io::Result<BTreeMap<String, String>> {
    fn walk(folder: &Path, prefix: &str, files: &mut BTreeMap<String, String>) -> io::Result<()> {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let name = entry.file_name().into_string().map_err(|name| {
                io::Error::new(io::ErrorKind::InvalidData, format!("{name:?} is not UTF-8"))
            })?;
            if name.starts_with('.') {
                continue;
            }
            if entry.file_type()?.is_dir() {
                walk(&entry.path(), &format!("{prefix}{name}/"), files)?;
            } else {
                files.insert(format!("{prefix}{name}"), fs::read_to_string(entry.path())?);
            }
        }
        Ok(())
    }
    let mut files = BTreeMap::new();
    walk(folder, "", &mut files)?;
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::read as read_files;
    use super::*;

    /// A folder of the file `path` and the lists of classes that the catalogue measures.
    fn folder(path: &str, text: &str) -> BTreeMap<String, String> {
        let lists = Lists::of_the_catalogue().render();
        BTreeMap::from([
            (CLASSES_FILE.to_owned(), lists),
            (path.to_owned(), text.to_owned()),
        ])
    }

    fn read(path: &str, text: &str) -> Vec<String> {
        combinations(&folder(path, text))
            .expect("the text is of the form")
            .into_iter()
            .map(|combination| combination.text)
            .collect()
    }

    #[test]
    fn a_line_of_the_dtype_table_stands_for_each_receiver_beside_each_argument() {
        let text = "= by | -, measured | -\n\
                    Date Datetime | - | allowed {R} many\n\
                    Float32 | - | refused schema: no `{r}` here: {R}\n";
        assert_eq!(
            read("dtypes/Expr.abs.txt", text),
            [
                "Expr.abs | by | Date | - | allowed Date many",
                "Expr.abs | by | Datetime(us) | - | allowed Datetime(us) many",
                "Expr.abs | by | Float32 | - | refused schema: no `f32` here: Float32",
            ]
        );
    }

    #[test]
    fn a_placeholder_of_the_argument_is_the_argument_and_one_of_no_class_stays() {
        let text = "= other | -, measured | -, measured\n\
                    - | DatetimeZoned | refused rows: {a} is not {A}, {R} and {r}\n";
        assert_eq!(
            read("dtypes/polars.max_horizontal.txt", text),
            [
                "polars.max_horizontal | other | - | Datetime(us, UTC) | refused rows: \
                 datetime[\u{3bc}s, UTC] is not Datetime(us, UTC), {R} and {r}"
            ]
        );
    }

    /// The classes that a set names, of the list `universe`.
    fn named(universe: &str, set: &str) -> Vec<String> {
        let lists = Lists::of_the_catalogue();
        let names = Names::new(&lists);
        let mut unknown = Vec::new();
        let universe = names.universe(universe, &mut unknown);
        let named = names.set(set, &universe, &mut unknown);
        assert_eq!(unknown, Vec::<String>::new());
        named
            .into_iter()
            .map(|class| written(class).to_owned())
            .collect()
    }

    #[test]
    fn a_set_names_classes_groups_of_them_or_all_but_some() {
        assert_eq!(
            named("measured", "Float*"),
            ["Float16", "Float32", "Float64"]
        );
        assert_eq!(
            named("measured", "List(*) Null"),
            ["List(Int64)", "List(String)", "Null"]
        );
        assert_eq!(named("all", "List(Int*)").len(), 5);
        assert_eq!(named("measured+core", "Array(*)").len(), 10);
        assert_eq!(named("-", "*"), ["-"]);
        assert_eq!(named("-, measured", "- Int8"), ["-", "Int8"]);
        let rest = named("measured", "* - Int* UInt* Float* List(*) Array(*)");
        assert_eq!(
            rest,
            [
                "String",
                "Binary",
                "Categorical",
                "Enum",
                "Boolean",
                "Date",
                "Time",
                "Datetime(us)",
                "Datetime(us, UTC)",
                "Duration(us)",
                "Null",
                "Struct(x: Int64, y: String)",
                "Decimal(10, 2)",
            ]
        );
        assert_eq!(named("Int8 UInt8", "*"), ["Int8", "UInt8"]);
    }

    #[test]
    fn the_named_lists_are_the_classes_that_methods_are_measured_on() {
        let lists = Lists::of_the_catalogue();
        let measured = lists.classes("measured").expect("a list");
        assert_eq!(measured.len(), Representative::MEASURED.len());
        let core = lists.classes("measured+core").expect("a list");
        assert_eq!(core.len(), measured.len() + CORE_NESTED.len());
        assert_eq!(lists.classes("all"), Some(&Representative::ALL[..]));
        assert_eq!(lists.contexts().len(), Context::all().len());
        for class in Representative::ALL {
            assert!(!short_name(class).contains(' '), "{class:?}");
        }
        let mut unread = Vec::new();
        assert_eq!(Lists::read(&lists.render(), &mut unread), lists);
        assert_eq!(unread, []);
    }

    /// The lines of the combinations that read, and what does not read.
    fn as_far(files: &BTreeMap<String, String>) -> (Vec<String>, Vec<String>) {
        let reading = read_files(files);
        (
            reading
                .combinations
                .into_iter()
                .map(|combination| combination.text)
                .collect(),
            reading.unread.iter().map(TextError::to_string).collect(),
        )
    }

    fn folder_of(files: &[(&str, &str)]) -> BTreeMap<String, String> {
        files
            .iter()
            .map(|&(path, text)| (path.to_owned(), text.to_owned()))
            .collect()
    }

    /// The files say the same combinations where the catalogue measures more classes and
    /// contexts than their lists name, as it does between the change that adds one and the
    /// refresh.
    #[test]
    fn a_block_stands_for_the_classes_and_the_contexts_that_the_folder_lists() {
        let files = folder_of(&[
            (
                CLASSES_FILE,
                "measured = Int8 List(Int64)\nall = Int8 Int16 List(Int64)\n\
                 contexts = select; filter\n",
            ),
            (
                "contexts/Expr.abs.txt",
                "= Expr.abs | - | - | *\n* - filter | ends | - | allowed -\n\
                 * | continues | - | allowed -\n",
            ),
            (
                "dtypes/Expr.abs.txt",
                "= - | measured | -\n* | - | allowed {R} many\n= by | all | -\n\
                 * - List(*) | - | allowed -\n",
            ),
        ]);
        assert_eq!(
            combinations(&files).expect("the text is of the form").len(),
            7
        );
        assert_eq!(
            as_far(&files).0,
            [
                "Expr.abs | select | ends | - | - | - | allowed -",
                "Expr.abs | select | continues | - | - | - | allowed -",
                "Expr.abs | filter | continues | - | - | - | allowed -",
                "Expr.abs | - | Int8 | - | allowed Int8 many",
                "Expr.abs | - | List(Int64) | - | allowed List(Int64) many",
                "Expr.abs | by | Int8 | - | allowed -",
                "Expr.abs | by | Int16 | - | allowed -",
            ]
        );
    }

    /// A class that is removed from the catalogue is left out, and the rest of each line that
    /// names it reads.
    #[test]
    fn what_reads_beside_a_name_that_does_not_is_read_and_each_place_that_does_not_is_named() {
        let files = folder_of(&[
            (
                CLASSES_FILE,
                "measured = Int8 Int9 Int16\nall = Int8 Int9 Int16\ncontexts = select\n",
            ),
            (
                "dtypes/Expr.abs.txt",
                "= - | measured | -\nInt8 Int9 | - | allowed -\nInt16 | allowed -\n\
                 = by | -\n* | - | allowed -\n= on | measured | -\n* - Int9 | - | allowed -\n",
            ),
            (
                "options/Expr.abs.txt",
                "* | a=true | allowed -\n* | a=false | allowed -\n",
            ),
        ]);
        let (read, unread) = as_far(&files);
        assert_eq!(
            read,
            [
                "Expr.abs | - | Int8 | - | allowed -",
                "Expr.abs | on | Int8 | - | allowed -",
                "Expr.abs | on | Int16 | - | allowed -",
            ]
        );
        let at = |file: &str, line: usize, problem: &str| {
            format!("api/catalogue/{file}, line {line}: {problem}")
        };
        assert_eq!(
            unread,
            [
                at("classes.txt", 1, "\"Int9\" is no class"),
                at("classes.txt", 2, "\"Int9\" is no class"),
                at(
                    "dtypes/Expr.abs.txt",
                    2,
                    "\"Int9\" is no class and no group of classes"
                ),
                at(
                    "dtypes/Expr.abs.txt",
                    3,
                    "expected 3 fields separated by \" | \""
                ),
                at(
                    "dtypes/Expr.abs.txt",
                    4,
                    "expected 3 fields separated by \" | \""
                ),
                at(
                    "dtypes/Expr.abs.txt",
                    7,
                    "\"Int9\" is no class and no group of classes"
                ),
                at(
                    "options/Expr.abs.txt",
                    1,
                    "no head of a block is above this line"
                ),
                at(
                    "options/Expr.abs.txt",
                    2,
                    "no head of a block is above this line"
                ),
            ]
        );
        assert_eq!(
            combinations(&files).expect_err("a class is removed").line,
            1
        );
    }

    #[test]
    fn a_line_of_the_context_table_stands_for_each_context_and_end_it_names() {
        let text = "= Expr.fill_null[strategy=forward] | Int64 | - | *\n\
                    select; filter > condition.value | both | - | allowed Int64 many\n\
                    = Expr.fill_null | - | - | select; sort\n\
                    * - sort | ends | a-rule | refused schema: no | and no\n";
        assert_eq!(
            read("contexts/Expr.fill_null.txt", text),
            [
                "Expr.fill_null[strategy=forward] | select | continues | Int64 | - | - | allowed Int64 many",
                "Expr.fill_null[strategy=forward] | select | ends | Int64 | - | - | allowed Int64 many",
                "Expr.fill_null[strategy=forward] | filter > condition.value | continues | Int64 | - | - | allowed Int64 many",
                "Expr.fill_null[strategy=forward] | filter > condition.value | ends | Int64 | - | - | allowed Int64 many",
                "Expr.fill_null | select | ends | - | - | a-rule | refused schema: no | and no",
            ]
        );
    }

    #[test]
    fn a_line_of_the_option_table_stands_for_each_receiver_it_names() {
        assert_eq!(
            read(
                "options/Expr.cast.txt",
                "= measured\nInt8 Int16 | dtype=Array(Int64, 2), strict=true | refused rows: {r}\n"
            ),
            [
                "Expr.cast | Int8 | dtype=Array(Int64, 2), strict=true | refused rows: i8",
                "Expr.cast | Int16 | dtype=Array(Int64, 2), strict=true | refused rows: i16",
            ]
        );
        assert_eq!(
            read(
                "options/LazyFrame.sort.txt",
                "= -\n- | nulls_last=true | allowed -\n"
            ),
            ["LazyFrame.sort | - | nulls_last=true | allowed -"]
        );
    }

    #[test]
    fn the_table_of_counts_is_read_line_by_line_and_a_description_holds_no_line() {
        assert_eq!(
            read(COUNTS_FILE, "# a header\n\nselect | one | allowed -\n"),
            ["select | one | allowed -"]
        );
        assert_eq!(read(FORMAT_FILE, "# the form\n#\n"), Vec::<String>::new());
    }

    #[test]
    fn a_folder_without_its_lists_is_refused_and_still_read_with_those_of_the_catalogue() {
        let files = folder_of(&[("options/Expr.abs.txt", "= -\n- | a=true | allowed -\n")]);
        let named = "api/catalogue/classes.txt, line 1: the file is missing, so the sets are read \
                     with the lists that the catalogue measures now";
        assert_eq!(
            combinations(&files).expect_err("no lists").to_string(),
            named
        );
        let (read, unread) = as_far(&files);
        assert_eq!(read, ["Expr.abs | - | a=true | allowed -"]);
        assert_eq!(unread, [named]);
    }

    #[test]
    fn a_file_of_the_context_table_needs_the_list_of_contexts() {
        let files = folder_of(&[
            (CLASSES_FILE, "all = Int8\n"),
            ("contexts/Expr.abs.txt", "= Expr.abs | - | - | *\n"),
        ]);
        assert_eq!(
            combinations(&files).expect_err("no contexts").to_string(),
            "api/catalogue/contexts/Expr.abs.txt, line 1: classes.txt lists no contexts"
        );
    }

    #[test]
    fn a_text_that_is_not_of_the_form_is_refused_with_its_file_and_line() {
        let refused = |path: &str, text: &str| combinations(&folder(path, text)).expect_err(text);
        let error = refused(
            "dtypes/Expr.abs.txt",
            "= - | measured | -\nInt8 Int9 | - | allowed -\n",
        );
        assert_eq!(
            error.to_string(),
            "api/catalogue/dtypes/Expr.abs.txt, line 2: \"Int9\" is no class and no group of classes"
        );
        for (path, text, line) in [
            ("dtypes/Expr.abs.txt", "Int8 | - | allowed -\n", 1),
            (
                "dtypes/Expr.abs.txt",
                "= - | measured | -\n\nBinary List(Binary) | - | allowed -\n",
                3,
            ),
            ("dtypes/Expr.abs.txt", "= - | measured\n", 1),
            (
                "dtypes/Expr.abs.txt",
                "= - | measured | -\nInt8 | allowed -\n",
                2,
            ),
            (
                "contexts/Expr.abs.txt",
                "= Expr.abs | - | - | *\nselect | sometimes | - | allowed -\n",
                2,
            ),
            (
                "contexts/Expr.abs.txt",
                "= Expr.abs | - | - | *\nselects | ends | - | allowed -\n",
                2,
            ),
            (
                "contexts/Expr.abs.txt",
                "= Expr.abs | - | - | select\nfilter | ends | - | allowed -\n",
                2,
            ),
            ("contexts/Expr.abs.txt", "= Expr.add | - | - | *\n", 1),
            ("options/Expr.abs.txt", "= every\n", 1),
            (FORMAT_FILE, "# the form\nselect | one | allowed -\n", 2),
            ("dtypes.csv", "", 1),
            ("values/Expr.abs.txt", "", 1),
            (CLASSES_FILE, "measured Int8\n", 1),
            (CLASSES_FILE, "# the lists\nall = Int8 Int9\n", 2),
        ] {
            assert_eq!(refused(path, text).line, line, "{path} {text:?}");
        }
    }
}
