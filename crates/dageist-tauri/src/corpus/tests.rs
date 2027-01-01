//! The corpus: what it holds, held against the engine's own tables and the catalogue, and the
//! snapshot of what it is.
//!
//! Every expectation is written from what the catalogue and the tables say, not from what the
//! generator made: the generator plans from the same tables, so a test that read its plan back
//! would hold nothing.

use std::collections::{BTreeSet, HashSet};
use std::sync::OnceLock;

use dageist_catalog::Applies;
use dageist_catalog::allowed::{Context, Representative, ResultLength};
use dageist_editor::allowed::{After, Unknown};
use dageist_editor::document::{Document, Start};
use dageist_engine_contract::{Call, Root, TimeZonePolicy, Value};
use dageist_engine_contract::{RefusalSource, Rule, Stage};
use serde_json::Value as Json;

use super::facts::{Fact, Follows, Verdict, facts};
use super::grid::{Cell, grid};
use super::source::{LIST, VALUE};
use super::{Part, Reported, corpus, planned};
use crate::snapshot::{self, committed};

/// The corpus, made once for the whole test binary.
fn parts() -> &'static [Part] {
    static PARTS: OnceLock<Vec<Part>> = OnceLock::new();
    PARTS.get_or_init(corpus)
}

/// Every document of the corpus.
fn documents() -> Vec<&'static Reported> {
    parts().iter().flat_map(|part| &part.documents).collect()
}

/// The integers and floats an argument writes, one written as a string included.
fn numeric_values_written(value: &Value) -> Vec<f64> {
    match value {
        Value::Integer(integer) => vec![*integer as f64],
        Value::Float(float) => vec![*float],
        Value::String(string) => string.trim().parse::<f64>().into_iter().collect(),
        Value::Expression(expression) => {
            let root = match expression.root() {
                Root::Call(call) => Some(call),
                _ => None,
            };
            root.into_iter()
                .chain(expression.methods())
                .flat_map(|call| call.arguments())
                .flat_map(|given| numeric_values_written(given.value()))
                .collect()
        }
        Value::List(items) => items.iter().flat_map(numeric_values_written).collect(),
        Value::Pairs(pairs) => pairs
            .iter()
            .flat_map(|(key, entry)| {
                numeric_values_written(key)
                    .into_iter()
                    .chain(numeric_values_written(entry))
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Polars draws a sample with replacement of all its values at once and the product refuses no
/// size, so the documents the corpus runs ask a small one: this holds it over the documents as the
/// planner makes them, before any is run. The corpus table has three rows of nulls, and the list it
/// connects two values, so a sample of at most three values with replacement is the most it asks.
#[test]
fn no_sample_of_the_corpus_holds_a_numeric_argument_past_3() {
    let mut samples = 0;
    for (file, cases) in planned() {
        for case in cases {
            let written = case.document.write();
            for call in calls_of(&case.document) {
                if !matches!(call.entry_id(), "Expr.sample" | "Expr.list.sample") {
                    continue;
                }
                samples += 1;
                for name in ["n", "fraction"] {
                    if let Some(given) = call.argument(name) {
                        for value in numeric_values_written(given) {
                            assert!(
                                value <= 3.0,
                                "{file}: {} gives {name} the numeric value {value}",
                                case.name
                            );
                        }
                    }
                }
                // A Boolean that is given is the corpus's own for a Boolean: `true`. The table the
                // corpus runs on is all null, so what is drawn is nulls: no value of a column is
                // read beside it, and the connected list, which holds values, is not what it
                // follows.
                if matches!(
                    call.argument("with_replacement"),
                    Some(Value::Boolean(Some(true)))
                ) {
                    assert!(
                        !written.contains(&format!(r#""input":"{LIST}""#)),
                        "{file}: {} draws with replacement from the connected list",
                        case.name
                    );
                }
            }
        }
    }
    // The corpus plans a document for each entry that samples, so the pin holds something.
    assert!(samples >= 2, "the corpus plans {samples} samples");
}

/// A sample draws at random, and the connected list of the corpus holds values, so a document the
/// corpus plans that samples without a seed would be reported otherwise from one run to the next:
/// each call of the two entries it plans has a seed, whatever the document is for.
#[test]
fn every_sample_the_corpus_plans_is_seeded() {
    let mut samples = 0;
    for (file, cases) in planned() {
        for case in cases {
            for call in calls_of(&case.document) {
                if matches!(call.entry_id(), "Expr.sample" | "Expr.list.sample") {
                    samples += 1;
                    assert!(
                        matches!(call.argument("seed"), Some(Value::Integer(_))),
                        "{file}: {} draws at random without a seed",
                        case.name
                    );
                }
            }
        }
    }
    assert!(samples >= 2, "the corpus plans {samples} samples");
}

fn held() -> &'static [Fact] {
    static FACTS: OnceLock<Vec<Fact>> = OnceLock::new();
    FACTS.get_or_init(|| facts(&documents()))
}

/// The calls of a document: the reader of its start, its steps, its writer, and each root call and
/// method of every expression inside them.
fn calls_of(document: &Document) -> Vec<&Call> {
    fn in_value<'a>(value: &'a Value, found: &mut Vec<&'a Call>) {
        match value {
            Value::Expression(expression) => {
                if let Root::Call(root) = expression.root() {
                    in_call(root, found);
                }
                for method in expression.methods() {
                    in_call(method, found);
                }
            }
            Value::List(items) => items.iter().for_each(|item| in_value(item, found)),
            Value::Pairs(pairs) => {
                for (key, entry) in pairs {
                    in_value(key, found);
                    in_value(entry, found);
                }
            }
            _ => {}
        }
    }
    fn in_call<'a>(call: &'a Call, found: &mut Vec<&'a Call>) {
        found.push(call);
        for given in call.arguments() {
            in_value(given.value(), found);
        }
    }
    let mut found = Vec::new();
    if let Start::Reader(reader) = document.start() {
        in_call(reader.call(), &mut found);
    }
    for step in document.steps() {
        for call in step.calls() {
            in_call(call, &mut found);
        }
    }
    if let Some(writer) = document.writer() {
        in_call(writer.call(), &mut found);
    }
    found
}

/// The methods the engine allows after a value of some result length in some context that the
/// corpus holds nowhere the walk allows them, each with why. The engine allows some methods after
/// a counted number of values only with an argument of the same count. The corpus gives no such
/// argument. The rule `values-meet-in-count` refuses a list of many values there. The argument that
/// `is_in` is allowed is an imploded collection, which the corpus does not give. The other array of
/// `arr.dot` and the indices of `list.gather` are in the same case. Polars refuses a column of many
/// values or an integer there, as it is neither an `Array` nor a `List`. The second case is a field
/// read after a count of structs. `value_counts` counts the values that differ. Its fields are the
/// column's own name and the count. Thus the one name that the corpus gives a field is absent
/// there. Renaming the fields is the third: a method added to an expression is given no names, and
/// a struct is refused names that are not as many as its fields.
const NOT_REACHED: [(&str, &str); 7] = [
    ("Expr.arr.dot", "counted"),
    ("Expr.is_in", "counted"),
    ("Expr.list.gather", "counted"),
    ("Expr.struct.field", "counted"),
    ("Expr.struct.rename_fields", "counted"),
    ("Expr.struct.rename_fields", "many"),
    ("Expr.struct.rename_fields", "one"),
];

/// What the engine allows of the methods, by the entry and the word of the result length, over
/// every context and value of the grid.
fn allowed_methods() -> BTreeSet<(&'static str, &'static str)> {
    let grid = grid();
    let mut found = BTreeSet::new();
    for (number, entry) in grid.entries.iter().enumerate() {
        if entry.applies() != Applies::Expression {
            continue;
        }
        for result_length in ResultLength::ALL {
            let in_some_context = (0..grid.contexts.len()).any(|context| {
                Representative::ALL.iter().any(|class| {
                    let after = grid.after_at(After::Value {
                        dtype: *class,
                        result_length,
                    });
                    matches!(grid.cell(context, after, number), Cell::Allowed { .. })
                })
            });
            if in_some_context {
                found.insert((entry.id().as_str(), result_length.name()));
            }
        }
    }
    found
}

#[test]
fn every_method_is_held_after_every_result_length_of_value_the_engine_allows_it_after() {
    let reached: BTreeSet<(&str, &str)> = held()
        .iter()
        .filter(|fact| fact.verdict == Verdict::Allowed)
        .filter_map(|fact| match &fact.follows {
            Follows::Value { result_length, .. } => Some((fact.entry, result_length.as_str())),
            _ => None,
        })
        .collect();
    let missing: BTreeSet<(&str, &str)> = allowed_methods().difference(&reached).copied().collect();
    let declared: BTreeSet<(&str, &str)> = NOT_REACHED.into_iter().collect();

    assert_eq!(
        missing, declared,
        "a method the corpus does not hold where the engine allows it, and is not declared; or one declared that it holds"
    );
}

#[test]
fn every_root_function_and_every_call_of_a_condition_is_held_where_the_engine_allows_it() {
    let grid = grid();
    let root = grid.after_at(After::Root);
    for (number, entry) in grid.entries.iter().enumerate() {
        let id = entry.id().as_str();
        let at_root = (0..grid.contexts.len())
            .any(|context| matches!(grid.cell(context, root, number), Cell::Allowed { .. }));
        match entry.applies() {
            Applies::Function | Applies::Condition if at_root => {
                assert!(
                    held().iter().any(|fact| fact.entry == id
                        && fact.follows == Follows::Root
                        && fact.verdict == Verdict::Allowed),
                    "{id} is not held as a root where the engine allows it"
                );
            }
            Applies::Condition => {
                assert!(
                    held().iter().any(|fact| fact.entry == id
                        && matches!(fact.follows, Follows::Condition(_))
                        && fact.verdict == Verdict::Allowed),
                    "{id} is not held in a condition where the engine allows it"
                );
            }
            Applies::Expression
            | Applies::Function
            | Applies::Frame
            | Applies::Grouped
            | Applies::Reader
            | Applies::Writer => {}
        }
    }
}

#[test]
fn every_context_the_tables_cover_holds_an_expression() {
    let held_in: HashSet<&str> = held()
        .iter()
        .filter_map(|fact| fact.context.as_deref())
        .collect();
    for context in Context::all() {
        assert!(
            held_in.contains(context.name().as_str()),
            "no expression is in {context}"
        );
    }
}

#[test]
fn every_context_where_the_engine_allows_a_method_holds_one() {
    let grid = grid();
    let held_methods: HashSet<&str> = held()
        .iter()
        .filter(|fact| {
            fact.verdict == Verdict::Allowed
                && matches!(fact.follows, Follows::Value { .. })
                && dageist_catalog::entry(fact.entry)
                    .is_some_and(|entry| entry.applies() == Applies::Expression)
        })
        .filter_map(|fact| fact.context.as_deref())
        .collect();
    for (at, context) in grid.contexts.iter().enumerate() {
        let allows_one = (0..grid.entries.len()).any(|number| {
            grid.entries[number].applies() == Applies::Expression
                && Representative::ALL.iter().any(|class| {
                    ResultLength::ALL.iter().any(|result_length| {
                        let after = grid.after_at(After::Value {
                            dtype: *class,
                            result_length: *result_length,
                        });
                        matches!(grid.cell(at, after, number), Cell::Allowed { .. })
                    })
                })
        });
        assert_eq!(
            held_methods.contains(context.name().as_str()),
            allows_one,
            "{context}: the engine allows a method there, or it does not, and the corpus holds one"
        );
    }
}

#[test]
fn every_step_of_the_catalogue_is_held() {
    // A step is held by the call that makes it, and by the calls on a group by that follow
    // `group_by`.
    let held_steps: HashSet<&str> = documents()
        .iter()
        .flat_map(|held| held.model.steps())
        .flat_map(|step| step.calls())
        .map(|call| call.entry_id())
        .collect();
    for entry in dageist_catalog::entries() {
        if entry.applies().is_of_a_step() {
            assert!(
                held_steps.contains(entry.id().as_str()),
                "no document holds a step {}",
                entry.id().as_str()
            );
        }
    }
}

#[test]
fn every_parameter_the_engine_offers_is_given_in_a_document_that_calls_its_entry() {
    let mut given: HashSet<(&str, &str)> = HashSet::new();
    for held in documents() {
        for call in calls_of(&held.model) {
            for argument in call.arguments() {
                given.insert((call.entry_id(), argument.parameter()));
            }
        }
    }
    let mut missing = Vec::new();
    for entry in dageist_catalog::entries() {
        for parameter in entry.parameters().iter().filter(|held| held.offered()) {
            if !given.contains(&(entry.id().as_str(), parameter.name())) {
                missing.push(format!("{} {}", entry.id().as_str(), parameter.name()));
            }
        }
    }
    assert_eq!(missing, Vec::<String>::new());
}

#[test]
fn every_root_that_the_census_lists_is_held() {
    let census = committed("census.json");
    let roots: Vec<&Json> = census["roots"].as_array().expect("roots").iter().collect();
    // The roots of the expressions of the corpus's documents, in the census's words.
    let mut found: HashSet<String> = HashSet::new();
    for held in documents() {
        roots_of(&held.model, &mut found);
    }
    for root in roots {
        let word = match root["kind"].as_str().expect("a kind") {
            "literal" => format!("typed {}", root["literal"].as_str().expect("a literal")),
            "function" => format!("function {}", root["entry"].as_str().expect("an entry")),
            other => other.to_owned(),
        };
        assert!(
            found.contains(&word),
            "no document has an expression whose root is {word}"
        );
    }
}

/// Notes the root of each expression of `document`, in the census's words.
fn roots_of(document: &Document, found: &mut HashSet<String>) {
    fn in_value(value: &Value, found: &mut HashSet<String>) {
        match value {
            Value::Expression(expression) => {
                found.insert(match expression.root() {
                    Root::Hole => "hole".to_owned(),
                    Root::Input(name) if name == VALUE => "connectedValue".to_owned(),
                    Root::Input(name) if name == LIST => "connectedList".to_owned(),
                    Root::Input(name) => format!("input {name}"),
                    Root::Call(call) => match call.entry_id() {
                        "polars.col" => "column".to_owned(),
                        "polars.lit" => match call.argument("value") {
                            Some(Value::Integer(_)) => "typed integer".to_owned(),
                            Some(Value::Float(_)) => "typed float".to_owned(),
                            Some(Value::String(_)) => "typed string".to_owned(),
                            Some(Value::Boolean(_)) => "typed boolean".to_owned(),
                            Some(Value::List(_)) => "typed list".to_owned(),
                            _ => "typed other".to_owned(),
                        },
                        other => format!("function {other}"),
                    },
                });
                if let Root::Call(call) = expression.root() {
                    for given in call.arguments() {
                        in_value(given.value(), found);
                    }
                }
                for method in expression.methods() {
                    for given in method.arguments() {
                        in_value(given.value(), found);
                    }
                }
            }
            Value::List(items) => items.iter().for_each(|item| in_value(item, found)),
            Value::Pairs(pairs) => {
                for (key, entry) in pairs {
                    in_value(key, found);
                    in_value(entry, found);
                }
            }
            _ => {}
        }
    }
    for step in document.steps() {
        for call in step.calls() {
            for given in call.arguments() {
                in_value(given.value(), found);
            }
        }
    }
}

#[test]
fn the_corpus_holds_each_outcome_of_a_step_each_state_of_its_rows_and_each_cause_of_a_refusal() {
    let mut outcomes = BTreeSet::new();
    let mut causes = BTreeSet::new();
    let mut rows = BTreeSet::new();
    for held in documents() {
        for step in held.run["steps"].as_array().expect("steps") {
            rows.insert(step["count"]["kind"].as_str().expect("a count").to_owned());
            outcomes.insert(
                step["outcome"]["status"]
                    .as_str()
                    .expect("a status")
                    .to_owned(),
            );
            if let Some(cause) = step["outcome"]["cause"]["kind"].as_str() {
                causes.insert(cause.to_owned());
            }
        }
    }
    let census = committed("census.json");
    let words = |name: &str| -> BTreeSet<String> {
        census[name]
            .as_array()
            .expect("a list")
            .iter()
            .map(|word| word.as_str().expect("a word").to_owned())
            .collect()
    };
    assert_eq!(outcomes, words("outcomes"));
    assert_eq!(causes, words("causes"));
    assert_eq!(rows, words("rowsStates"));
}

/// Why no document of the corpus is refused by a rule of a writer.
const WRITER_RULE: &str = "a rule of a writer refuses a writer, and no report of a step holds it; the editor's tests and the grids of the writers hold each rule of a writer";

/// The rules that no document of the corpus is refused by, each with why. The offers give a call
/// three rules at its insertion point and the walk the others the corpus meets, among them those of
/// a pattern, a duration, a time zone, a range, a join's keys, a window given a count of values, a
/// replacement and two `Datetime`s of different time zones, for each of which a document is made by
/// editing one that is allowed. These are the rest.
const NOT_HELD: &[(&str, &str)] = &[
    (
        "field-stands-in-no-element-body",
        "no document the corpus plans gives an item of a struct body a body of elements; the grids of the struct bodies hold each cell of it to Polars",
    ),
    (
        "literal-struct-in-a-group-takes-literals",
        "no document the corpus plans gives a literal `Struct` items in a group or a window; the grids of the struct bodies hold each cell of it to Polars",
    ),
    (
        "struct-body-follows-no-field-of-one-value-in-a-group",
        "no document the corpus plans gives a struct body in an item of another one in a group or a window; the grids of the struct bodies hold each cell of it to Polars",
    ),
    (
        "struct-body-keeps-its-dtype-over-no-group",
        "no document the corpus plans gives a struct body in a group; the grids of the struct bodies and `ask.rs` of the harness hold each cell of it to Polars",
    ),
    (
        "struct-of-one-value-takes-operators-in-a-group",
        "no document the corpus plans gives a struct body in a group; the grids of the struct bodies and `ask.rs` of the harness hold each cell of it to Polars",
    ),
    ("compression-level-fits-the-compression", WRITER_RULE),
    ("size-in-rows-fits-the-index", WRITER_RULE),
    ("data-page-size-is-unsigned", WRITER_RULE),
    ("metadata-keys-are-named-once", WRITER_RULE),
    ("metadata-keeps-arrow-schema", WRITER_RULE),
    ("parquet-struct-has-a-field", WRITER_RULE),
    ("csv-byte-stands-apart-from-values", WRITER_RULE),
    ("csv-column-dtype-is-written", WRITER_RULE),
    (
        "external-compression-level-fits-the-compression",
        WRITER_RULE,
    ),
    ("json-lines-hold-no-binary", WRITER_RULE),
    ("csv-table-has-a-column", WRITER_RULE),
    ("csv-writer-byte-is-one-byte", WRITER_RULE),
    ("csv-writer-quote-char-differs", WRITER_RULE),
    ("extension-fits-the-compression", WRITER_RULE),
    ("float-precision-fits", WRITER_RULE),
    ("line-terminator-ends-a-row", WRITER_RULE),
    ("null-value-needs-no-quotes", WRITER_RULE),
    ("scientific-decimal-comma-needs-a-precision", WRITER_RULE),
    ("temporal-format-needs-no-quotes", WRITER_RULE),
    (
        "path-does-not-begin-with-a-tilde",
        "a rule of the path of a reader or a writer refuses a start or a writer, and no report of a step holds it; the catalogue's and the editor's tests hold each rule of a path",
    ),
    (
        "path-has-no-parent-part",
        "a rule of the path of a reader or a writer refuses a start or a writer, and no report of a step holds it; the catalogue's and the editor's tests hold each rule of a path",
    ),
    (
        "path-is-not-a-url",
        "a rule of the path of a reader or a writer refuses a start or a writer, and no report of a step holds it; the catalogue's and the editor's tests hold each rule of a path",
    ),
    (
        "path-is-not-empty",
        "a rule of the path of a reader or a writer refuses a start or a writer, and no report of a step holds it; the catalogue's and the editor's tests hold each rule of a path",
    ),
    (
        "relative-path-has-plain-parts",
        "a rule of the path of a reader or a writer refuses a start or a writer, and no report of a step holds it; the catalogue's and the editor's tests hold each rule of a path",
    ),
    (
        "relative-path-needs-a-workspace",
        "a rule of the path of a reader or a writer refuses a start or a writer, and no report of a step holds it; the catalogue's and the editor's tests hold each rule of a path",
    ),
    (
        "row-count-is-unsigned",
        "a rule of an argument of a reader refuses a start, and no report of a step holds it; the editor's tests and the grids of the reader entries hold each rule of a reader",
    ),
    (
        "row-index-name-is-no-line-column",
        "a rule of an argument of a reader refuses a start, and no report of a step holds it; the editor's tests and the grids of the reader entries hold each rule of a reader",
    ),
    (
        "row-index-name-is-no-schema-column",
        "a rule of an argument of a reader refuses a start, and no report of a step holds it; the editor's tests and the grids of the reader entries hold each rule of a reader",
    ),
    (
        "row-index-offset-fits-the-index",
        "a rule of an argument of a reader refuses a start, and no report of a step holds it; the editor's tests and the grids of the reader entries hold each rule of a reader",
    ),
    (
        "schema-columns-are-named-once",
        "a rule of an argument of a reader refuses a start, and no report of a step holds it; the editor's tests and the grids of the reader entries hold each rule of a reader",
    ),
    (
        "ignored-extra-columns-are-truncated",
        "a rule of an argument of a reader refuses a start, and no report of a step holds it; the editor's tests and the grids of the reader entries hold each rule of a reader",
    ),
    (
        "infer-schema-length-is-bounded",
        "a rule of an argument of a reader refuses a start, and no report of a step holds it; the editor's tests and the grids of the reader entries hold each rule of a reader",
    ),
    (
        "infer-schema-length-is-positive",
        "a rule of an argument of a reader refuses a start, and no report of a step holds it; the editor's tests and the grids of the reader entries hold each rule of a reader",
    ),
    (
        "new-columns-are-named-once",
        "a rule of an argument of a reader refuses a start, and no report of a step holds it; the editor's tests and the grids of the reader entries hold each rule of a reader",
    ),
    (
        "new-columns-beside-schema-need-a-header",
        "a rule of an argument of a reader refuses a start, and no report of a step holds it; the editor's tests and the grids of the reader entries hold each rule of a reader",
    ),
    (
        "reader-reads-the-dtype",
        "a rule of an argument of a reader refuses a start, and no report of a step holds it; the editor's tests and the grids of the reader entries hold each rule of a reader",
    ),
    (
        "schema-overrides-stand-without-schema",
        "a rule of an argument of a reader refuses a start, and no report of a step holds it; the editor's tests and the grids of the reader entries hold each rule of a reader",
    ),
    (
        "comment-prefix-is-not-empty",
        "a rule of an argument of a reader refuses a start, and no report of a step holds it; the editor's tests and the grids of the reader entries hold each rule of a reader",
    ),
    (
        "csv-byte-is-one-byte",
        "a rule of an argument of a reader refuses a start, and no report of a step holds it; the editor's tests and the grids of the reader entries hold each rule of a reader",
    ),
    (
        "quote-char-differs",
        "a rule of an argument of a reader refuses a start, and no report of a step holds it; the editor's tests and the grids of the reader entries hold each rule of a reader",
    ),
    (
        "array-width-is-a-literal",
        "no document the corpus plans gives `linear_spaces` with `as_array` a `num_samples` that is no integer literal; the grid of the numbers of samples of `linear_spaces` holds each cell of it to Polars",
    ),
    (
        "date-diff-takes-dates-or-times",
        "no document the corpus plans gives `date_diff` a `Time` beside a `Date` or a `Datetime`, or counts `Time` values in a unit of a day or more; the grids of `date_diff` hold each cell of it to Polars",
    ),
    (
        "time-range-bound-is-no-struct",
        "no document the corpus plans gives `time_ranges` a `Struct` as a bound; the grid of the dtypes of the bounds of the ranges for each row holds each cell of it to Polars",
    ),
    (
        "column-place-is-in-the-table",
        "no document the corpus plans reads an index that the table it runs on lacks. Whether one is possible is untested. The grid of the indices of `nth` holds each such cell to Polars",
    ),
    (
        "one-or-zero-fits-the-dtype",
        "no document the corpus plans gives `ones` or `zeros` a dtype for which Python lacks both a one and a zero. Whether one is possible is untested. The grid of the dtypes of `ones` and `zeros` holds each such cell to Python and Polars",
    ),
    (
        "pivot-aggregate-reads-no-column",
        "no document the corpus plans reads a column by its index or its name in a pivot's aggregate. Whether one is possible is untested. The grid of the roots in a pivot's aggregate holds each such cell to Polars",
    ),
    (
        "aggregated-body-is-no-constant",
        "no document the corpus plans gives the body of `list.agg`, `arr.agg` or `arr.eval` anything but `element()`, or that of `cumulative_eval` anything but `element().last()`; the grids of the bodies hold each cell of it to Polars",
    ),
    (
        "cumulative-eval-body-is-scalar",
        "no document the corpus plans gives the body of `cumulative_eval` anything but `element().last()`; the grids of `cumulative_eval` hold each cell of it to Polars",
    ),
    (
        "cumulative-eval-body-reads-no-column-in-a-group",
        "no document the corpus plans gives the body of `cumulative_eval` anything but `element().last()`; the grids of `cumulative_eval` hold each cell of it to Polars",
    ),
    (
        "cumulative-eval-follows-no-scalar-in-a-group",
        "no document the corpus plans follows a scalar with `cumulative_eval` where a group or a window evaluates it; the grids of `cumulative_eval` hold each cell of it to Polars",
    ),
    (
        "cumulative-eval-min-samples-is-unsigned",
        "no document the corpus plans gives `min_samples` of `cumulative_eval`; the grids of `cumulative_eval` hold each cell of it to Polars",
    ),
    (
        "cumulative-eval-body-keeps-its-dtype",
        "no document the corpus plans gives the body of `cumulative_eval` anything but `element().last()`; the grids of `cumulative_eval` hold each cell of it to Polars",
    ),
    (
        "cumulative-eval-window-reads-no-column",
        "no document the corpus plans gives the body of `cumulative_eval` anything but `element().last()`; the grids of `cumulative_eval` hold each cell of it to Polars",
    ),
    (
        "array-eval-body-is-length-preserving",
        "no document the corpus plans gives the body of `arr.eval` anything but `element()`; the grids of the bodies hold each cell of it to Polars",
    ),
    (
        "list-filter-predicate-is-boolean",
        "no document the corpus plans gives `list.filter` a predicate that is no `Boolean`; the grids of the bodies hold each cell of it to Polars",
    ),
    (
        "arg-sort-by-names-its-first-key",
        "no document the corpus plans gives the body of a method of the `list` or the `arr` namespace anything but `element()`, or `element().is_not_null()` for `list.filter`; the grids of the bodies hold each cell of it to Polars",
    ),
    (
        "body-gives-one-column",
        "no document the corpus plans gives the body of a method of the `list` or the `arr` namespace anything but `element()`, or `element().is_not_null()` for `list.filter`; the grids of the bodies hold each cell of it to Polars",
    ),
    (
        "column-in-a-body-meets-the-rows",
        "no document the corpus plans gives the body of a method of the `list` or the `arr` namespace anything but `element()`, or `element().is_not_null()` for `list.filter`; the grids of the bodies hold each cell of it to Polars",
    ),
    (
        "rolling-stands-in-no-element-body",
        "no document the corpus plans gives the body of a method of the `list` or the `arr` namespace anything but `element()`, or `element().is_not_null()` for `list.filter`; the grids of the bodies hold each cell of it to Polars",
    ),
    (
        "name-keep-needs-a-column",
        "no document the corpus plans keeps the name of an expression without a column. Such expressions include integer and string literals, the row count and ranges. Whether such a document is possible is untested. The grid of the roots of a name holds each such cell to Polars",
    ),
    (
        "replacement-list-meets-the-patterns",
        "no document the corpus plans gives `replace_many` two list literals of different lengths, for it edits the documents that are allowed and the lists it is offered are of one string; the grid of the methods that match many patterns holds each cell of it to Polars",
    ),
    (
        "replacement-lists-hold-no-null",
        "no document the corpus plans gives `replace_many` a list literal with a null among its strings, for it edits the documents that are allowed and the lists it is offered hold strings only; the grid of the methods that match many patterns holds each cell of it to Polars",
    ),
    (
        "flat-number-is-no-list",
        "no document the corpus plans gives a literal without an explicit dtype as the indices `list.gather` takes, as the other `Array` of `arr.dot` or beside an `Array` that `list.concat` joins, for it edits the documents that are allowed and offers these a `List` or `Array` column; the grids of a `List` column beside another `List` column hold each cell of it to Polars",
    ),
    (
        "angle-is-not-of-a-struct",
        "no document the corpus plans takes the angle of a `Struct`, for it edits the documents that are allowed and offers the angle only a float; the grid of the angle of a `Struct` in `struct_angle.rs` holds each cell of it to Polars, which overflows its stack on a `Struct` as the first argument and panics on one as the second",
    ),
    (
        "unpivot-values-share-a-dtype",
        "no document the corpus plans unpivots a binary, a categorical or an enum beside a column it has no dtype in common with: its unpivots read no column other than an `Int64` and a `Float64`, and no table of the corpus holds a `Categorical` or an `Enum` column; the grids of the unpivot's columns hold each cell of it to Polars, which panics on them where the walk refuses",
    ),
    (
        "append-without-upcast-meets-one-dtype",
        "no document the corpus plans appends a column to a column of another dtype with `upcast` off; the grids of the lengths hold each cell of it to Polars",
    ),
    (
        "array-cut-is-of-a-constant",
        "no document the corpus plans slices an `Array` with `as_array` by a column or an expression, for it gives `as_array` only with literals, as Polars panics on a null `Array` sliced so; the grids of the slices by a column or an expression hold each cell of it to Polars",
    ),
    (
        "array-cut-keeps-its-dtype",
        "no document the corpus plans slices an `Array` of a dtype that Polars stores as another dtype with `as_array`, for it gives `as_array` only with literals; the grids of the slices hold each cell of it to Polars",
    ),
    (
        "cast-gives-the-named-dtype",
        "no document the corpus plans casts a value to a dtype that Polars does not give of it; the grids in `list_casts.rs` hold each cell of it to Polars",
    ),
    (
        "dtype-of-each-value-is-read",
        "the walk gives no refusal by it: a run does, of a part whose dtype it cannot read, and the run tests in `dageist-polars-fuzz` hold it",
    ),
    (
        "nested-structs-share-fields",
        "the run raises it, where the walk cannot judge a call of lists or arrays of structs, and no document the corpus plans is one; the tests of the run in `dageist-polars-fuzz` hold it",
    ),
    (
        "bound-needs-a-dtype",
        "no document the corpus plans asks a literal without an explicit dtype for its minimum or maximum; the grids of the bounds and of the literals without an explicit dtype hold each cell of it to Polars",
    ),
    (
        "concat-arr-meets-one-dtype",
        "no document the corpus plans gathers values of one class and of two time units, precisions or dynamic integers into an `Array`, for it edits the documents that are allowed and offers an `Array` only the values of one dtype; the grid of the units, zones and precisions of the gathering functions holds each cell of it to Polars",
    ),
    (
        "array-place-is-in-the-width",
        "no document the corpus plans reads an index of an `Array` column beyond its width; the grid of the indices in the width holds each cell of it to Polars",
    ),
    (
        "place-is-not-a-struct",
        "no document the corpus plans reads an index of a `List` column by a `Struct`; the grid of struct indices in `lists.rs` holds each cell of it to Polars, which panics on one where the rows run, as its panic watch records",
    ),
    (
        "key-matches-the-values",
        "no document the corpus plans gives the key of `ewm_mean_by`, `ewm_sum_by` or `interpolate_by` as a scalar beside many values or many beside a scalar; the grids of the keys hold each cell of it to Polars",
    ),
    (
        "decimal-scale-is-in-range",
        "no document the corpus plans parses a string as a `Decimal` of a negative scale or of more than 38 digits; the grid of the settings holds each cell of it to Polars and to Python's own refusal",
    ),
    (
        "seed-is-unsigned",
        "no document the corpus plans gives `hash`, `rank`, `rolling_rank`, `rolling_rank_by` or `shuffle` a negative seed; the grid of the seeds of the catalogue holds each cell of it to Python's own refusal",
    ),
    (
        "json-path-is-valid",
        "no document the corpus plans gives `json_path_match` a path Polars cannot compile; the grid of the paths holds each cell of it to Polars",
    ),
    (
        "integer-base-is-in-range",
        "no document the corpus plans parses a string as an integer in a base below 2 or above 36; the grid of the bases holds each cell of it to Polars",
    ),
    (
        "strptime-dtype-is-a-time",
        "no document the corpus plans gives `strptime` a dtype that is none of `Date`, `Datetime` and `Time`; the grid of the dtypes holds each cell of it to Python's own refusal",
    ),
    (
        "time-format-is-readable",
        "no document the corpus plans gives a method that parses a string as a `Date` or `Datetime` a format of hours without minutes, seconds without hours or a 12-hour time without its meridiem; the grid of the formats holds each cell of it to Polars",
    ),
    (
        "rolling-key-matches-the-values",
        "no document the corpus plans gives the key of a rolling window of a `Duration` as a scalar beside many values or many beside a scalar; the grid of the keys holds each cell of it to Polars",
    ),
    (
        "rolling-min-samples-fits-the-window",
        "no document the corpus plans asks a rolling window of more `min_samples` than it holds; the grid of the settings holds each cell of it to Polars",
    ),
    (
        "literal-beside-values-in-a-group",
        "no document the corpus plans gives a method that maps a literal, or replaces the values of one, the values of a group or an aggregation beside it; the grid of the kernels of a group holds each cell of it to Polars",
    ),
    (
        "lookup-list-is-typed",
        "no document the corpus plans looks a value made of literals up in a list gathered from literals without an explicit dtype; the grid of the lookup holds each cell of it to Polars",
    ),
    (
        "open-number-is-not-reinterpreted",
        "no document the corpus plans reinterprets a literal without an explicit dtype; the grid of the literals without an explicit dtype in `reinterpret.rs` holds each cell of it to Polars",
    ),
    (
        "open-number-floor-divisor-becomes-numeric",
        "no document the corpus plans floor divides a literal without an explicit dtype by a `Null`, a `Categorical`, an `Enum`, a `Binary` or a `Boolean`; the grids of the floor division hold each cell of it to Polars",
    ),
    (
        "moment-is-not-shifted-in-an-open-number",
        "no document the corpus plans shifts a `Date`, `Datetime`, `Duration` or `Time` and fills it with a literal without an explicit dtype; the grid of the shift's fill holds each cell of it to Polars",
    ),
    (
        "struct-is-no-bound-of-a-literal",
        "no document the corpus plans clips a literal by a `Struct`; the grid of the clip by a `Struct` holds each cell of it to Polars",
    ),
    (
        "struct-key-is-not-filled-with-a-number",
        "no document the corpus plans keys a `group_by` by a `Struct` filled with an integer or a float; the grid of the filled keys holds each cell of it to Polars",
    ),
    (
        "one-column-is-needed",
        "no document the corpus plans unnests a `Struct` of several fields where a filter needs one column. Whether one is possible is untested",
    ),
    (
        "to-struct-names-are-distinct",
        "no document the corpus plans names the fields of a `Struct` that a `List` or an `Array` is made into. Whether one is possible is untested",
    ),
    (
        "struct-is-filled-forward-or-backward",
        "no document the corpus plans fills a `Struct` by a `strategy`. Whether one is possible is untested",
    ),
    (
        "written-names-are-distinct",
        "no document the corpus plans writes one name twice by a field of a `Struct`. Whether one is possible is untested",
    ),
    (
        "arrays-meet-at-one-width",
        "the `Array` columns of the corpus's tables all have the width that the tables measure, 2. Thus no document gives an operation two of these columns with different widths",
    ),
    (
        "folded-function-is-no-join-key",
        "no document the corpus plans joins on a `Datetime` or a `Duration` made of numeric literals; the editor's tests assert the refusal of each",
    ),
    (
        "group-window-reads-the-table",
        "no document the corpus plans holds a window in a group by whose keys and aggregates read no column of the table; the grids of the window in the aggregates and of the window as a key hold each cell of it to Polars, each asked in a process of its own",
    ),
    (
        "group-keys-depend-on-the-table",
        "no document the corpus plans groups by keys that are all made of literals and counts the groups; the grid of the group keys holds each cell of it to Polars",
    ),
    (
        "window-input-is-not-widened",
        "no document the corpus plans gives a window function a value of one row that an expression widens. Whether one is possible is untested",
    ),
    (
        "update-columns-share-a-dtype",
        "no `update` the corpus plans has a column of one name in both of its tables, for the names of the columns of the connected table start with `r_`. The grids of `update` hold each cell of it to Polars",
    ),
    (
        "categories-are-the-same",
        "no table of the corpus holds a `Categorical` or an `Enum` column; the grids of the categories hold each cell of it to Polars",
    ),
    (
        "enum-literal-is-a-category",
        "no table of the corpus holds an `Enum` column; the grids of the categories hold each cell of it to Polars",
    ),
    (
        "enum-fill-takes-no-string-literal",
        "no table of the corpus holds an `Enum` column; the grids of the categories hold each cell of it to Polars",
    ),
    (
        "bin-argument-is-valid",
        "no document the corpus plans gives a binning method a count or a list in a form it does not take; the editor's tests assert the refusal of each",
    ),
    (
        "bin-breaks-are-valid",
        "no document the corpus plans gives `bin_intervals` a list of breakpoints; the grids of the breakpoints hold each cell of it to Polars",
    ),
    (
        "bin-count-is-within-bounds",
        "no document the corpus plans gives a count of bins out of its bounds; the editor's tests assert the refusal of each",
    ),
    (
        "bin-count-takes-numeric",
        "the corpus gives the count of `bin_intervals` to numeric columns alone; the grids of the counts hold each cell of it to Polars",
    ),
    (
        "bin-labels-are-one-for-each-bin",
        "the corpus gives each binning method `labels` as `False`; the grid of the labels holds each cell of it to Polars",
    ),
    (
        "cat-to-takes-categories",
        "the corpus gives `cat.to` the dtype `Categorical`; the grid of its dtypes holds each cell of it to Polars",
    ),
];

/// Every word of a rule that a report names as the source of a refusal.
fn rules_in(json: &Json, found: &mut BTreeSet<String>) {
    match json {
        Json::Object(fields) => {
            if fields.get("by").and_then(Json::as_str) == Some("rule")
                && let Some(rule) = fields.get("rule").and_then(Json::as_str)
            {
                found.insert(rule.to_owned());
            }
            fields.values().for_each(|inner| rules_in(inner, found));
        }
        Json::Array(items) => items.iter().for_each(|inner| rules_in(inner, found)),
        _ => {}
    }
}

#[test]
fn the_corpus_holds_a_refusal_by_each_rule_and_each_stage_of_polars_the_tables_give() {
    let grid = grid();
    // Every refusal the tables give a call in a context and after a value of the grid, by its
    // source.
    let mut given: BTreeSet<String> = BTreeSet::new();
    for context in 0..grid.contexts.len() {
        for after in 0..grid.afters.len() {
            for entry in 0..grid.entries.len() {
                if let Cell::Refused(source) = grid.cell(context, after, entry) {
                    given.insert(source_word(source));
                }
            }
        }
    }
    let held_refusals: BTreeSet<String> = held()
        .iter()
        .filter_map(|fact| match &fact.verdict {
            Verdict::Refused(source) => Some(source.clone()),
            _ => None,
        })
        .collect();
    let unheld: Vec<&String> = given
        .iter()
        .filter(|source| !held_refusals.contains(*source))
        .collect();
    assert_eq!(unheld, Vec::<&String>::new());
    // The stage of a table that ran on no rows refuses no call at its insertion point: what Polars
    // refuses only there it refuses at schema resolution or at execution on the other tables as
    // well.
    for stage in [Stage::SchemaResolution, Stage::Execution] {
        assert!(
            given.contains(&format!("polars {}", stage.name())),
            "no call is refused at the stage {}",
            stage.name()
        );
    }
    assert!(!given.contains(&format!("polars {}", Stage::EmptyExecution.name())));

    // Every rule is the source of a refusal in some report, or is declared not to be.
    let mut held_rules = BTreeSet::new();
    for held in documents() {
        rules_in(&held.run, &mut held_rules);
    }
    let not_held: BTreeSet<&str> = Rule::ALL
        .iter()
        .map(|rule| rule.name())
        .filter(|rule| !held_rules.contains(*rule))
        .collect();
    let declared: BTreeSet<&str> = NOT_HELD.iter().map(|(rule, _)| *rule).collect();
    assert_eq!(not_held, declared);
}

/// The reasons a walk says it cannot tell that no document of the corpus is told by, each with why.
const UNKNOWN_NOT_HELD: &[(&str, &str)] = &[
    (
        "the-fields-of-a-struct",
        "no document the corpus plans reads, drops or renames a field of a `Struct` whose fields the walk lost. Whether one is possible is untested",
    ),
    (
        "an-unnest-as-a-key",
        "no document the corpus plans unnests a `Struct` as a join's key. Whether one is possible is untested",
    ),
    (
        "an-unnest-of-no-field",
        "no document the corpus plans unnests a `Struct` that has no field. Whether one is possible is untested",
    ),
    (
        "a-literal-without-dtype-in-a-key",
        "no document the corpus plans makes a `Struct` of a literal without an explicit dtype as a join's key. Whether one is possible is untested",
    ),
    (
        "several-columns-of-a-field-read",
        "no document the corpus plans reads a `Struct` by several names outside a `select` or a `sort`. Whether one is possible is untested",
    ),
    (
        "an-unnest-among-predicates",
        "no document the corpus plans unnests a `Struct` beside another predicate of a `filter`. Whether one is possible is untested",
    ),
    (
        "arithmetic-on-a-struct",
        "no document the corpus plans calculates with a `Struct`. The corpus leaves the fields of such a value unmade. Whether one is possible is untested",
    ),
    (
        "supertype-of-structs-with-other-fields",
        "no document the corpus plans takes the supertype of two `Struct`s whose fields differ. Whether one is possible is untested",
    ),
];

/// Collects the words of every ending that says it cannot tell, in a report.
fn cannot_tell_in(json: &Json, found: &mut BTreeSet<String>) {
    match json {
        Json::Object(fields) => {
            if fields.get("kind").and_then(Json::as_str) == Some("notKnown")
                && let Some(because) = fields.get("because").and_then(Json::as_str)
            {
                found.insert(because.to_owned());
            }
            fields
                .values()
                .for_each(|inner| cannot_tell_in(inner, found));
        }
        Json::Array(items) => items.iter().for_each(|inner| cannot_tell_in(inner, found)),
        _ => {}
    }
}

#[test]
fn the_corpus_holds_a_call_the_walk_cannot_tell_for_each_reason_or_declares_it_not_held() {
    let mut held_reasons = BTreeSet::new();
    for held in documents() {
        cannot_tell_in(&held.run, &mut held_reasons);
    }
    let not_held: BTreeSet<&str> = Unknown::ALL
        .iter()
        .filter(|unknown| !held_reasons.contains(&unknown.to_string()))
        .map(|unknown| unknown.name())
        .collect();
    let declared: BTreeSet<&str> = UNKNOWN_NOT_HELD.iter().map(|(name, _)| *name).collect();
    assert_eq!(not_held, declared);
}

/// The word `facts` writes a source of refusal as.
fn source_word(source: RefusalSource) -> String {
    match source {
        RefusalSource::Rule(rule) => format!("rule {}", rule.name()),
        RefusalSource::Polars(stage) => {
            format!("polars {}", stage.name())
        }
        RefusalSource::Structure => "structure".to_owned(),
    }
}

#[test]
fn what_the_walk_allows_where_the_corpus_puts_a_call_is_what_the_tables_allow_there() {
    let grid = grid();
    let mut disagree = Vec::new();
    let in_the_expressions: HashSet<&str> = parts()
        .iter()
        .filter(|part| part.file == "corpus-methods.json" || part.file == "corpus-roots.json")
        .flat_map(|part| &part.documents)
        .map(|held| held.name.as_str())
        .collect();
    for fact in held() {
        if !in_the_expressions.contains(fact.document.as_str()) {
            continue;
        }
        let (
            Follows::Value {
                dtype,
                result_length,
            },
            Some(context),
        ) = (&fact.follows, &fact.context)
        else {
            continue;
        };
        let (Some(class), Some(result_length), Some(context)) = (
            Representative::from_name(dtype),
            ResultLength::from_name(result_length),
            Context::from_name(context),
        ) else {
            continue;
        };
        if NOT_REACHED
            .iter()
            .any(|(id, word)| *id == fact.entry && *word == result_length.name())
        {
            continue;
        }
        let entry = grid.entry_at(fact.entry);
        let there = grid.cell(
            grid.context_at(context),
            grid.after_at(After::Value {
                dtype: class,
                result_length,
            }),
            entry,
        );
        let tables = matches!(there, Cell::Allowed { .. });
        if tables != (fact.verdict == Verdict::Allowed) {
            disagree.push(format!("{} in {}", fact.entry, fact.document));
        }
    }
    assert_eq!(disagree, Vec::<String>::new());
}

#[test]
fn every_document_writes_as_text_that_reads_back_as_the_same_document() {
    let held = documents();
    let mut failures = Vec::new();
    for reported in &held {
        let text = match dageist_text::write(&reported.model) {
            Ok(text) => text,
            Err(error) => {
                failures.push(format!("{} is not written: {error}", reported.name));
                continue;
            }
        };
        match dageist_text::read(&text, TimeZonePolicy::Validate) {
            Ok(read) if read == reported.model => {}
            Ok(read) => failures.push(format!(
                "{} reads back as another document:\n{text}\n{}\n{}",
                reported.name,
                read.write(),
                reported.model.write()
            )),
            Err(error) => {
                failures.push(format!("{} does not read: {error}\n{text}", reported.name))
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} documents:\n{}",
        failures.len(),
        held.len(),
        failures
            .iter()
            .take(5)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n\n")
    );
}

#[test]
fn the_snapshot_is_what_the_host_reports() {
    // What the node is connected to, which the expressions whose root is an input name.
    let inputs = serde_json::to_value(
        crate::node::inputs_view(
            &super::source::inputs(&Representative::ALL.into_iter().collect()),
            dageist_engine_contract::EngineContext::new(
                crate::test_support::fixture_engine().as_ref(),
                &dageist_engine_contract::RequestContext::within(std::time::Duration::from_secs(
                    60,
                )),
            ),
        )
        .expect("the inputs"),
    )
    .expect("a view serializes");
    for part in parts() {
        let documents: Vec<Json> = part
            .documents
            .iter()
            .map(|held| {
                serde_json::json!({
                    "name": held.name,
                    "document": held.document,
                    "run": held.run,
                })
            })
            .collect();
        snapshot::check(
            &snapshot::CORPUS,
            part.file,
            &serde_json::json!({ "inputs": inputs, "documents": documents }),
        );
    }
}
