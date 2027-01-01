//! The five grids of this file hold `Expr.sample` and `Expr.list.sample` to Python and Polars.
//! These methods take some values of a column, or of each sub-list, at random. The grids check that
//! the walk and Polars, asked through its Python API, both allow or both refuse the step of each
//! cell.
//!
//! Python takes `n`, `fraction`, `with_replacement`, `shuffle` and `seed`, and refuses a call that
//! gives both `n` and `fraction` with a `ValueError` before it asks Polars, whatever the values,
//! the receiver, the table and the engine; a call that gives neither takes one value. Polars casts
//! `n` to `UInt32` and reads `fraction` as a fraction, and draws the values at random, so the cells
//! compare the dtypes and the refusals and not the values: a seeded and an unseeded sample are the
//! same cell. `Expr.sample` reads `n` and `fraction` as a scalar; a list's sample may be given a
//! column, a count for each sub-list.
//!
//! With replacement Polars draws all the values of a sample at once and refuses no size first, so
//! no cell asks one that the guard of `dageist_polars_fuzz::sample` holds: samples that can draw
//! more than 16 times the values they follow, a fraction above 3, a size the guard cannot read (it
//! reads a literal of at most 16, and in a document of one step the length of the table and a
//! column or one of its ends) or a third such sample in a document. An axis leaves each such cell
//! out by name, with the reason `SAMPLE_NOT_ASKED`, which is about the harness and not about
//! Polars, exactly where the guard holds the cell's document, and asks the same sizes without
//! replacement, where Polars refuses a size past what it follows before it makes anything and no
//! cell is left out.
//!
//! What the grids cross, each in its own grid:
//!
//! - the forms: both entries, every column of the world as what the call follows in four forms,
//!   with neither `n` nor `fraction`, each given alone, both given, and an `n` that is a column, a
//!   `head`, an arithmetic of a column, the length of the table, the first value of a column, a sum
//!   and the length of an imploded column, and a `fraction` that is a column and the first value of
//!   one, each with `with_replacement` not set, false and true;
//! - the literals: each of `n` and `fraction` given a literal a quick run keeps of every value
//!   type, without an explicit dtype and with each group of dtype, with and without replacement;
//! - the Boolean parameters: `shuffle` not set, true, false and null, `with_replacement` not set
//!   and true, a seed, and the size of the default and of two values;
//! - the contexts: every context, over a column, a scalar and the first row, with seven calls that
//!   take the default, a count, the length of the table and fractions;
//! - the counts: a sample, without replacement of 1 and 2 values and with it of the default and of
//!   1 to 4 values, and one with replacement given the dtype `Boolean` as `n`, beside a column, a
//!   `head` and another sample, in a `select`, in `with_columns` and as the keys of a `group_by`,
//!   on the table's rows and on a table of zero rows. These are the contexts where the walk
//!   compares the counts of values that stand side by side. A scalar passes that comparison beside
//!   any other. With replacement a sample of equal counts is allowed beside another, and one of
//!   unequal counts is refused, as the walk says; a table of zero rows gives a sample with
//!   replacement no value whatever `n` is.
//!
//! Every grid asks each engine Polars executes a query with, the one it picks, the in-memory one
//! and the streaming one, on a table of three rows and, beside it, on a table of zero rows, as the
//! tables count a combination.
//!
//! What the grids leave out, and why:
//!
//! - the counts of the two branches of a condition and of the values of a replacement, where the
//!   walk also compares counts (`Rule::ValuesMeetInCount`, in `walk/expressions.rs`): the grid of
//!   the contexts puts one sample at the value of a condition and at its predicate, against a
//!   column or a null, and no grid of the samples puts two samples, or a sample and another counted
//!   value, in the branches of a condition or among the values of a replacement. Other grids hold
//!   counted values there: `group_keys.rs`, `ranges.rs` and `literals_without_dtype.rs` put counted
//!   values in the branches of a condition, and `replace.rs` crosses a column, a scalar and a count
//!   of two values as the `old`, `new` and `default` of a replacement.
//!
//! What the axes leave out, and why, each on its axis:
//!
//! - `with_replacement` given null, and `with_replacement` or `shuffle` given a string: Python
//!   refuses it with a `TypeError`, where `shuffle` given null is accepted, is the default and is
//!   crossed by the grid of the Boolean parameters;
//! - the seed edges, which `seeds.rs` crosses over every method that takes one;
//! - `n` written as `None`: a document holds no such argument;
//! - the contexts beyond the grid of the contexts, and the literals beyond the grid of the numeric
//!   literals.

use dageist_editor::document::WalkRefusal;
use dageist_engine_contract::{RefusalSource, Rule};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Scale, Verdicts};
use dageist_polars_fuzz::doc::{
    self, call, column, column_call, column_then, expression_from, many, then,
};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::sample;
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::Engine;
use serde_json::{Map, Value, json};

use super::rolling::{
    ExpressionContext, Form, given, known_unbuildable, select, where_a_literal_does_not_cast,
};
use super::shared_lines::no_value_to_cast;

/// The entries the grids hold.
const SAMPLE: &str = "Expr.sample";
const LIST_SAMPLE: &str = "Expr.list.sample";

/// The rule that holds Python's refusal of a call that gives both `n` and `fraction`.
const BOTH: &str = "sample-takes-n-or-a-fraction";

/// A Boolean parameter: not in the call, written as null, or set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BooleanParameter {
    NotSet,
    Null,
    Set(bool),
}

impl BooleanParameter {
    fn json(self) -> Option<Value> {
        match self {
            Self::NotSet => None,
            Self::Null => Some(json!({ "boolean": null })),
            Self::Set(set) => Some(doc::boolean(set)),
        }
    }

    const fn words(self) -> &'static str {
        match self {
            Self::NotSet => "not set",
            Self::Null => "null",
            Self::Set(true) => "true",
            Self::Set(false) => "false",
        }
    }
}

/// What a call of a sample is given.
#[derive(Debug, Clone)]
struct Given {
    n: Option<Value>,
    fraction: Option<Value>,
    with_replacement: BooleanParameter,
    shuffle: BooleanParameter,
    seed: Option<i64>,
}

impl Given {
    const fn neither() -> Self {
        Self {
            n: None,
            fraction: None,
            with_replacement: BooleanParameter::NotSet,
            shuffle: BooleanParameter::NotSet,
            seed: None,
        }
    }

    const fn gives_both(&self) -> bool {
        self.n.is_some() && self.fraction.is_some()
    }

    fn arguments(&self) -> Map<String, Value> {
        let mut arguments = Map::new();
        if let Some(n) = &self.n {
            arguments.insert("n".to_owned(), n.clone());
        }
        if let Some(fraction) = &self.fraction {
            arguments.insert("fraction".to_owned(), fraction.clone());
        }
        if let Some(boolean) = self.with_replacement.json() {
            arguments.insert("with_replacement".to_owned(), boolean);
        }
        if let Some(boolean) = self.shuffle.json() {
            arguments.insert("shuffle".to_owned(), boolean);
        }
        if let Some(seed) = self.seed {
            arguments.insert("seed".to_owned(), doc::integer(seed));
        }
        arguments
    }

    /// Whether the guard holds a case of a sample with these arguments back, on a table of three
    /// rows: the axes leave out each such cell by name.
    fn is_held(&self) -> bool {
        let text = doc::document(vec![doc::step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression_from(
                column_call("n"),
                vec![call(SAMPLE, Value::Object(self.arguments()))],
            )]) }),
        )]);
        let table = World::get().of(&["Int64"]);
        sample::past_what_is_asked(&text, &[&table], &[])
    }
}

/// A method and the column of the world that it takes as its own.
#[derive(Debug, Clone)]
struct Method {
    id: &'static str,
    receiver: &'static str,
}

fn methods() -> Choices<Method> {
    Choices::new("method")
        .with(
            SAMPLE,
            Method {
                id: SAMPLE,
                receiver: "Int64",
            },
        )
        .with(
            LIST_SAMPLE,
            Method {
                id: LIST_SAMPLE,
                receiver: "List(Int64)",
            },
        )
}

fn engines() -> Choices<Engine> {
    Choices::of(
        "engine",
        [
            ("the one Polars picks", Engine::Auto),
            ("in memory", Engine::InMemory),
            ("streaming", Engine::Streaming),
        ],
    )
}

fn small(number: i64) -> Value {
    Written::Integer(number).expression(None)
}

fn share(number: f64) -> Value {
    Written::Float(number).expression(None)
}

fn null() -> Value {
    Written::Null.expression(None)
}

/// The expressions a call is given as `n`, which `Expr.sample` reads as a scalar: a column, a
/// `head` of it, an arithmetic of it, the length of the table, its first value, its sum and the
/// length of an imploded column.
fn scalar_forms() -> Vec<(&'static str, Value)> {
    vec![
        ("n=a column", column("n")),
        (
            "n=a head of one value",
            column_then(
                "n",
                vec![call("Expr.head", json!({ "n": doc::integer_literal(1) }))],
            ),
        ),
        (
            "n=a column plus one",
            column_then(
                "n",
                vec![call(
                    "Expr.add",
                    json!({ "other": doc::integer_literal(1) }),
                )],
            ),
        ),
        (
            "n=the length of the table",
            expression_from(call("polars.len", json!({})), Vec::new()),
        ),
        (
            "n=the first value",
            column_then("n", vec![call("Expr.first", json!({}))]),
        ),
        (
            "n=the sum",
            column_then("n", vec![call("Expr.sum", json!({}))]),
        ),
        (
            "n=the length of what a column imploded holds",
            column_then(
                "n",
                vec![
                    call("Expr.implode", json!({})),
                    call("Expr.list.len", json!({})),
                ],
            ),
        ),
    ]
}

/// Every size a call is given, as an axis named `name`, each with `with_replacement` not set, false
/// and true; the cells the guard holds back are left out by name.
fn forms(name: &'static str) -> Choices<Given> {
    let mut sizes: Vec<(String, Given)> = vec![("neither".to_owned(), Given::neither())];
    for number in [0, 1, 2, 4] {
        sizes.push((
            format!("n={number}"),
            Given {
                n: Some(small(number)),
                ..Given::neither()
            },
        ));
    }
    sizes.push((
        "n=null".to_owned(),
        Given {
            n: Some(null()),
            ..Given::neither()
        },
    ));
    for number in [0.0, 0.5, 1.0, 1.5, -0.5] {
        sizes.push((
            format!("fraction={number:?}"),
            Given {
                fraction: Some(share(number)),
                ..Given::neither()
            },
        ));
    }
    sizes.push((
        "fraction=null".to_owned(),
        Given {
            fraction: Some(null()),
            ..Given::neither()
        },
    ));
    for (label, n, fraction) in [
        ("both n=1 and fraction=0.5", small(1), share(0.5)),
        ("both n=0 and fraction=0.0", small(0), share(0.0)),
        ("both n=null and fraction=null", null(), null()),
    ] {
        sizes.push((
            label.to_owned(),
            Given {
                n: Some(n),
                fraction: Some(fraction),
                ..Given::neither()
            },
        ));
    }
    for (label, n) in scalar_forms() {
        sizes.push((
            label.to_owned(),
            Given {
                n: Some(n),
                ..Given::neither()
            },
        ));
    }
    // A fraction that is a column or the first value of one, which `Expr.sample` reads as a scalar
    // (the rule `parameter-takes-one-value` holds it) and `Expr.list.sample` as one for each
    // sub-list.
    for (label, fraction) in [
        ("fraction=a column", column("n")),
        (
            "fraction=the first value",
            column_then("n", vec![call("Expr.first", json!({}))]),
        ),
    ] {
        sizes.push((
            label.to_owned(),
            Given {
                fraction: Some(fraction),
                ..Given::neither()
            },
        ));
    }
    let mut axis = Choices::new(name);
    for (label, size) in sizes {
        for replacement in [
            BooleanParameter::NotSet,
            BooleanParameter::Set(false),
            BooleanParameter::Set(true),
        ] {
            let given = Given {
                with_replacement: replacement,
                ..size.clone()
            };
            let label = format!("{label}, with_replacement {}", replacement.words());
            axis = if given.is_held() {
                axis.leave_out(label, doc::SAMPLE_NOT_ASKED)
            } else {
                axis.with(label, given)
            };
        }
    }
    axis.leave_out(
        "with_replacement given null, or either Boolean given a string",
        "Python refuses it with a TypeError before Polars is asked, as it refuses a Boolean \
         parameter given another dtype for any method; shuffle given null is accepted and is its \
         default, which the grid of the Boolean parameters crosses",
    )
    .leave_out(
        "n written as None",
        "a document holds no such argument: a parameter that is not given is not in the call",
    )
}

/// What a cell reads: a column of the world, in a form.
#[derive(Debug, Clone)]
struct Receiver(Column, Form);

fn receivers() -> Choices<Receiver> {
    let mut axis = Choices::new("receiver");
    for (label, held) in World::get().columns("receiver").iter() {
        for (form_label, form) in [
            ("a column", Form::Column),
            ("a scalar", Form::Scalar),
            ("the first row", Form::FirstRow),
            ("a literal", Form::Literal),
        ] {
            let name = format!("{label} {form_label}");
            let is_literal = match form {
                Form::Literal => held.class.and_then(literals::one_of).is_some(),
                _ => true,
            };
            axis = if is_literal {
                axis.with(name, Receiver(held.clone(), form))
            } else {
                axis.leave_out(
                    name,
                    "the editor writes no literal of a list, an array or a struct, nor of a class \
                     whose dtype a document cannot write, or the tables have no class of",
                )
            };
        }
    }
    for left in World::get().columns("receiver").left_out() {
        axis = axis.leave_out(left.label.clone(), left.reason.clone());
    }
    axis.one_of_each(
        Scale::of_run(),
        "form of a column and dtype group: one column of each dtype group or dtype with no class",
        |_, Receiver(held, form)| format!("{} {form:?}", held.dtype_group()),
    )
}

/// What a cell asks.
#[derive(Debug, Clone)]
enum Asks {
    /// One call after a base expression, in a context.
    One {
        method: Method,
        receiver: Receiver,
        given: Given,
        expression_context: ExpressionContext,
    },
    /// Two values beside one another in a context where the walk compares their counts.
    Pair {
        first: Given,
        second: Beside,
        side_by_side: SideBySide,
    },
}

/// What stands beside a sample in a pair.
#[derive(Debug, Clone)]
enum Beside {
    /// A sample of `n` values, or of the default, with replacement where `replaces` is set.
    Sample {
        n: Option<i64>,
        replaces: bool,
    },
    Head(i64),
    Column,
}

impl Beside {
    fn expression(&self) -> Value {
        match self {
            Self::Sample { n, replaces } => column_then(
                "n",
                vec![call(
                    SAMPLE,
                    Value::Object(
                        Given {
                            n: n.map(small),
                            with_replacement: if *replaces {
                                BooleanParameter::Set(true)
                            } else {
                                BooleanParameter::NotSet
                            },
                            ..Given::neither()
                        }
                        .arguments(),
                    ),
                )],
            ),
            Self::Head(n) => column_then("n", vec![call("Expr.head", json!({ "n": small(*n) }))]),
            Self::Column => column("n"),
        }
    }
}

/// The contexts this grid crosses where the walk compares the counts of values that stand side by
/// side: the items of a `select`, the columns `with_columns` adds, whose counts it also compares
/// with the table's rows, and the keys of a `group_by`. The branches of a condition and the values
/// of a replacement are contexts where it compares counts too, which no grid of the samples crosses
/// with two samples, or a sample and another counted value (the header of the file says which grids
/// hold counted values there).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SideBySide {
    Select,
    WithColumns,
    GroupKeys,
}

impl SideBySide {
    fn case(self, items: Vec<Value>, working: polars::prelude::DataFrame) -> Result<Case, String> {
        match self {
            Self::Select => Case::of_step(
                "LazyFrame.select",
                json!({ "exprs": many(items) }),
                working,
                Connections::new(),
            ),
            Self::WithColumns => Case::of_step(
                "LazyFrame.with_columns",
                json!({ "exprs": many(items) }),
                working,
                Connections::new(),
            ),
            Self::GroupKeys => Case::of_grouping(
                json!({ "by": many(items) }),
                vec![call("LazyGroupBy.len", json!({}))],
                working,
                Connections::new(),
            ),
        }
    }
}

/// The expression and the case a cell asks.
fn case_of(asks: &Asks) -> Result<Case, String> {
    match asks {
        Asks::One {
            method,
            receiver: Receiver(held, form),
            given: arguments,
            expression_context,
        } => {
            let (receiver, mut methods) =
                given(held, *form, *expression_context, "as the receiver")?;
            methods.push(call(method.id, Value::Object(arguments.arguments())));
            let expression = expression_from(receiver, methods);
            let working = World::get().of(&[held.label.as_str()]);
            match expression_context {
                ExpressionContext::Context(context) => {
                    dageist_polars_fuzz::contexts::at(*context, expression, working)
                }
                ExpressionContext::Window | ExpressionContext::WindowThatJoins => {
                    let mut over = json!({ "partition_by": many(vec![column("k")]) });
                    if *expression_context == ExpressionContext::WindowThatJoins {
                        over["mapping_strategy"] = json!({ "choice": "join" });
                    }
                    Case::of_step(
                        "LazyFrame.select",
                        json!({ "exprs": many(vec![then(expression, [call("Expr.over", over)])]) }),
                        working,
                        Connections::new(),
                    )
                }
                ExpressionContext::PivotAggregate => Case::of_step(
                    "LazyFrame.pivot",
                    json!({
                        "on": { "columns": ["k"] },
                        "on_columns": { "table": "on_k" },
                        "index": { "columns": ["n"] },
                        "values": { "columns": [held.name] },
                        "aggregate_function": expression,
                    }),
                    working,
                    Connections::new().table(
                        "on_k",
                        polars::prelude::df!("k" => ["a", "b"]).expect("the values"),
                    ),
                ),
            }
        }
        Asks::Pair {
            first,
            second,
            side_by_side,
        } => {
            let held = World::get().column("Int64");
            let sampled = expression_from(
                column_call(&held.name),
                vec![call(SAMPLE, Value::Object(first.arguments()))],
            );
            side_by_side.case(
                vec![sampled, second.expression()],
                World::get().of(&["Int64"]),
            )
        }
    }
}

fn refused_by_the_rule(refusal: &WalkRefusal) -> bool {
    matches!(refusal.refusal().source(), RefusalSource::Rule(rule) if rule.name() == BOTH)
}

fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_the_empty_table()
        .with_dtypes_beyond_the_rows()
        .cannot_tell(|_| true)
}

/// One cell of the grids.
#[derive(Default)]
struct Point {
    method: Option<Method>,
    receiver: Option<Receiver>,
    given: Option<Given>,
    expression_context: Option<ExpressionContext>,
    second: Option<Beside>,
    side_by_side: Option<SideBySide>,
    engine: Option<Engine>,
}

impl Point {
    fn asks(&self) -> Result<Asks, String> {
        let given = self.given.clone().ok_or("no call")?;
        if let Some(second) = &self.second {
            return Ok(Asks::Pair {
                first: given,
                second: second.clone(),
                side_by_side: self.side_by_side.unwrap_or(SideBySide::Select),
            });
        }
        let method = self.method.clone().ok_or("no method")?;
        let receiver = match &self.receiver {
            Some(receiver) => receiver.clone(),
            None => Receiver(World::get().column(method.receiver).clone(), Form::Column),
        };
        Ok(Asks::One {
            method,
            receiver,
            given,
            expression_context: self.expression_context.unwrap_or_else(select),
        })
    }
}

/// The judgement of a cell: the walk and Polars each say allow or refuse. A call that gives both
/// `n` and `fraction` is held to the one refusal of the walk that is Python's, by the rule; every
/// other call is held to a refusal that is not by it.
fn judged(point: &Point, question: &Question) -> Judged<Outcome> {
    let mut question = point.engine.map_or(*question, |engine| question.on(engine));
    let asks = point.asks();
    question.walk_counts = match &asks {
        Ok(Asks::One { given, .. } | Asks::Pair { first: given, .. }) if given.gives_both() => {
            refused_by_the_rule
        }
        _ => |refusal| !refused_by_the_rule(refusal),
    };
    question.judge(asks.and_then(|asks| case_of(&asks)))
}

const SELECT_ONLY_FORMS: &str = "every form of the call is crossed in a select only: the grid of the \
     contexts crosses seven calls in every context over three forms of a column, and a context does \
     not read what a sample is given differently, except that Polars may not evaluate a call there";

fn forms_cells() -> Grid<Point> {
    Grid::<Point>::new("samples-forms")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_FORMS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(methods(), |point, method| {
            point.method = Some(method.clone())
        })
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone())
        })
        .axis(forms("given"), |point, given| {
            point.given = Some(given.clone())
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
}

/// The numeric literals given as `n` and as `fraction`, with each dtype a literal is given, with
/// and without replacement, as an axis named `size`.
fn numeric_literals() -> Choices<Given> {
    let values = literals::values_of_run(8);
    let words = literals::dtype_words_of_run();
    let mut axis = Choices::new("size");
    for parameter in ["n", "fraction"] {
        for (label, written) in values.iter() {
            for (word_label, word) in words.iter() {
                for replacement in [BooleanParameter::NotSet, BooleanParameter::Set(true)] {
                    let literal = Some(written.expression(word.as_deref()));
                    let given = Given {
                        n: literal.clone().filter(|_| parameter == "n"),
                        fraction: literal.filter(|_| parameter == "fraction"),
                        with_replacement: replacement,
                        ..Given::neither()
                    };
                    let label = format!(
                        "{parameter}={label} as {word_label}, with_replacement {}",
                        replacement.words()
                    );
                    axis = if given.is_held() {
                        axis.leave_out(label, doc::SAMPLE_NOT_ASKED)
                    } else {
                        axis.with(label, given)
                    };
                }
            }
        }
    }
    axis
}

fn numeric_literals_cells() -> Grid<Point> {
    Grid::<Point>::new("samples-numeric-literals")
        .axis(methods(), |point, method| {
            point.method = Some(method.clone())
        })
        .axis(numeric_literals(), |point, given| {
            point.given = Some(given.clone())
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
}

/// The size of the default and of two values, as an axis named `size`.
fn default_and_two() -> Choices<Option<i64>> {
    Choices::new("size")
        .with("the default", None)
        .with("n=2", Some(2))
}

fn boolean_parameters_cells() -> Grid<Point> {
    Grid::<Point>::new("samples-boolean-parameters")
        .axis(methods(), |point, method| {
            point.method = Some(method.clone())
        })
        .axis(default_and_two(), |point, size| {
            point.given = Some(Given {
                n: size.map(small),
                ..Given::neither()
            });
        })
        .axis(
            Choices::of(
                "shuffle",
                [
                    BooleanParameter::NotSet,
                    BooleanParameter::Set(true),
                    BooleanParameter::Set(false),
                    BooleanParameter::Null,
                ]
                .map(|boolean| (boolean.words(), boolean)),
            ),
            |point, boolean| {
                if let Some(given) = &mut point.given {
                    given.shuffle = *boolean;
                }
            },
        )
        .axis(
            Choices::of(
                "with_replacement",
                [BooleanParameter::NotSet, BooleanParameter::Set(true)]
                    .map(|boolean| (boolean.words(), boolean)),
            )
            .leave_out(
                "false, null and a string",
                "false is not set, which the grid of the forms crosses, and Python refuses null \
                 and a string with a TypeError",
            ),
            |point, boolean| {
                if let Some(given) = &mut point.given {
                    given.with_replacement = *boolean;
                }
            },
        )
        .axis(
            Choices::of("seed", [("not set", None), ("0", Some(0)), ("1", Some(1))]).leave_out(
                "the edges of a seed",
                "`seeds.rs` crosses the seed of every method that takes one with its edges",
            ),
            |point, seed| {
                if let Some(given) = &mut point.given {
                    given.seed = *seed;
                }
            },
        )
        .axis(engines(), |point, engine| point.engine = Some(*engine))
}

/// The calls a context is crossed with, as an axis named `call`.
fn context_calls() -> Choices<Given> {
    let call_of =
        |n: Option<Value>, fraction: Option<Value>, replacement: BooleanParameter| Given {
            n,
            fraction,
            with_replacement: replacement,
            ..Given::neither()
        };
    Choices::new("call")
        .with("sample()", call_of(None, None, BooleanParameter::NotSet))
        .with(
            "sample(1)",
            call_of(Some(small(1)), None, BooleanParameter::NotSet),
        )
        .with(
            "sample(2)",
            call_of(Some(small(2)), None, BooleanParameter::NotSet),
        )
        .with(
            "sample(n=the length of the table)",
            call_of(
                Some(expression_from(call("polars.len", json!({})), Vec::new())),
                None,
                BooleanParameter::NotSet,
            ),
        )
        .with(
            "sample(fraction=1.0)",
            call_of(None, Some(share(1.0)), BooleanParameter::NotSet),
        )
        .with(
            "sample(fraction=0.5)",
            call_of(None, Some(share(0.5)), BooleanParameter::NotSet),
        )
        .with(
            "sample(n=1, fraction=0.5)",
            call_of(Some(small(1)), Some(share(0.5)), BooleanParameter::NotSet),
        )
        .with(
            "sample(2, with_replacement=true)",
            call_of(Some(small(2)), None, BooleanParameter::Set(true)),
        )
}

/// The calls of the grid of the contexts that give no replacement: not set, as every call but the
/// last is.
const CONTEXT_CALLS_WITHOUT_REPLACEMENT: [&str; 7] = [
    "sample()",
    "sample(1)",
    "sample(2)",
    "sample(n=the length of the table)",
    "sample(fraction=1.0)",
    "sample(fraction=0.5)",
    "sample(n=1, fraction=0.5)",
];

fn contexts_cells() -> Grid<Point> {
    Grid::<Point>::new("samples-contexts")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| point.expression_context = Some(*expression_context),
        )
        .axis(methods(), |point, method| {
            point.method = Some(method.clone())
        })
        .axis(
            Choices::of(
                "form",
                [
                    ("a column", Form::Column),
                    ("a scalar", Form::Scalar),
                    ("the first row", Form::FirstRow),
                ],
            )
            .leave_out(
                "a literal",
                "it gives a scalar, as the first value of a column does: the grid of the forms \
                 crosses every form in a select",
            ),
            |point, form| {
                let receiver = point
                    .method
                    .as_ref()
                    .map_or("Int64", |method| method.receiver);
                point.receiver = Some(Receiver(World::get().column(receiver).clone(), *form));
            },
        )
        .axis(context_calls(), |point, given| {
            point.given = Some(given.clone())
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
}

/// What stands beside a sample, as an axis named `beside`: a sample without replacement of 1 and of
/// 2, and with replacement of the default and of 1 to 4 values, a `head` of 1 to 4 values and a
/// column.
fn besides() -> Choices<Beside> {
    let mut axis = Choices::new("beside");
    for n in [1, 2] {
        axis = axis.with(
            format!("a sample of {n}"),
            Beside::Sample {
                n: Some(n),
                replaces: false,
            },
        );
    }
    axis = axis.with(
        "a sample of the default, with replacement",
        Beside::Sample {
            n: None,
            replaces: true,
        },
    );
    for n in 1..=4 {
        axis = axis.with(
            format!("a sample of {n}, with replacement"),
            Beside::Sample {
                n: Some(n),
                replaces: true,
            },
        );
    }
    for n in 1..=4 {
        axis = axis.with(format!("a head of {n}"), Beside::Head(n));
    }
    axis.with("a column", Beside::Column)
}

/// The sample that stands first, as an axis named `sample`: without replacement of 1 and of 2, and
/// with replacement of the default and of 1 to 4 values.
fn first_samples() -> Choices<Given> {
    let mut axis = Choices::new("sample");
    for (label, n) in [("of 1", 1), ("of 2", 2)] {
        axis = axis.with(
            label,
            Given {
                n: Some(small(n)),
                ..Given::neither()
            },
        );
    }
    axis = axis.with(
        "of the default, with replacement",
        Given {
            with_replacement: BooleanParameter::Set(true),
            ..Given::neither()
        },
    );
    for n in 1..=4 {
        axis = axis.with(
            format!("of {n}, with replacement"),
            Given {
                n: Some(small(n)),
                with_replacement: BooleanParameter::Set(true),
                ..Given::neither()
            },
        );
    }
    // A count that is a literal given the dtype `Boolean`, which Polars casts to 1 whatever the
    // integer is: the one value that a sample of 2 with replacement is not.
    axis.with(
        "of 2 as Boolean, with replacement",
        Given {
            n: Some(Written::Integer(2).expression(Some("Boolean"))),
            with_replacement: BooleanParameter::Set(true),
            ..Given::neither()
        },
    )
}

fn counts_cells() -> Grid<Point> {
    Grid::<Point>::new("samples-counts")
        .axis(first_samples(), |point, given| {
            point.given = Some(given.clone());
        })
        .axis(besides(), |point, second| {
            point.second = Some(second.clone())
        })
        .axis(
            Choices::of(
                "in",
                [
                    ("select", SideBySide::Select),
                    ("with_columns", SideBySide::WithColumns),
                    ("group keys", SideBySide::GroupKeys),
                ],
            ),
            |point, side_by_side| point.side_by_side = Some(*side_by_side),
        )
        .axis(engines(), |point, engine| point.engine = Some(*engine))
}

fn grid_of(cells: Grid<Point>) -> Verdicts<Outcome> {
    let question = question();
    cells.judge(|point| judged(point, &question))
}

/// The words of the refusal of a sample larger than what it follows, without replacement.
const POPULATION: &str = "cannot take a larger sample than the total population";

/// What the walk says where it refuses a count of values that the data or the arguments decide.
const COUNT_WORDS: [&str; 3] = [
    "rule values-meet-in-count",
    "rule window-input-is-not-counted",
    "neither 1 nor the height of the table, cannot end in",
];

/// The patterns of the cells of one grid that give no replacement, from a pattern that names the
/// rest of what a line says: a sample with replacement has no refusal for what it follows, so a
/// line about one is scoped to these cells.
type Without = fn(Pattern) -> Vec<Pattern>;

/// What stands in every grid: what the editor cannot write, a value that does not cast to the dtype
/// it is given, a sample without replacement that Polars refuses for what it follows, and a
/// fraction of a sub-list outside 0 to 1 without replacement. `without` names the cells of the grid
/// that give no replacement.
fn known_shared(without: Without) -> Vec<Known<Kind>> {
    let mut known: Vec<Known<Kind>> = known_unbuildable();
    known.extend(where_a_literal_does_not_cast(
        Kind::BuildRefusesOnly,
        "the value does not cast to the dtype it is given: an integer out of its range, a \
         string that does not parse into it, a float that overflows it. The step \
         engine refuses the step when it builds the literal, as Python's lit does, and the \
         walk allows it, though it could foretell it by casting the value as the catalogue \
         does (#225)",
        &["conversion from `", "casting from ", "cannot cast "],
    ));
    known.extend(["size", "given"].map(|axis| {
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of(axis, ["n=null", "fraction=null"]),
            "the table of the schema refuses a cast of an integer to the dtype Null, which the \
             null given as the count or the fraction is, where Polars folds it (#228)",
        )
        .saying("to `null` failed")
        .shared()
    }));
    known.extend(["size", "given"].map(|axis| {
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of(axis, ["n=null as Binary", "fraction=null as Binary"]),
            "Polars takes a null of `Binary` as the count or the fraction and gives no value of it; \
             the tables measured the cast of the non-null values of `Binary`, which Polars refuses \
             (#228)",
        )
        .saying("casting from BinaryView to")
        .shared()
    }));
    known.extend(without(Pattern::new()).into_iter().map(|pattern| {
        Known::new(
            Kind::PolarsRefusesOnly,
            pattern,
            "without replacement Polars refuses a sample of more values than it follows, which the \
             rows decide, a table of zero rows having no value to follow, and which the elements \
             of each sub-list decide for its sample; the walk allows it where it does not know \
             what the data hold",
        )
        .saying(POPULATION)
        .shared()
    }));
    known.extend(
        without(Pattern::new().is("method", LIST_SAMPLE))
            .into_iter()
            .map(|pattern| {
                Known::new(
                    Kind::PolarsRefusesOnly,
                    pattern,
                    "Polars refuses a fraction of the values of a sub-list outside 0 to 1 without \
                     replacement, whatever the data hold and on a table of zero rows too, where \
                     the walk reads no literal value of a fraction (#224)",
                )
                .saying("fraction must be between")
                .shared()
            }),
    );
    known
}

/// What the walk and Polars say apart where a call is given a numeric literal as `n`.
fn known_of_the_literal_counts(axis: &'static str) -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().starts(axis, "n="),
            "Polars casts the count to UInt32, strictly, at execution, and refuses a negative \
             count, one it cannot cast, a string that does not parse as an integer and a value of \
             a Date, a Datetime or a Duration; the walk reads no value of a count (#229)",
        )
        .saying("failed in column 'literal'")
        .shared(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().starts(axis, "n="),
            "the tables measured the count as a string that does not parse into a numeric dtype, \
             and refuse the numeric string that Polars casts to a count where it accepts one (#229)",
        )
        .saying("conversion from `str` to `u32` failed")
        .shared(),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().starts(axis, "n="),
            "Polars casts a float to the integer of a count, truncating its fractional part, and \
             the walk does not know the dtype of a float given where an integer count goes (#229)",
        )
        .saying("the dtype of an argument of")
        .shared(),
    ]
}

/// A literal that Polars panics on where it builds its own message for the value it refuses.
fn known_of_the_panics() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .contains_one_of("size", ["=2147483647 as Date", "=2147483647.0 as Date"]),
            "Polars panics where a `Date` literal is out of the range of dates it holds, when it \
         formats the expression as it refuses the count or the fraction that is one, in the \
         in-memory engine for `Expr.sample` and in the in-memory and the streaming engine for \
         `Expr.list.sample`, and refuses a `Date` within them as it refuses any other count (#292)",
        )
        .saying("out-of-range date"),
    ]
}

/// What the walk and Polars say apart in the grid of the numeric literals.
fn known_of_the_numeric_literals() -> Vec<Known<Kind>> {
    let mut known = known_shared(|pattern| {
        vec![pattern.contains_one_of(
            "size",
            [", with_replacement not set", ", with_replacement false"],
        )]
    });
    known.extend(known_of_the_literal_counts("size"));
    known.extend(known_of_the_panics());
    known.push(no_value_to_cast(Pattern::new().contains_one_of(
        "size",
        ["=null as Categorical", "=null as Enum"],
    )));
    known
}

/// What the walk and Polars say apart in the grid of the Boolean parameters.
fn known_of_the_boolean_parameters() -> Vec<Known<Kind>> {
    known_shared(|pattern| vec![pattern.is("with_replacement", "not set")])
}

/// The cells of another grid where a sample without replacement asks Polars for more values than it
/// follows, which the rows decide, and on a table of zero rows the default of one value too; the
/// walk allows the call where it does not know what the data hold. `pattern` names the cells in the
/// grid that holds the sample.
pub(super) fn known_a_sample_the_rows_decide(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        pattern,
        "without replacement Polars refuses a sample of more values than it follows, which the \
         rows decide, a table of zero rows having no value to follow, where the walk allows it as \
         it does not know what the data hold",
    )
    .saying(POPULATION)
    .shared()
}

/// One value that is a column and no scalar, which `sample` reads its count and its fraction as and
/// Polars refuses at execution.
pub(super) fn known_a_sample_given_a_column(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        pattern,
        "Polars reads the count and the fraction of a sample, and the fill of a shift, as a scalar \
         and refuses a column of one value at schema resolution, which the walk reads as one value \
         (#252)",
    )
    .saying_one_of(&[
        "must be a scalar value in `sample`",
        "must be a scalar value in `shift_and_fill`",
    ])
    .shared()
}

/// A sample of what is one value, a literal, the first value of a column or the first row, of a
/// count that is a numeric literal above 1 and no replacement, which Polars refuses whatever the
/// rows are, where the walk knows the count of what the sample follows and allows it, as the
/// pattern `pattern` names the cells. A count that the rows decide (the length of the table, the
/// first value of a column, a sum) is no such cell: Polars accepts it where the rows give no value.
fn known_of_a_count_the_arguments_fix(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        pattern,
        "without replacement Polars refuses a sample of more values than it follows, and where the \
         walk knows the count of what the sample follows, one literal value, the first value of a \
         column or its first row, it allows a count literal above it, which no rows change (#461)",
    )
    .saying(POPULATION)
    .shared()
}

/// What the walk and Polars say apart in the grid of the forms.
fn known_of_the_forms() -> Vec<Known<Kind>> {
    let mut known = known_shared(|pattern| {
        vec![pattern.contains_one_of(
            "given",
            [", with_replacement not set", ", with_replacement false"],
        )]
    });
    known.push(known_of_a_count_the_arguments_fix(
        Pattern::new()
            .is("method", SAMPLE)
            .contains_one_of("receiver", [" a scalar", " the first row", " a literal"])
            .one_of(
                "given",
                ["n=2", "n=4"].into_iter().flat_map(|label| {
                    [", with_replacement not set", ", with_replacement false"]
                        .map(|boolean| format!("{label}{boolean}"))
                }),
            ),
    ));
    known.extend(known_of_the_literal_counts("given"));
    known.extend(known_of_the_walk_counts());
    known.push(
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("method", "Expr.list.sample")
                .is("receiver", "List(Categorical) a scalar")
                .contains_one_of("given", ["n=a column"])
                .is("engine", "in memory"),
            "Polars' in-memory engine panics where it samples a list of categories that is one \
             value once for each count of a column: a Polars bug candidate (#292)",
        )
        .saying("cannot cast List inner type: 'UInt32' to Categorical"),
    );
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("method", SAMPLE)
                .contains_one_of(
                    "receiver",
                    [
                        "List(Struct(x: Int64, y: String))",
                        "Array(Struct(x: Int64, y: String), 2)",
                    ],
                )
                .contains_one_of("given", ["n=null", "fraction=null"]),
            "a null given as a count or a share after a list or an array of structs: the tables \
             measured the method on a list of numbers, with a number cast to `Null`, so the walk \
             does not judge it (#228)",
        )
        .saying("the dtype the arguments decide"),
    );
    known
}

/// The contexts of a key that orders a window or the `sort` step, which Polars refuses where the
/// key is one value in the in-memory engine.
const SORT_KEYS: [&str; 5] = [
    "sort",
    "sort > over.order_by",
    "select > over.order_by",
    "filter > over.order_by",
    "group_key > over.order_by",
];

/// What the walk refuses of a count that may be the rows, in every grid that puts a sample beside
/// a column, in a window, as a key or as the input of a window.
fn known_of_the_walk_counts() -> Vec<Known<Kind>> {
    vec![Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new().one_of(
                "context",
                [
                    "aggregate > condition.value",
                    "filter > over.order_by",
                    "filter > over.partition_by",
                    "group_key > condition.value",
                    "group_key > over.order_by",
                    "group_key > over.partition_by",
                    "select > condition.value",
                    "select > over.order_by",
                    "select > over.partition_by",
                    "sort",
                    "sort > condition.value",
                    "sort > over.order_by",
                    "sort > over.partition_by",
                    "window",
                ],
            ),
        "a count that may be the rows, as the length of the table and a fraction of 1 are, or a \
         value beside a column, in a window and as a key, is refused by the walk as it refuses any \
         count the data or the arguments decide, where Polars accepts it: stricter by design \
         (#232)",
    )
    .saying_one_of(&COUNT_WORDS)
    .shared(),
    Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new()
                .is("method", "Expr.list.sample")
                .contains_one_of("given", ["n=a column", "n=a head of one value"]),
        "a count that may be the rows, as the length of the table and a fraction of 1 are, or a \
         value beside a column, in a window and as a key, is refused by the walk as it refuses any \
         count the data or the arguments decide, where Polars accepts it: stricter by design \
         (#232)",
    )
    .saying_one_of(&COUNT_WORDS)
    .shared()]
}

/// What the walk and Polars say apart in the grid of the contexts.
fn known_of_the_contexts() -> Vec<Known<Kind>> {
    let mut known =
        known_shared(|pattern| vec![pattern.one_of("call", CONTEXT_CALLS_WITHOUT_REPLACEMENT)]);
    known.push(known_of_a_count_the_arguments_fix(
        Pattern::new()
            .is("method", SAMPLE)
            .one_of("form", ["a scalar", "the first row"])
            .is("call", "sample(2)"),
    ));
    known.extend(known_of_the_walk_counts());
    known.extend([
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new()
                .one_of(
                    "context",
                    [
                        "aggregate > over.partition_by",
                        "having > over.partition_by",
                    ],
                )
                .one_of("form", ["a scalar", "the first row"])
                .is("call", "sample(n=1, fraction=0.5)"),
            "Python refuses a call that gives both `n` and `fraction` before it asks Polars, and \
             the builder refuses it in every context; the walk refuses the key of the window \
             before it reaches the call: the key of a window in what `group_by` evaluates in `agg` \
             or `having` must be elementwise, which `first` and `head` are not, so the walk \
             refuses the key of what the sample follows and the rule that holds Python's refusal \
             is not the refusal it gives",
        )
        .saying("cannot specify both"),
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new()
                .one_of(
                    "context",
                    ["join_left > over.partition_by", "join_left > over.order_by"],
                )
                .is("call", "sample(n=1, fraction=0.5)"),
            "Python refuses a call that gives both `n` and `fraction` before it asks Polars, and \
             the builder refuses it in every context; the walk refuses the key of the window \
             before it reaches the call, whatever the sample follows: the key of a join must be \
             elementwise, which a window is not, so the walk refuses the key before the call and \
             the rule that holds Python's refusal is not the refusal it gives",
        )
        .saying("cannot specify both"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("method", LIST_SAMPLE)
                .is("form", "a column")
                .is("call", "sample(2)")
                .one_of(
                    "context",
                    [
                        "group_key > condition.value",
                        "join_left > condition.value",
                        "select > condition.value",
                        "sort > condition.value",
                    ],
                )
                .one_of("engine", ["streaming", "the one Polars picks"]),
            "the streaming engine of Polars, which the one it picks may be, evaluates the value of \
             a condition for every row where it has one thread. With more threads it evaluates \
             the rows where the predicate holds. Thus one thread makes Polars refuse a sample of \
             two of each sub-list for the one that has a single value, whose predicate is null. \
             Two, three or four threads give no such refusal, so a run names these cells or none \
             by the threads Polars has. The walk allows the count that the elements of the \
             sub-lists decide",
        )
        .saying(POPULATION)
        .shared(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("context", "pivot aggregate"),
            "Polars lets an aggregation that gives one value per row of its group stand in a pivot \
             where the walk refuses it: stricter by design",
        )
        .saying("rule pivot-aggregate-gives-one-value"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("form", "a scalar")
                .one_of("context", SORT_KEYS),
            "a sample of one value of a scalar is one value, which the streaming engine of Polars, \
             and the one it picks, broadcast as a key, where the in-memory engine refuses it as a \
             column of one value beside more rows; the walk says it is a scalar and allows it \
             (#430)",
        )
        .saying_one_of(&[
            "sort expressions must have same length as DataFrame",
            "the order by expression evaluated to a length",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("context", "group_key"),
            "the values a sample of two makes are fewer than the rows of the table, which the \
             in-memory engine of Polars refuses as the key of a group of the table's rows; the walk \
             allows the count the data decide there (#430)",
        )
        .saying("can't broadcast Series"),
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new()
                .is("form", "a scalar")
                .one_of("context", ["aggregate", "aggregate > condition.value"]),
            "after `first()` Polars gives a list of the sample for each group in an aggregate, where \
             the walk gives a scalar (#244)",
        )
        .saying("Polars gives List(Int"),
    ]);
    known
}

/// The samples with replacement that stand first in the grid of the counts, with how many values
/// each gives on the three rows of the world: a count of 3 is the rows, and the default is one.
const FIRST_WITH_REPLACEMENT: [(&str, usize); 5] = [
    ("of the default, with replacement", 1),
    ("of 1, with replacement", 1),
    ("of 2, with replacement", 2),
    ("of 3, with replacement", 3),
    ("of 4, with replacement", 4),
];

/// What stands beside a sample in the grid of the counts, with how many values it gives on the
/// three rows of the world, and whether it is a column, which has the table's rows, or a `head` of
/// one value, a count the walk reads as one value: a sample of the default is one value.
const BESIDE: [(&str, usize, Beside2); 12] = [
    ("a sample of 1", 1, Beside2::Sample),
    ("a sample of 2", 2, Beside2::Sample),
    (
        "a sample of the default, with replacement",
        1,
        Beside2::Sample,
    ),
    ("a sample of 1, with replacement", 1, Beside2::Sample),
    ("a sample of 2, with replacement", 2, Beside2::Sample),
    ("a sample of 3, with replacement", 3, Beside2::Sample),
    ("a sample of 4, with replacement", 4, Beside2::Sample),
    ("a head of 1", 1, Beside2::Head),
    ("a head of 2", 2, Beside2::Head),
    ("a head of 3", 3, Beside2::Head),
    ("a head of 4", 3, Beside2::Head),
    ("a column", 3, Beside2::Column),
];

/// The form of what stands beside a sample in [`BESIDE`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Beside2 {
    Sample,
    Head,
    Column,
}

/// The labels of what stands beside `first` for which `meets` holds of its count and form.
fn besides_where(meets: impl Fn(usize, Beside2) -> bool) -> Vec<&'static str> {
    BESIDE
        .iter()
        // A sample without replacement beside has no values on the table of zero rows, where the
        // cell is refused by Polars as the rows decide: the lines of the rows hold it.
        .filter(|(label, count, kind)| {
            (*kind != Beside2::Sample || label.ends_with("with replacement"))
                && meets(*count, *kind)
        })
        .map(|(label, _, _)| *label)
        .collect()
}

/// The lines of the walk refusing a count that Polars accepts, for one context of the counts. A
/// sample with replacement stands first. Polars accepts one value beside values of another count,
/// in the streaming engine and the one it picks, which broadcast it, and a count of as many values
/// as the table has rows beside a column. The walk reads the count of a sample as neither a scalar
/// nor the rows, and refuses it beside another count or a column.
fn known_of_the_counts_it_refuses(context: &'static str, reason: &'static str) -> Vec<Known<Kind>> {
    FIRST_WITH_REPLACEMENT
        .iter()
        .filter_map(|(label, first)| {
            let besides = besides_where(|count, kind| match (context, kind) {
                // A column added is as long as the rows, whatever stands beside it, so each count
                // Polars accepts there is one or the rows.
                ("with_columns", _) => matches!(*first, 1 | 3) && matches!(count, 1 | 3),
                (_, Beside2::Column) => matches!(*first, 1 | 3),
                // A `head` of more than one value is a count the walk allows beside a sample of one
                // value, and refuses where the `head` has one value and the sample does not.
                (_, Beside2::Head) => count == 1 && *first != 1,
                (_, Beside2::Sample) => *first != count && (*first == 1 || count == 1),
            });
            (!besides.is_empty()).then(|| {
                Known::new(
                    Kind::WalkRefusesOnly,
                    Pattern::new()
                        .is("in", context)
                        .is("sample", *label)
                        .one_of("beside", besides),
                    reason,
                )
                .saying("rule values-meet-in-count")
            })
        })
        .collect()
}

/// The sample of 2 given the dtype `Boolean` that stands first in the grid of the counts.
const FIRST_AS_BOOLEAN: &str = "of 2 as Boolean, with replacement";

/// The lines of a count that is a literal given the dtype `Boolean`, which Polars casts to 1 and
/// the walk reads no value of: the walk refuses a count it does not know beside a column and as a
/// column a step adds, where Polars accepts one value as it accepts the sample of one, and allows
/// it beside any sample, where the in-memory engine of Polars refuses one value beside more.
fn known_of_a_boolean_count_literal() -> Vec<Known<Kind>> {
    // The samples of two or more values that stand beside it, with and without replacement.
    let samples_of_more = || {
        let mut labels = besides_where(|values, kind| kind == Beside2::Sample && values >= 2);
        labels.push("a sample of 2");
        labels
    };
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("sample", FIRST_AS_BOOLEAN)
                .one_of("in", ["select", "group keys"])
                .is("beside", "a column"),
            "a count given the dtype Boolean is cast by Polars to 1, one value, which the streaming \
             engine and the one it picks broadcast beside a column, and the walk reads no value of \
             it and refuses a count it does not know beside a column: stricter by design (#232)",
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("sample", FIRST_AS_BOOLEAN)
                .is("in", "with_columns")
                .one_of(
                    "beside",
                    besides_where(|values, _| matches!(values, 1 | 3)),
                ),
            "a count given the dtype Boolean is cast by Polars to 1, one value, which the streaming \
             engine and the one it picks broadcast to the rows of a column `with_columns` adds, and \
             the walk reads no value of it and refuses a count it does not know as such a column: \
             stricter by design (#232)",
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("sample", FIRST_AS_BOOLEAN)
                .one_of("in", ["select", "group keys"])
                .one_of("beside", samples_of_more()),
            "a count given the dtype Boolean is cast by Polars to 1, one value, which the in-memory \
             engine refuses beside more values as it refuses any count of one value that is not \
             the table's rows, and as a key of a group of more rows than it, and the walk reads no \
             value of it and allows it beside any count (#229)",
        )
        .saying_one_of(&["lengths don't match"]),
    ]
}

/// What the walk and Polars say apart in the grid of the counts.
fn known_of_the_counts() -> Vec<Known<Kind>> {
    let mut known = known_shared(|pattern| {
        vec![
            pattern.clone().one_of("sample", ["of 1", "of 2"]),
            pattern.one_of("beside", ["a sample of 1", "a sample of 2"]),
        ]
    });
    known.extend(known_of_the_counts_it_refuses(
        "select",
        "a sample or a `head` of one value beside values of another count, which the streaming \
         engine of Polars, and the one it picks, broadcast where the in-memory engine refuses \
         them, and a sample or a `head` of as many values as the table has rows beside a column, \
         which every engine accepts: the walk reads the count of a sample as one that the \
         data or the arguments decide, which is neither a scalar nor the table's rows, and \
         refuses it beside another count or a column: stricter by design (#232)",
    ));
    known.extend(known_of_the_counts_it_refuses(
        "with_columns",
        "a column `with_columns` adds has as many values as the table has rows, which Polars \
         accepts of a sample or a `head` of one value, which the streaming engine and the one it \
         picks broadcast, and of a sample or a `head` of as many values as the rows in every \
         engine: the walk reads the count of a sample as one that the data or the arguments \
         decide, which is neither a scalar nor the table's rows, and refuses it as a column a \
         step adds: stricter by design (#232)",
    ));
    known.extend(known_of_the_counts_it_refuses(
        "group keys",
        "the keys of a `group_by`: Polars broadcasts a key of one value, a sample or a `head`, \
         beside keys of another count in the streaming engine and the one it picks, and in the \
         in-memory engine where they are as many as the table's rows, and accepts a column beside \
         a key of as many values as the rows: the walk reads the count of a sample as one that the \
         data or the arguments decide, which is neither a scalar nor the table's rows, and refuses \
         it beside another count or a column: stricter by design (#232)",
    ));
    known.extend(known_of_a_boolean_count_literal());
    known.extend([
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().starts("beside", "a head of"),
            "a `head` keeps as many values as it is given or the table's three rows, whichever is \
             fewer, which differs from the count of a sample beside it where the `head` is given \
             more values than the rows, or a sample is given fewer values than the `head` keeps, \
             which the walk, reading a `head` as at most as many values as it is given, may allow: \
             the rows decide",
        )
        .saying_one_of(&[
            "lengths don't match",
            "zip node received non-equal length inputs",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("in", "group keys").one_of(
                "sample",
                ["of 2", "of 2, with replacement", "of 4, with replacement"],
            ),
            "the values a sample of two or of four makes are fewer or more than the rows of the \
             table, which the in-memory engine of Polars refuses as a key of a group of the \
             table's rows, and the streaming engine accepts; the walk allows the count the data \
             decide there (#430)",
        )
        .saying("can't broadcast Series"),
    ]);
    known
}

#[test]
fn every_form_of_a_sample_is_what_python_and_polars_say() {
    grid_of(forms_cells()).assert_agree(&known_of_the_forms(), 51_876);
}

#[test]
fn a_numeric_literal_as_a_size_is_what_python_and_polars_say() {
    grid_of(numeric_literals_cells()).assert_agree(&known_of_the_numeric_literals(), 2_598);
}

#[test]
fn the_boolean_parameters_and_the_seed_of_a_sample_are_what_python_and_polars_say() {
    grid_of(boolean_parameters_cells()).assert_agree(&known_of_the_boolean_parameters(), 288);
}

#[test]
fn a_sample_is_what_polars_says_in_every_context() {
    grid_of(contexts_cells()).assert_agree(&known_of_the_contexts(), 5_412);
}

#[test]
fn the_count_of_a_sample_is_what_polars_says_beside_a_column_a_head_and_another_sample() {
    grid_of(counts_cells()).assert_agree(&known_of_the_counts(), 864);
}

/// How many cells of `verdicts` Polars refuses only for a sample larger than what it follows, which
/// a count literal fixes: those of the method `Expr.sample` that `named` says, and no other, so
/// that a count the rows decide (the length of the table, the first value of a column, a sum) is
/// not one.
fn cells_where_a_count_literal_is_beyond_what_a_sample_follows(
    verdicts: &Verdicts<Outcome>,
    named: impl Fn(&dageist_fuzz::grid::Cell<Outcome>) -> bool,
) -> usize {
    use dageist_fuzz::grid::Outcome as _;
    verdicts
        .listed()
        .filter(|cell| {
            cell.outcome.kind() == Kind::PolarsRefusesOnly
                && cell.outcome.said().contains(POPULATION)
                && cell.label("method") == Some(SAMPLE)
                && named(cell)
        })
        .count()
}

#[test]
fn the_line_of_a_count_the_arguments_fix_names_only_the_cells_of_a_count_literal_without_replacement()
 {
    let line_of = |known: &[Known<Kind>], verdicts: &Verdicts<Outcome>| {
        verdicts
            .tally(known)
            .known
            .into_iter()
            .find(|line| line.reason.ends_with("(#461)"))
            .expect("the line of #461")
            .cells
    };
    let literals = ["n=2", "n=4"].into_iter().flat_map(|label| {
        [", with_replacement not set", ", with_replacement false"]
            .map(|boolean| format!("{label}{boolean}"))
    });
    let literals: Vec<String> = literals.collect();
    let forms = grid_of(forms_cells());
    let expected = cells_where_a_count_literal_is_beyond_what_a_sample_follows(&forms, |cell| {
        cell.label("receiver").is_some_and(|receiver| {
            [" a scalar", " the first row", " a literal"]
                .iter()
                .any(|word| receiver.contains(word))
        }) && cell
            .label("given")
            .is_some_and(|given| literals.iter().any(|label| label == given))
    });
    assert!(expected > 0);
    assert_eq!(line_of(&known_of_the_forms(), &forms), expected);
    let contexts = grid_of(contexts_cells());
    let expected = cells_where_a_count_literal_is_beyond_what_a_sample_follows(&contexts, |cell| {
        matches!(cell.label("form"), Some("a scalar" | "the first row"))
            && cell.label("call") == Some("sample(2)")
    });
    assert!(expected > 0);
    assert_eq!(line_of(&known_of_the_contexts(), &contexts), expected);
}

#[test]
fn the_entries_and_the_rule_of_the_grids_are_in_the_catalogue() {
    for id in [SAMPLE, LIST_SAMPLE] {
        assert!(
            dageist_catalog::entry(id).is_some(),
            "{id} is no entry of the catalogue"
        );
    }
    assert!(
        Rule::ALL.iter().any(|rule| rule.name() == BOTH),
        "{BOTH} is the name of no rule"
    );
}

/// The case of every cell of `cells`, which is built and never asked.
fn every_case_of(cells: &Grid<Point>) -> Vec<(String, Result<Case, String>)> {
    (0..cells.size())
        .map(|index| {
            let label = format!("{:?}", cells.labels(index));
            let case = cells.point(index).asks().and_then(|asks| case_of(&asks));
            (label, case)
        })
        .collect()
}

#[test]
fn no_cell_of_the_grids_of_the_samples_is_held_back() {
    for cells in [
        forms_cells(),
        numeric_literals_cells(),
        boolean_parameters_cells(),
        contexts_cells(),
        counts_cells(),
    ] {
        let name = cells.name();
        let held: Vec<String> = every_case_of(&cells)
            .into_iter()
            .filter(|(_, case)| {
                case.as_ref().err().map(String::as_str) == Some(doc::SAMPLE_NOT_ASKED)
            })
            .map(|(label, _)| label)
            .collect();
        assert!(
            held.is_empty(),
            "{name}: {} cells are held back, as {:?}",
            held.len(),
            held.first()
        );
    }
}

/// A case that is only built, never asked, of a sample with replacement past what is asked: the
/// sizes here are the ones no run asks, and each is held where it stands.
#[test]
fn a_sample_past_what_is_asked_is_no_cell() {
    let rows = World::get().of(&["Int64"]);
    let sum = column_then("n", vec![call("Expr.sum", json!({}))]);
    for (entry, arguments) in [
        (SAMPLE, json!({ "n": small(4_294_967_295) })),
        (SAMPLE, json!({ "n": small(i64::MAX) })),
        (SAMPLE, json!({ "fraction": share(1e300) })),
        (SAMPLE, json!({ "fraction": share(f64::MAX) })),
        (SAMPLE, json!({ "n": sum.clone() })),
        (LIST_SAMPLE, json!({ "n": small(4_294_967_295) })),
        (LIST_SAMPLE, json!({ "fraction": share(1e300) })),
        (LIST_SAMPLE, json!({ "n": sum.clone() })),
        (SAMPLE, json!({ "n": small(1_001) })),
        (SAMPLE, json!({ "n": small(17) })),
        (SAMPLE, json!({ "fraction": share(3.5) })),
        // A cast is read by no size, and neither is a string, one of two columns or arithmetic.
        (
            SAMPLE,
            json!({ "n": then(small(2), [call("Expr.cast", json!({ "dtype": doc::dtype("Int64") }))]) }),
        ),
        (SAMPLE, json!({ "n": doc::string_literal("3") })),
        (
            LIST_SAMPLE,
            json!({ "n": expression_from(call("polars.col", json!({ "name": doc::columns(&["n", "k"]) })), Vec::new()) }),
        ),
        (
            LIST_SAMPLE,
            json!({ "fraction": then(share(1.0), [call("Expr.add", json!({ "other": share(1.0) }))]) }),
        ),
    ] {
        let mut arguments = arguments;
        arguments["with_replacement"] = doc::boolean(true);
        let made = Case::of_step(entry, arguments.clone(), rows.clone(), Connections::new());
        assert_eq!(
            made.err().as_deref(),
            Some(doc::SAMPLE_NOT_ASKED),
            "{entry} {arguments}"
        );
    }
    // Three samples with replacement in one document are held too.
    let three = expression_from(
        column_call("n"),
        (0..3)
            .map(|_| {
                call(
                    SAMPLE,
                    json!({ "n": small(1), "with_replacement": doc::boolean(true) }),
                )
            })
            .collect(),
    );
    let made = Case::of_step(
        "LazyFrame.select",
        json!({ "exprs": many(vec![three]) }),
        rows,
        Connections::new(),
    );
    assert_eq!(made.err().as_deref(), Some(doc::SAMPLE_NOT_ASKED));
}
