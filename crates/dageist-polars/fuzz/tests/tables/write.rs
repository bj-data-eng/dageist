//! The files of the tables, written from their combinations.
//!
//! `dageist_catalog::allowed::text_form` reads them, and `format.txt` of the folder describes
//! them. The same combinations always give the same bytes: each choice below depends on the
//! combinations alone, and every group and line is written in a fixed order.

use std::collections::{BTreeMap, BTreeSet};

use dageist_catalog::allowed::Representative;
use dageist_catalog::allowed::text_form::{
    self, ARGUMENT_IN_POLARS_PLACEHOLDER, ARGUMENT_PLACEHOLDER, Lists, NO_CLASS,
    RECEIVER_IN_POLARS_PLACEHOLDER, RECEIVER_PLACEHOLDER, Table, class_order, name_in_polars,
    short_name,
};

/// A receiver or an argument: a class, or none.
type Class = Option<Representative>;

/// The combinations of the four tables, one line of text each, with the fields that `format.txt`
/// gives for its table.
#[derive(Default)]
pub(super) struct Combinations {
    pub dtypes: Vec<String>,
    pub contexts: Vec<String>,
    pub options: Vec<String>,
    pub counts: Vec<String>,
}

impl Combinations {
    pub(super) fn of(&self, table: Table) -> &[String] {
        match table {
            Table::Dtypes => &self.dtypes,
            Table::Contexts => &self.contexts,
            Table::Options => &self.options,
            Table::Counts => &self.counts,
        }
    }

    fn of_mut(&mut self, table: Table) -> &mut Vec<String> {
        match table {
            Table::Dtypes => &mut self.dtypes,
            Table::Contexts => &mut self.contexts,
            Table::Options => &mut self.options,
            Table::Counts => &mut self.counts,
        }
    }

    /// The combinations that the files hold, each table sorted, or what the first file that does
    /// not read lacks.
    pub(super) fn read(files: &BTreeMap<String, String>) -> Result<Self, text_form::TextError> {
        Ok(Self::of_read(text_form::combinations(files)?))
    }

    /// The combinations `held`, each table sorted, a line that is held twice once.
    pub(super) fn of_read(held: Vec<text_form::Combination<'_>>) -> Self {
        let mut read = Self::default();
        for combination in held {
            read.of_mut(combination.table).push(combination.text);
        }
        read.sort();
        read
    }

    pub(super) fn sort(&mut self) {
        for table in Table::ALL {
            let lines = self.of_mut(table);
            lines.sort();
            lines.dedup();
        }
    }
}

/// The files that hold `combinations`, by their path in the folder, with `format` as the
/// description of their form.
///
/// # Panics
///
/// Where the files do not give the combinations back, as where a reason of Polars' holds a
/// placeholder of the templates.
pub(super) fn files(combinations: &Combinations, format: String) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    files.insert(text_form::FORMAT_FILE.to_owned(), format);
    let writer = Writer::new();
    files.insert(text_form::CLASSES_FILE.to_owned(), writer.lists.render());
    files.insert(
        text_form::COUNTS_FILE.to_owned(),
        text_of(sorted(combinations.counts.clone())),
    );
    for (entry, lines) in by_entry(&combinations.dtypes) {
        files.insert(Table::Dtypes.file_of(entry), writer.dtypes(&lines));
    }
    for (entry, lines) in by_entry(&combinations.contexts) {
        files.insert(Table::Contexts.file_of(entry), writer.contexts(&lines));
    }
    for (entry, lines) in by_entry(&combinations.options) {
        files.insert(Table::Options.file_of(entry), writer.options(&lines));
    }
    // macOS takes two names that differ in case alone for one file.
    let folded: BTreeSet<String> = files.keys().map(|path| path.to_lowercase()).collect();
    assert_eq!(folded.len(), files.len(), "two files differ in case alone");
    let read = Combinations::read(&files).expect("what is written reads");
    for table in Table::ALL {
        let written = sorted(combinations.of(table).to_vec());
        let lost = written
            .iter()
            .zip(read.of(table))
            .find(|(written, read)| written != read);
        assert!(
            lost.is_none() && written.len() == read.of(table).len(),
            "the files of {} do not give the combinations back: {} of {}, first {lost:?}",
            table.name(),
            read.of(table).len(),
            written.len()
        );
    }
    files
}

fn sorted(mut lines: Vec<String>) -> Vec<String> {
    lines.sort();
    lines.dedup();
    lines
}

fn text_of(lines: Vec<String>) -> String {
    lines.into_iter().map(|line| line + "\n").collect()
}

/// The lines of each entry, by the identifier that begins them, without a form.
fn by_entry(lines: &[String]) -> BTreeMap<&str, Vec<&str>> {
    let mut entries: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for line in lines {
        let first = line.split(" | ").next().expect("a line has a field");
        let entry = first.split('[').next().expect("a field has a start");
        entries.entry(entry).or_default().push(line);
    }
    entries
}

fn fields<const N: usize>(line: &str) -> [&str; N] {
    let fields: Vec<&str> = line.splitn(N, " | ").collect();
    fields
        .try_into()
        .unwrap_or_else(|_| panic!("{line:?} has {N} fields"))
}

fn class(name: &str) -> Class {
    (name != NO_CLASS).then(|| {
        Representative::from_name(name).unwrap_or_else(|| panic!("{name:?} is not a class"))
    })
}

/// The classes of `found`, in the order of the classes.
fn ordered(found: impl IntoIterator<Item = Class>) -> Vec<Class> {
    let mut classes: Vec<Class> = found.into_iter().collect();
    classes.sort_by_key(|class| class_order(*class));
    classes.dedup();
    classes
}

/// `text` with `placeholder` in place of each `word` that no letter, digit or `_` joins.
fn replace_word(text: &str, word: &str, placeholder: &str) -> String {
    let joins = |letter: char| letter.is_ascii_alphanumeric() || letter == '_';
    let mut replaced = String::with_capacity(text.len());
    let mut taken = 0;
    for (at, _) in text.match_indices(word) {
        let end = at + word.len();
        if text[..at].chars().next_back().is_some_and(joins)
            || text[end..].chars().next().is_some_and(joins)
        {
            continue;
        }
        replaced.push_str(&text[taken..at]);
        replaced.push_str(placeholder);
        taken = end;
    }
    replaced.push_str(&text[taken..]);
    replaced
}

/// `outcome` with the placeholders of `placeholders` in place of each class, in both its
/// spellings.
fn with_placeholders(outcome: &str, placeholders: &[(&str, &str, Class)]) -> String {
    placeholders.iter().fold(
        outcome.to_owned(),
        |text, (placeholder, in_polars, class)| {
            let Some(class) = class else { return text };
            let text = replace_word(&text, class.name(), placeholder);
            replace_word(&text, &name_in_polars(*class), in_polars)
        },
    )
}

/// Every template of `outcome` that gives it for this receiver and argument: the outcome as it
/// is, and with the placeholders of one class or of both, in either order where one spelling is
/// a part of the other.
fn templates(outcome: &str, receiver: Class, argument: Class) -> Vec<String> {
    let receiver = (
        RECEIVER_PLACEHOLDER,
        RECEIVER_IN_POLARS_PLACEHOLDER,
        receiver,
    );
    let argument = (
        ARGUMENT_PLACEHOLDER,
        ARGUMENT_IN_POLARS_PLACEHOLDER,
        argument,
    );
    let mut templates = vec![outcome.to_owned()];
    for placeholders in [
        &[receiver, argument][..],
        &[argument, receiver][..],
        &[receiver][..],
        &[argument][..],
    ] {
        let template = with_placeholders(outcome, placeholders);
        if !templates.contains(&template) {
            templates.push(template);
        }
    }
    templates
}

struct Writer {
    lists: Lists,
    groups: Vec<(String, Vec<Representative>)>,
}

impl Writer {
    fn new() -> Self {
        Self {
            lists: Lists::of_the_catalogue(),
            groups: text_form::class_groups(),
        }
    }

    /// The names of the classes `wanted`, of those of `universe`: each group all of whose
    /// classes of the universe are wanted, those of the most classes first, then each class
    /// left.
    fn names(&self, wanted: &BTreeSet<Class>, universe: &[Class]) -> String {
        let mut left = wanted.clone();
        let mut names = Vec::new();
        for (name, group) in &self.groups {
            let inside: Vec<Class> = universe
                .iter()
                .copied()
                .filter(|class| class.is_some_and(|class| group.contains(&class)))
                .collect();
            if inside.len() > 1 && inside.iter().all(|class| left.contains(class)) {
                names.push(name.clone());
                for class in inside {
                    left.remove(&class);
                }
            }
        }
        names.extend(
            universe
                .iter()
                .filter(|class| left.contains(class))
                .map(|class| class.map_or_else(|| NO_CLASS.to_owned(), short_name)),
        );
        names.join(" ")
    }

    /// The set `wanted` of the classes of `universe`: `*` for all of them, and otherwise the
    /// shorter of its names and of `* - ` with the names of the others.
    fn set(&self, wanted: &[Class], universe: &[Class]) -> String {
        let wanted: BTreeSet<Class> = wanted.iter().copied().collect();
        let others: BTreeSet<Class> = universe
            .iter()
            .copied()
            .filter(|class| !wanted.contains(class))
            .collect();
        if others.is_empty() && universe.len() > 1 {
            return "*".to_owned();
        }
        let plain = self.names(&wanted, universe);
        let but = format!("* - {}", self.names(&others, universe));
        if !others.is_empty() && but.len() < plain.len() {
            but
        } else {
            plain
        }
    }

    /// The list of classes `universe` as the head of a block writes it.
    fn universe(&self, universe: &[Class]) -> String {
        let none = universe.contains(&None);
        let classes: BTreeSet<Representative> = universe.iter().copied().flatten().collect();
        if let Some((name, _)) = self.lists.class_lists().find(|(_, list)| {
            list.len() == classes.len() && list.iter().all(|class| classes.contains(class))
        }) {
            return if none {
                format!("{NO_CLASS}, {name}")
            } else {
                name.to_owned()
            };
        }
        let every: Vec<Class> = std::iter::once(None)
            .chain(Representative::ALL.into_iter().map(Some))
            .collect();
        self.set(universe, &every)
    }

    /// The file of the dtype table of one entry: a block for each parameter, and in it a line for
    /// each rectangle of receivers and arguments that have one template.
    fn dtypes(&self, lines: &[&str]) -> String {
        let mut blocks: BTreeMap<&str, Vec<(Class, Class, &str)>> = BTreeMap::new();
        for line in lines {
            let [_, parameter, receiver, argument, outcome] = fields(line);
            blocks
                .entry(parameter)
                .or_default()
                .push((class(receiver), class(argument), outcome));
        }
        let mut text = Vec::new();
        for (parameter, cells) in blocks {
            let receivers = ordered(cells.iter().map(|cell| cell.0));
            let arguments = ordered(cells.iter().map(|cell| cell.1));
            text.push(format!(
                "= {parameter} | {} | {}",
                self.universe(&receivers),
                self.universe(&arguments)
            ));
            // The template of each cell is the one that stands for the most cells of the block.
            let candidates: Vec<Vec<String>> = cells
                .iter()
                .map(|&(receiver, argument, outcome)| templates(outcome, receiver, argument))
                .collect();
            let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
            for template in candidates.iter().flatten() {
                *seen.entry(template).or_default() += 1;
            }
            let mut by_template: BTreeMap<&str, Vec<(Class, Class)>> = BTreeMap::new();
            for (&(receiver, argument, _), candidates) in cells.iter().zip(&candidates) {
                let template = candidates
                    .iter()
                    .map(String::as_str)
                    .max_by_key(|template| (seen[template], *template))
                    .expect("an outcome is a template of itself");
                by_template
                    .entry(template)
                    .or_default()
                    .push((receiver, argument));
            }
            let mut body = Vec::new();
            for (template, cells) in by_template {
                for (held, given) in rectangles(&cells) {
                    body.push(format!(
                        "{} | {} | {template}",
                        self.set(&held, &receivers),
                        self.set(&given, &arguments)
                    ));
                }
            }
            text.extend(sorted(body));
        }
        text_of(text)
    }

    /// The file of the context table of one entry: a block for each form, receiver and argument,
    /// and in it a line for each outcome with the contexts that have it.
    fn contexts(&self, lines: &[&str]) -> String {
        type Cells<'a> = BTreeMap<(&'a str, &'a str), (&'a str, &'a str)>;
        let mut blocks: BTreeMap<(&str, &str, &str), Cells<'_>> = BTreeMap::new();
        for line in lines {
            let [entry, context, end, receiver, argument, rules, outcome] = fields(line);
            blocks
                .entry((entry, receiver, argument))
                .or_default()
                .insert((context, end), (rules, outcome));
        }
        let every = self.lists.contexts();
        let mut text = Vec::new();
        for ((entry, receiver, argument), cells) in blocks {
            let present: Vec<&str> = every
                .iter()
                .map(String::as_str)
                .filter(|context| cells.keys().any(|(name, _)| name == context))
                .collect();
            let universe = if present.len() == every.len() {
                "*".to_owned()
            } else {
                present.join("; ")
            };
            text.push(format!("= {entry} | {receiver} | {argument} | {universe}"));
            let mut groups: BTreeMap<(&str, &str, &str), Vec<&str>> = BTreeMap::new();
            for context in &present {
                let continues = cells.get(&(context, "continues"));
                let ends = cells.get(&(context, "ends"));
                let both = continues.filter(|_| continues == ends);
                if let Some(&(rules, outcome)) = both {
                    groups
                        .entry(("both", rules, outcome))
                        .or_default()
                        .push(context);
                    continue;
                }
                for (end, held) in [("continues", continues), ("ends", ends)] {
                    if let Some(&(rules, outcome)) = held {
                        groups
                            .entry((end, rules, outcome))
                            .or_default()
                            .push(context);
                    }
                }
            }
            let mut body = Vec::new();
            for ((end, rules, outcome), contexts) in groups {
                let others: Vec<&str> = present
                    .iter()
                    .copied()
                    .filter(|context| !contexts.contains(context))
                    .collect();
                let listed = contexts.join("; ");
                let but = format!("* - {}", others.join("; "));
                let set = if others.is_empty() {
                    "*".to_owned()
                } else if but.len() < listed.len() {
                    but
                } else {
                    listed
                };
                body.push(format!("{set} | {end} | {rules} | {outcome}"));
            }
            text.extend(sorted(body));
        }
        text_of(text)
    }

    /// The file of the option table of one entry: a line for each setting of its options and
    /// outcome, with the receivers that have it.
    fn options(&self, lines: &[&str]) -> String {
        let mut groups: BTreeMap<(&str, String), Vec<Class>> = BTreeMap::new();
        let mut receivers = Vec::new();
        for line in lines {
            let [_, receiver, options, outcome] = fields(line);
            let receiver = class(receiver);
            receivers.push(receiver);
            let template = with_placeholders(
                outcome,
                &[(
                    RECEIVER_PLACEHOLDER,
                    RECEIVER_IN_POLARS_PLACEHOLDER,
                    receiver,
                )],
            );
            groups
                .entry((options, template))
                .or_default()
                .push(receiver);
        }
        let receivers = ordered(receivers);
        let mut body = Vec::new();
        for ((options, template), held) in groups {
            body.push(format!(
                "{} | {options} | {template}",
                self.set(&held, &receivers)
            ));
        }
        let mut text = vec![format!("= {}", self.universe(&receivers))];
        text.extend(sorted(body));
        text_of(text)
    }
}

/// `cells` as rectangles of receivers and arguments, which hold each cell once: a rectangle for
/// the receivers that have the same arguments, or for the arguments that have the same receivers,
/// whichever gives fewer.
fn rectangles(cells: &[(Class, Class)]) -> Vec<(Vec<Class>, Vec<Class>)> {
    let grouped = |key: fn(&(Class, Class)) -> Class, other: fn(&(Class, Class)) -> Class| {
        let mut others: BTreeMap<usize, (Class, Vec<Class>)> = BTreeMap::new();
        for cell in cells {
            others
                .entry(class_order(key(cell)))
                .or_insert_with(|| (key(cell), Vec::new()))
                .1
                .push(other(cell));
        }
        let mut alike: BTreeMap<Vec<usize>, (Vec<Class>, Vec<Class>)> = BTreeMap::new();
        for (held, given) in others.into_values() {
            let given = ordered(given);
            let order = given.iter().map(|class| class_order(*class)).collect();
            alike
                .entry(order)
                .or_insert_with(|| (Vec::new(), given))
                .0
                .push(held);
        }
        alike.into_values().collect::<Vec<_>>()
    };
    let by_receiver = grouped(|cell| cell.0, |cell| cell.1);
    let by_argument: Vec<(Vec<Class>, Vec<Class>)> = grouped(|cell| cell.1, |cell| cell.0)
        .into_iter()
        .map(|(arguments, receivers)| (receivers, arguments))
        .collect();
    if by_argument.len() < by_receiver.len() {
        by_argument
    } else {
        by_receiver
    }
}
