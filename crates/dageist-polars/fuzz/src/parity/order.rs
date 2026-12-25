//! Where the worker and the in-process engine may give the same values in another order, and
//! where they may not.
//!
//! Polars leaves an order free only where it is not asked for: the rows of a group by that is not
//! given `maintain_order`, and the values of `mode` and `unique` that are not given it and of
//! `value_counts` that is not given `sort`, and of `shuffle` that is not given a seed, and the rows
//! of a sort that tie on its keys, where it is not given `maintain_order`. A sort whose keys are no
//! column of its output is read no further than that its rows are in some order. Two runs of one
//! engine differ in them as two engines do. Every other step keeps the order of its rows, and a
//! call asked for its order keeps its values in it, so another order there is a difference.
//!
//! [`Freedom`] reads from a step of the document what it leaves free: whether the rows of its
//! output are, and which of its columns hold values a free call gives. [`compare`] holds two
//! answers to it, whole rows against whole rows.

use std::collections::BTreeMap;

use serde_json::Value;

/// What asks a call for its order, where it has a parameter that does.
#[derive(Clone, Copy)]
enum Asks {
    /// A Boolean parameter, which asks for it when it is `true`.
    Boolean(&'static str),
    /// A choice, which asks for it when it is anything but `none`.
    Choice(&'static str),
    /// A choice whose default keeps the order, so that only `none` asks for no order.
    ChoiceOfNone(&'static str),
    /// An integer seed, which asks for it when it is given: the call draws the order of its values
    /// at random unless a seed fixes it.
    Seed(&'static str),
    /// No parameter: the call gives its values in no order that is kept, and says so.
    Nothing,
}

/// The calls that give their values in no order Polars keeps unless asked, each with what asks for
/// it. `top_k` and `bottom_k` say in Polars' documentation that their values are in no particular
/// order, so that no parameter asks for one.
const UNORDERED_VALUES: [(&str, Asks); 8] = [
    ("Expr.mode", Asks::Boolean("maintain_order")),
    ("Expr.unique", Asks::Boolean("maintain_order")),
    ("Expr.value_counts", Asks::Boolean("sort")),
    ("Expr.shuffle", Asks::Seed("seed")),
    ("Expr.sample", Asks::Seed("seed")),
    ("Expr.list.sample", Asks::Seed("seed")),
    ("Expr.top_k", Asks::Nothing),
    ("Expr.bottom_k", Asks::Nothing),
];

/// The calls among them that draw their values at random, which a seed fixes. Without a seed two
/// runs draw other values, not only the same values in another order, so what a call after the
/// draw picks of them is held as free as the order is: the values are left unchecked where they
/// differ and the counts and the lengths still match.
const DRAWN_VALUES: [&str; 2] = ["Expr.sample", "Expr.list.sample"];

/// The steps that give their rows in no order Polars keeps unless asked, each with what asks for
/// it: a group by, a join, whose `maintain_order` is `none` unless a choice says otherwise, a
/// `join_where` and a `union`, which nothing asks an order of, and an update, whose
/// `maintain_order` is `left` unless a choice says `none`.
const UNORDERED_ROWS: [(&str, Asks); 5] = [
    ("LazyFrame.group_by", Asks::Boolean("maintain_order")),
    ("LazyFrame.join", Asks::Choice("maintain_order")),
    ("LazyFrame.join_where", Asks::Nothing),
    ("LazyFrame.update", Asks::ChoiceOfNone("maintain_order")),
    ("polars.union", Asks::Nothing),
];

/// The sort, whose rows that tie on its keys come in any order unless `maintain_order` asks for
/// the order they had.
const UNSTABLE_SORT: [(&str, Asks); 1] = [("LazyFrame.sort", Asks::Boolean("maintain_order"))];

/// The merge of two sorted tables, whose rows that are equal on `key` come from either table first
/// unless `maintain_order` asks for those of the first table.
const UNSTABLE_MERGE: [(&str, Asks); 1] =
    [("LazyFrame.merge_sorted", Asks::Boolean("maintain_order"))];

/// The steps whose expressions each name a column of the output, so that a call in one of them
/// feeds the column the expression names.
const NAMING_STEPS: [&str; 3] = [
    "LazyFrame.select",
    "LazyFrame.with_columns",
    "LazyGroupBy.agg",
];

/// The columns that hold values a free call gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Columns {
    /// These columns, by name, each with whether a call follows the free call in its expression,
    /// so that what it picks of the values the free call gives is as free as their order.
    Named(BTreeMap<String, bool>),
    /// Any column: the call feeds a context that does not name one.
    All,
}

impl Columns {
    fn none() -> Self {
        Self::Named(BTreeMap::new())
    }

    /// Whether the column holds values a free call gives, and if it does, whether a call follows
    /// it.
    fn holds(&self, name: &str) -> Option<bool> {
        match self {
            Self::Named(names) => names.get(name).copied(),
            Self::All => Some(true),
        }
    }

    fn add(&mut self, more: Self) {
        match (&mut *self, more) {
            (Self::All, _) => {}
            (_, Self::All) => *self = Self::All,
            (Self::Named(names), Self::Named(more)) => {
                for (name, followed) in more {
                    *names.entry(name).or_default() |= followed;
                }
            }
        }
    }
}

/// What order the rows of a step's output keep.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Rows {
    /// The order the step makes, row for row.
    Kept,
    /// No order that is kept: the step is a group by or a join that is not asked to keep one.
    Free,
    /// The order of the keys the step sorts on, with the rows that tie on them in any order: the
    /// step is a sort that is not asked to be stable, whose keys are columns of its output.
    Tied(Vec<String>),
    /// No order that is read: the step is a sort that is not asked to be stable, with a key that
    /// is not a column.
    Unread,
}

/// What a step of a document leaves free in its output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Freedom {
    /// What order the rows keep.
    pub(super) rows: Rows,
    /// The columns whose values a call gives in no order that is kept.
    pub(super) values: Columns,
}

impl Freedom {
    /// What every step of the document, as its JSON writes it, leaves free. A step does not take
    /// the freedom of the step before it: what follows a group by is held to an order.
    pub(super) fn of_steps(document: &str) -> Vec<Self> {
        let document: Value = serde_json::from_str(document).expect("a document is JSON");
        document["steps"]
            .as_array()
            .map(|steps| steps.iter().map(Self::of_step).collect())
            .unwrap_or_default()
    }

    fn of_step(step: &Value) -> Self {
        let call = &step["call"];
        let thens = step["methods"].as_array().map_or(&[][..], Vec::as_slice);
        let rows = rows_of(call);
        let mut values = Columns::none();
        // The calls of the step that name the columns they make: the step's own, or the ones that
        // finish a group by.
        for named in std::iter::once(call).chain(thens) {
            let entry = named["entry"].as_str().unwrap_or_default();
            if NAMING_STEPS.contains(&entry) {
                values.add(named_columns(&named["arguments"]));
            } else if holds_free_call(&named["arguments"]) {
                values.add(Columns::All);
            }
        }
        Self { rows, values }
    }
}

/// What order the rows of the step `call` makes keep.
fn rows_of(call: &Value) -> Rows {
    if is_free(call, &UNORDERED_ROWS) {
        return Rows::Free;
    }
    if is_free(call, &UNSTABLE_SORT) {
        return match sort_keys(&call["arguments"]) {
            Some(keys) => Rows::Tied(keys),
            // A key that is an expression is not a column of the output, so the rows are not
            // known by it.
            None => Rows::Unread,
        };
    }
    if is_free(call, &UNSTABLE_MERGE) {
        return match merge_keys(&call["arguments"]["key"]) {
            Some(keys) => Rows::Tied(keys),
            None => Rows::Unread,
        };
    }
    Rows::Kept
}

/// The names of the columns in the list that `key` of a merge is.
fn merge_keys(key: &Value) -> Option<Vec<String>> {
    let mut keys = Vec::new();
    for item in key["list"].as_array()? {
        for name in item["columns"].as_array()? {
            keys.push(name.as_str()?.to_owned());
        }
    }
    (!keys.is_empty()).then_some(keys)
}

/// The names of the columns a sort's keys are, where every key is a column and no more, which is
/// all a comparison can tell the order of.
fn sort_keys(arguments: &Value) -> Option<Vec<String>> {
    let mut keys = Vec::new();
    for parameter in ["by", "more_by"] {
        let Some(held) = arguments.get(parameter) else {
            continue;
        };
        let items = held["list"].as_array()?;
        for item in items {
            let expression = &item["expression"];
            let plain = expression["methods"].as_array().is_some_and(Vec::is_empty)
                && expression["root"]["entry"] == "polars.col";
            let names = expression["root"]["arguments"]["name"]["columns"].as_array()?;
            if !plain {
                return None;
            }
            for name in names {
                keys.push(name.as_str()?.to_owned());
            }
        }
    }
    (!keys.is_empty()).then_some(keys)
}

/// Whether `call` is one of `calls` and is not asked to keep its order.
fn is_free(call: &Value, calls: &[(&str, Asks)]) -> bool {
    let Some(entry) = call["entry"].as_str() else {
        return false;
    };
    calls.iter().any(|(called, asks)| {
        *called == entry
            && match asks {
                Asks::Nothing => true,
                // An argument that is written in any other way than as the default is taken to
                // ask for the order.
                Asks::Boolean(boolean) => call["arguments"]
                    .get(*boolean)
                    .is_none_or(|held| *held == serde_json::json!({ "boolean": false })),
                Asks::Choice(choice) => call["arguments"]
                    .get(*choice)
                    .is_none_or(|held| *held == serde_json::json!({ "choice": "none" })),
                Asks::ChoiceOfNone(choice) => call["arguments"]
                    .get(*choice)
                    .is_some_and(|held| *held == serde_json::json!({ "choice": "none" })),
                // A seed that is not given leaves the draw to chance; a document holds no other way
                // of writing a seed that is not given, and any seed it holds is taken to fix the
                // order.
                Asks::Seed(seed) => call["arguments"].get(*seed).is_none(),
            }
    })
}

/// Whether a call that gives its values in no order that is kept stands anywhere in `value`.
fn holds_free_call(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            is_free(value, &UNORDERED_VALUES) || fields.values().any(holds_free_call)
        }
        Value::Array(items) => items.iter().any(holds_free_call),
        _ => false,
    }
}

/// The columns an `arguments` object makes, where it holds a call that gives its values in no
/// order that is kept in the expression of the column.
fn named_columns(arguments: &Value) -> Columns {
    let mut columns = Columns::none();
    let Value::Object(parameters) = arguments else {
        return columns;
    };
    for value in parameters.values() {
        if let Some(pairs) = value["pairs"].as_array() {
            for pair in pairs {
                if holds_free_call(&pair[1]) {
                    columns.add(names_of(&pair[0]["columns"], column_of(&pair[1])));
                }
            }
        } else if let Some(items) = value["list"].as_array() {
            for item in items.iter().filter(|item| holds_free_call(item)) {
                columns.add(column_of(item));
            }
        } else if holds_free_call(value) {
            columns.add(column_of(value));
        }
    }
    columns
}

/// The columns a name says, which each hold what the expression that is named for them makes.
fn names_of(columns: &Value, made: Columns) -> Columns {
    let followed = match made {
        Columns::Named(names) => names.values().any(|followed| *followed),
        Columns::All => true,
    };
    match columns.as_array() {
        Some(names) if names.iter().all(Value::is_string) => Columns::Named(
            names
                .iter()
                .filter_map(|name| name.as_str().map(|name| (name.to_owned(), followed)))
                .collect(),
        ),
        _ => Columns::All,
    }
}

/// The column an expression makes: the column of its root, or any where its root is anything else,
/// which the catalogue does not let a call rename. Whether a call follows the free call is
/// for the methods of the expression: where the free call is its last, the values it makes are the
/// ones it gives.
fn column_of(expression: &Value) -> Columns {
    let expression = &expression["expression"];
    let root = &expression["root"];
    let methods = expression["methods"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let (last, before) = methods
        .split_last()
        .map_or((None, &[][..]), |(last, before)| (Some(last), before));
    let last_is_free = last.is_some_and(|method| is_free(method, &UNORDERED_VALUES));
    let elsewhere = holds_free_call(root) || before.iter().any(holds_free_call);
    let last_is_drawn = last.is_some_and(|method| {
        method["entry"]
            .as_str()
            .is_some_and(|entry| DRAWN_VALUES.contains(&entry))
    });
    let followed = !(last_is_free && !elsewhere) || last_is_drawn;
    if root["entry"] == "polars.col"
        && let Some(names) = root["arguments"]["name"]["columns"].as_array()
        && names.iter().all(Value::is_string)
    {
        return Columns::Named(
            names
                .iter()
                .filter_map(|name| name.as_str().map(|name| (name.to_owned(), followed)))
                .collect(),
        );
    }
    Columns::All
}

/// How two answers that are not the same differ only in what the document leaves free.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Same {
    /// Every value at the index the other has it at.
    Exactly,
    /// Every row there, in another order, which a group by or a join that keeps none gives. Where
    /// a column of a call that gives its values in no order differs too, its values are held as
    /// [`Same::ValuesReordered`] says.
    RowsReordered,
    /// Every row there, in another order, which a sort gives where rows tie on its keys or its
    /// keys are not columns of its output.
    SortReordered,
    /// Every value of a column a free call gives there, in another order.
    ValuesReordered,
    /// The same but for values a free call gives where only some of them are shown, or where a
    /// call picks of them, which cannot be told apart from the ones that are not.
    Unchecked,
}

/// One column's values, as each engine shows them.
pub(super) type Column<'a> = &'a [Option<String>];

/// Whether `found` is what `expected` is, in the order the document leaves free and no other, or
/// `None` where it is not. `complete` says that every row is shown.
///
/// - Where the rows are free, the rows are held whole: each row keeps the values it has in the
///   columns that are held to an order, and none is shown but all of them, or the answers are the
///   same.
/// - A column a free call feeds is held as the values it has, in any order. A list or a struct in
///   it is held with its elements in any order too, since a call of a group that gives its values
///   in no order gives a list of them. Where a call follows the free call, what it picks of the
///   values is as free as their order, so that values that are not the same are left unchecked.
pub(super) fn compare(
    freedom: &Freedom,
    names: &[&str],
    expected: &[Column<'_>],
    found: &[Column<'_>],
    complete: bool,
) -> Option<Same> {
    if expected == found {
        return Some(Same::Exactly);
    }
    if expected.len() != found.len() || names.len() != expected.len() {
        return None;
    }
    let rows = expected.first().map_or(0, |column| column.len());
    if expected
        .iter()
        .chain(found)
        .any(|column| column.len() != rows)
    {
        return None;
    }
    let free: Vec<Option<bool>> = names
        .iter()
        .map(|name| freedom.values.holds(name))
        .collect();
    let held: Vec<usize> = (0..names.len()).filter(|at| free[*at].is_none()).collect();
    let reordered = match &freedom.rows {
        Rows::Kept => {
            if held.iter().any(|at| expected[*at] != found[*at]) {
                return None;
            }
            None
        }
        Rows::Free | Rows::Unread => {
            // Only some of the rows of a table that keeps no order are rows of no one's choosing,
            // and which some are not held.
            if !complete {
                return Some(Same::Unchecked);
            }
            if sorted_rows(expected, &held) != sorted_rows(found, &held) {
                return None;
            }
            let moved = held.iter().any(|at| expected[*at] != found[*at]);
            moved.then_some(if freedom.rows == Rows::Free {
                Same::RowsReordered
            } else {
                Same::SortReordered
            })
        }
        Rows::Tied(keys) => {
            let key_at: Vec<usize> = keys
                .iter()
                .filter_map(|key| names.iter().position(|name| name == key))
                .collect();
            if key_at.len() != keys.len() {
                // A key that the output does not hold, so that the rows are not known by it.
                if !complete {
                    return Some(Same::Unchecked);
                }
                if sorted_rows(expected, &held) != sorted_rows(found, &held) {
                    return None;
                }
            } else {
                if key_at.iter().any(|at| expected[*at] != found[*at]) {
                    return None;
                }
                if !tied_rows_agree(expected, found, &held, &key_at, complete) {
                    return None;
                }
            }
            held.iter()
                .any(|at| expected[*at] != found[*at])
                .then_some(Same::SortReordered)
        }
    };
    let mut same = reordered.unwrap_or(Same::ValuesReordered);
    for (at, followed) in free
        .iter()
        .enumerate()
        .filter_map(|(at, free)| Some((at, (*free)?)))
    {
        if expected[at] == found[at] {
            continue;
        }
        let in_any_order = complete && elements_sorted(expected[at]) == elements_sorted(found[at]);
        if in_any_order {
            continue;
        }
        // The values are not the ones the other has: where only some are shown, or what a call
        // picked of them is as free as their order, which cannot be held; where all are shown and
        // no call picks, the free call gives a set, and it is the same set or it is not.
        if !followed && complete {
            return None;
        }
        same = Same::Unchecked;
    }
    Some(same)
}

/// Whether the rows that tie on the key columns `keys` are the same rows in each answer, in any
/// order within a run of rows that tie. The key columns are the same in both, so the runs are.
/// Where only some of the rows are shown, the last run may be truncated where the other truncated
/// it, and is not held.
fn tied_rows_agree(
    expected: &[Column<'_>],
    found: &[Column<'_>],
    held: &[usize],
    keys: &[usize],
    complete: bool,
) -> bool {
    let rows = expected.first().map_or(0, |column| column.len());
    let key = |row: usize| {
        keys.iter()
            .map(|at| &expected[*at][row])
            .collect::<Vec<_>>()
    };
    let mut from = 0;
    while from < rows {
        let mut to = from + 1;
        while to < rows && key(to) == key(from) {
            to += 1;
        }
        let last = to == rows;
        if !(last && !complete) {
            fn run<'a>(
                columns: &[Column<'a>],
                held: &[usize],
                rows: std::ops::Range<usize>,
            ) -> Vec<Vec<&'a Option<String>>> {
                let mut each: Vec<Vec<&Option<String>>> = rows
                    .map(|row| held.iter().map(|at| &columns[*at][row]).collect())
                    .collect();
                each.sort_unstable();
                each
            }
            if run(expected, held, from..to) != run(found, held, from..to) {
                return false;
            }
        }
        from = to;
    }
    true
}

/// The rows of the columns at `held`, each as the values it has in them, in a fixed order.
fn sorted_rows<'a>(columns: &[Column<'a>], held: &[usize]) -> Vec<Vec<&'a Option<String>>> {
    let rows = columns.first().map_or(0, |column| column.len());
    let mut each: Vec<Vec<&Option<String>>> = (0..rows)
        .map(|row| held.iter().map(|at| &columns[*at][row]).collect())
        .collect();
    each.sort_unstable();
    each
}

/// The values of a column in a fixed order, each with the elements of the list it is in a fixed
/// order too.
fn elements_sorted(column: Column<'_>) -> Vec<Option<String>> {
    let mut values: Vec<_> = column
        .iter()
        .map(|value| value.as_deref().map(canonical))
        .collect();
    values.sort_unstable();
    values
}

/// A value as a string with the elements of every list in it in a fixed order. The string of a list
/// is `[` and `]` round elements that `, ` sets apart, and that of a struct is `{` and `}` round
/// fields that `,` sets apart, in the order they have.
fn canonical(text: &str) -> String {
    let inner = |open: char, close: char| text.strip_prefix(open)?.strip_suffix(close);
    if let Some(inner) = inner('[', ']') {
        let mut elements: Vec<String> = split_top_level(inner)
            .into_iter()
            .map(|element| canonical(element.trim_start()))
            .collect();
        elements.sort_unstable();
        return format!("[{}]", elements.join(", "));
    }
    if let Some(inner) = inner('{', '}') {
        let fields: Vec<String> = split_top_level(inner).into_iter().map(canonical).collect();
        return format!("{{{}}}", fields.join(","));
    }
    text.to_owned()
}

/// The parts of `text` that commas set apart where no bracket, brace or quote is open.
fn split_top_level(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut depth, mut quoted, mut escaped, mut from) = (0_usize, false, false, 0);
    for (at, character) in text.char_indices() {
        match character {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            _ if quoted => {}
            '[' | '{' | '(' => depth += 1,
            ']' | '}' | ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(&text[from..at]);
                from = at + 1;
            }
            _ => {}
        }
    }
    if !text.is_empty() {
        parts.push(&text[from..]);
    }
    parts
}
