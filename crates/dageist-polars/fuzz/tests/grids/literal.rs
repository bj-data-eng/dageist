//! The grids of this file ask about each rule that reads the value or the dtype of a literal. They
//! cross each rule with every literal that a document can write. They also cross it with every
//! class of column as the other operand. Polars is the judge.
//!
//! A rule reads a literal where Polars treats a numeric literal without an explicit dtype
//! differently from a column or a literal with an explicit dtype: it adapts to the dtype of the
//! other operand, or is cast to that dtype strictly, or is read as a count or as a share. The
//! literals worth crossing are those at the edges of the classes, and those whose value type
//! differs from the dtype they are given. The engine casts such a literal strictly before Polars
//! sees it.
//!
//! Every axis is the catalogue's or the world's. The parameters are every expression parameter of a
//! method that reads one by its role ([`axes::literal_parameters`]). Each is given the literal on
//! either side of the column ([`axes::orders`]). The columns are one of each class that the tables
//! measure. The literals are every value at the edges of every class ([`literals::every_value`])
//! with every dtype a literal is given ([`literals::dtype_words`]). A quick run keeps one value in
//! several of each value type and one dtype of each dtype group. The grids of the literals by their
//! role and of the comparisons ask Polars of the schema, and of the rows where the walk refuses.
//! Focused grids cover one-bound clips and shifts and slices with their default arguments. The
//! grids of literals by their role, comparisons, comparisons in a condition with equal branches,
//! clips and shifts are asked the rows of every cell too, and run with the rest of the grids; to
//! run them alone at quick scale:
//!
//! ```sh
//! DAGEIST_GRID_SCALE=quick cargo test --offline --locked -p dageist-polars-fuzz --test grids \
//!     literal::at_the_rows -- --nocapture --test-threads 1
//! ```
//!
//! What the axes leave out, and why: a count of `extend_constant` that Polars reads, from zero to
//! below 2^64, and that is more than 70,000 values, whether the case writes it or calculates it,
//! and a count that calculates where the rows are a group's or a window's. Polars builds the column
//! of the count at once and refuses no size first, so every case a grid asks is made by `Case`.
//! `Case` reads each count of `extend_constant` before the case is asked
//! ([`dageist_polars_fuzz::extension::past_what_is_asked`]). If an integer, a float or a string of
//! one that the count writes is past the bound, the case is held back. A count that calls more than
//! a literal also holds the case back where the document has a group by, a `pivot`, an `over` or an
//! `element`. This is true whatever the count would be, because its value is that of the rows of
//! each group or window. Any other count that calls more is asked of Polars alone in a `select` of
//! the same rows, the counts inside it first. A cell held back is unbuildable. The grids of the
//! literals by their role (at both depths), of the counts and of a numeric literal beside a
//! datetime cross `extend_constant`'s count with the edges of every class and name those cells with
//! a line. The grids of the lengths bound the count on their axis. No other grid gives
//! `extend_constant` a count past 70,000. A count that Polars cannot read is refused before any
//! value is made, and is asked. Such a count is negative, a null, a non-numeric string, or 2^64 or
//! more. A count that Polars refuses alone is asked too. The grid of the counts holds the rule's
//! bound at 2^64 with a float of 2^64 or more. What the walk allows below that bound is asked only
//! up to 70,000.
//!
//! A line of a test that names cells says why the walk and Polars part there; a reason that ends in
//! an issue is a difference this repository has not settled, and one that names a Polars bug
//! candidate is Polars' own.

use super::rolling::where_a_literal_does_not_cast;
use dageist_catalog::allowed::{Context, Nested, Outer, Representative};
use dageist_catalog::{Applies, Family, Kind as ParameterKind, ValueType};
use dageist_fuzz::grid::{Choices, Grid, Known, Pattern, Scale, Verdicts};
use dageist_polars_fuzz::axes::{self, Param};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{
    call, column, column_call, column_then, expression_from, integer, integer_literal, many,
};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Question};
use dageist_polars_fuzz::literals::{self, Literal, Written};
use dageist_polars_fuzz::world::{Column, World};
use serde_json::{Map, Value, json};

/// One column of each class the tables measure. A class they read as another, a list or an array of
/// another inner dtype, is left out: the grid holds the column of the class that stands for it.
fn columns() -> Choices<Column> {
    World::get().classes("column").keep_unless(|_, column| {
        let class = column.class.expect("a column of a class");
        (class.sibling() != class).then(|| {
            format!(
                "the tables read it as {}, whose column the grid holds",
                class.sibling()
            )
        })
    })
}

/// The dtype group of the class of a column.
fn dtype_group_of(column: &Column) -> &'static str {
    axes::dtype_group_of_class(column.class.expect("a column of a class"))
}

/// A cell of a method given a literal: the column, which parameter the literal is given as, on
/// which side of the column, and the literal.
#[derive(Default)]
struct Given {
    column: Option<Column>,
    param: Option<Param>,
    first: bool,
    literal: Literal,
}

/// The item of a select that is a method given a literal, with the column first, or with the
/// literal first and the column given as the parameter.
fn given_item(point: &Given) -> Result<Value, String> {
    axes::method_given(
        point.param.as_ref().expect("a parameter"),
        &point.literal,
        point.column.as_ref().expect("a column"),
        point.first,
    )
}

fn given_case(point: &Given) -> Result<Case, String> {
    let column = point.column.as_ref().expect("a column");
    select_case(column, given_item(point)?)
}

fn select_case(column: &Column, item: Value) -> Result<Case, String> {
    Case::of_step(
        "LazyFrame.select",
        json!({ "exprs": many(vec![item]) }),
        World::get().of(&[&column.label]),
        Connections::new(),
    )
}

/// Select a call whose companion arguments are supplied by the grid, including an empty map to
/// exercise the defaults.
fn given_case_with(point: &Given, mut arguments: Map<String, Value>) -> Result<Case, String> {
    let frame_column = point.column.as_ref().expect("a column");
    let param = point.param.as_ref().expect("a parameter");
    let (receiver, varied) = if point.first {
        (point.literal.call(), column(&frame_column.name))
    } else {
        (column_call(&frame_column.name), point.literal.expression())
    };
    arguments.insert(param.name().to_owned(), varied);
    let item = expression_from(
        receiver,
        vec![call(param.method(), Value::Object(arguments))],
    );
    select_case(frame_column, item)
}

fn given_grid(
    name: &'static str,
    columns: Choices<Column>,
    parameters: Choices<Param>,
    orders: Choices<bool>,
    values: Choices<Written>,
    words: Choices<Option<String>>,
) -> Grid<Given> {
    Grid::<Given>::new(name)
        .axis(columns, |point, column| point.column = Some(column.clone()))
        .axis(parameters, |point, param| point.param = Some(*param))
        .axis(orders, |point, first| point.first = *first)
        .axis(values, |point, value| {
            point.literal.value = Some(value.clone());
        })
        .axis(words, |point, word| point.literal.word.clone_from(word))
}

/// The grid of the literals by their role, asked Polars as far as `depth`.
fn literal_grid(depth: Depth) -> Verdicts<dageist_polars_fuzz::judge::Outcome> {
    let grid = given_grid(
        if depth == Depth::Execution {
            "literal-at-the-rows"
        } else {
            "literal"
        },
        columns(),
        axes::literal_parameters("parameter"),
        axes::orders("order"),
        literals::values_of_run(8),
        literals::dtype_words_of_run(),
    );
    let question = Question::any_refusal().at(depth);
    grid.judge(|point| question.judge(given_case(point)))
}

/// The scalar column dtypes in the original clip and shift grids.
fn default_argument_columns() -> Choices<Column> {
    columns().keep_unless(|_, column| {
        matches!(
            column.class.expect("a column of a class"),
            Representative::DatetimeZoned
                | Representative::Decimal
                | Representative::Null
                | Representative::Struct
                | Representative::List(_)
                | Representative::Array(_)
        )
        .then(|| "the original single-argument grid crossed the other scalar dtypes".to_owned())
    })
}

/// The dtype spellings crossed with defaulted arguments in the original grids.
fn default_argument_words() -> Choices<Option<String>> {
    literals::dtype_words().keep_unless(|label, word| {
        let was_crossed = word.is_none()
            || Representative::from_name(label).is_some_and(|class| {
                literals::integer_bounds(class).is_some()
                    || literals::float_bounds(class).is_some()
                    || class == Representative::Boolean
            });
        (!was_crossed).then(|| "the original grids crossed numeric and Boolean dtypes".to_owned())
    })
}

/// The focused grids also keep the float values from the earlier literal axes, including the
/// halfway-to-infinity Float16 value and the floats two above the exact integer limits.
fn default_argument_values() -> Choices<Written> {
    [
        65_520.0,
        16_777_218.0,
        9_007_199_254_740_994.0,
        1e18,
        2e38,
        3.5e38,
    ]
    .into_iter()
    .map(Written::Float)
    .fold(literals::every_value(), |values, value| {
        let label = value.label();
        if values.get(&label).is_some() {
            values
        } else {
            values.with(label, value)
        }
    })
}

/// The earlier slice and temporal join grids crossed only numeric and string literals.
fn numeric_and_string_values() -> Choices<Written> {
    default_argument_values().keep_unless(|_, value| {
        matches!(value, Written::Boolean(_) | Written::Null)
            .then(|| "the original grid crossed numeric and string literals".to_owned())
    })
}

/// Only vary the literal argument, keeping the receiver a column as in the shift and slice grids.
fn column_first() -> Choices<bool> {
    axes::orders("order").keep_unless(|_, first| {
        first.then(|| "this grid crosses literals supplied as arguments to a column".to_owned())
    })
}

fn one_argument_grid(
    name: &'static str,
    method: &str,
    orders: Choices<bool>,
    depth: Depth,
) -> Verdicts<dageist_polars_fuzz::judge::Outcome> {
    let parameters = axes::literal_parameters("parameter").keep_unless(|_, param| {
        (param.method() != method).then(|| format!("this grid exercises only {method} defaults"))
    });
    let grid = given_grid(
        name,
        default_argument_columns(),
        parameters,
        orders,
        default_argument_values(),
        default_argument_words(),
    );
    let question = Question::any_refusal().at(depth);
    grid.judge(|point| question.judge(given_case_with(point, Map::new())))
}

/// A slice with an omitted length, or with a varied length and the original offset of one.
fn slice_with_default_length_or_offset_one() -> Verdicts<dageist_polars_fuzz::judge::Outcome> {
    let columns = columns().keep_unless(|label, _| {
        (label != "Int64").then(|| "the original slice grid cuts an Int64 column".to_owned())
    });
    let parameters = axes::literal_parameters("parameter").keep_unless(|_, param| {
        (param.method() != "Expr.slice").then(|| "this grid exercises only slices".to_owned())
    });
    let grid = given_grid(
        "literal-slice-to-end-or-from-one",
        columns,
        parameters,
        column_first(),
        numeric_and_string_values(),
        default_argument_words(),
    );
    let question = Question::any_refusal().at(Depth::Execution);
    grid.judge(|point| {
        let mut arguments = Map::new();
        if point.param.as_ref().expect("a parameter").name() == "length" {
            arguments.insert("offset".to_owned(), integer_literal(1));
        }
        question.judge(given_case_with(point, arguments))
    })
}

/// The parameters that are a count or a length, which Polars reads at execution.
fn counts() -> Choices<Param> {
    axes::literal_parameters("parameter").keep_unless(|_, param| {
        (!param.role().is_a_count()).then(|| "Polars reads it before execution".to_owned())
    })
}

/// The grid of the counts and the lengths, asked the rows of every cell. A count is read the same
/// after a column of any class, so the column is the one of `Int64`.
fn count_grid() -> Verdicts<dageist_polars_fuzz::judge::Outcome> {
    let columns = columns().keep_unless(|label, _| {
        (label != "Int64").then(|| {
            "a count is read the same after any column, and Int64 stands for them".to_owned()
        })
    });
    let grid = given_grid(
        "literal-counts",
        columns,
        counts(),
        axes::orders("order"),
        literals::values_of_run(4),
        literals::dtype_words_of_run(),
    );
    let question = Question::any_refusal().at(Depth::Execution);
    grid.judge(|point| question.judge(given_case(point)))
}

/// The grid of a numeric literal without an explicit dtype beside a date, a datetime, a duration or
/// a time, asked the rows of every cell.
fn temporal_grid() -> Verdicts<dageist_polars_fuzz::judge::Outcome> {
    let columns = columns().keep_unless(|_, column| {
        (dtype_group_of(column) != "temporal")
            .then(|| "no date, datetime, duration or time".to_owned())
    });
    let words = literals::dtype_words().keep_unless(|label, _| {
        (label != "none").then(|| {
            "a numeric literal with an explicit dtype keeps it in Polars, and this grid is about \
             the literals without one"
                .to_owned()
        })
    });
    let grid = given_grid(
        "literal-temporals",
        columns,
        axes::literal_parameters("parameter"),
        axes::orders("order"),
        literals::edge_integers()
            .and(literals::edge_floats())
            .thin(Scale::of_run(), 8),
        words,
    );
    let question = Question::any_refusal().at(Depth::Execution);
    grid.judge(|point| question.judge(given_case(point)))
}

// ---------------------------------------------------------------------------
// Comparisons with a literal where a predicate stands

/// A comparison with a literal and where it stands.
#[derive(Default)]
struct Compared {
    given: Given,
    context: Option<Context>,
}

/// The contexts that read a predicate: a filter, a group's `having` and a condition's predicate in
/// a select.
fn predicate_contexts() -> Choices<Context> {
    contexts::contexts("context").keep_unless(|_, context| {
        let reads = matches!(
            (context.outer(), context.nested()),
            (Outer::Filter | Outer::Having, None)
                | (Outer::Select, Some(Nested::ConditionPredicate))
        );
        (!reads).then(|| "it reads no predicate of its own".to_owned())
    })
}

/// The parameters of the comparisons.
fn comparisons() -> Choices<Param> {
    axes::literal_parameters("parameter").keep_unless(|_, param| {
        (param.entry.family() != Family::Compare).then(|| "it is no comparison".to_owned())
    })
}

/// The grid of the comparisons with a literal, asked Polars as far as `depth`.
fn comparison_grid(depth: Depth) -> Verdicts<dageist_polars_fuzz::judge::Outcome> {
    let grid = Grid::<Compared>::new(if depth == Depth::Execution {
        "literal-comparisons-at-the-rows"
    } else {
        "literal-comparisons"
    })
    .axis(predicate_contexts(), |point, context| {
        point.context = Some(*context)
    })
    .axis(columns(), |point, column| {
        point.given.column = Some(column.clone())
    })
    .axis(comparisons(), |point, param| {
        point.given.param = Some(*param)
    })
    .axis(axes::orders("order"), |point, first| {
        point.given.first = *first
    })
    .axis(literals::values_of_run(12), |point, value| {
        point.given.literal.value = Some(value.clone());
    })
    .axis(literals::dtype_words_of_run(), |point, word| {
        point.given.literal.word.clone_from(word)
    });
    let question = Question::any_refusal().at(depth);
    grid.judge(|point| {
        let column = point.given.column.as_ref().expect("a column");
        question.judge(given_item(&point.given).and_then(|item| {
            contexts::at(
                point.context.expect("a context"),
                item,
                World::get().of(&[&column.label]),
            )
        }))
    })
}

/// The original condition with two equal scalar branches. Polars may simplify the predicate
/// only where dropping it preserves errors and the expression's length.
fn same_branch_comparison_grid(depth: Depth) -> Verdicts<dageist_polars_fuzz::judge::Outcome> {
    let parameters = comparisons().keep_unless(|_, param| {
        let included = matches!(param.method(), "Expr.eq" | "Expr.eq_missing" | "Expr.gt")
            || (depth == Depth::Execution
                && matches!(
                    param.method(),
                    "Expr.ne" | "Expr.ne_missing" | "Expr.ge" | "Expr.lt" | "Expr.le"
                ));
        (!included).then(|| {
            "the original condition did not cross this comparison at this depth".to_owned()
        })
    });
    let grid = given_grid(
        if depth == Depth::Execution {
            "literal-comparisons-equal-branches-at-the-rows"
        } else {
            "literal-comparisons-equal-branches"
        },
        default_argument_columns(),
        parameters,
        axes::orders("order"),
        literals::of_run(default_argument_values(), 8),
        literals::words_of_run(default_argument_words()),
    );
    let question = Question::any_refusal().at(depth);
    grid.judge(|point| {
        let column = point.column.as_ref().expect("a column");
        question.judge(given_item(point).and_then(|predicate| {
            let item = expression_from(
                call(
                    "polars.when",
                    json!({ "predicates": many(vec![predicate]) }),
                ),
                vec![
                    call("When.then", json!({ "statement": integer_literal(1) })),
                    call("Then.otherwise", json!({ "statement": integer_literal(1) })),
                ],
            );
            select_case(column, item)
        }))
    })
}

// ---------------------------------------------------------------------------
// Integer literals given to a parameter that is no expression

/// An integer literal given to a parameter that takes one, of a step or of a method.
#[derive(Default)]
struct Counted {
    param: Option<Param>,
    integer: Option<Written>,
    length_one: bool,
}

/// Every parameter of a step of the list or of a method of an expression that takes an integer
/// literal, and no expression.
fn integer_parameters() -> Choices<Param> {
    let mut axis = Choices::new("parameter");
    for entry in dageist_catalog::entries() {
        for parameter in entry.parameters() {
            if parameter.kind() != ParameterKind::Value(ValueType::Integer) {
                continue;
            }
            let param = Param { entry, parameter };
            axis = match entry.applies() {
                Applies::Frame | Applies::Expression => axis.with(param.label(), param),
                _ => axis.leave_out(
                    param.label(),
                    "a function or a call that follows a group by is no step and no method the \
                     world's table is given to",
                ),
            };
        }
    }
    axis
}

fn counted_case(point: &Counted) -> Result<Case, String> {
    let param = point.param.as_ref().expect("a parameter");
    let integer = point.integer.as_ref().expect("an integer");
    // A call that gives a struct of strings makes a field for each part it is told to make.
    if integer.is_at_least(1e6)
        && axes::gives_after(param.entry, Representative::String) == Some(Representative::Struct)
    {
        return Err(
            "Polars never ends: it makes a struct of as many fields as it is given".to_owned(),
        );
    }
    // Polars reserves a buffer of the width of the window for the median, a quantile and a rank
    // of a rolling method, so a width of millions asks it for memory it aborts for: the grid of
    // the rolling methods holds the windows, up to the most it asks of Polars.
    if param.entry.family() == dageist_catalog::Family::Rolling
        && param.name() == "window_size"
        && integer.is_at_least(70_001.0)
    {
        return Err(
            "Polars reserves a buffer of the width of the window it is given, and aborts where it \
             cannot"
                .to_owned(),
        );
    }
    let column = World::get().column("Int64");
    let mut arguments = Map::new();
    for parameter in param.entry.parameters() {
        if parameter.name() == param.name() {
            let given = match parameter.shape() {
                dageist_catalog::Shape::Many => many(vec![integer.json()]),
                _ => integer.json(),
            };
            arguments.insert(parameter.name().to_owned(), given);
        } else if parameter.is_needed() {
            arguments.insert(
                parameter.name().to_owned(),
                axes::filler(param.entry, parameter, Some(column))?,
            );
        }
    }
    let working = World::get().of(&["Int64"]);
    match param.entry.applies() {
        Applies::Frame => Case::of_step(
            param.method(),
            Value::Object(arguments),
            working,
            Connections::new(),
        ),
        _ => Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(vec![column_then(&column.name, vec![call(param.method(), Value::Object(arguments))])]) }),
            working,
            Connections::new(),
        ),
    }
}

fn counted_grid() -> Verdicts<dageist_polars_fuzz::judge::Outcome> {
    // The document reads only an integer there. Thus the floats and the strings that the other
    // grids cross are outside this grid.
    let grid = Grid::<Counted>::new("literal-integers")
        .axis(integer_parameters(), |point, param| {
            point.param = Some(*param)
        })
        .axis(
            literals::edge_integers().named("integer"),
            |point, integer| {
                point.integer = Some(integer.clone());
            },
        );
    let question = Question::any_refusal().at(Depth::Execution);
    grid.judge(|point| question.judge(counted_case(point)))
}

// ---------------------------------------------------------------------------
// The parts of a function of literals, in a join's key

/// A function given the literal as one of its parts, as a join's key.
#[derive(Default)]
struct Made {
    param: Option<Param>,
    literal: Literal,
}

/// Every expression parameter of a root function.
fn function_parameters() -> Choices<Param> {
    let mut axis = Choices::new("part");
    for entry in dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == Applies::Function)
    {
        for parameter in entry.parameters() {
            if matches!(parameter.kind(), ParameterKind::Expression(_)) {
                let param = Param { entry, parameter };
                axis = axis.with(param.label(), param);
            }
        }
    }
    axis
}

fn made_expression(point: &Made) -> Result<Value, String> {
    let param = point.param.as_ref().expect("a part");
    let mut arguments = Map::new();
    for parameter in param.entry.parameters() {
        if parameter.name() == param.name() {
            let literal = point.literal.expression();
            let literal = match parameter.shape() {
                dageist_catalog::Shape::Many => many(vec![literal]),
                _ => literal,
            };
            arguments.insert(parameter.name().to_owned(), literal);
        } else if parameter.is_needed() {
            arguments.insert(
                parameter.name().to_owned(),
                axes::filler(param.entry, parameter, None)?,
            );
        }
    }
    Ok(expression_from(
        call(param.method(), Value::Object(arguments)),
        Vec::new(),
    ))
}

fn made_case(point: &Made) -> Result<Case, String> {
    contexts::at(
        Context::step(Outer::JoinLeft),
        made_expression(point)?,
        World::get().of(&[]),
    )
}

fn function_parameters_grid() -> Verdicts<dageist_polars_fuzz::judge::Outcome> {
    let grid = Grid::<Made>::new("literal-function-parameters")
        .axis(function_parameters(), |point, param| {
            point.param = Some(*param)
        })
        .axis(literals::values_of_run(6), |point, value| {
            point.literal.value = Some(value.clone())
        })
        .axis(literals::dtype_words_of_run(), |point, word| {
            point.literal.word.clone_from(word)
        });
    let question = Question::any_refusal();
    grid.judge(|point| question.judge(made_case(point)))
}

fn temporal_function_against_column_grid() -> Verdicts<dageist_polars_fuzz::judge::Outcome> {
    let parts = function_parameters().keep_unless(|label, _| {
        (!matches!(label, "polars.datetime(year)" | "polars.duration(weeks)")).then(|| {
            "the original join paired datetime(year) and duration(weeks) with columns".to_owned()
        })
    });
    let grid = Grid::<Made>::new("literal-temporal-function-against-column")
        .axis(parts, |point, param| point.param = Some(*param))
        .axis(numeric_and_string_values(), |point, value| {
            point.literal.value = Some(value.clone());
        })
        .axis(default_argument_words(), |point, word| {
            point.literal.word.clone_from(word);
        });
    let world = World::get();
    let question = Question::any_refusal();
    grid.judge(|point| {
        let class = match point.param.as_ref().expect("a part").method() {
            "polars.datetime" => Representative::Datetime,
            "polars.duration" => Representative::Duration,
            _ => unreachable!("only temporal functions cross a column key in this grid"),
        };
        let key = world.column(class.name());
        question.judge(made_expression(point).and_then(|left| {
            Case::of_step(
                "LazyFrame.join",
                json!({
                    "other": { "table": "other" },
                    "left_on": many(vec![left]),
                    "right_on": many(vec![column(&key.name)]),
                }),
                world.of(&["Int64"]),
                Connections::new().table("other", world.of(&[&key.label])),
            )
        }))
    })
}

// ---------------------------------------------------------------------------
// The lines

/// The cells whose literal the catalogue cannot build. Python's `lit` casts the value to the dtype
/// it is given strictly. Thus the step build refuses a value that does not fit, a string that holds
/// no value of the dtype or a string given `Boolean`, with Polars' words for the cast. This refusal
/// comes before the walk is asked, and every step that holds such a literal is refused the same
/// way. A float with a fraction given an integer dtype is truncated, and is no such value.
fn known_casts() -> Vec<Known<Kind>> {
    [].into_iter()
        .chain(where_a_literal_does_not_cast(
            Kind::BuildRefusesOnly,
            "the value does not cast to the dtype it is given: an integer past its edges, a string \
             that holds no value of it, a string given Boolean, a float that overflows it. The \
             engine refuses the step when it builds the literal, as Python's lit does, and the \
             walk allows it, though it could foretell it by casting the value as the catalogue \
             does (#225)",
            &["conversion from `", "casting from ", "cannot cast "],
        ))
        .collect::<Vec<_>>()
}

/// The integer literals that the catalogue, Polars or the rows refuse and the walk does not read.
fn known_integers() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new().contains_one_of(
                "parameter",
                [
                    "(min_samples)",
                    "(window_size)",
                    "(ddof)",
                    "(n)",
                    "(offset)",
                    "(limit)",
                    "(decimals)",
                    "(k)",
                    "(digits)",
                    "(length)",
                ],
            ),
            "the catalogue holds an integer literal to the range the parameter of Python's binding \
             takes, a count or an index that is negative or past an index of 32 bits, and refuses \
             one outside it when it builds the step, as Python does; the walk reads no literal's \
             value (#259)",
        )
        .saying("takes an integer `"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().is("parameter", "Expr.hist(bin_count)"),
            "a `bin_count` past what the guard of `reshape` and `hist` asks, 10,000 values in all, \
             which Polars makes before it refuses anything; the walk allows one of up to \
             4,294,967,295",
        )
        .saying("the bins of a `hist`"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("parameter", "Expr.reshape(dimensions)"),
            "`reshape` takes a dimension that the values fill, which the data decide: the column \
             of the world holds three values",
        )
        .saying_one_of(&[
            "cannot reshape array of size",
            "cannot reshape non-empty array",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("parameter", "Expr.round_sig_figs(digits)"),
            "Polars rounds to one significant figure at least and refuses fewer at execution, \
             where the catalogue takes any `Int32` and the walk allows it (#259)",
        )
        .saying("digits must be an integer >="),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("parameter", "LazyFrame.with_row_index(offset)"),
            "the index of the last row passes the largest index of 32 bits where the offset and \
             the rows of the table do together, which the rows decide and the walk cannot know",
        )
        .saying("overflows on dataframe with height"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().one_of(
                "parameter",
                ["Expr.str.split_exact(n)", "Expr.str.splitn(n)"],
            ),
            "a call that splits a string into a struct makes a field for each part it is told to \
             make, so a count above what memory holds is no cell to run",
        )
        .saying("Polars never ends: it makes a struct"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().contains_one_of("parameter", ["Expr.rolling_"]),
            "a rolling method reserves a buffer of the width of the window it is given, so a \
             width above what memory holds is no cell to run; the grid of the rolling methods \
             holds the windows up to the most it asks of Polars",
        )
        .saying("Polars reserves a buffer of the width of the window"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().contains_one_of(
                "parameter",
                [
                    "Expr.rolling_max_by(",
                    "Expr.rolling_mean_by(",
                    "Expr.rolling_median_by(",
                    "Expr.rolling_min_by(",
                    "Expr.rolling_quantile_by(",
                    "Expr.rolling_rank_by(",
                    "Expr.rolling_std_by(",
                    "Expr.rolling_sum_by(",
                    "Expr.rolling_var_by(",
                ],
            ),
            "the window of a method that follows a key is a count of rows (2i) where the key is an \
             integer and a duration (2d) where it is a date or a datetime, and the filler gives \
             every call the duration 1d and, for the column of integers, an integer literal \
             without an explicit dtype as the key, which Polars infers as `Int32` and refuses the \
             duration beside; the walk leaves the dtype of such a key not known and does not tell \
             from it whether the window is a count of rows or a duration, as it does for a key \
             that is a column of a known class, which the grids of the rolling methods hold (#374)",
        )
        .saying("duration must be a parsed integer"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("parameter", "Expr.rolling_rank(window_size)")
                .is("integer", "0"),
            "the rank of a window of no values panics Polars where the values hold a null, which \
             the world's column does: the data decide it, as the grid of the rolling methods holds",
        )
        .saying("index out of bounds"),
    ]
}

/// The cells of a function of numeric literals, as a join's key, where the walk and Polars part.
fn known_function_parameters() -> Vec<Known<Kind>> {
    let mut known = vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("dtype", "Categorical")
                .is("value", "null"),
            "a null holds no value to cast, so that Polars takes it as a part of the function, \
             where the tables measured the call on a column of values and recorded that Polars \
             refuses a `Categorical` (#228)",
        )
        .saying("cannot cast categorical types"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("part", "polars.sum_horizontal(exprs)")
                .is("dtype", "Categorical"),
            "Polars fills the nulls of what it sums only where the values hold one, and a \
             `Categorical` literal of a value holds none, where the tables measured a column \
             with nulls and recorded that Polars fills no `Categorical`: the data decide (#258)",
        )
        .saying("fill-null strategy Zero not supported"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("part", "polars.from_epoch(column)")
                .is("dtype", "Duration(us)")
                .is("value", "null"),
            "from_epoch of a null with an explicit `Duration` dtype gives a null datetime and \
             works as a join key. The table measured a column of durations, which fails the cast \
             at execution (#228)",
        )
        .saying(
            "tables of Polars at Execution: casting from Duration('μs') to Datetime('μs') not supported",
        ),
    ];
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of(
                    "part",
                    [
                        "polars.datetime(day)",
                        "polars.datetime(hour)",
                        "polars.datetime(microsecond)",
                        "polars.datetime(minute)",
                        "polars.datetime(month)",
                        "polars.datetime(second)",
                        "polars.datetime(year)",
                        "polars.linear_spaces(num_samples)",
                        "polars.time_ranges(end)",
                        "polars.time_ranges(start)",
                    ],
                )
                .is("dtype", "Binary")
                .is("value", "null"),
            "Polars takes a null of `Binary` as a part of a datetime, a bound of `time_ranges` or \
             a number of samples, and gives a null; the table measured columns of `Binary`, which \
             fail the cast at execution (#228)",
        )
        .saying("casting from BinaryView to"),
    );
    known.extend(known_datetime_function_parameters());
    known.extend(known_supertype_function_parameters());
    known.extend(known_pair_function_parameters());
    known.extend(known_range_for_each_row_parameters());
    known
}

/// The cells of a range for each row given a numeric literal, as a join's key, where the walk and
/// Polars part, and the cells that are not asked.
fn known_range_for_each_row_parameters() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::Unbuildable,
            Pattern::new().one_of(
                "part",
                [
                    "polars.date_ranges(end)",
                    "polars.date_ranges(start)",
                    "polars.datetime_ranges(end)",
                    "polars.datetime_ranges(start)",
                    "polars.int_ranges(end)",
                    "polars.int_ranges(start)",
                    "polars.linear_spaces(num_samples)",
                ],
            ),
            "Polars makes the list of each row of a range for each row and refuses no size first, \
             so a cell whose lists can hold more values than the guard of the harness lets it ask, \
             or whose size the guard cannot read, is not asked",
        )
        .saying(dageist_polars_fuzz::doc::RANGE_NOT_ASKED),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of(
                    "part",
                    ["polars.time_ranges(end)", "polars.time_ranges(start)"],
                )
                .one_of("dtype", ["Date", "Duration(us)", "String"])
                .is("value", "null"),
            "Polars takes a null literal with an explicit `Date`, `Duration` or `String` dtype as \
             a bound of `time_ranges`, whose row is then null; the table measured columns of those \
             dtypes, which fail the cast to `Time` at execution (#228)",
        )
        .saying_one_of(&["to Time not supported", "casting from string to time"]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("part", "polars.linear_spaces(num_samples)")
                .is("dtype", "String"),
            "Polars parses the digits of a `String` literal as the number of samples and takes a \
             null one; the tables measured `num_samples` with strings that are no numbers, so the \
             walk refuses every `String` (#129)",
        )
        .saying("conversion from `str` to `u64` failed"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of(
                    "part",
                    ["polars.linear_spaces(end)", "polars.linear_spaces(start)"],
                )
                .is("dtype", "Float16"),
            "the tables measure each bound beside one of its own dtype, where the schema of two \
             `Float16` bounds says `Float16` and the rows give `Float64` (a Polars bug candidate, \
             #292), so the walk refuses a `Float16` literal beside the other bound of the call",
        )
        .saying("the schema says"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of(
                    "part",
                    [
                        "polars.int_ranges(end)",
                        "polars.int_ranges(start)",
                        "polars.int_ranges(step)",
                    ],
                )
                .one_of("dtype", ["Float16", "none"]),
            "Polars casts a float bound or step of `int_ranges` to `Int64` and refuses one that \
             is infinite, `NaN` or out of its range; the walk reads no value of such a literal \
             (#225)",
        )
        .saying_one_of(&[
            "conversion from `f16` to `i64` failed",
            "conversion from `f64` to `i64` failed",
        ]),
    ]
}

/// The methods that give a column of another length, `append` and `extend_constant`, each parameter
/// held to the literal beside the column of a class, at schema resolution and at execution.
fn known_length_methods() -> Vec<Known<Kind>> {
    const NESTED: [&str; 4] = [
        "Array(Int64, 2)",
        "List(Int64)",
        "List(String)",
        "Struct(x: Int64, y: String)",
    ];
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("parameter", "Expr.append(other)")
                .is("dtype", "none"),
            "the other values of an append are a numeric literal without an explicit dtype, for \
             which Polars finds no supertype with a date, a datetime, a time, a duration or a \
             nested column. The walk gives such a literal no class for that supertype, so it \
             allows the call (#227)",
        )
        .saying_one_of(&[
            "invalid or ambiguous dtypes",
            "is incompatible with expected type",
        ]),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .one_of(
                    "parameter",
                    ["Expr.append(other)", "Expr.extend_constant(value)"],
                )
                .is("column", "String")
                .one_of("dtype", ["Datetime(us)", "Datetime(us, UTC)"])
                .is("value", "-9223372036854775808"),
            "Polars panics where it casts a datetime at the edge of `Int64` to the supertype with \
             a string column (#292)",
        )
        .saying("invalid or out-of-range datetime"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("parameter", "Expr.extend_constant(n)"),
            "Polars' streaming engine reads a string of a float, or of minus zero, as a count \
             where its in-memory engine refuses it as a string that is no integer count of values; \
             the walk follows the in-memory engine (#292)",
        )
        .saying("rule range-is-valid"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("column", NESTED)
                .one_of(
                    "parameter",
                    ["Expr.extend_constant(n)", "Expr.extend_constant(value)"],
                )
                .is("order", "the column first"),
            "Polars casts the value that extend_constant adds to the list, the array or the struct \
             it follows, which it cannot do for a numeric value or a string. Polars refuses it at \
             execution, and the walk allows it (#370)",
        )
        .saying_one_of(&[
            "to list type is not supported",
            "to FixedSizeList(",
            "must specify one field in the struct",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("column", "Decimal(10, 2)")
                .is("parameter", "Expr.extend_constant(value)")
                .is("dtype", "none"),
            "Polars casts the value that extend_constant adds to the decimal it follows strictly \
             and refuses a numeric value with more digits than its precision holds at execution, \
             which the walk does not read (#225)",
        )
        .saying("decimal precision"),
    ]
}

/// The functions that resolve a supertype of the expressions they are given, each part held to the
/// numeric literal beside it. The walk gives a numeric literal without an explicit dtype no class
/// for its supertype with a date. It says that it cannot tell where Polars refuses.
fn known_supertype_function_parameters() -> Vec<Known<Kind>> {
    const SUPERTYPE_PARAMETERS: [&str; 10] = [
        "polars.all_horizontal(exprs)",
        "polars.any_horizontal(exprs)",
        "polars.coalesce(exprs)",
        "polars.coalesce(more_exprs)",
        "polars.concat_str(exprs)",
        "polars.concat_str(more_exprs)",
        "polars.max_horizontal(exprs)",
        "polars.mean_horizontal(exprs)",
        "polars.min_horizontal(exprs)",
        "polars.sum_horizontal(exprs)",
    ];
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("part", SUPERTYPE_PARAMETERS)
                .is("value", "null"),
            "Polars gives a null with an explicit dtype a Boolean or a string dtype without \
             casting any value, where the tables measure the unsupported cast of the non-null \
             values of the dtype (#228)",
        )
        .saying("casting from "),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of("part", SUPERTYPE_PARAMETERS),
            "the other expression of the call is a numeric literal without an explicit dtype, for \
             which Polars finds no supertype with a date, a datetime, a time or a duration \
             (\"invalid or ambiguous dtypes\"), or which it cannot cast to a string for a \
             duration. The walk gives such a literal no class for that supertype, so it cannot \
             tell and allows it (#227)",
        )
        .saying_one_of(&["invalid or ambiguous dtypes", "casting from Duration"]),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new().one_of("part", SUPERTYPE_PARAMETERS),
            "Polars panics where a date literal is out of the range of `Date`, or a datetime at \
             the edge of `Int64` is formatted, when it makes the value as an operand of the call \
             (#292)",
        )
        .saying_one_of(&["out-of-range date", "invalid or out-of-range datetime"]),
    ]
}

/// The statistics of two expressions, each part held to the numeric literal beside it.
fn known_pair_function_parameters() -> Vec<Known<Kind>> {
    const STATISTICS: [&str; 4] = [
        "polars.corr(a)",
        "polars.corr(b)",
        "polars.cov(a)",
        "polars.cov(b)",
    ];
    const ROLLING: [&str; 4] = [
        "polars.rolling_corr(a)",
        "polars.rolling_corr(b)",
        "polars.rolling_cov(a)",
        "polars.rolling_cov(b)",
    ];
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of("part", ROLLING),
            "the tables measured the rolling correlation and covariance of two columns, which a \
             join's key may not hold as they are no elementwise call, where Polars takes the \
             rolling statistic of literals alone as a key, as it does the rolling window of one \
             literal",
        )
        .saying("all join key expressions must be elementwise"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of("part", STATISTICS),
            "the other expression of the call is a numeric literal without an explicit dtype, for \
             which Polars finds no supertype with a date, a datetime, a time or a duration \
             (\"invalid or ambiguous dtypes\"). The walk gives such a literal no class for that \
             supertype, so it cannot tell and allows it (#227)",
        )
        .saying("invalid or ambiguous dtypes"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new().one_of("part", STATISTICS),
            "Polars panics where a date literal is out of the range of `Date`, when it makes the \
             value as an operand of the call (#292)",
        )
        .saying("out-of-range date"),
    ]
}

fn known_datetime_function_parameters() -> Vec<Known<Kind>> {
    let mut known = vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().starts("part", "polars.datetime("),
            "a part of a datetime past what the calendar holds makes no datetime, so Polars keeps \
             the call and does not fold it, which the document does not decide: the walk takes \
             every numeric literal as a part that folds",
        )
        .saying("rule folded-function-is-no-join-key"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().starts("part", "polars.datetime("),
            "Polars casts a numeric string with the explicit dtype `String`, and a Boolean, to the \
             part it stands for and folds the call, which a join's key may not hold. The walk \
             takes only a numeric literal as a part that folds (#259)",
        )
        .saying("'alias' is not allowed in a join key"),
    ];
    // A check of the debug build alone, so that a release build meets no such cell.
    if cfg!(debug_assertions) {
        known.push(
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new().starts("part", "polars.datetime("),
                "Polars panics in a debug build where the parts of a datetime overflow when they \
                 are made into its count of the time unit: a check of the debug build, which the \
                 release builds do not make",
            )
            .saying("attempt to multiply with overflow"),
        );
    }
    known
}

/// A literal count or length, which Polars reads at execution and the walk does not read.
fn known_counts() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("parameter", "Expr.bin.get(index)"),
            "an index out of the bounds of a value, the literal or the column being the index, is \
             refused where `null_on_oob` is not set: decided by the data",
        )
        .saying("get index is out of bounds"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("dtype", "Categorical")
                .is("value", "null"),
            "a null holds no value to cast, so that Polars takes it as a count, a length, an \
             index or a part, where the tables measured the call with numbers and recorded that \
             Polars refuses a `Categorical` (#228)",
        )
        .saying("cannot cast categorical types"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("order", "the column first"),
            "Polars reads the count of top_k, bottom_k and shift as an integer that fits an index \
             and is no null, and casts the count of diff and the length of a slice to an integer \
             strictly, at execution, and refuses a float, a string, a null or a value beyond their \
             range. The walk reads no value of a count (#229)",
        )
        .saying_one_of(&[
            "invalid value of 'k' in top_k",
            "invalid value of 'n' in shift",
            "must not be null",
            "failed in column 'literal'",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("order", "the column first")
                .is("parameter", "Expr.get(index)"),
            "Polars reads the index `get` reads as an integer at execution and refuses a float, a \
             string or a null of the dtype `Null`; the walk reads no value of an index (#229)",
        )
        .saying("expected integers as index"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("order", "the column first")
                .is("parameter", "Expr.get(index)"),
            "an index out of bounds of the values the table holds is refused at execution, as the \
             index of `gather` is, unless `null_on_oob` is true: the data decide, and the walk \
             reads no value of an index",
        )
        .saying_one_of(&[
            "gather indices are out of bounds",
            "get index is out of bounds",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("order", "the column first"),
            "Polars cannot extract a length or an offset from a null, or from a value of 128 bits \
             that does not fit 64, which the walk does not read (#230)",
        )
        .saying("unable to extract"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("value", "null"),
            "the table of the schema refuses a cast of an integer to the dtype Null, which the \
             null given as the count, the fill, the share or the value is, where Polars folds it \
             (#228)",
        )
        .saying("to `null` failed"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().one_of(
                "parameter",
                [
                    "Expr.str.pad_end(length)",
                    "Expr.str.pad_start(length)",
                    "Expr.str.zfill(length)",
                ],
            ),
            "Polars never ends: it pads a string to the length it is given, so a length of \
             millions of characters is no cell to run within a cell's deadline",
        )
        .saying("Polars never ends: it pads"),
    ]
}

/// A literal width of `str.zfill` that casts, in an integer dtype, to a value past what Polars
/// writes the zeros of.
fn known_zfill_width_built() -> Known<Kind> {
    Known::new(
        Kind::BuildRefusesOnly,
        Pattern::new().is("parameter", "Expr.str.zfill(length)"),
        "the builder of str.zfill refuses a width past the 65,535 characters Polars writes the \
         zeros of, which it panics on. The width is refused when its literal is built, however it \
         was written. That can be an integer, or a float or a string that casts to a value past \
         that bound in an integer dtype. The walk reads only an integer literal without an explicit dtype",
    )
    .saying("`str.zfill` takes a `length` of at most")
}

/// The overflows of the arithmetic Polars does with a literal, which a debug build checks and
/// panics on, and the release builds the application runs do not.
fn known_overflows() -> Vec<Known<Kind>> {
    if !cfg!(debug_assertions) {
        return Vec::new();
    }
    vec![
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new().one_of(
                "parameter",
                [
                    "Expr.dot(other)",
                    "Expr.pct_change(n)",
                    "Expr.pow(exponent)",
                ],
            ),
            "Polars panics in a debug build where the arithmetic it does with a literal overflows, \
             as the dot product, the change by a count and the power do: a check that only a \
             debug build makes, which a release build does not",
        )
        .saying_one_of(&[
            "attempt to negate with overflow",
            "attempt to multiply with overflow",
            "attempt to exponentiate with overflow",
            "attempt to add with overflow",
            "attempt to subtract with overflow",
        ]),
    ]
}

/// The column given as a parameter that Polars reads as a scalar, where the call follows a
/// literal: Polars refuses it, and the walk allows it.
fn known_scalar_given_the_column() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new().is("order", "the literal first"),
        "the walk does not refuse the column given as a parameter Polars reads as a scalar, a \
         count, a fill, a share or an index, where the call follows a literal, though it refuses \
         it after a column (#252)",
    )
    .saying_one_of(&["must be a scalar value", "should be a scalar"])
}

/// A numeric literal without an explicit dtype beside a date, a datetime, a duration or a time.
fn known_temporals() -> Vec<Known<Kind>> {
    let mut known = known_polars_panics_on_a_value();
    known.extend(super::by_and_bounds::known_in_the_grids_of_every_method(
        "parameter",
    ));
    known.extend(known_literal_clipped_by_a_struct());
    known.push(known_temporal_shift_filled_without_dtype());
    known.extend([
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(
                "parameter",
                [
                    "Expr.clip(lower_bound)",
                    "Expr.clip(upper_bound)",
                    "Expr.replace(old)",
                    "Expr.replace(new)",
                    "Expr.replace_strict(old)",
                    "Expr.fill_nan(value)",
                ],
            ),
            "Polars casts a bound, the values a replacement lists and the value fill_nan fills \
             with to the dtype of what they follow strictly and refuses one that dtype cannot hold \
             at execution, which the walk does not read (#225)",
        )
        .saying("failed in column 'literal'"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(
                "parameter",
                ["Expr.quantile(quantile)", "Expr.approx_quantile(quantile)"],
            ),
            "a share outside 0 to 1 is refused by Polars, and the walk does not read the value of \
             a share (#224)",
        )
        .saying("`quantile` should be between"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of(
                    "parameter",
                    ["Expr.quantile(quantile)", "Expr.approx_quantile(quantile)"],
                )
                .is("order", "the literal first"),
            "Polars takes only a numeric expression as a share, and refuses a date, a datetime, a \
             duration or a time given as one, which the walk allows (#252)",
        )
        .saying("expected expression of dtype 'numeric' for quantile"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of(
                    "parameter",
                    ["Expr.replace(new)", "Expr.replace_strict(new)"],
                )
                .is("order", "the literal first"),
            "a replacement that follows a literal and is given the column as its new values, of \
             another number than its one old value, is refused by Polars where the column is of \
             dates, datetimes, durations or times; the walk refuses it for every other column \
             (#252)",
        )
        .saying("`new` input for `replace` must have the same length"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(
                "parameter",
                ["Expr.is_close(other)", "Expr.fill_null(value)"],
            ),
            "Polars finds no supertype of a numeric literal without an explicit dtype and a date, \
             a datetime, a duration or a time. This is true in is_close on either side, and in \
             fill_null of the literal that is given the column. The walk allows these calls (#227)",
        )
        .saying("got invalid or ambiguous dtypes"),
    ]);
    known
}

/// A datetime shifted and filled with a numeric literal without an explicit dtype, which the grid
/// gives shift as its fill beside its count, or as its count beside the fill it fills with.
fn known_temporal_shift_filled_without_dtype() -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new()
            .one_of(
                "column",
                [
                    "Date",
                    "Datetime(us)",
                    "Datetime(us, UTC)",
                    "Duration(us)",
                    "Time",
                ],
            )
            .one_of("parameter", ["Expr.shift(n)", "Expr.shift(fill_value)"])
            .is("order", "the column first"),
        "Polars panics where a shift keeps some of the rows of a date, a datetime, a duration or a \
         time and fills the others with a numeric literal without an explicit dtype, and gives a \
         column where it keeps no row or fills all, which the count and the rows decide and the \
         walk does not read: it refuses every such shift, stricter by design where the count keeps \
         no row, or all of the rows",
    )
    .saying("moment-is-not-shifted-in-an-open-number")
}

/// What Polars panics on where a value makes an otherwise valid call fail, which the engine takes
/// and Polars panics on when it makes or shows the value. The harness's asker does not show the
/// rows, so the cells below are met where the engine's worker runs the document, which answers the
/// panic as the failure "Polars panicked". The walk refuses no value, so each line names a cell by
/// its context, its column, its dtype and the values of the dates it holds, and only the cells
/// Polars panics on. The lines are held by the grids that run through the worker, so they are
/// shared.
fn known_polars_panics_on_a_value() -> Vec<Known<Kind>> {
    // The days that no date holds, and the durations of the extremes of an `Int64` that, added to
    // or subtracted from a date, make a day that no date holds.
    const DAYS_OUT_OF_DATE_BOUNDS: [&str; 4] =
        ["-2147483648", "-2147483648.0", "2147483647", "2147483647.0"];
    const DURATIONS_OUT_OF_DATE_BOUNDS: [&str; 5] = [
        "\"-9223372036854775808\"",
        "\"9223372036854775807\"",
        "-9.223372036854776e18",
        "-9223372036854775808",
        "9223372036854775807",
    ];
    vec![
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("column", "Date")
                .one_of(
                    "parameter",
                    [
                        "Expr.clip(lower_bound)",
                        "Expr.clip(upper_bound)",
                        "Expr.replace(new)",
                    ],
                )
                .is("order", "the column first"),
            "a bound of a date, or what replaces one, given as a numeric literal whose day count \
             is past the dates a date holds, which the engine takes and Polars panics on as it \
             makes the date",
        )
        .saying("polars-arrow/src/temporal_conversions.rs")
        .shared(),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("parameter", "Expr.clip(lower_bound)")
                .is("order", "the literal first")
                .is("dtype", "Date")
                .one_of("value", ["-2147483648", "-2147483648.0"]),
            "a date literal whose day count is before the dates a date holds, which a column of \
             any dtype is clipped to as the lower bound, which Polars panics on as it shows the \
             date",
        )
        .saying("polars-arrow/src/temporal_conversions.rs")
        .shared(),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("parameter", "Expr.clip(upper_bound)")
                .is("order", "the literal first")
                .is("dtype", "Date")
                .one_of("value", ["2147483647", "2147483647.0"]),
            "a date literal whose day count is past the dates a date holds, which a column of any \
             dtype is clipped to as the upper bound, which Polars panics on as it shows the date",
        )
        .saying("polars-arrow/src/temporal_conversions.rs")
        .shared(),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("parameter", "Expr.replace(old)")
                .is("order", "the literal first")
                .is("dtype", "Date")
                .one_of("value", DAYS_OUT_OF_DATE_BOUNDS),
            "a date literal whose day count is past the dates a date holds, which a column of any \
             dtype has replaced, which Polars panics on as it shows the date",
        )
        .saying("polars-arrow/src/temporal_conversions.rs")
        .shared(),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .one_of("column", ["Date", "Null"])
                .is("parameter", "Expr.fill_null(value)")
                .is("dtype", "Date")
                .one_of("value", DAYS_OUT_OF_DATE_BOUNDS),
            "a column of dates or of nulls filled with a date literal whose day count is past the \
             dates a date holds, which Polars panics on as it shows the date",
        )
        .saying("polars-arrow/src/temporal_conversions.rs")
        .shared(),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("column", "Date")
                .one_of("parameter", ["Expr.add(other)", "Expr.sub(other)"])
                .is("dtype", "Duration(us)")
                .one_of("value", DURATIONS_OUT_OF_DATE_BOUNDS),
            "a date added to or subtracted a duration of the extremes of an `Int64`, which makes a \
             day that no date holds, and Polars panics on as it shows the date",
        )
        .saying("polars-arrow/src/temporal_conversions.rs")
        .shared(),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("column", "Duration(us)")
                .is("parameter", "Expr.add(other)")
                .is("order", "the column first")
                .is("dtype", "Date")
                .one_of("value", DAYS_OUT_OF_DATE_BOUNDS),
            "a duration added to a date literal whose day count is past the dates a date holds, \
             which Polars panics on as it shows the date",
        )
        .saying("polars-arrow/src/temporal_conversions.rs")
        .shared(),
    ]
}

/// A literal clipped by a struct given as its bound, which Polars resolves and then refuses, or
/// panics on, at execution. The walk refuses the cell at schema resolution. The line is shared,
/// since a run that asks the rows of the cells meets the refusal alone.
fn known_literal_clipped_by_a_struct() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("column", "Struct(x: Int64, y: String)")
                .one_of(
                    "parameter",
                    ["Expr.clip(lower_bound)", "Expr.clip(upper_bound)"],
                )
                .is("order", "the literal first"),
            "a literal clipped by a struct given as its bound, which Polars resolves and refuses \
             or panics on at execution, in every cell: the walk refuses it at schema resolution, \
             and the grid of the clip by a struct holds each cell of it to Polars",
        )
        .saying("struct-is-no-bound-of-a-literal")
        .shared(),
    ]
}

/// The calls that panic Polars whatever their values, which the walk does not refuse yet. Each line
/// names the cells of its context and its column, and every cell it names is one Polars panics on.
fn known_panics_the_walk_does_not_refuse_yet() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("column", "Struct(x: Int64, y: String)")
                .is("parameter", "Expr.list.concat(other)"),
            "a numeric literal beside a struct that `concat` joins it to, which Polars refuses as \
             it cannot choose a field of the struct to take the literal as. The walk does not know \
             the dtype of a numeric literal without an explicit dtype there (#227)",
        )
        .saying("must specify one field in the struct")
        .shared(),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .one_of("column", ["List(String)", "String"])
                .one_of("dtype", ["Datetime(us)", "Datetime(us, UTC)"])
                .is("parameter", "Expr.list.concat(other)"),
            "a numeric literal with the explicit dtype of a datetime that `concat` joins to a \
             string, which Polars panics on where it builds a datetime out of range from them (a \
             Polars bug candidate, #292)",
        )
        .saying("invalid or out-of-range datetime")
        .shared(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of(
                    "column",
                    [
                        "Array(Int64, 2)",
                        "List(Int64)",
                        "List(String)",
                        "Struct(x: Int64, y: String)",
                    ],
                )
                .one_of("parameter", ["Expr.shift(n)", "Expr.shift(fill_value)"])
                .is("order", "the column first"),
            "a list, an array or a struct shifted with a numeric literal without an explicit dtype \
             as its fill, which the rule refuses whatever the count. Polars 2.2 gives a column for \
             some counts. The count and the rows decide which, and the walk reads neither, so the \
             walk is stricter by design there",
        )
        .saying("rule shift-fill-meets-the-shifted-dtype")
        .shared(),
    ]
}

fn known_strings_measured_as_1d() -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new().one_of(
            "parameter",
            [
                "Expr.and_(others)",
                "Expr.bin.head(n)",
                "Expr.bin.slice(length)",
                "Expr.bin.tail(n)",
                "Expr.clip(lower_bound)",
                "Expr.clip(upper_bound)",
                "Expr.or_(others)",
                "Expr.replace(new)",
                "Expr.replace(old)",
                "Expr.replace_strict(default)",
                "Expr.replace_strict(old)",
                "Expr.str.head(n)",
                "Expr.str.pad_end(length)",
                "Expr.str.pad_start(length)",
                "Expr.str.slice(length)",
                "Expr.str.tail(n)",
                "Expr.str.zfill(length)",
                "Expr.xor(other)",
            ],
        ),
        "the tables were measured with the string 1d, which is not numeric, so they refuse at \
         execution a numeric string that Polars casts to the dtype of the other operand (#226)",
    )
    .saying_one_of(&[
        "tables of Polars at Execution: conversion from `str`",
        "tables of Polars at Execution: cannot unpack series of type `str`",
    ])
}

fn known_literal_cast_as_a_scalar() -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new().one_of(
                "parameter",
                [
                    "Expr.and_(others)",
                    "Expr.is_between(upper_bound)",
                    "Expr.replace_strict(default)",
                    "Expr.replace_strict(new)",
                    "Expr.replace_strict(old)",
                ],
            ),
        "a literal is a scalar, which Polars casts and broadcasts differently from a column. The \
         tables measure the argument as a column of its dtype, as in these cases: a Boolean as the \
         operand of a bitwise operation with a list or an array, a string read as a bound of an \
         interval of datetimes, the one new value of a strict replacement of lists (#258)",
    )
    .saying_one_of(&[
        "`bitand` operation not supported for dtype",
        "tables of Polars at SchemaResolution: cannot compare 'date/datetime/time' to a string value",
        "tables of Polars at SchemaResolution: lengths don't match: 'new' must be a scalar value",
    ])
}

fn known_nulls_beside_a_boolean() -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new().is("column", "Null"),
        "the table of rows measured what a Boolean added to or divided by a numeric value gives, \
         which a column of nulls with a Boolean operand of an explicit dtype does not change in \
         Polars' query plan (#258)",
    )
    .saying("the schema says Boolean and the rows give")
}

fn known_shift_filled_with_another_dtype() -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new().is("parameter", "Expr.shift(fill_value)"),
        "the table of rows measured a shift filled with a value of another dtype than what it \
         shifts, on which Polars panics there, where Polars casts a literal with an explicit dtype \
         to the dtype of what it fills (#258)",
    )
    .saying("tables of Polars at Execution: Polars panicked: should not fail: SchemaMismatch")
}

/// A literal that the walk judges as a column of its dtype, where Polars casts or broadcasts it as
/// a scalar. The tables measure an argument as a column of the dtype, and were measured with the
/// string `1d`, which is not numeric.
fn known_literals_are_scalars() -> Vec<Known<Kind>> {
    vec![
        known_strings_measured_as_1d(),
        known_literal_cast_as_a_scalar(),
        known_shift_filled_with_another_dtype(),
    ]
}

/// An integer exponent that does not fit `UInt32`, which only execution shows.
fn known_exponents() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new().is("parameter", "Expr.pow(exponent)"),
        "Polars casts the integer exponent to `UInt32` at execution and refuses a negative one or \
         one above it, which the walk does not read (#224)",
    )
    .saying("failed in column 'literal'")
}

/// A refusal the walk gives at the schema that Polars gives only at execution: the verdict is the
/// same, and its stage is not.
fn known_stages() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("parameter", "Expr.fill_nan(value)"),
            "the walk refuses fill_nan of a date, a datetime, a duration, a time, a list or an \
             array filled with a numeric literal without an explicit dtype at the schema, as no \
             supertype of the two, where Polars refuses it only at execution, for its test of NaN \
             takes none of them (#231)",
        )
        .saying("failed to determine supertype of"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("column", ["List(Int64)", "Array(Int64, 2)"])
                .one_of(
                    "parameter",
                    [
                        "Expr.replace_strict(old)",
                        "Expr.replace_strict(new)",
                        "Expr.replace_strict(default)",
                    ],
                ),
            "the walk refuses at the schema a strict replacement of a list or an array given a \
             value of another dtype, where Polars refuses it only at execution, as it cannot \
             replace the values of the column by it (#231)",
        )
        .saying("failed to determine supertype of"),
    ]
}

/// A share outside 0 to 1, or of a non-numeric dtype.
fn known_shares() -> Vec<Known<Kind>> {
    let quantiles: &[&str] = &["Expr.quantile(quantile)", "Expr.approx_quantile(quantile)"];
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of("parameter", quantiles),
            "a share outside 0 to 1 is refused by Polars, and the walk does not read the value of \
             a share (#224)",
        )
        .saying("`quantile` should be between"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("parameter", quantiles)
                .is("order", "the literal first"),
            "Polars takes only a numeric expression as a share, and refuses a column of another \
             dtype given as one after a literal, which the walk allows (#252)",
        )
        .saying("expected expression of dtype 'numeric' for quantile"),
    ]
}

fn known_ambiguous_dtypes() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new()
            .one_of(
                "parameter",
                ["Expr.is_close(other)", "Expr.fill_null(value)"],
            )
            .is("dtype", "none"),
        "Polars finds no supertype of a numeric literal without an explicit dtype and a \
         non-numeric value: a date, a datetime, a duration, a time, a string, a list or an array. \
         This is true in is_close on either side and in fill_null. The walk allows these calls \
         (#227)",
    )
    .saying("got invalid or ambiguous dtypes")
}

fn known_x_log_y_beside_a_literal_without_dtype() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new()
            .is("parameter", "Expr.x_log_y(y)")
            .is("dtype", "none")
            .is("order", "the literal first"),
        "Polars refuses a non-numeric column, of strings, lists, arrays, structs or nulls, as the \
         exponent of a numeric literal without an explicit dtype. The walk leaves this not known \
         beside other dtypes, as it does the arithmetic of strings (#227)",
    )
    .saying("as argument")
    .shared()
}

fn known_bitwise_booleans() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new().is("column", "Boolean").is("dtype", "none"),
        "Polars refuses a Boolean and a numeric literal without an explicit dtype as the operands \
         of a bitwise call, on either side. The walk leaves this not known, as it does the \
         arithmetic of strings (#227)",
    )
    .saying("is not supported Hint: cast the Boolean")
}

fn known_string_arithmetic() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new().is("column", "String"),
        "Polars refuses arithmetic of a string and a numeric literal without an explicit dtype, on \
         either side, which the walk leaves to the tables because the kept cases of the fuzz \
         campaign settle such a prefix as one they could not judge (#227)",
    )
    .saying_one_of(&[
        "arithmetic on dtypes str and dyn",
        "arithmetic on dtypes dyn",
    ])
}

fn known_string_division() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new().is("parameter", "Expr.truediv(other)"),
        "Polars refuses to divide a string, or a list or a struct that holds one. Where the other \
         operand is a numeric literal without an explicit dtype or a string, the walk leaves this \
         to the tables (#227)",
    )
    .saying("division with 'String' datatypes")
}

fn known_padding_lengths() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new()
            .one_of(
                "parameter",
                [
                    "Expr.str.pad_start(length)",
                    "Expr.str.pad_end(length)",
                    "Expr.str.zfill(length)",
                ],
            )
            .is("column", "String"),
        "Polars casts the length of a padding to `UInt64` and refuses a negative value, a float \
         with a fraction or a date, which the walk does not read (#224)",
    )
    .saying("failed in column 'scalar'")
}

fn known_struct_arithmetic_after_a_literal_without_dtype() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new()
            .starts("column", "Struct(")
            .is("order", "the literal first"),
        "Polars refuses a numeric literal without an explicit dtype added to, multiplied by or \
         divided by a struct with a string field. The rule struct-arithmetic-needs-numbers refuses \
         this where the struct comes first, and not where the literal comes first (#227)",
    )
    .saying("a struct with non-numeric field")
}

fn known_struct_arithmetic_with_a_date() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new()
            .starts("column", "Struct(")
            .is("dtype", "Date"),
        "Polars refuses arithmetic of a struct and a date literal, on either side, which the walk \
         allows (#227)",
    )
    .saying_one_of(&[
        "not allowed on",
        "division of 'Date' datatype is not allowed",
    ])
}

fn known_interval_of_structs() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new()
            .starts("column", "Struct(")
            .is("order", "the literal first"),
        "Polars refuses an interval of a numeric literal whose bounds are a struct, because it \
         asks a struct of one field there. The walk allows it (#227)",
    )
    .saying("must specify one field in the struct")
}

fn known_null_with_dtype_folded() -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new().is("value", "null"),
        "a null given a dtype is a scalar, which Polars folds where its other operand is a value \
         it cannot compare, cast, list twice or find a supertype with. The tables measured a \
         column of the dtype there and refuse what Polars takes (#228)",
    )
    .saying("tables of Polars at")
}

fn known_null_with_dtype_of_another_dtype() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new().is("value", "null"),
        "Polars finds no supertype of a value and a null given a dtype that has none with it, as \
         in a list or an array filled with a null of a numeric, Boolean or date dtype, or a struct \
         divided by a null. The walk allows it (#228)",
    )
    .saying_one_of(&[
        "failed to determine supertype of",
        "cannot div two structs",
        "`divide` operation not supported for dtype `struct[",
    ])
}

fn known_date_out_of_bounds() -> Known<Kind> {
    Known::new(
        Kind::PolarsPanicked,
        Pattern::new().is("dtype", "Date"),
        "Polars panics where a date literal is out of the range of `Date`, when it makes the value \
         as an operand beside the column (a Polars bug candidate, #292)",
    )
    .saying("out-of-range date")
}

const BETWEEN_BOUNDS: [&str; 2] = [
    "Expr.is_between(lower_bound)",
    "Expr.is_between(upper_bound)",
];
const DATETIME_DTYPES: [&str; 2] = ["Datetime(us)", "Datetime(us, UTC)"];

/// A duration and a datetime compared in an interval with one loose bound.
fn known_interval_with_duration() -> [Known<Kind>; 2] {
    [
        Pattern::new()
            .is("column", "Duration(us)")
            .one_of("dtype", DATETIME_DTYPES),
        Pattern::new()
            .one_of("column", DATETIME_DTYPES)
            .is("dtype", "Duration(us)"),
    ]
    .map(|pattern| {
        Known::new(
            Kind::WalkRefusesOnly,
            pattern.one_of("parameter", BETWEEN_BOUNDS),
            "with an integer literal without an explicit dtype as the other bound, is_between \
             leaves the duration and datetime to be compared at their common time unit on rows. \
             The table measures the other bound as a column of the receiver's dtype, which can \
             make the plan insert an unsupported cast from duration to datetime (#280)",
        )
        .saying("tables of Polars at Execution: casting from Duration('μs') to Datetime('μs'")
    })
}

fn known_string_bounded_by_a_date() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new().is("column", "String").is("dtype", "Date"),
        "a string compared with a date literal as a bound of an interval is refused by Polars, \
         which the walk allows (#227)",
    )
    .saying("cannot compare 'date/datetime/time' to a string value")
}

fn known_string_bounded_by_other_temporal_literals() -> [Known<Kind>; 2] {
    let known_pattern = Pattern::new()
        .is("column", "String")
        .is("order", "the column first")
        .one_of("parameter", BETWEEN_BOUNDS);
    [
        Known::new(
            Kind::PolarsRefusesOnly,
            known_pattern.clone().one_of("dtype", DATETIME_DTYPES),
            "is_between of a string with a datetime literal as either bound is refused during \
             comparison type coercion, which does not compare a string to a datetime (#280)",
        )
        .saying("cannot compare 'date/datetime/time' to a string value"),
        Known::new(
            Kind::PolarsRefusesOnly,
            known_pattern.is("dtype", "Duration(us)"),
            "is_between of a string with a duration literal as either bound tries to cast the \
             duration to String in the plan, which Polars does not support (#280)",
        )
        .saying("casting from Duration('μs') to String not supported"),
    ]
}

fn known_decimal_with_a_wide_integer() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new()
            .is("column", "Decimal(10, 2)")
            .one_of("dtype", ["Int128", "UInt128"])
            .one_of(
                "parameter",
                [
                    "Expr.add(other)",
                    "Expr.eq(other)",
                    "Expr.eq_missing(other)",
                    "Expr.fill_nan(value)",
                    "Expr.fill_null(value)",
                    "Expr.floordiv(other)",
                    "Expr.ge(other)",
                    "Expr.gt(other)",
                    "Expr.is_close(other)",
                    "Expr.le(other)",
                    "Expr.lt(other)",
                    "Expr.mod(other)",
                    "Expr.mul(other)",
                    "Expr.ne(other)",
                    "Expr.ne_missing(other)",
                    "Expr.sub(other)",
                    "Expr.truediv(other)",
                ],
            ),
        "In its query plan, Polars casts the integer literal to a decimal for arithmetic, \
         comparisons or a fill beside a decimal. Some 128-bit integers exceed even 38 digits, \
         which the walk does not check (#225)",
    )
    .saying_one_of(&[
        "conversion from `i128` to `decimal[",
        "conversion from `u128` to `decimal[",
    ])
}

fn known_unsigned_literal_in_signed_fill_nan() -> [Known<Kind>; 2] {
    [
        (
            Pattern::new()
                .one_of(
                    "column",
                    ["Date", "Datetime(us)", "Datetime(us, UTC)", "Duration(us)"],
                )
                .is("order", "the literal first")
                .is("dtype", "UInt64"),
            "conversion from `u64` to `i64` failed in column 'scalar'",
        ),
        (
            Pattern::new()
                .one_of("column", ["Int8", "Int16", "Int32", "Int64", "Int128"])
                .is("dtype", "UInt128"),
            "conversion from `u128` to `i128` failed in column 'scalar'",
        ),
    ]
    .map(|(pattern, diagnostic)| {
        Known::new(
            Kind::PolarsRefusesOnly,
            pattern.is("parameter", "Expr.fill_nan(value)"),
            "In its query plan, Polars writes fill_nan as a condition and strictly casts the \
             unsigned literal to the signed integer supertype of its branches. A literal past the \
             signed range fails this cast, which the walk does not check (#225)",
        )
        .saying(diagnostic)
    })
}

fn known_datetime_out_of_range_in_string_fill() -> Known<Kind> {
    Known::new(
        Kind::PolarsPanicked,
        Pattern::new()
            .one_of("column", ["Binary", "String"])
            .one_of("dtype", DATETIME_DTYPES)
            .one_of(
                "parameter",
                [
                    "Expr.fill_null(value)",
                    "Expr.shift(fill_value)",
                    "Expr.replace(new)",
                    "Expr.replace(old)",
                    "Expr.replace_strict(default)",
                    "Expr.replace_strict(new)",
                    "Expr.replace_strict(old)",
                ],
            ),
        "Polars panics when the fill or the replacement casts a datetime at the edge of the physical i64 \
         range to String. The timestamp is outside the range Polars can format, even in a \
         release build (a Polars bug candidate, #292)",
    )
    .saying("Polars panicked: invalid or out-of-range datetime")
}

fn known_or_false_skips_bitwise() -> [Known<Kind>; 2] {
    let bitwise = Pattern::new()
        .one_of("column", ["Array(Int64, 2)", "List(Int64)", "List(String)"])
        .is("parameter", "Expr.or_(others)")
        .is("order", "the column first");
    [
        bitwise.clone().is("dtype", "none").is("value", "false"),
        bitwise
            .is("dtype", "Boolean")
            .one_of("value", ["false", "0", "0.0", "-0.0"]),
    ]
    .map(|pattern| {
        Known::new(
            Kind::WalkRefusesOnly,
            pattern,
            "Polars removes or(false) entirely, including when zero is written as a Boolean. \
             Or(true) still runs the bitwise kernel and refuses lists and arrays. The walk \
             checks the call even where Polars skips it, which is stricter by design",
        )
        .saying_one_of(&[
            "tables of Polars at Execution: `bitor` operation not supported for dtype `list[",
            "tables of Polars at Execution: `bitor` operation not supported for dtype `array[",
        ])
    })
}

fn known_struct_arithmetic_with_other_temporal_literals() -> [Known<Kind>; 2] {
    let temporal = Pattern::new()
        .is("column", "Struct(x: Int64, y: String)")
        .one_of(
            "dtype",
            ["Datetime(us)", "Datetime(us, UTC)", "Duration(us)", "Time"],
        );
    [
        Known::new(
            Kind::PolarsRefusesOnly,
            temporal.clone().one_of(
                "parameter",
                [
                    "Expr.add(other)",
                    "Expr.sub(other)",
                    "Expr.mul(other)",
                    "Expr.floordiv(other)",
                    "Expr.truncdiv(other)",
                    "Expr.mod(other)",
                ],
            ),
            "Polars refuses these arithmetic operators between a struct and a datetime, duration \
             or time literal with an explicit dtype on either side. Addition and subtraction \
             reject the operand pair, as do multiplication, floor division and remainder for \
             datetime and time. For duration those last three operators find no supertype (#280)",
        )
        .saying_one_of(&["not allowed on ", "failed to determine supertype of "]),
        Known::new(
            Kind::PolarsRefusesOnly,
            temporal
                .is("parameter", "Expr.truediv(other)")
                .is("order", "the literal first"),
            "Polars' true-division type rules refuse dividing a datetime or time, and allow \
             dividing a duration only by a duration or a numeric value. The walk allows true \
             division when the temporal literal with an explicit dtype comes before the struct \
             (#280)",
        )
        .saying_one_of(&[
            "division of 'Datetime' datatype is not allowed",
            "division of 'Time' datatype is not allowed",
            "true division of duration[μs] with struct[2] is not allowed",
        ]),
    ]
}

fn known_booleans_replaced_by_a_date() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new().is("column", "Boolean").is("dtype", "Date"),
        "a strict replacement of Booleans given a date literal as its new values or its default is \
         refused by Polars, which finds no supertype of the two, and the walk allows it (#227)",
    )
    .saying("failed to determine supertype of")
}

fn known_booleans_replaced_by_other_temporal_literals() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new()
            .is("column", "Boolean")
            .is("order", "the column first")
            .one_of(
                "dtype",
                ["Datetime(us)", "Datetime(us, UTC)", "Duration(us)", "Time"],
            )
            .one_of(
                "parameter",
                ["Expr.replace_strict(new)", "Expr.replace_strict(default)"],
            ),
        "the grid supplies a Boolean for the other branch of replace_strict. Polars needs a \
         supertype for the new and default values, and finds none for Boolean and a datetime, \
         duration or time (#280)",
    )
    .saying("failed to determine supertype of ")
}

fn known_strict_default_of_the_column() -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new()
            .is("parameter", "Expr.replace_strict(default)")
            .is("order", "the literal first"),
        "a strict replacement that follows a literal and is given the column as its default, of \
         more values than the literal, is allowed by Polars where the column is of Booleans or \
         strings, which the rule replacement-values-match-in-number refuses (#252)",
    )
    .saying("rule replacement-values-match-in-number")
}

/// A numeric literal without an explicit dtype beside a non-numeric value, which the walk leaves to
/// the tables or allows, and arithmetic of a struct.
fn known_literals_without_dtype_beside_non_numeric() -> Vec<Known<Kind>> {
    vec![
        known_ambiguous_dtypes(),
        known_x_log_y_beside_a_literal_without_dtype(),
        known_bitwise_booleans(),
        known_string_arithmetic(),
        known_string_division(),
        known_padding_lengths(),
        known_struct_arithmetic_after_a_literal_without_dtype(),
        known_struct_arithmetic_with_a_date(),
        known_interval_of_structs(),
        known_string_bounded_by_a_date(),
        known_booleans_replaced_by_a_date(),
        known_strict_default_of_the_column(),
    ]
}

/// The columns of a list, an array or a struct that the grids cross.
const NESTED_COLUMNS: [&str; 4] = [
    "Array(Int64, 2)",
    "List(Int64)",
    "List(String)",
    "Struct(x: Int64, y: String)",
];
/// The integer and float dtypes a literal is given.
const INTEGER_AND_FLOAT_DTYPES: [&str; 13] = [
    "Int8", "Int16", "Int32", "Int64", "Int128", "UInt8", "UInt16", "UInt32", "UInt64", "UInt128",
    "Float16", "Float32", "Float64",
];
/// The columns of Booleans and the integers that Polars refuses to compare with a date, a datetime
/// or a duration: those of 8, 16 and 128 bits. It compares those of 32 and 64 bits, signed or not,
/// and the floats, and refuses a time beside the unsigned ones of 32 and 64 bits too.
const BOOLEAN_AND_INTEGER_COLUMNS: [&str; 7] = [
    "Boolean", "Int8", "Int16", "Int128", "UInt8", "UInt16", "UInt128",
];
const INTEGER_DTYPES_NOT_COMPARED_TO_TEMPORALS: [&str; 6] =
    ["Int8", "Int16", "Int128", "UInt8", "UInt16", "UInt128"];
const TEMPORAL_COLUMNS: [&str; 5] = [
    "Date",
    "Datetime(us)",
    "Datetime(us, UTC)",
    "Duration(us)",
    "Time",
];
const BITWISE: [&str; 3] = ["Expr.and_(others)", "Expr.or_(others)", "Expr.xor(other)"];
const REPLACED: [&str; 5] = [
    "Expr.replace(old)",
    "Expr.replace(new)",
    "Expr.replace_strict(old)",
    "Expr.replace_strict(new)",
    "Expr.replace_strict(default)",
];

/// Every line of the grid of the literals by their role, asked the rows of every cell, beyond those
/// of the comparisons: what Polars resolves and refuses at execution, in every cell the line names,
/// and the walk allows. A cause that no other issue tracks is named by #370.
fn known_literal_refused_at_execution() -> Vec<Known<Kind>> {
    let mut known = known_comparisons_refused_at_execution();
    known.extend(known_bitwise_refused_at_execution());
    known.extend(known_replacements_refused_at_execution());
    known.extend(known_arithmetic_refused_at_execution());
    known.extend(known_fills_refused_at_execution());
    known.extend(known_struct_refused_at_execution());
    known.push(known_zfill_width_refused_at_execution());
    known
}

/// Every line of the grid of the comparisons, asked the rows of every cell, beyond those the grid
/// of the literals by their role shares: a comparison in `having`, which only this grid has a
/// context for.
fn known_comparison_refused_at_execution() -> Vec<Known<Kind>> {
    let mut known = known_comparisons_refused_at_execution();
    known.extend(known_binary_compared_at_the_rows());
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("context", "having"),
            "a comparison in `having` of a column, which a group holds as a list of its rows, \
             gives a list of Booleans for each group where `having` needs one Boolean, which \
             Polars refuses at execution, with or without an explicit dtype on the literal, and \
             the walk allows (#370)",
        )
        .saying("cannot cast List type"),
    );
    known
}

/// The comparisons of a category with what is no string and no category, which Polars refuses
/// where it runs them.
fn known_categories_compared_at_the_rows() -> Vec<Known<Kind>> {
    let typed: Vec<&str> = INTEGER_AND_FLOAT_DTYPES
        .into_iter()
        .chain(TEMPORAL_COLUMNS)
        .chain(["Boolean", "Binary"])
        .collect();
    let words = [
        "cannot compare categorical with",
        "cannot compare enum with",
    ];
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("column", CATEGORIES)
                .is("dtype", "none"),
            "Polars refuses to compare a category with a number without an explicit dtype where \
             it runs the comparison, and the walk does not refuse the number (#227)",
        )
        .saying_one_of(&words),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("column", CATEGORIES)
                .one_of("dtype", typed),
            "Polars refuses to compare a category with a literal of another dtype where it runs \
             the comparison, and the walk does not refuse it (#370)",
        )
        .saying_one_of(&words),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("column", CATEGORIES)
                .is("dtype", "Null"),
            "Polars refuses to compare a category with a null of the dtype Null where it runs the \
             comparison, and the walk does not refuse it (#228)",
        )
        .saying_one_of(&words),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("dtype", "Categorical"),
            "Polars refuses to compare a `Categorical` literal with a column of another dtype \
             where it runs the comparison, and the walk does not refuse it (#370)",
        )
        .saying_one_of(&words),
    ]
}

/// What Polars refuses when it evaluates a comparison, which the walk does not judge by the dtypes
/// the two sides have. The grids that cross the literals with a comparison share these lines.
fn known_comparisons_refused_at_execution() -> Vec<Known<Kind>> {
    let mut known = known_categories_compared_at_the_rows();
    known.extend([
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("column", NESTED_COLUMNS)
                .is("dtype", "none"),
            "Polars resolves the comparison of a numeric literal without an explicit dtype with a \
             list, an array or a struct, on either side, as an equality, an order or a bound of an \
             interval, and refuses it at execution, which the walk leaves not known and allows \
             (#227)",
        )
        .saying("comparison between series"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("column", NESTED_COLUMNS)
                .one_of("dtype", INTEGER_AND_FLOAT_DTYPES),
            "Polars resolves the comparison of a numeric literal with an integer or float dtype, \
             or of a string that casts to a numeric value in such a dtype, with a list, an array or a \
             struct, on either side, as an equality, an order or a bound of an interval, and \
             refuses it at execution, which the walk allows (#370)",
        )
        .saying("comparison between series"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("column", BOOLEAN_AND_INTEGER_COLUMNS)
                .one_of("parameter", BETWEEN_BOUNDS)
                .one_of("dtype", TEMPORAL_COLUMNS)
                .is("order", "the column first"),
            "Polars refuses to compare a Boolean, or an integer of 8, 16 or 128 bits, with a date, \
             a datetime, a duration or a time literal as a bound of an interval at execution, \
             which the walk allows. It compares an integer of 32 or 64 bits, and a float, with the \
             first three (#280)",
        )
        .saying("comparison between series 'c_"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("column", ["UInt32", "UInt64"])
                .one_of("parameter", BETWEEN_BOUNDS)
                .is("dtype", "Time")
                .is("order", "the column first"),
            "Polars refuses to compare an unsigned integer of 32 or 64 bits with a time literal as \
             a bound of an interval at execution, which the walk allows, where it compares one \
             with a date, a datetime or a duration (#280)",
        )
        .saying("comparison between series 'c_"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("column", TEMPORAL_COLUMNS)
                .one_of("parameter", BETWEEN_BOUNDS)
                .one_of("dtype", INTEGER_DTYPES_NOT_COMPARED_TO_TEMPORALS)
                .is("order", "the literal first"),
            "Polars refuses to compare an integer given the dtype Int8, Int16, Int128, UInt8, \
             UInt16 or UInt128 with a date, a datetime, a duration or a time as the bound of an \
             interval at execution, which the walk allows. It compares one given another integer \
             dtype or a float with the first three, and a numeric literal without an explicit \
             dtype with every one (#370)",
        )
        .saying("comparison between series 'literal'"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("column", "Time")
                .one_of("parameter", BETWEEN_BOUNDS)
                .one_of("dtype", ["UInt32", "UInt64"])
                .is("order", "the literal first"),
            "Polars refuses to compare an integer given the dtype UInt32 or UInt64 with a time as \
             the bound of an interval at execution, which the walk allows, where it compares one \
             with a date, a datetime or a duration. A quick run keeps no such cell (#370)",
        )
        .saying("comparison between series 'literal'")
        .shared(),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("dtype", "String"),
            "Polars refuses to compare a numeric value, as the column or as the bound of an \
             interval, with a string literal, or a numeric literal given the dtype String, at \
             execution, which the walk allows (#370)",
        )
        .saying("cannot compare string with numeric"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("dtype", "none")
                .contains_one_of("value", ["\""]),
            "Polars refuses to compare a numeric value, as the column or as the bound of an \
             interval, with a string literal without an explicit dtype at execution, which the \
             walk allows (#370)",
        )
        .saying("cannot compare string with numeric"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("column", "String").is("dtype", "none"),
            "Polars refuses to compare a string with a numeric literal without an explicit dtype \
             at execution, which the walk allows (#227)",
        )
        .saying("cannot compare string with numeric"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("column", "String")
                .one_of("dtype", INTEGER_AND_FLOAT_DTYPES),
            "Polars refuses to compare a string with a numeric literal given an integer or float \
             dtype, at execution, which the walk allows (#370)",
        )
        .saying("cannot compare string with numeric"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("column", "Struct(x: Int64, y: String)")
                .is("dtype", "none"),
            "Where a struct and a numeric literal without an explicit dtype are the operands of a \
             fill, of is_close or of an interval bound, Polars casts the struct to the literal's \
             dtype. It refuses the string that the struct's field holds at execution. The walk \
             leaves this not known and allows it (#227)",
        )
        .saying_one_of(&[
            "conversion from `struct[",
            "is_close operation not supported for dtype `struct[",
        ]),
    ]);
    known
}

/// A bitwise call that Polars refuses at execution.
fn known_bitwise_refused_at_execution() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("parameter", BITWISE)
                .is("order", "the literal first")
                .is("dtype", "none"),
            "Polars refuses a bitwise call that follows a float literal without an explicit dtype, \
             whatever it is given, and one that follows a numeric literal without an explicit \
             dtype and is given a column of floats, which the walk leaves not known and allows \
             (#227)",
        )
        .saying("operation not supported for dtype `f"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .starts("column", "Decimal(")
                .one_of("parameter", BITWISE)
                .is("order", "the literal first")
                .is("dtype", "none"),
            "Polars refuses a bitwise call on a decimal at execution, which the walk allows \
             (#370)",
        )
        .saying("operation not supported for dtype `decimal"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("column", "Null")
                .one_of("parameter", BITWISE)
                .is("order", "the column first")
                .is("dtype", "none"),
            "Polars refuses a bitwise call on a column of the dtype Null at execution, which the \
             walk allows (#370)",
        )
        .saying("operation not supported for dtype `null`"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("column", NESTED_COLUMNS)
                .one_of("parameter", BITWISE)
                .is("order", "the literal first")
                .is("dtype", "none"),
            "Polars refuses a bitwise call that follows a numeric literal without an explicit \
             dtype and is given a list, an array or a struct: it casts the list or the array to \
             the literal's dtype, and unpacks the struct into that dtype, and cannot. The walk \
             leaves this not known and allows it (#227)",
        )
        .saying_one_of(&[
            "cannot cast List type",
            "cannot cast Array type",
            "cannot unpack series",
        ]),
    ]
}

/// A replacement Polars refuses at execution, whatever literal it is given.
fn known_replacements_refused_at_execution() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("column", "Boolean")
                .one_of(
                    "parameter",
                    ["Expr.replace(old)", "Expr.replace_strict(old)"],
                )
                .is("order", "the literal first"),
            "Polars refuses a replacement whose old values hold a value twice, which a column of \
             Booleans given as them does where it holds more rows than the two Booleans: the walk \
             reads no value of a column (#370)",
        )
        .saying("must not contain duplicates"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("column", ["Array(Int64, 2)", "List(Int64)", "List(String)"])
                .one_of("parameter", REPLACED)
                .is("order", "the column first"),
            "Polars casts a numeric value that replaces the values of a list or an array, or is \
             replaced in it, to the list or the array. It cannot do this, and refuses it at \
             execution, which the walk allows (#370)",
        )
        .saying_one_of(&["to FixedSizeList(", "to list type is not supported"]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .starts("column", "Decimal(")
                .one_of(
                    "parameter",
                    [
                        "Expr.clip(lower_bound)",
                        "Expr.clip(upper_bound)",
                        "Expr.replace(old)",
                        "Expr.replace(new)",
                        "Expr.replace_strict(old)",
                    ],
                )
                .is("order", "the column first"),
            "Polars casts a bound and the values a replacement lists to the decimal strictly and \
             refuses a numeric value with more digits than its precision holds at execution, which \
             the walk does not read (#225)",
        )
        .saying("decimal precision"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("column", "Struct(x: Int64, y: String)")
                .one_of("parameter", REPLACED)
                .is("order", "the column first"),
            "Polars refuses to replace the values of a struct by one value unless it names the one \
             field it replaces, which the walk allows (#370)",
        )
        .saying("must specify one field in the struct"),
    ]
}

/// The arithmetic Polars refuses at execution.
fn known_arithmetic_refused_at_execution() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("column", "Struct(x: Int64, y: String)")
                .one_of(
                    "parameter",
                    [
                        "Expr.sub(other)",
                        "Expr.mul(other)",
                        "Expr.mod(other)",
                        "Expr.floordiv(other)",
                        "Expr.truncdiv(other)",
                    ],
                ),
            "Polars refuses to subtract, multiply, take the remainder of or divide a struct with a \
             string field by a string, a numeric string or a null given a dtype, on either side, \
             at execution, which the walk allows (#370)",
        )
        .saying_one_of(&[
            "operation not supported for dtypes `str` and `str`",
            "floor_div operation not supported for dtype `str`",
            "trunc_div operation not supported for dtype `str`",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("column", "List(String)")
                .one_of(
                    "parameter",
                    [
                        "Expr.add(other)",
                        "Expr.sub(other)",
                        "Expr.mul(other)",
                        "Expr.mod(other)",
                        "Expr.floordiv(other)",
                        "Expr.truncdiv(other)",
                    ],
                )
                .is("order", "the literal first"),
            "Polars refuses arithmetic between a string and a list of strings at execution, which \
             the walk allows (#370)",
        )
        .saying("str != list[str]"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("column", "Null")
                .one_of(
                    "parameter",
                    ["Expr.floordiv(other)", "Expr.truncdiv(other)"],
                )
                .is("order", "the column first"),
            "Polars refuses to divide a column of the dtype Null at execution, which the walk \
             allows (#370)",
        )
        .saying_one_of(&[
            "floor_div operation not supported for dtype `null`",
            "trunc_div operation not supported for dtype `null`",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .starts("column", "Decimal(")
                .one_of(
                    "parameter",
                    [
                        "Expr.floordiv(other)",
                        "Expr.truncdiv(other)",
                        "Expr.mod(other)",
                        "Expr.truediv(other)",
                    ],
                )
                .is("order", "the column first"),
            "Polars refuses to divide a decimal by zero at execution. The value decides, which the \
             walk does not read: a zero literal, or a fraction that casts to zero in the integer \
             dtype it is given (#370)",
        )
        .saying("division by zero Decimal"),
    ]
}

/// What Polars refuses at execution where a value fills a list, an array or a duration.
fn known_fills_refused_at_execution() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("column", ["Array(Int64, 2)", "List(Int64)"])
                .is("parameter", "Expr.fill_nan(value)")
                .is("order", "the literal first")
                .is("dtype", "none"),
            "Polars finds no supertype of a numeric literal without an explicit dtype, the \
             receiver of fill_nan, and the list or the array that it is given as the fill value. \
             The walk leaves this not known and allows it (#227)",
        )
        .saying("failed to determine supertype of"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("column", "List(String)")
                .is("parameter", "Expr.fill_nan(value)")
                .is("order", "the literal first")
                .is("dtype", "none"),
            "Polars casts a list of strings, which fill_nan is given to fill with after a numeric \
             literal without an explicit dtype, to a string, and cannot, which the walk leaves not \
             known and allows (#227)",
        )
        .saying("cannot cast List type"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("column", ["Array(Int64, 2)", "List(Int64)", "List(String)"])
                .is("parameter", "Expr.fill_null(value)")
                .is("order", "the column first")
                .is("value", "null")
                .is("dtype", "String"),
            "a list or an array filled with a null given the dtype String is cast to a string, \
             which Polars cannot do, where it ignores the dtype of a null in other fills, which \
             the walk allows as a null it folds (#228)",
        )
        .saying_one_of(&["cannot cast List type", "cannot cast Array type"]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("column", "Duration(us)")
                .is("parameter", "Expr.fill_null(value)")
                .is("order", "the column first")
                .is("value", "null"),
            "a duration filled with a null given the dtype String, Date or a datetime is cast to \
             it, which Polars cannot do, where it ignores the dtype of a null in other fills, \
             which the walk allows as a null it folds (#228)",
        )
        .saying("casting from Duration"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("column", "String")
                .one_of(
                    "parameter",
                    ["Expr.replace_strict(new)", "Expr.replace_strict(default)"],
                )
                .is("order", "the column first")
                .is("dtype", "Duration(us)"),
            "Polars cannot cast a duration to a string, which it does where one is the new values \
             or the default of a strict replacement of strings, and refuses it at execution, which \
             the walk allows (#280)",
        )
        .saying("casting from Duration"),
    ]
}

/// What Polars refuses of a struct at execution.
fn known_struct_refused_at_execution() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("column", "Struct(x: Int64, y: String)")
                .is("parameter", "Expr.fill_null(value)")
                .is("value", "null")
                .is("dtype", "String"),
            "a struct filled with a null given the dtype String is cast to a string, which Polars \
             cannot do for the row of nulls the struct holds, where it ignores the dtype of a null \
             in other fills, which the walk allows as a null it folds (#228)",
        )
        .saying("conversion from `struct["),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("column", "Struct(x: Int64, y: String)")
                .is("parameter", "Expr.truediv(other)")
                .is("order", "the column first")
                .is("dtype", "Date"),
            "a struct divided by a date literal is refused by Polars at execution, which the walk \
             allows (#227)",
        )
        .saying("div operation not supported for dtypes `struct["),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("column", "Struct(x: Int64, y: String)")
                .is("parameter", "Expr.truediv(other)")
                .is("order", "the column first")
                .one_of(
                    "dtype",
                    ["Datetime(us)", "Datetime(us, UTC)", "Duration(us)", "Time"],
                ),
            "Polars refuses to divide a struct by a datetime, a duration or a time literal at \
             execution, which the walk allows (#280)",
        )
        .saying("div operation not supported for dtypes `struct["),
    ]
}

/// The width of `str.zfill` that the engine holds to, where a literal casts to a value past it in
/// its dtype.
fn known_zfill_width_refused_at_execution() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new().is("parameter", "Expr.str.zfill(length)"),
        "the engine holds the width of str.zfill to the 65,535 characters Polars writes the zeros \
         of, and refuses a wider one at execution. A float, or a string that casts to a larger \
         value in a dtype, makes such a width. The walk reads only an integer literal without an \
         explicit dtype (#224)",
    )
    .saying("`str.zfill` takes a `length` of at most")
}

// ---------------------------------------------------------------------------
// The tests

/// The order of a literal that is the receiver of a method of a list or an array: the literal
/// first, with the column given as the parameter.
fn literal_receiver() -> Choices<bool> {
    axes::orders("order").keep_unless(|_, first| {
        (!first).then(|| {
            "a column is the receiver of a method of a list or an array in the grids of those \
             methods, which cross the columns that are lists and arrays"
                .to_owned()
        })
    })
}

/// The grid of a literal that is the receiver of a method of a list or an array, which no literal
/// is: a numeric literal without an explicit dtype, a Boolean, a string, a datetime and the rest.
fn literal_receiver_of_a_nested_method_grid() -> Verdicts<dageist_polars_fuzz::judge::Outcome> {
    // The column is what the method is given, beside the literal that is its receiver: one class
    // of it stands for the others, which the grids of the list and array methods cross.
    let columns = columns().keep_unless(|label, _| {
        (label != "Int64").then(|| {
            "the receiver is the literal, which no column changes, and Int64 stands for the \
             columns given beside it"
                .to_owned()
        })
    });
    let grid = given_grid(
        "literal-receiver-of-a-nested-method",
        columns,
        axes::nested_expression_parameters("parameter"),
        literal_receiver(),
        literals::values_of_run(8),
        literals::dtype_words_of_run(),
    );
    let question = Question::any_refusal().at(Depth::SchemaResolution);
    grid.judge(|point| question.judge(given_case(point)))
}

#[test]
fn the_walk_refuses_a_literal_as_the_receiver_of_a_list_or_array_method_as_polars_does() {
    literal_receiver_of_a_nested_method_grid()
        .assert_agree(&known_literal_receivers_of_nested_methods(), 60_000);
}

fn known_literal_receivers_of_nested_methods() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("dtype", "none")
                .is("order", "the literal first"),
            "a numeric literal without an explicit dtype is no list and no array whatever dtype it \
             comes to take, and Polars refuses the method of one that follows it, where the walk \
             waits for the dtype of such a receiver and allows it. No walk rule refuses a method \
             of a list or an array after a numeric literal yet (#227)",
        )
        .saying_one_of(&[
            "expected List data type for list operation, got: Unknown(",
            "expected Array datatype for array operation, got: Unknown(",
            // The words of Polars for the separator of a join, which it reads as a list too.
            "attempted list to_struct on non-list dtype: dyn ",
        ]),
    ]
}

#[test]
fn the_walk_takes_clip_with_one_bound_as_polars_does() {
    one_argument_grid(
        "literal-clip-one-bound",
        "Expr.clip",
        axes::orders("order"),
        Depth::SchemaResolution,
    )
    .assert_agree(&known_one_bound_clip(), 9_000);
}

#[test]
fn at_the_rows_of_every_cell_the_walk_takes_clip_with_one_bound_as_polars_does() {
    let mut known = known_one_bound_clip();
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("order", "the column first"),
            "Polars casts the literal bound to the column's dtype strictly on rows and refuses \
             a value that dtype cannot hold, which the walk does not read (#225)",
        )
        .saying("failed in column 'literal'"),
    );
    one_argument_grid(
        "literal-clip-one-bound-at-the-rows",
        "Expr.clip",
        axes::orders("order"),
        Depth::Execution,
    )
    .assert_agree(&known, 30_000);
}

fn known_one_bound_clip() -> Vec<Known<Kind>> {
    let mut known = known_casts();
    known.push(known_strings_measured_as_1d());
    known.extend(known_polars_panics_on_a_value());
    known.extend(known_literal_clipped_by_a_struct());
    known
}

#[test]
fn the_walk_takes_shift_with_one_argument_as_polars_does() {
    one_argument_grid(
        "literal-shift-one-argument",
        "Expr.shift",
        column_first(),
        Depth::SchemaResolution,
    )
    .assert_agree(&known_shift_with_one_argument(), 5_000);
}

#[test]
fn at_the_rows_of_every_cell_the_walk_takes_shift_with_one_argument_as_polars_does() {
    one_argument_grid(
        "literal-shift-one-argument-at-the-rows",
        "Expr.shift",
        column_first(),
        Depth::Execution,
    )
    .assert_agree(&known_shift_with_one_argument(), 15_000);
}

fn known_shift_with_one_argument() -> Vec<Known<Kind>> {
    let mut known = known_casts();
    known.push(known_a_string_that_is_no_category());
    known.extend([
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("parameter", "Expr.shift(n)"),
            "Polars reads a shift count on rows as an integer scalar that it can represent. The \
             walk does not read the value of a count (#229)",
        )
        .saying_one_of(&["invalid value of 'n' in shift", "must not be null"])
        .shared(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("parameter", "Expr.shift(n)")
                .is("value", "null")
                .is("dtype", "none"),
            "the table refuses a cast to Null at the schema for a shift whose count is a null \
             literal without an explicit dtype. Polars resolves that shift and rejects the null \
             count at execution (#229)",
        )
        .saying("tables of Polars at SchemaResolution: conversion from `i64` to `null` failed")
        .shared(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("parameter", "Expr.shift(fill_value)")
                .is("value", "null"),
            "the table of the schema refuses a cast of an integer to the dtype Null, where Polars \
             folds the literal null used as a shift fill (#228)",
        )
        .saying("to `null` failed")
        .shared(),
    ]);
    known
}

#[test]
fn the_walk_takes_slice_to_the_end_or_from_one_as_polars_does() {
    let mut known = known_casts();
    known.extend([
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("parameter", "Expr.slice(offset)")
                .one_of("dtype", ["Int128", "UInt64", "UInt128"]),
            "Polars cannot extract an offset from a UInt64 or 128-bit integer outside the \
             signed 64-bit range, which the walk does not read (#230)",
        )
        .saying("unable to extract offset from"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("parameter", "Expr.slice(length)")
                .one_of("dtype", ["Int128", "UInt128"]),
            "Polars cannot extract a slice length from an Int128 or UInt128 above the largest \
             length it can represent, which the walk does not read (#230)",
        )
        .saying_one_of(&[
            "unable to extract length from Int128(",
            "unable to extract length from UInt128(",
        ]),
    ]);
    slice_with_default_length_or_offset_one().assert_agree(&known, 1_000);
}

#[test]
fn the_walk_takes_a_literal_by_the_role_of_its_parameter_as_polars_does() {
    literal_grid(Depth::SchemaResolution).assert_agree(&known_literal_grid(), 100_000);
}

/// The counts of `extend_constant` that Polars reads and builds a column of at once, which no grid
/// asks it: the cell is judged from that count by the walk's rule, and not asked.
fn known_extension_not_asked() -> Known<Kind> {
    Known::new(
        Kind::Unbuildable,
        Pattern::new().is("parameter", "Expr.extend_constant(n)"),
        "a count of more than 70,000 values that `extend_constant` is given, written or \
         calculated, or one that calculates where the rows are a group's or a window's, and Polars \
         reads is a column it builds at once and refuses no size of first, which asks it for \
         memory the worker's settings bound, so the cell is not asked. A count that Polars cannot \
         read is refused before any value is made, and is asked. Such a count is negative, a null, \
         a non-numeric string, or 2^64 or more",
    )
    .saying(dageist_polars_fuzz::doc::EXTENSION_NOT_ASKED)
    .shared()
}

/// Every line of the grid of the literals by their role.
fn known_literal_grid() -> Vec<Known<Kind>> {
    let mut known = known_casts();
    known.push(known_extension_not_asked());
    known.extend(super::lists_of_values::known_counts_of_repeat_by());
    // The counts are read at execution, which this grid asks only where the walk refuses.
    known.extend(known_counts().into_iter().map(Known::shared));
    known.push(known_zfill_width_built());
    known.extend(known_overflows().into_iter().map(Known::shared));
    known.push(known_exponents().shared());
    // The grid asked the rows of every cell meets Polars' refusal of these, and both refuse.
    known.extend(known_stages().into_iter().map(Known::shared));
    known.push(known_scalar_given_the_column());
    known.push(known_nulls_beside_a_boolean());
    known.extend(known_shares());
    known.extend(known_literals_without_dtype_beside_non_numeric());
    known.extend(known_temporals().into_iter().map(Known::shared));
    known.extend(known_length_methods().into_iter().map(Known::shared));
    known.extend(known_panics_the_walk_does_not_refuse_yet());
    known.extend(known_interval_with_duration());
    known.extend(known_string_bounded_by_other_temporal_literals());
    known.push(known_decimal_with_a_wide_integer());
    known.extend(known_unsigned_literal_in_signed_fill_nan());
    known.push(known_datetime_out_of_range_in_string_fill());
    known.extend(known_or_false_skips_bitwise());
    known.extend(known_struct_arithmetic_with_other_temporal_literals());
    known.push(known_booleans_replaced_by_other_temporal_literals());
    known.extend(known_binary_by_role());
    known.push(known_binary_column_bounded_by_the_literal());
    known.extend(known_categories_by_role());
    // The grid asked the rows of every cell may judge these otherwise, so the lines are shared.
    known.push(known_date_out_of_bounds().shared());
    known.push(known_null_with_dtype_folded().shared());
    known.push(known_null_with_dtype_of_another_dtype().shared());
    // The lines of the scalars come last: of lines as specific as one another, the first names
    // the cell, and these name cells that the lines above also match.
    known.extend(known_literals_are_scalars());
    known
}

#[test]
fn the_walk_takes_a_literal_count_or_length_as_polars_does_at_execution() {
    let mut known = known_casts();
    known.push(known_extension_not_asked());
    known.extend(known_counts());
    known.extend(known_overflows());
    known.push(known_scalar_given_the_column());
    known.push(known_date_out_of_bounds().shared());
    known.extend(known_length_methods().into_iter().map(Known::shared));
    known.push(super::samples::known_a_sample_the_rows_decide(
        Pattern::new().one_of("parameter", ["Expr.sample(n)", "Expr.sample(fraction)"]),
    ));
    known.extend(super::lists_of_values::known_counts_of_repeat_by());
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("column", "Int64")
                .one_of(
                    "parameter",
                    ["Expr.pct_change(n)", "Expr.repeat_by(by)", "Expr.sample(n)"],
                )
                .is("dtype", "Binary")
                .is("value", "null"),
            "Polars takes a null of `Binary` as the count of these calls and gives a null; the \
             tables measured the cast of the non-null values of `Binary`, which Polars refuses \
             (#228)",
        )
        .saying("casting from BinaryView to"),
    );
    count_grid().assert_agree(&known, 1_000);
}

#[test]
fn a_numeric_literal_without_a_dtype_beside_a_datetime_is_taken_as_polars_takes_it_at_execution() {
    let mut known = known_temporals();
    known.push(known_extension_not_asked());
    known.extend(known_counts().into_iter().map(Known::shared));
    known.extend(known_overflows());
    known.push(known_scalar_given_the_column());
    known.extend(known_length_methods().into_iter().map(Known::shared));
    known.push(super::samples::known_a_sample_the_rows_decide(
        Pattern::new().one_of("parameter", ["Expr.sample(n)", "Expr.sample(fraction)"]),
    ));
    known.extend(super::lists_of_values::known_counts_of_repeat_by());
    temporal_grid().assert_agree(&known, 1_000);
}

#[test]
fn the_walk_takes_a_comparison_with_a_literal_in_a_predicate_as_polars_does() {
    comparison_grid(Depth::SchemaResolution).assert_agree(&known_comparison_grid(), 50_000);
}

/// Every line of the grid of the comparisons with a literal.
fn known_comparison_grid() -> Vec<Known<Kind>> {
    let mut known = known_casts();
    known.extend([
        // This one names the cells of a null that the next also matches, so it comes first: of
        // lines as specific as one another, the first names the cell.
        known_null_with_dtype_folded().shared(),
        known_literal_cast_as_a_scalar(),
        known_ambiguous_dtypes(),
        known_interval_of_structs(),
        known_string_bounded_by_a_date(),
        // The grid asked the rows of every cell may judge these otherwise, so they are shared.
        known_date_out_of_bounds().shared(),
    ]);
    known.extend(known_interval_with_duration());
    known.extend(known_string_bounded_by_other_temporal_literals());
    known.push(known_decimal_with_a_wide_integer());
    known.push(known_binary_column_bounded_by_the_literal());
    known
}

/// The column dtypes of which the tables hold no number: categories and `Binary`.
const CATEGORIES_AND_BINARY: [&str; 3] = ["Binary", "Categorical", "Enum"];

/// The columns of categories.
const CATEGORIES: [&str; 2] = ["Categorical", "Enum"];

/// A string literal that is cast to an `Enum` of which it is no category.
fn known_a_string_that_is_no_category() -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new().is("column", "Enum").one_of(
            "parameter",
            [
                "Expr.extend_constant(value)",
                "Expr.index_of(element)",
                "Expr.shift(fill_value)",
            ],
        ),
        "the string literal is no category of the `Enum` that the call casts it to, which the \
         rule refuses; Polars takes the call on these rows: stricter by design (#292)",
    )
    .saying("rule enum-literal-is-a-category")
}

/// The calls of a category in the grid of the literals by their role that the walk and Polars
/// judge apart, at the plan and at the rows.
fn known_categories_by_role() -> Vec<Known<Kind>> {
    vec![
        known_a_string_that_is_no_category(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("column", "Enum")
                .is("parameter", "Expr.fill_null(value)"),
            "the rule refuses a `String` literal that fills an `Enum`, as Polars plans another \
             dtype than it gives for some such fills; Polars takes this one: stricter by design (a \
             Polars bug candidate, #292)",
        )
        .saying("rule enum-fill-takes-no-string-literal"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("column", "Enum")
                .is("dtype", "Categorical")
                .one_of(
                    "parameter",
                    [
                        "Expr.clip(lower_bound)",
                        "Expr.clip(upper_bound)",
                        "Expr.shift(fill_value)",
                    ],
                ),
            "the rule refuses a `Categorical` put with an `Enum`, whose categories are not the \
             same; Polars takes the call on these rows: stricter by design (#292)",
        )
        .saying("rule categories-are-the-same"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("column", "String")
                .is("dtype", "Categorical")
                .is("parameter", "Expr.fill_null(value)"),
            "the tables record that Polars' schema says `Categorical` where its rows give \
             `String` for this fill, which the walk keeps as a refusal; Polars refuses none of \
             these cells (a Polars bug candidate, #292)",
        )
        .saying("the schema says Categorical and the rows give String"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("column", ["Boolean", "Struct(x: Int64, y: String)"])
                .is("dtype", "Categorical"),
            "Polars finds no supertype of a `Categorical` literal and a Boolean, or a field of the \
             struct, at schema resolution; the walk does not refuse it (#370)",
        )
        .saying_one_of(&["of cat and", " and cat"]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("column", CATEGORIES)
                .is("dtype", "none")
                .is("parameter", "Expr.index_of(element)"),
            "Polars casts the number that is looked for to the category, and cannot; the walk does \
             not refuse a number without an explicit dtype there (#227)",
        )
        .saying_one_of(&["losslessly to cat", "losslessly to enum"]),
    ]
}

/// The calls of a category that Polars refuses where it runs them, and the walk allows.
fn known_categories_by_role_at_the_rows() -> Vec<Known<Kind>> {
    let words = [
        "supertype of cat and",
        "supertype of enum and",
        " and cat",
        " and enum",
        "to cat is not supported",
        "to enum is not supported",
        "cannot cast categorical types to",
        "failed to materialize unknown type",
    ];
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("column", CATEGORIES)
                .is("dtype", "none"),
            "Polars refuses a number without an explicit dtype beside a category where it runs \
             the call, and the walk does not refuse the number (#227)",
        )
        .saying_one_of(&words),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("dtype", "Categorical"),
            "Polars finds no supertype of a `Categorical` literal and the dtype beside it, or \
             casts one to the other and cannot, where it runs the call; the walk does not refuse \
             it (#370)",
        )
        .saying_one_of(&words),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .one_of("column", CATEGORIES)
                .one_of("dtype", DATETIME_DTYPES)
                .one_of(
                    "parameter",
                    ["Expr.replace_strict(default)", "Expr.replace_strict(new)"],
                )
                .is("value", "-9223372036854775808"),
            "Polars panics where it casts a datetime at the edge of `Int64` to the values of a \
             strict replacement of a category (a Polars bug candidate, #292)",
        )
        .saying("invalid or out-of-range datetime"),
    ]
}

/// The comparisons of a `Binary` that Polars refuses at execution and the walk allows.
fn known_binary_compared_at_the_rows() -> Vec<Known<Kind>> {
    let of_no_issue_of_temporals = ["Boolean"]
        .into_iter()
        .chain(INTEGER_AND_FLOAT_DTYPES)
        .collect::<Vec<_>>();
    let compared_with_binary = ["Boolean", "Null"]
        .into_iter()
        .chain(INTEGER_AND_FLOAT_DTYPES)
        .collect::<Vec<_>>();
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("column", "Binary").is("dtype", "none"),
            "Polars refuses a comparison of a `Binary` with a numeric or Boolean literal without \
             an explicit dtype, on either side, at execution, which the walk leaves not known and \
             allows (#227)",
        )
        .saying("comparison between series"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("column", "Binary")
                .one_of("parameter", BETWEEN_BOUNDS)
                .one_of("dtype", TEMPORAL_COLUMNS),
            "Polars refuses to compare a `Binary` with a temporal literal of an explicit dtype as \
             a bound of an interval at execution, which the walk leaves not known and allows \
             (#280)",
        )
        .saying("comparison between series"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("column", "Binary")
                .one_of("parameter", BETWEEN_BOUNDS)
                .one_of("dtype", of_no_issue_of_temporals),
            "Polars refuses to compare a `Binary` with a Boolean or numeric literal of an explicit \
             dtype as a bound of an interval at execution, which the walk leaves not known and \
             allows (#370)",
        )
        .saying("comparison between series"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("column", compared_with_binary)
                .one_of("parameter", BETWEEN_BOUNDS)
                .is("dtype", "Binary"),
            "Polars refuses to compare a Boolean, a numeric value or a null with a `Binary` \
             literal as a bound of an interval at execution, which the walk leaves not known and \
             allows (#370)",
        )
        .saying("comparison between series"),
    ]
}

/// The calls of a numeric type and of a `Binary` in the grids of the literals by their role that
/// the walk and Polars judge apart, at the plan and at the rows.
fn known_binary_by_role() -> Vec<Known<Kind>> {
    let arithmetic = [
        "Expr.add(other)",
        "Expr.floordiv(other)",
        "Expr.mod(other)",
        "Expr.mul(other)",
        "Expr.sub(other)",
        "Expr.truediv(other)",
        "Expr.truncdiv(other)",
    ];
    let stricter = "the two dtypes have no supertype, or one is a category, and the rule refuses \
                    the fill whatever the count; the grid shifts by 0, which keeps every row, \
                    where Polars gives the column: stricter by design (a Polars bug candidate, \
                    #292)";
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("column", CATEGORIES_AND_BINARY)
                .is("parameter", "Expr.shift(fill_value)")
                .is("order", "the column first"),
            stricter,
        )
        .saying("rule shift-fill-meets-the-shifted-dtype")
        .shared(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("dtype", ["Binary", "Categorical"])
                .is("parameter", "Expr.shift(fill_value)")
                .is("order", "the column first"),
            stricter,
        )
        .saying("rule shift-fill-meets-the-shifted-dtype")
        .shared(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("column", CATEGORIES_AND_BINARY)
                .is("dtype", "none")
                .is("order", "the column first")
                .one_of(
                    "parameter",
                    [
                        "Expr.and_(others)",
                        "Expr.dot(other)",
                        "Expr.floordiv(other)",
                        "Expr.mod(other)",
                        "Expr.mul(other)",
                        "Expr.or_(others)",
                        "Expr.sub(other)",
                        "Expr.truncdiv(other)",
                        "Expr.xor(other)",
                    ],
                ),
            "Polars plans an unknown dtype for these calls of a `Binary`, a `Categorical` or an \
             `Enum` and a numeric literal without an explicit dtype, and refuses them only where \
             it runs them; the walk refuses them at the schema: the verdict is the same, and its \
             stage is not (#227)",
        )
        .saying_one_of(&[
            "tables of Polars at SchemaResolution: failed to determine supertype of binary",
            "tables of Polars at SchemaResolution: failed to determine supertype of cat",
            "tables of Polars at SchemaResolution: failed to determine supertype of enum",
        ])
        .shared(),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("column", "Struct(x: Int64, y: String)")
                .is("dtype", "Binary")
                .one_of("parameter", arithmetic),
            "Polars finds no supertype of a field of the struct and a `Binary` literal, or casts \
             the literal to the dtype of a quotient, on either side; the walk judges arithmetic on \
             a struct field by field, does not tell what it gives, and allows it (#688)",
        )
        .saying_one_of(&[
            "failed to determine supertype of",
            "casting from BinaryView to",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("column", "Boolean")
                .is("dtype", "Binary")
                .is("order", "the column first")
                .one_of(
                    "parameter",
                    ["Expr.replace_strict(default)", "Expr.replace_strict(new)"],
                ),
            "the grid supplies a Boolean for the other branch of replace_strict, and Polars finds \
             no supertype of a Boolean and a `Binary`; the walk allows it (#688)",
        )
        .saying("failed to determine supertype of"),
    ]
}

/// The calls of a `Binary` in the grid of the literals by their role that Polars refuses or
/// panics on where it runs them, and the walk allows.
fn known_binary_by_role_at_the_rows() -> Vec<Known<Kind>> {
    let replaced = ["Expr.replace_strict(default)", "Expr.replace_strict(new)"];
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("column", "Binary").is("dtype", "none"),
            "Polars finds no supertype of a `Binary` and a numeric literal without an explicit \
             dtype, or casts the `Binary` to a number, on either side, at execution; the walk \
             leaves the dtype of such a literal not known beside a `Binary` and allows the call \
             (#227)",
        )
        .saying_one_of(&[
            "failed to determine supertype of",
            "failed to materialize unknown type",
            "casting from BinaryView to",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("dtype", "Binary")
                .is("order", "the column first")
                .one_of("parameter", replaced),
            "the grid supplies a numeric literal without an explicit dtype for the other branch of \
             replace_strict, and Polars finds no supertype of it and a `Binary`; the walk leaves \
             its dtype not known beside the `Binary` and allows the call (#227)",
        )
        .saying("failed to determine supertype of binary"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("column", CATEGORIES_AND_BINARY)
                .is("dtype", "Duration(us)")
                .one_of("parameter", replaced),
            "the grid supplies a string for the other branch of replace_strict, and Polars casts \
             the duration literal to String, which it does not support; the walk allows it (#280)",
        )
        .saying("casting from Duration('μs') to String not supported"),
    ]
}

/// The interval of a literal whose bounds are a string and a column of `Binary`.
fn known_binary_column_bounded_by_the_literal() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new()
            .one_of("column", CATEGORIES_AND_BINARY)
            .is("parameter", "Expr.is_between(upper_bound)")
            .is("order", "the literal first"),
        "the other bound of the interval is a string literal without an explicit dtype, which the \
         grid gives for a `Binary`, a `Categorical` or an `Enum` column; Polars refuses to compare \
         a numeric or temporal literal with it at execution, and the walk leaves that bound not \
         known and allows the call (#370)",
    )
    .saying_one_of(&[
        "cannot compare 'date/datetime/time' to a string value",
        "cannot compare string with numeric",
        "and series 'literal' of dtype: String",
    ])
}

#[test]
fn the_walk_takes_a_comparison_in_a_condition_with_equal_branches_as_polars_does() {
    let mut known = known_casts();
    known.push(known_null_with_dtype_folded().shared());
    same_branch_comparison_grid(Depth::SchemaResolution).assert_agree(&known, 40_000);
}

#[test]
fn at_the_rows_of_every_cell_a_comparison_in_a_condition_with_equal_branches_agrees_with_polars() {
    let mut known = known_casts();
    known.push(known_null_with_dtype_folded().shared());
    known.extend(
        known_categories_compared_at_the_rows()
            .into_iter()
            .map(Known::shared),
    );
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("column", "Binary").is("dtype", "none"),
            "Polars refuses a comparison of a `Binary` with a numeric literal without an explicit \
             dtype where it evaluates the predicate at execution; the walk cannot tell the dtype of \
             that argument and allows it (#227)",
        )
        .saying("comparison between series"),
    );
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("column", "String").is("dtype", "none"),
            "Polars refuses a comparison of a string with a numeric literal without an explicit \
             dtype where it evaluates the predicate at execution, which the walk allows (#227)",
        )
        .saying("cannot compare string with numeric"),
    );
    same_branch_comparison_grid(Depth::Execution).assert_agree(&known, 200_000);
}

#[test]
fn a_step_or_a_method_given_an_integer_literal_is_taken_as_polars_takes_it() {
    counted_grid().assert_agree(&known_integers(), 600);
}

#[test]
fn a_frame_slice_with_or_without_a_length_takes_an_offset_as_polars_does() {
    let parameters = integer_parameters().keep_unless(|label, _| {
        (label != "LazyFrame.slice(offset)")
            .then(|| "this grid varies the starting row of a frame slice".to_owned())
    });
    // The former grid also tried these offsets near the last row Polars counts. The other
    // boundaries it added, u32::MAX and the next integer, are already in edge_integers().
    let near_the_end = i64::MAX - i64::from(u32::MAX);
    let numbers = literals::edge_integers()
        .and(Choices::of(
            "value",
            [near_the_end, near_the_end + 1]
                .into_iter()
                .map(Written::Integer)
                .map(|number| (number.label(), number)),
        ))
        .named("integer");
    let grid = Grid::<Counted>::new("literal-frame-slice")
        .axis(parameters, |point, param| point.param = Some(*param))
        .axis(numbers, |point, number| {
            point.integer = Some(number.clone())
        })
        .axis(
            Choices::of("length", [("omitted", false), ("1", true)]),
            |point, length_one| point.length_one = *length_one,
        );
    let question = Question::any_refusal().at(Depth::Execution);
    grid.judge(|point| {
        let param = point.param.as_ref().expect("a parameter");
        let offset = point.integer.as_ref().expect("an offset");
        let mut arguments = Map::from_iter([(param.name().to_owned(), offset.json())]);
        if point.length_one {
            arguments.insert("length".to_owned(), integer(1));
        }
        question.judge(Case::of_step(
            param.method(),
            Value::Object(arguments),
            World::get().of(&["Int64"]),
            Connections::new(),
        ))
    })
    .assert_agree(&[], 80);
}

#[test]
fn a_function_of_numeric_literals_is_a_join_key_as_polars_takes_it_however_they_are_written() {
    let mut known = known_casts();
    known.extend(known_function_parameters());
    function_parameters_grid().assert_agree(&known, 2_000);
}

#[test]
fn a_temporal_function_as_a_join_key_against_a_column_is_taken_as_polars_takes_it() {
    let mut known = known_casts();
    known.extend(
        known_datetime_function_parameters()
            .into_iter()
            .map(Known::shared),
    );
    temporal_function_against_column_grid().assert_agree(&known, 500);
}

#[test]
fn at_the_rows_of_every_cell_the_walk_takes_a_literal_by_the_role_of_its_parameter_as_polars_does()
{
    let mut known = known_literal_grid();
    known.extend(known_literal_refused_at_execution());
    known.extend(known_binary_compared_at_the_rows());
    known.extend(known_binary_by_role_at_the_rows());
    known.extend(known_categories_by_role_at_the_rows());
    known.push(super::samples::known_a_sample_the_rows_decide(
        Pattern::new().one_of("parameter", ["Expr.sample(n)", "Expr.sample(fraction)"]),
    ));
    literal_grid(Depth::Execution).assert_agree(&known, 1_000_000);
}

#[test]
fn at_the_rows_of_every_cell_the_walk_takes_a_comparison_with_a_literal_as_polars_does() {
    let mut known = known_comparison_grid();
    known.extend(known_comparison_refused_at_execution());
    comparison_grid(Depth::Execution).assert_agree(&known, 200_000);
}
