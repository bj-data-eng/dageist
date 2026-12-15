//! The size of a sample with replacement, read before Polars is asked of a case that holds one.
//!
//! With replacement Polars draws all the values of a sample at once, from the count it is given,
//! and refuses no size first: `n` is cast to an unsigned 32-bit number, so a count of billions asks
//! it for gigabytes, and a `fraction` makes the length times the fraction. Without replacement it
//! refuses a size past what it follows before it makes anything, so no size without it is held back.
//! The size is read here from the text of the document, with no Polars, and the case is held back
//! where any of these holds:
//!
//! - the document has more than [`doc::MOST_SAMPLES_WITH_REPLACEMENT`] calls of `Expr.sample` and
//!   `Expr.list.sample` that give `with_replacement` another word than false (a flag it cannot read
//!   counts as true);
//! - the `n` or the `fraction` of one is made of more than `polars.lit`, `polars.col`, `Expr.cast`,
//!   `polars.len`, `Expr.len`, `Expr.first`, `Expr.last`, `Expr.min` and `Expr.max`, and so is a size
//!   that no number typed in or column of the tables fixes;
//! - the value of an `n` is more than [`doc::MOST_SAMPLED_COUNT`] or that of a `fraction` more than
//!   [`doc::MOST_SAMPLED_FRACTION`]: the largest of the numbers it writes, of the numbers of the
//!   tables where it reads a column or an aggregate of one, and of the most elements one of them
//!   holds where it asks the length;
//! - the values the samples make together, the elements the tables hold times the largest count
//!   and the fractions multiplied (a group or a list takes a count of its own, a fraction of what
//!   a sample before it made multiplies), are more than [`doc::MOST_SAMPLED`].
//!
//! A document that cannot be read, and names a sample, is held back: the guard fails closed. A case
//! that is held back is no cell to run, and `Case` makes it unbuildable.

use std::panic::{AssertUnwindSafe, catch_unwind};

use dageist_editor::document::{Document, Step};
use polars::chunked_array::cast::CastOptions;
use polars::prelude::{AnyValue, ChunkAgg, DataFrame, DataType, Series};
use serde_json::Value;

use crate::ask::{Connected, Named};
use crate::doc::{
    self, MOST_SAMPLED, MOST_SAMPLED_COUNT, MOST_SAMPLED_FRACTION, MOST_SAMPLES_WITH_REPLACEMENT,
};
use crate::judge::{Case, Connections};

/// The entries that sample.
const SAMPLES: [&str; 2] = ["Expr.sample", "Expr.list.sample"];

/// The calls a size is made of: what it writes, the columns it reads, the casts of them, and the
/// length and the ends of what it reads.
const SIZES: [&str; 9] = [
    "polars.lit",
    "polars.col",
    "Expr.cast",
    "polars.len",
    "Expr.len",
    "Expr.first",
    "Expr.last",
    "Expr.min",
    "Expr.max",
];

/// Whether `text` names a call of a sample, which a text that cannot be read is held back for.
fn names_a_sample(text: &str) -> bool {
    SAMPLES.iter().any(|entry| text.contains(entry))
}

/// The arguments of each call of a sample in `text` that gives `with_replacement` another word than
/// false, or `None` where `text` names a sample and cannot be read as lines of JSON.
fn samples_that_replace(text: &str) -> Option<Vec<Value>> {
    fn scan(value: &Value, found: &mut Vec<Value>) {
        match value {
            Value::Object(map) => {
                map.values().for_each(|item| scan(item, found));
                let entry = map.get("entry").and_then(Value::as_str);
                if entry.is_some_and(|entry| SAMPLES.contains(&entry)) {
                    let arguments = map.get("arguments").cloned().unwrap_or(Value::Null);
                    let replaces = arguments
                        .get("with_replacement")
                        .is_some_and(|flag| *flag != doc::flag(false));
                    // Arguments that are no object are not read, so they are held as replacing.
                    if replaces || !arguments.is_object() {
                        found.push(arguments);
                    }
                }
            }
            Value::Array(items) => items.iter().for_each(|item| scan(item, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        match serde_json::from_str::<Value>(line) {
            Ok(parsed) => scan(&parsed, &mut found),
            Err(_) if names_a_sample(text) => return None,
            Err(_) => {}
        }
    }
    Some(found)
}

/// What the tables a case runs on say of a size: the most elements one holds and its largest number.
struct Sizes {
    elements: usize,
    largest: f64,
}

impl Sizes {
    fn of(tables: &[&DataFrame], lists: &[&Series]) -> Self {
        let mut sizes = Self {
            elements: 0,
            largest: 0.0,
        };
        for table in tables {
            sizes.elements = sizes.elements.max(table.height());
            for column in table.columns() {
                sizes.read(column.as_materialized_series());
            }
        }
        for list in lists {
            sizes.read(list);
        }
        sizes
    }

    /// Reads `series`: its length, and its numbers, those of a list, an array or a struct by their
    /// elements and fields. A column that does not cast to a float counts as nothing: Polars refuses
    /// it as a size before it draws.
    fn read(&mut self, series: &Series) {
        self.elements = self.elements.max(series.len());
        match series.dtype() {
            DataType::List(_) | DataType::Array(..) => {
                for value in series.iter() {
                    if let AnyValue::List(inner) | AnyValue::Array(inner, _) = value {
                        self.read(&inner);
                    }
                }
            }
            DataType::Struct(_) => {
                if let Ok(held) = series.struct_() {
                    for field in held.fields_as_series() {
                        self.read(&field);
                    }
                }
            }
            _ => {
                if let Ok(floats) =
                    series.cast_with_options(&DataType::Float64, CastOptions::NonStrict)
                    && let Ok(floats) = floats.f64()
                    && let Some(most) = floats.max()
                {
                    self.largest = self.largest.max(most);
                }
            }
        }
    }

    /// The largest value the size `argument` can have, or `None` where it is made of more than a
    /// size is.
    fn value_of(&self, argument: &Value) -> Option<f64> {
        fn made_of_sizes(value: &Value, reads: &mut (bool, bool)) -> bool {
            match value {
                Value::Object(map) => {
                    if let Some(entry) = map.get("entry").and_then(Value::as_str) {
                        if !SIZES.contains(&entry) {
                            return false;
                        }
                        match entry {
                            "polars.col" | "Expr.first" | "Expr.last" | "Expr.min" | "Expr.max" => {
                                reads.0 = true;
                            }
                            "polars.len" | "Expr.len" => reads.1 = true,
                            _ => {}
                        }
                    }
                    if map.contains_key("input") {
                        reads.0 = true;
                    }
                    if map.contains_key("hole") {
                        return false;
                    }
                    map.values().all(|item| made_of_sizes(item, reads))
                }
                Value::Array(items) => items.iter().all(|item| made_of_sizes(item, reads)),
                _ => true,
            }
        }
        let mut reads = (false, false);
        if !made_of_sizes(argument, &mut reads) {
            return None;
        }
        let mut value = doc::numbers_written(argument)
            .into_iter()
            .fold(f64::NEG_INFINITY, f64::max);
        if reads.0 {
            value = value.max(self.largest);
        }
        if reads.1 {
            value = value.max(self.elements as f64);
        }
        Some(value)
    }
}

/// Whether the document `text`, run on `tables` and with `lists` connected, holds a sample with
/// replacement that asks more than the grids and the campaigns ask of Polars. It asks no Polars.
#[must_use]
pub fn past_what_is_asked(text: &str, tables: &[&DataFrame], lists: &[&Series]) -> bool {
    let Some(calls) = samples_that_replace(text) else {
        return true;
    };
    if calls.is_empty() {
        return false;
    }
    if calls.len() > MOST_SAMPLES_WITH_REPLACEMENT {
        return true;
    }
    let sizes = Sizes::of(tables, lists);
    let (mut count, mut share) = (1.0_f64, 1.0_f64);
    for arguments in &calls {
        for (name, most) in [
            ("n", MOST_SAMPLED_COUNT),
            ("fraction", MOST_SAMPLED_FRACTION),
        ] {
            let Some(argument) = arguments.get(name) else {
                continue;
            };
            let Some(value) = sizes.value_of(argument) else {
                return true;
            };
            if value > most {
                return true;
            }
            if name == "n" {
                count = count.max(value);
            } else {
                share *= value.max(1.0);
            }
        }
    }
    sizes.elements as f64 * count * share > MOST_SAMPLED
}

/// The same for the document `text` of a case: the tables are the working one and each connected
/// one, and the lists those connected.
#[must_use]
pub fn of_connections(text: &str, working: &DataFrame, connections: &Connections) -> bool {
    let tables: Vec<&DataFrame> = std::iter::once(working)
        .chain(connections.tables().map(|(_, table)| table))
        .collect();
    let lists: Vec<&Series> = connections.lists().map(|(_, list)| list).collect();
    past_what_is_asked(text, &tables, &lists)
}

/// The same for the document of `case`.
#[must_use]
pub fn of_case(case: &Case) -> bool {
    of_connections(&case.document.write(), &case.working, &case.connections)
}

/// The same for the one step `step`, run on `working` with `connected` as what it names: the
/// step is written as a one-step document, and the tables and lists it names are read through
/// `connected`. What the step names that `connected` cannot give, or that cannot be read, holds it.
#[must_use]
pub fn past_what_is_asked_of_step(
    step: &Step,
    working: &DataFrame,
    connected: Connected<'_>,
) -> bool {
    let text = match Document::new(vec![step.clone()]) {
        Ok(document) => document.write(),
        Err(_) => return names_a_sample(&format!("{step:?}")),
    };
    match samples_that_replace(&text) {
        Some(calls) if calls.is_empty() => return false,
        Some(_) => {}
        None => return true,
    }
    let mut tables = vec![working.clone()];
    let mut lists = Vec::new();
    for name in connected_names(&text) {
        let read = catch_unwind(AssertUnwindSafe(|| connected.named(&name)));
        match read {
            Ok(Some(Named::Table(table))) => tables.push(table),
            Ok(Some(Named::List(list))) => lists.push(list),
            _ => return true,
        }
    }
    let tables: Vec<&DataFrame> = tables.iter().collect();
    let lists: Vec<&Series> = lists.iter().collect();
    past_what_is_asked(&text, &tables, &lists)
}

/// The names of the tables and of the values and lists that `text` connects.
fn connected_names(text: &str) -> Vec<String> {
    fn scan(value: &Value, found: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                for (key, item) in map {
                    match (key.as_str(), item) {
                        ("input" | "table", Value::String(name)) => found.push(name.clone()),
                        _ => scan(item, found),
                    }
                }
            }
            Value::Array(items) => items.iter().for_each(|item| scan(item, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for line in text.lines() {
        if let Ok(parsed) = serde_json::from_str::<Value>(line) {
            scan(&parsed, &mut found);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use polars::prelude::{NamedFrom, df};
    use serde_json::json;

    use super::*;
    use crate::doc::{call, chain, column, column_call, document, many, step, whole};

    /// A table of three rows.
    fn three() -> DataFrame {
        df!("a" => [1_i64, 2, 3], "b" => [1_i64, 3, 2]).expect("a table")
    }

    /// A select of `a` and a call of `entry` given `arguments`.
    fn sampled(entry: &str, arguments: Value) -> String {
        document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![chain(column_call("a"), vec![call(entry, arguments)])]) }),
        )])
    }

    fn replacing(arguments: Value) -> Value {
        let mut arguments = arguments;
        arguments["with_replacement"] = doc::flag(true);
        arguments
    }

    fn held(text: &str, table: &DataFrame) -> bool {
        past_what_is_asked(text, &[table], &[])
    }

    fn typed(number: f64) -> Value {
        doc::fraction(number)
    }

    #[test]
    fn a_count_with_replacement_is_held_back_from_a_thousand_and_one() {
        for entry in SAMPLES {
            let asked = |n: Value| held(&sampled(entry, replacing(json!({ "n": n }))), &three());
            assert!(asked(whole(4_294_967_295)), "{entry}");
            assert!(asked(whole(4_294_967_296)), "{entry}");
            assert!(asked(whole(1_001)), "{entry}");
            assert!(!asked(whole(1_000)), "{entry}");
            assert!(asked(typed(1e300)), "{entry}");
            assert!(asked(doc::text("1001")), "{entry}");
            assert!(!asked(whole(-1)), "{entry}");
        }
    }

    #[test]
    fn a_fraction_with_replacement_is_held_back_above_three() {
        for entry in SAMPLES {
            let asked = |fraction: Value| {
                held(
                    &sampled(entry, replacing(json!({ "fraction": fraction }))),
                    &three(),
                )
            };
            assert!(asked(typed(1e300)), "{entry}");
            assert!(asked(typed(3.5)), "{entry}");
            assert!(!asked(typed(3.0)), "{entry}");
            assert!(!asked(typed(-1.0)), "{entry}");
            assert!(!asked(typed(0.5)), "{entry}");
        }
    }

    #[test]
    fn a_sample_without_replacement_is_never_held_back() {
        for entry in SAMPLES {
            for argument in [
                json!({ "n": whole(4_294_967_295) }),
                json!({ "n": whole(1_001) }),
                json!({ "fraction": typed(1e300) }),
                json!({ "n": whole(1_001), "with_replacement": doc::flag(false) }),
            ] {
                assert!(!held(&sampled(entry, argument), &three()), "{entry}");
            }
        }
    }

    #[test]
    fn a_size_that_no_number_typed_in_or_column_fixes_is_held_back() {
        let sum = chain(column_call("a"), vec![call("Expr.sum", json!({}))]);
        for entry in SAMPLES {
            let asked = |n: Value| held(&sampled(entry, replacing(json!({ "n": n }))), &three());
            assert!(asked(sum.clone()), "{entry}");
            assert!(asked(doc::then(
                whole(600),
                [call("Expr.add", json!({ "other": whole(1) }))]
            )));
            assert!(!asked(doc::then(
                whole(5),
                [call("Expr.cast", json!({ "dtype": doc::dtype("Int64") }))]
            )));
        }
    }

    #[test]
    fn a_size_read_from_a_column_or_the_length_is_the_most_the_tables_hold() {
        let asked = |n: Value, table: &DataFrame| {
            held(
                &sampled("Expr.list.sample", replacing(json!({ "n": n }))),
                table,
            )
        };
        // A column of 1, 3 and 2 and the length of three rows are asked.
        assert!(!asked(column("b"), &three()));
        assert!(!asked(
            chain(call("polars.len", json!({})), Vec::new()),
            &three()
        ));
        // One that holds 3e9 is held, as is a length past a thousand.
        let big = df!("a" => [1_i64, 2, 3], "b" => [1_i64, 3, 3_000_000_000]).expect("a table");
        assert!(asked(column("b"), &big));
        let long = DataFrame::new(
            1_001,
            vec![Series::new("a".into(), vec![1_i64; 1_001]).into()],
        )
        .expect("a table");
        assert!(asked(
            chain(call("polars.len", json!({})), Vec::new()),
            &long
        ));
        let first = chain(column_call("b"), vec![call("Expr.first", json!({}))]);
        assert!(!asked(first.clone(), &three()));
        assert!(asked(first, &big));
    }

    #[test]
    fn a_third_sample_with_replacement_is_held_back_and_two_are_asked_where_they_make_a_million_or_less()
     {
        let samples = |count: usize, n: i64, table: &DataFrame| {
            let links = (0..count)
                .map(|_| call("Expr.sample", replacing(json!({ "n": whole(n) }))))
                .collect();
            let text = document(vec![step(
                "s",
                "LazyFrame.select",
                json!({ "exprs": many(vec![chain(column_call("a"), links)]) }),
            )]);
            held(&text, table)
        };
        assert!(samples(3, 1, &three()));
        assert!(!samples(2, 1_000, &three()));
        let long = DataFrame::new(
            2_000,
            vec![Series::new("a".into(), vec![1_i64; 2_000]).into()],
        )
        .expect("a table");
        assert!(samples(2, 1_000, &long));
        assert!(!samples(1, 100, &long));
    }

    #[test]
    fn a_text_that_cannot_be_read_and_names_a_sample_is_held_back() {
        assert!(past_what_is_asked("Expr.sample {", &[&three()], &[]));
        assert!(past_what_is_asked(
            "{\"steps\": [] \nnot json Expr.list.sample",
            &[&three()],
            &[]
        ));
        assert!(!past_what_is_asked("not json at all", &[&three()], &[]));
        // A flag it cannot read counts as set.
        let unreadable = sampled(
            "Expr.sample",
            json!({ "n": whole(1_001), "with_replacement": { "flag": null } }),
        );
        assert!(held(&unreadable, &three()));
    }

    #[test]
    fn the_elements_of_a_list_connected_or_in_a_column_are_what_a_length_asks() {
        let list = Series::new("l".into(), vec![1_i64; 1_001]);
        let text = sampled(
            "Expr.sample",
            replacing(json!({ "n": chain(call("polars.len", json!({})), Vec::new()) })),
        );
        assert!(past_what_is_asked(&text, &[&three()], &[&list]));
        assert!(!past_what_is_asked(&text, &[&three()], &[]));
    }

    #[test]
    fn a_case_of_a_sample_past_what_is_asked_is_unbuildable_with_the_reason_of_the_guard() {
        use crate::judge::{Case, Connections};
        for entry in SAMPLES {
            for arguments in [
                replacing(json!({ "n": whole(1_001) })),
                replacing(json!({ "fraction": typed(3.5) })),
            ] {
                let made = Case::of_step(entry, arguments, three(), Connections::new());
                assert_eq!(
                    made.err().as_deref(),
                    Some(doc::SAMPLE_NOT_ASKED),
                    "{entry}"
                );
            }
        }
    }

    #[test]
    fn a_list_connected_to_a_case_is_read_for_its_length_through_the_connections() {
        use crate::judge::Connections;
        let list = Series::new("l".into(), vec![1_i64; 1_001]);
        let text = sampled(
            "Expr.sample",
            replacing(json!({ "n": chain(call("polars.len", json!({})), Vec::new()) })),
        );
        let alone = Connections::new();
        let with_list = Connections::new().list("l", list);
        assert!(!of_connections(&text, &three(), &alone));
        assert!(of_connections(&text, &three(), &with_list));
    }

    #[test]
    fn a_step_written_as_a_one_step_document_reads_back_as_the_step_it_is() {
        // The form of the guard for a step reads the document the step is written as, so it holds
        // only where that document is the step: here the step of an entry that exists.
        let text = document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![chain(column_call("a"), vec![call("Expr.shuffle", json!({ "seed": doc::integer(1) }))])]) }),
        )]);
        let read = Document::read(&text, crate::asked_policy()).expect("a document");
        let once = &read.steps()[0];
        let written = Document::new(vec![once.clone()])
            .expect("a document")
            .write();
        let again = Document::read(&written, crate::asked_policy()).expect("a document");
        assert_eq!(&again.steps()[0], once);
        assert!(!past_what_is_asked_of_step(
            once,
            &three(),
            Connected::tables(&|_| None)
        ));
    }
}
