//! The corpus: what it holds, held against the engine's own tables and the catalogue, and the
//! snapshot of what it is.
//!
//! Every expectation is written from what the catalogue and the tables say, not from what the
//! generator made: the generator plans from the same tables, so a test that read its plan back
//! would hold nothing. There is no earlier failing run of the corpus writer to show: the writer is
//! new, so these tests establish what it holds and do not repeat a regression.

use std::collections::{BTreeSet, HashSet};
use std::sync::OnceLock;

use dageist_catalog::Applies;
use dageist_catalog::allowed::{Context, Representative, ResultLength};
use dageist_editor::allowed::{After, Unknown};
use dageist_editor::document::Document;
use dageist_engine_contract::{Call, Root, TimeZonePolicy, Value};
use dageist_engine_contract::{RefusalSource, Rule, Stage};
use serde_json::Value as Json;

use super::facts::{Fact, Follows, Verdict, facts};
use super::grid::{Cell, grid};
use super::source::{LIST, VALUE};
use super::{Part, Reported, corpus, planned};
use crate::snapshot::{self, committed};

/// Set to rewrite the snapshot instead of checking it.
const REFRESH: &str = "DAGEIST_REFRESH_CORPUS";

/// The command that refreshes the snapshot.
const REFRESH_COMMAND: &str = "cargo test --offline --locked -p dageist-tauri corpus::tests::the_snapshot_is_what_the_host_reports";

/// The corpus, made once for the whole test binary.
fn parts() -> &'static [Part] {
    static PARTS: OnceLock<Vec<Part>> = OnceLock::new();
    PARTS.get_or_init(corpus)
}

/// Every document of the corpus.
fn documents() -> Vec<&'static Reported> {
    parts().iter().flat_map(|part| &part.documents).collect()
}

/// Every call of every expression in the corpus.
/// The integers and floats an argument writes, one written as a string included.
fn numbers_written(value: &Value) -> Vec<f64> {
    match value {
        Value::Integer(number) => vec![*number as f64],
        Value::Float(number) => vec![*number],
        Value::String(string) => string.trim().parse::<f64>().into_iter().collect(),
        Value::Expression(expression) => {
            let root = match expression.root() {
                Root::Call(call) => Some(call),
                _ => None,
            };
            root.into_iter()
                .chain(expression.methods())
                .flat_map(|call| call.arguments())
                .flat_map(|given| numbers_written(given.value()))
                .collect()
        }
        Value::List(items) => items.iter().flat_map(numbers_written).collect(),
        Value::Pairs(pairs) => pairs
            .iter()
            .flat_map(|(key, entry)| {
                numbers_written(key)
                    .into_iter()
                    .chain(numbers_written(entry))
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
fn no_sample_of_the_corpus_holds_a_number_past_3() {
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
                        for number in numbers_written(given) {
                            assert!(
                                number <= 3.0,
                                "{file}: {} gives {name} the number {number}",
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

/// The calls of a document: its steps, and every first call and method of every expression inside
/// them.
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
    for step in document.steps() {
        for call in step.calls() {
            in_call(call, &mut found);
        }
    }
    found
}

/// The methods the engine allows after a value of a shape in some context that the corpus holds
/// nowhere the walk allows them, each with why. A method the engine allows after a count of values
/// only with an argument that meets the count is one the corpus can give no such argument of: a
/// list of many values is refused by the rule that the values a call meets meet in count, and the
/// argument that `is_in` is allowed is a collection imploded, which the corpus does not give; the
/// other array of `arr.dot` and the indices of `list.gather` are in the same case, a column of many
/// values or an integer that Polars refuses as no `Array` and no `List`. A field read after a count
/// of structs is the other: the values that differ are counted by `value_counts`, whose fields are
/// the column's own name and the count, so the one name the corpus gives a field is no field of it.
/// Renaming the fields is the third: a method added to an expression is given no names, and a
/// struct is refused names that are not as many as its fields.
const NOT_REACHED: [(&str, &str); 7] = [
    ("Expr.arr.dot", "counted"),
    ("Expr.is_in", "counted"),
    ("Expr.list.gather", "counted"),
    ("Expr.struct.field", "counted"),
    ("Expr.struct.rename_fields", "counted"),
    ("Expr.struct.rename_fields", "many"),
    ("Expr.struct.rename_fields", "one"),
];

/// What the engine allows of the methods, by the entry and the word of the shape, over every
/// context and value of the grid.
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
fn every_function_that_begins_an_expression_and_every_call_of_a_condition_is_held_where_the_engine_allows_it()
 {
    let grid = grid();
    let root = grid.after_at(After::Root);
    for (number, entry) in grid.entries.iter().enumerate() {
        let id = entry.id().as_str();
        let at_start = (0..grid.contexts.len())
            .any(|context| matches!(grid.cell(context, root, number), Cell::Allowed { .. }));
        match entry.applies() {
            Applies::Function | Applies::Condition if at_start => {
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
            Applies::Expression | Applies::Function | Applies::Frame | Applies::Grouped => {}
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
fn every_way_an_expression_begins_that_the_census_lists_is_held() {
    let census = committed("census.json");
    let roots: Vec<&Json> = census["roots"].as_array().expect("roots").iter().collect();
    // What the expressions of the corpus's documents begin with, in the census's words.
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
            "no document begins an expression with {word}"
        );
    }
}

/// Notes what each expression of `document` begins with, in the census's words.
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

/// The rules that no document of the corpus is refused by, each with why. The offers give a call
/// three rules at its insertion point and the walk the others the corpus meets, among them those of
/// a pattern, a duration, a time zone, a range, a join's keys, a window given a count of values, a
/// replacement and two `Datetime`s of different time zones, for each of which a document is made by
/// editing one that is allowed. These are the rest.
const NOT_HELD: &[(&str, &str)] = &[
    (
        "column-place-is-in-the-table",
        "no document the corpus plans reads an index that the table it runs on lacks; one was not tried, and may be built; the grid of the indices of `nth` holds each cell of it to Polars",
    ),
    (
        "one-or-zero-fits-the-dtype",
        "no document the corpus plans gives `ones` or `zeros` a dtype that Python has neither one nor zero of; one was not tried, and may be built; the grid of the dtypes of `ones` and `zeros` holds each cell of it to Python and Polars",
    ),
    (
        "pivot-aggregate-reads-no-column",
        "no document the corpus plans reads a column by its index or its name in a pivot's aggregate; one was not tried, and may be built; the grid of the roots in a pivot's aggregate holds each cell of it to Polars",
    ),
    (
        "name-keep-needs-a-column",
        "no document the corpus plans keeps the name of an expression that reads no column, an integer literal or a string literal, the count of the rows or a range; one was not tried, and may be built; the grid of the roots of a name holds each cell of it to Polars",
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
        "no document the corpus plans gives a literal without an explicit dtype as the indices `list.gather` takes, as the other `Array` of `arr.dot` or beside an `Array` that `list.concat` joins, for it edits the documents that are allowed and offers these a `List` or `Array` column; the grids of the `List` columns that meet another `List` column hold each cell of it to Polars",
    ),
    (
        "angle-is-not-of-a-struct",
        "no document the corpus plans takes the angle of a `Struct`, for it edits the documents that are allowed and offers the angle only a float; the grid of the angle of a `Struct` in `struct_angle.rs` holds each cell of it to Polars, which overflows its stack on a `Struct` as the first argument and panics on one as the second",
    ),
    (
        "unpivot-values-share-a-dtype",
        "no document the corpus plans unpivots a binary, a categorical or an enum beside a column it has no dtype in common with, for the tables it plans on hold no column of those dtypes; the grid of the unpivot's columns holds each cell of it to Polars, which panics on them where the walk refuses",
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
        "no document the corpus plans slices an `Array` of `Date`, `Time`, `Datetime`, `Duration` or `Decimal` with `as_array`, for it gives `as_array` only with literals; the grids of the slices hold each cell of it to Polars",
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
        "ewm-key-matches-the-values",
        "no document the corpus plans gives the key of an exponentially weighted method of a `Duration` as one value beside many values or many beside one; the grid of the keys holds each cell of it to Polars",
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
        "integer-base-fits-thirty-two-bits",
        "no document the corpus plans parses a string as an integer in a base that is negative or above 32 bits; the grid of the bases holds each cell of it to Polars",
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
        "no document the corpus plans gives the key of a rolling window of a `Duration` as one value beside many values or many beside one; the grid of the keys holds each cell of it to Polars",
    ),
    (
        "rolling-min-samples-fits-the-window",
        "no document the corpus plans asks a rolling window of more `min_samples` than it holds; the grid of the settings holds each cell of it to Polars",
    ),
    (
        "literal-beside-values-in-a-group",
        "no document the corpus plans gives a method that maps a literal, or replaces the values of one, the values of a group or one value of an aggregate beside it; the grid of the kernels of a group holds each cell of it to Polars",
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
        "open-number-is-not-floor-divided-by-a-null",
        "no document the corpus plans floor divides a literal without an explicit dtype by a null; the grid of the floor division by a null holds each cell of it to Polars",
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
        "no document the corpus plans unnests a `Struct` of several fields where a filter needs one column; one was not tried, and may be built",
    ),
    (
        "to-struct-names-are-distinct",
        "no document the corpus plans names the fields of a `Struct` that a `List` or an `Array` is made into; one was not tried, and may be built",
    ),
    (
        "struct-is-filled-forward-or-backward",
        "no document the corpus plans fills a `Struct` by a `strategy`; one was not tried, and may be built",
    ),
    (
        "written-names-are-distinct",
        "no document the corpus plans writes one name twice by a field of a `Struct`; one was not tried, and may be built",
    ),
    (
        "arrays-meet-at-one-width",
        "the `Array` columns of the corpus's tables are all of the one width the tables measure, 2, so none meets one of another width",
    ),
    (
        "folded-function-is-no-join-key",
        "the one document tried, a `Date` made of integer literals as a join's key, is refused by Polars as the tables record it before the rule is asked; another may hold it",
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
        "no document the corpus plans gives a window function a value of one row that an expression widens; one was not tried, and may be built",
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
        "no document the corpus plans reads, drops or renames a field of a `Struct` whose fields the walk lost; one was not tried, and may be built",
    ),
    (
        "an-unnest-as-a-key",
        "no document the corpus plans unnests a `Struct` as a join's key; one was not tried, and may be built",
    ),
    (
        "an-unnest-of-no-field",
        "no document the corpus plans unnests a `Struct` that has no field; one was not tried, and may be built",
    ),
    (
        "a-literal-without-dtype-in-a-key",
        "no document the corpus plans makes a `Struct` of a literal without an explicit dtype as a join's key; one was not tried, and may be built",
    ),
    (
        "several-columns-of-a-field-read",
        "no document the corpus plans reads a `Struct` by several names outside a `select` or a `sort`; one was not tried, and may be built",
    ),
    (
        "an-unnest-among-predicates",
        "no document the corpus plans unnests a `Struct` beside another predicate of a `filter`; one was not tried, and may be built",
    ),
    (
        "arithmetic-on-a-struct",
        "no document the corpus plans calculates with a `Struct`, whose fields it does not make; one was not tried, and may be built",
    ),
    (
        "supertype-of-structs-with-other-fields",
        "no document the corpus plans takes the supertype of a `Struct` and a `Struct` of other fields; one was not tried, and may be built",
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
    // What the node is connected to, which the expressions that begin with an input name.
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
        snapshot::check_lines(
            part.file,
            &serde_json::json!({ "inputs": inputs, "documents": documents }),
            REFRESH,
            REFRESH_COMMAND,
        );
    }
}
