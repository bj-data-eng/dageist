//! The grids of this file hold to Polars the dtype that the walk says `Expr.rolling` gives: that
//! of its receiver where schema resolution takes the receiver for a scalar, and a `List` of it
//! elsewhere.
//!
//! The grids of `expression_rolling.rs` cross each call after a column, a first value and a
//! literal, each function with literals, the finished conditions and each literal. These cross
//! what else decides whether the receiver is a scalar:
//!
//! - each expression parameter of each method, after a first value, and of each function, given a
//!   literal, a column, its first value and a condition of it that has no `otherwise`, of a column
//!   of a dtype that the tables allow there;
//! - the roots that are no column: a list literal and the values and lists that are connected, with
//!   `is_in` of a connected list, alone and followed;
//! - each option and each count that changes it, after a column and after its first value, alone
//!   and followed by a call of a list, the calls that leave out an operand that gives no
//!   expression, and the conditions with a constraint.
//!
//! Every cell is asked of each of Polars' engines, on a table with rows and on one with none, and
//! the dtype that the walk says is held to the dtype of schema resolution. The grid of the
//! arguments reads the schema of each cell and runs the cells that the walk refuses; the other two
//! run every cell on its rows, which show where execution gives another dtype than the schema.

use dageist_catalog::allowed::{Context, Inner, Outer, Representative, ResultLength};
use dageist_catalog::{Applies, Kind as ParameterKind, Role, Shape};
use dageist_editor::allowed::{self, After, Chosen, InsertionPoint};
use dageist_fuzz::grid::{Choices, Grid, Known, Pattern, Verdicts};
use dageist_polars_fuzz::axes::{self, Param};
use dageist_polars_fuzz::doc::{self, call, column, column_then, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::with_engine;
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{Engine, NamedFrom, Series};
use serde_json::{Value, json};

use super::expression_rolling::{over_m, received_rows};
use super::windows::{Rows, both_engines, question, rows_of};

/// The case of a `select` of `expression` rolled over `m`, on the columns `labels` and the helpers,
/// with `connections`.
fn rolled(
    expression: Value,
    labels: &[&str],
    rows: Rows,
    connections: Connections,
) -> Result<Case, String> {
    Case::of_step(
        "LazyFrame.select",
        json!({ "exprs": many(vec![then(expression, [over_m()])]) }),
        rows_of(World::get().of(labels), rows),
        connections,
    )
}

fn first() -> Value {
    call("Expr.first", json!({}))
}

// ---------------------------------------------------------------------------
// The arguments

/// A parameter that holds an expression, of a method or of a function.
fn parameters() -> Choices<Param> {
    let mut axis = Choices::new("parameter");
    for entry in dageist_catalog::entries()
        .iter()
        .filter(|entry| matches!(entry.applies(), Applies::Expression | Applies::Function))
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

/// The classes that an argument can be made of besides the receiver's, in the order in which the
/// grid tries them.
const GIVEN: [Representative; 6] = [
    Representative::Int64,
    Representative::Float64,
    Representative::String,
    Representative::Boolean,
    Representative::Date,
    Representative::List(Inner::Int64),
];

/// The class of the argument that the grid gives `param` beside a receiver of `receiver`: the first
/// of the receiver's class and [`GIVEN`] that the tables allow there, and the receiver's where
/// they allow none. A function stands alone, and is asked as the root of an expression.
fn given_class(param: &Param, receiver: Representative) -> Representative {
    let after = if param.entry.applies() == Applies::Function {
        After::Root
    } else {
        After::Value {
            dtype: receiver,
            result_length: ResultLength::FrameLength,
        }
    };
    let insertion_point = InsertionPoint::new(Context::step(Outer::Select), after);
    let allows = |class: &Representative| {
        let given = [(param.name(), *class)];
        with_engine(|context| {
            allowed::offer(
                param.entry,
                &insertion_point,
                &Chosen::default().with_arguments(&given),
                context.questions(),
            )
        })
        .expect("the in-process offer")
        .is_allowed()
    };
    std::iter::once(receiver)
        .chain(GIVEN)
        .find(allows)
        .unwrap_or(receiver)
}

/// The column of `class`, and its label where it is not a helper. An integer is the helper `n`,
/// whose values are small and hold no null.
fn column_of(class: Representative) -> (String, Option<String>) {
    if class == Representative::Int64 {
        return ("n".to_owned(), None);
    }
    let column = World::get().column(class.name());
    (column.name.clone(), Some(column.label.clone()))
}

/// How an argument is written.
#[derive(Clone, Copy, Default, PartialEq)]
enum Form {
    #[default]
    Literal,
    Column,
    FirstValue,
    Condition,
}

fn forms() -> Choices<Form> {
    Choices::of(
        "form",
        [
            ("a literal", Form::Literal),
            ("a column", Form::Column),
            ("its first value", Form::FirstValue),
            ("a condition with no otherwise", Form::Condition),
        ],
    )
}

/// A list literal of two integers.
fn list_literal() -> Value {
    doc::expression_from(
        call(
            "polars.lit",
            json!({ "value": { "list": [{ "integer": 1 }, { "integer": 2 }] } }),
        ),
        Vec::new(),
    )
}

/// A literal of `class`: a list literal, one of the class, or the literal of a struct, which is a
/// function of a literal.
pub(super) fn literal_of(class: Representative) -> Result<Value, String> {
    match class {
        Representative::List(_) => Ok(list_literal()),
        // A document writes no `Array` dtype, and Polars makes an array of a list.
        Representative::Array(_) => Ok(then(
            list_literal(),
            [call(
                "Expr.list.to_array",
                json!({ "width": doc::integer(2) }),
            )],
        )),
        Representative::Struct => Ok(doc::expression_from(
            call(
                "polars.struct",
                json!({ "exprs": many(vec![doc::integer_literal(1)]) }),
            ),
            Vec::new(),
        )),
        class => literals::one_of(class)
            .map(|literal| literal.expression())
            .ok_or_else(|| "the editor writes no literal of the class".to_owned()),
    }
}

/// The argument that `form` makes of the column `name`, of `class`.
fn argument(form: Form, name: &str, class: Representative) -> Result<Value, String> {
    Ok(match form {
        Form::Literal => literal_of(class)?,
        Form::Column => column(name),
        Form::FirstValue => column_then(name, vec![first()]),
        Form::Condition => doc::expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![column_then(
                    name,
                    vec![first(), call("Expr.is_not_null", json!({}))],
                )]) }),
            ),
            vec![call(
                "When.then",
                json!({ "statement": column_then(name, vec![first()]) }),
            )],
        ),
    })
}

/// The arguments of the method or function of `param`, where it is given `varied`: each other
/// expression parameter that the arguments of the framework give a literal is given a literal of
/// the class of `varied` instead, so that a function of several dates is given dates, and each
/// count and offset the integer 1.
fn arguments_of(
    param: &Param,
    varied: &Value,
    accepted: &Column,
    class: Representative,
) -> Result<Value, String> {
    let mut given = axes::arguments(param, varied, accepted)?;
    for parameter in param.entry.parameters() {
        let other = parameter.name() != param.name()
            && matches!(parameter.kind(), ParameterKind::Expression(_));
        if other && given.get(parameter.name()).is_some() {
            let literal = if parameter.role().is_a_count() || parameter.name() == "offset" {
                Written::Integer(1).expression(None)
            } else if parameter.role() == Role::Share {
                Written::Float(0.5).expression(None)
            } else {
                literal_of(class)?
            };
            given[parameter.name()] = match parameter.shape() {
                Shape::Many => many(vec![literal]),
                Shape::One | Shape::PerItem(_) => literal,
            };
        }
    }
    Ok(given)
}

#[derive(Default)]
struct Given {
    parameter: Option<Param>,
    form: Form,
    rows: Rows,
    engine: Option<Engine>,
}

fn given_case(point: &Given) -> Result<Case, String> {
    let param = point.parameter.ok_or("no parameter")?;
    let class = axes::accepted_class(param.entry);
    let accepted = World::get().column(class.name());
    let given = given_class(&param, class);
    let (name, label) = column_of(given);
    let varied = argument(point.form, &name, given)?;
    let mut held = arguments_of(&param, &varied, accepted, given)?;
    // Python refuses `over` given neither a key to partition by nor one to order by.
    if param.method() == "Expr.over" && held.get("partition_by").is_none() {
        held["partition_by"] = many(vec![column("k")]);
    }
    let made = call(param.method(), held);
    let expression = if param.entry.applies() == Applies::Function {
        doc::expression_from(made, Vec::new())
    } else {
        column_then(&accepted.name, vec![first(), made])
    };
    let mut labels = vec![accepted.label.as_str()];
    labels.extend(label.as_deref());
    rolled(expression, &labels, point.rows, Connections::new())
}

/// The question of the grid of the arguments, which reads the schema of a cell that both allow:
/// the grid holds the dtype of schema resolution, and the grids of each method hold their
/// execution.
fn schema_question(engine: Engine) -> Question {
    Question::any_refusal().on(engine)
}

fn given_verdicts() -> Verdicts<Outcome> {
    Grid::<Given>::new("expression-rolling-arguments")
        .axis(parameters(), |point, param| point.parameter = Some(*param))
        .axis(forms(), |point, form| point.form = *form)
        .axis(received_rows(), |point, rows| point.rows = *rows)
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            schema_question(point.engine.unwrap_or(Engine::Auto))
                .with_dtypes()
                .cannot_tell(|_| true)
                .judge(given_case(point))
        })
}

#[test]
fn every_argument_of_a_call_before_rolling_is_what_polars_says() {
    given_verdicts().assert_agree(&known_of_arguments(), 1_000);
}

/// The reason of a cell that a rule of the walk refuses on a table of no rows, which Polars takes
/// there as it makes no window.
const NO_WINDOW: &str = "the walk refuses it whatever the rows, and a table of no rows makes no \
    window, so Polars takes it there";

fn known_of_arguments() -> Vec<Known<Kind>> {
    let of_no_rows = |parameters: Pattern| parameters.is("rows", "none");
    let of_a_struct_body = || {
        Pattern::new().one_of(
            "parameter",
            ["Expr.struct.eval(exprs)", "Expr.struct.with_fields(exprs)"],
        )
    };
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            of_a_struct_body().one_of(
                "form",
                [
                    "a column",
                    "its first value",
                    "a condition with no otherwise",
                ],
            ),
            "the item reads a column, which reads the rows of the table where the walk does not \
             know that the `Struct` has one value for each row; Polars takes it on these rows: \
             stricter by design (#885)",
        )
        .saying("rule struct-body-meets-the-rows"),
        Known::new(
            Kind::WalkRefusesOnly,
            of_a_struct_body().is("form", "a literal"),
            "the item is `polars.struct` of a literal, and the receiver of `rolling` is computed \
             as a group, where the walk takes fields, literals, aggregations and operators alone \
             beside a `Struct` of one value; Polars takes it: stricter by design (#885)",
        )
        .saying("rule struct-of-one-value-takes-operators-in-a-group"),
        Known::new(
            Kind::WalkRefusesOnly,
            of_no_rows(Pattern::new().is("parameter", "Expr.dt.round(every)")),
            "the walk takes `every` of `dt.round` on a naive `Datetime` as a literal alone, \
             whatever the rows; a table of no rows has no value to round, and Polars takes \
             another expression there",
        )
        .saying("`every` is not a literal"),
        Known::new(
            Kind::WalkRefusesOnly,
            of_no_rows(Pattern::new().is("parameter", "Expr.str.to_integer(base)"))
                .is("form", "a literal"),
            "the walk refuses a literal `base` out of range whatever the rows, and Polars reads \
             the base with the rows",
        )
        .saying("rule integer-base-is-in-range"),
        Known::new(
            Kind::WalkRefusesOnly,
            of_no_rows(Pattern::new().one_of(
                "parameter",
                [
                    "Expr.ewm_mean_by(by)",
                    "Expr.ewm_sum_by(by)",
                    "Expr.interpolate_by(by)",
                ],
            )),
            NO_WINDOW,
        )
        .saying("rule key-matches-the-values"),
        Known::new(
            Kind::WalkRefusesOnly,
            of_no_rows(Pattern::new().one_of(
                "parameter",
                [
                    "Expr.replace(new)",
                    "Expr.replace_strict(default)",
                    "Expr.replace_strict(new)",
                ],
            )),
            NO_WINDOW,
        )
        .saying("rule replacement-values-match-in-number"),
        Known::new(
            Kind::WalkRefusesOnly,
            of_no_rows(Pattern::new().is("parameter", "Expr.arr.join(separator)")),
            "the array that `arr.join` follows holds integers, which the walk refuses whatever \
             the rows, and Polars takes on a table of no rows",
        )
        .saying("invalid series dtype: expected `String`"),
        Known::new(
            Kind::WalkRefusesOnly,
            of_no_rows(Pattern::new().one_of(
                "parameter",
                ["Expr.over(more_exprs)", "Expr.over(partition_by)"],
            ))
            .is("engine", "streaming"),
            "the walk judges what stands before `rolling` as in an `agg`, where a window takes an \
             elementwise key alone; Polars' streaming engine takes this key on a table of no rows",
        )
        .saying("window expression with non-elementwise"),
        Known::new(
            Kind::WalkRefusesOnly,
            of_no_rows(Pattern::new().one_of(
                "parameter",
                [
                    "Expr.arr.agg(expr)",
                    "Expr.list.agg(expr)",
                    "Expr.list.eval(expr)",
                ],
            ))
            .is("engine", "streaming")
            .one_of(
                "form",
                [
                    "a column",
                    "its first value",
                    "a condition with no otherwise",
                ],
            ),
            "the body reads a column after the first value of a list or an array, which the walk \
             judges as in an `agg`; Polars' streaming engine takes it on a table of no rows",
        )
        .saying("rule column-in-a-body-meets-the-rows"),
        Known::new(
            Kind::WalkRefusesOnly,
            of_no_rows(Pattern::new().is("parameter", "Expr.list.filter(predicate)")),
            "the walk refuses a predicate of `list.filter` that is no `Boolean` whatever the \
             rows, and a table of no rows has no element, so Polars takes it there",
        )
        .saying("rule list-filter-predicate-is-boolean"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new()
                .one_of(
                    "parameter",
                    [
                        "Expr.arr.agg(expr)",
                        "Expr.arr.eval(expr)",
                        "Expr.list.agg(expr)",
                    ],
                )
                .is("form", "a literal"),
            "the harness holds the cell back: a constant body of `list.agg`, `arr.agg` or \
             `arr.eval` is not asked of Polars in a group, which the receiver of `rolling` is",
        )
        .saying("once for each element"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().is("parameter", "Expr.cumulative_eval(expr)"),
            "the harness holds the cell back: a body of `cumulative_eval` that reads nothing of \
             its prefix is not asked of Polars in a group, which the receiver of `rolling` is",
        )
        .saying("once for each element"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("parameter", "Expr.list.eval(expr)")
                .is("form", "a literal"),
            "a list literal as the body gives a list of lists, which has no class, so the walk \
             judges no `rolling` that follows it (#237)",
        )
        .saying("the dtype of the expression before `Expr.rolling`"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of(
                    "parameter",
                    ["Expr.head(n)", "Expr.limit(n)", "Expr.tail(n)"],
                )
                .is("form", "a column"),
            "Polars reads the count of `head`, `tail` and `limit` as a scalar, and the walk does \
             not judge it (#252)",
        )
        .saying("must be a scalar value in `slice`"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().is("parameter", "Expr.extend_constant(n)"),
            "the harness holds the cell back: its guard reads no count of `extend_constant` that \
             is calculated in a group, which the receiver of `rolling` is",
        )
        .saying("a count it reads, or calculates"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new()
                .one_of(
                    "parameter",
                    [
                        "polars.date_ranges(end)",
                        "polars.date_ranges(start)",
                        "polars.datetime_ranges(end)",
                        "polars.datetime_ranges(start)",
                        "polars.int_ranges(end)",
                        "polars.int_ranges(start)",
                        "polars.linear_spaces(num_samples)",
                    ],
                )
                .is("form", "a condition with no otherwise"),
            "the harness holds the cell back: its guard of the ranges of each row reads no size \
             of a condition",
        )
        .saying("a range for each row"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new()
                .is("parameter", "Expr.repeat_by(by)")
                .is("form", "a condition with no otherwise"),
            "the harness holds the cell back: its guard of `repeat_by` reads no size of a \
             condition",
        )
        .saying("`repeat_by`"),
    ]
}

// ---------------------------------------------------------------------------
// The roots that are no column

/// The inputs of a cell: the value `one` and the list `several`.
fn connected() -> Connections {
    Connections::new()
        .value("one", 1)
        .list("several", Series::new("several".into(), [1_i64, 2, 3]))
}

fn input(name: &str) -> Value {
    doc::expression_from(json!({ "input": name }), Vec::new())
}

/// The first value of the helper `n`.
fn first_n() -> Value {
    column_then("n", vec![first()])
}

fn looked_up(receiver: Value) -> Value {
    then(
        receiver,
        [call("Expr.is_in", json!({ "other": input("several") }))],
    )
}

fn roots() -> Choices<fn() -> Value> {
    Choices::of(
        "root",
        [
            ("a list literal", list_literal as fn() -> Value),
            ("a list literal of a dtype", || {
                doc::expression_from(
                    call(
                        "polars.lit",
                        json!({
                            "value": { "list": [{ "integer": 1 }, { "integer": 2 }] },
                            "dtype": doc::dtype("List(Int8)"),
                        }),
                    ),
                    Vec::new(),
                )
            }),
            ("a null literal", null_literal),
            ("a connected value", || input("one")),
            ("a connected list", || input("several")),
            ("n.is_in(a connected list)", || looked_up(column("n"))),
            ("n.first().is_in(a connected list)", || looked_up(first_n())),
            ("lit(1, dtype=Int64).is_in(a connected list)", || {
                looked_up(typed(1))
            }),
            ("a connected list.is_in(a connected list)", || {
                looked_up(input("several"))
            }),
            ("n.first() + a connected value", || {
                then(
                    first_n(),
                    [call("Expr.add", json!({ "other": input("one") }))],
                )
            }),
            ("n.first() + a connected list", || {
                then(
                    first_n(),
                    [call("Expr.add", json!({ "other": input("several") }))],
                )
            }),
            ("n.first().replace(a connected list)", || {
                then(
                    first_n(),
                    [call(
                        "Expr.replace",
                        json!({ "old": input("several"), "new": input("several") }),
                    )],
                )
            }),
            (
                "n.first().replace_strict(default=a connected value)",
                || {
                    then(
                        first_n(),
                        [call(
                            "Expr.replace_strict",
                            json!({
                                "old": typed(1),
                                "new": typed(2),
                                "default": input("one"),
                            }),
                        )],
                    )
                },
            ),
        ],
    )
}

fn followed() -> Choices<Option<&'static str>> {
    Choices::of(
        "then",
        [
            ("nothing", None),
            ("sort()", Some("Expr.sort")),
            ("is_null()", Some("Expr.is_null")),
            ("first()", Some("Expr.first")),
            ("drop_nulls()", Some("Expr.drop_nulls")),
        ],
    )
}

#[derive(Default)]
struct Rooted {
    root: Option<fn() -> Value>,
    then: Option<&'static str>,
    rows: Rows,
    engine: Option<Engine>,
}

fn rooted_case(point: &Rooted) -> Result<Case, String> {
    let root = point.root.ok_or("no root")?;
    let methods = point.then.map(|entry| call(entry, json!({})));
    rolled(then(root(), methods), &[], point.rows, connected())
}

#[test]
fn every_connected_value_and_list_before_rolling_is_what_polars_says() {
    Grid::<Rooted>::new("expression-rolling-inputs")
        .axis(roots(), |point, root| point.root = Some(*root))
        .axis(followed(), |point, then| point.then = *then)
        .axis(received_rows(), |point, rows| point.rows = *rows)
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            question(point.engine.unwrap_or(Engine::Auto))
                .with_dtypes()
                .cannot_tell(|_| true)
                .judge(rooted_case(point))
        })
        .assert_agree(&[], 100);
}

// ---------------------------------------------------------------------------
// The options and counts that change what the schema says

/// The receiver of a call: a column of integers, or its first value.
#[derive(Clone, Copy, Default, PartialEq)]
enum Receiver {
    #[default]
    Column,
    FirstValue,
}

/// A call after the receiver, or a function or a whole expression that stands alone, which reads
/// no receiver.
#[derive(Clone, Copy)]
enum Following {
    After(fn() -> Value),
    Alone(fn() -> Value),
    Whole(fn() -> Value),
}

/// A list literal of two integers given its dtype.
fn typed_list() -> Value {
    doc::expression_from(
        call(
            "polars.lit",
            json!({
                "value": { "list": [{ "integer": 1 }, { "integer": 2 }] },
                "dtype": doc::dtype("List(Int64)"),
            }),
        ),
        Vec::new(),
    )
}

/// A selection that picks no column, followed by `methods`: it gives no expression, which the
/// calls that flatten their inputs, and joined predicates, leave out.
fn picks_nothing(methods: Vec<Value>) -> Value {
    doc::expression_from(
        call("polars.nth", json!({ "indices": many(Vec::new()) })),
        methods,
    )
}

/// The sum across the first value of `n` and `other`.
fn summed(other: Value) -> Value {
    call(
        "polars.sum_horizontal",
        json!({ "exprs": many(vec![first_n(), other]) }),
    )
}

fn first_is_null() -> Value {
    column_then("n", vec![first(), call("Expr.is_null", json!({}))])
}

/// Two predicates, of which one gives no expression.
fn joined_with_nothing() -> Value {
    json!({ "predicates": many(vec![first_is_null(), picks_nothing(Vec::new())]) })
}

/// The call `id` of a condition that gives the first value of `n`.
fn chosen(id: &str) -> Value {
    call(id, json!({ "statement": first_n() }))
}

/// A predicate, and a constraint of the column that `key` picks to `value`.
fn constrained_by(key: &str, value: Value) -> Value {
    json!({
        "predicates": many(vec![first_is_null()]),
        "constraints": { "pairs": [[{ "columns": [key] }, value]] },
    })
}

/// A condition of `given`, whose values are the first value of `n`.
fn condition(given: Value) -> Value {
    doc::expression_from(
        call("polars.when", given),
        vec![chosen("When.then"), chosen("Then.otherwise")],
    )
}

/// A condition of one predicate and then of `given`, whose values are the first value of `n`.
fn second_condition(given: Value) -> Value {
    doc::expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![first_is_null()]) }),
        ),
        vec![
            chosen("When.then"),
            call("Then.when", given),
            chosen("ChainedWhen.then"),
            chosen("ChainedThen.otherwise"),
        ],
    )
}

fn over(mut given: Value, mapping: Option<&str>) -> Value {
    if let Some(mapping) = mapping {
        given["mapping_strategy"] = doc::choice(mapping);
    }
    call("Expr.over", given)
}

fn by_k() -> Value {
    json!({ "partition_by": many(vec![column("k")]) })
}

fn by_m() -> Value {
    json!({ "order_by": many(vec![column("m")]) })
}

fn gather(indices: Value) -> Value {
    call("Expr.gather", json!({ "indices": indices }))
}

fn one_integer(entry: &str, name: &str, number: i64) -> Value {
    let mut arguments = json!({});
    arguments[name] = doc::integer_literal(number);
    call(entry, arguments)
}

fn gather_every(offset: Option<i64>) -> Value {
    let mut arguments = json!({ "n": doc::integer(1) });
    if let Some(offset) = offset {
        arguments["offset"] = doc::integer(offset);
    }
    call("Expr.gather_every", arguments)
}

fn replaced_strictly(default: Option<Value>) -> Value {
    let mut arguments = json!({ "old": typed(1), "new": typed(2) });
    if let Some(default) = default {
        arguments["default"] = default;
    }
    call("Expr.replace_strict", arguments)
}

fn sorted_by(by: Value) -> Value {
    call("Expr.sort_by", json!({ "by": many(vec![by]) }))
}

/// An `Int64` literal of `value`.
fn typed(value: i64) -> Value {
    Written::Integer(value).expression(Some("Int64"))
}

/// The literal `None`.
fn null_literal() -> Value {
    Written::Null.expression(None)
}

fn between(lower: Value, upper: Value) -> Value {
    call(
        "Expr.is_between",
        json!({ "lower_bound": lower, "upper_bound": upper }),
    )
}

fn arg_sort_by(key: Value) -> Value {
    call("polars.arg_sort_by", json!({ "exprs": key }))
}

fn calls() -> Choices<Following> {
    use Following::{After, Alone, Whole};
    Choices::of(
        "call",
        [
            ("diff()", After(|| call("Expr.diff", json!({})))),
            (
                "diff(null_behavior=drop)",
                After(|| call("Expr.diff", json!({ "null_behavior": doc::choice("drop") }))),
            ),
            ("over(k)", After(|| over(by_k(), None))),
            ("over(k, join)", After(|| over(by_k(), Some("join")))),
            ("over(k, explode)", After(|| over(by_k(), Some("explode")))),
            (
                "over(lit(1))",
                After(|| over(json!({ "partition_by": many(vec![typed(1)]) }), None)),
            ),
            ("over(order_by=m)", After(|| over(by_m(), None))),
            (
                "over(order_by=m, explode)",
                After(|| over(by_m(), Some("explode"))),
            ),
            (
                "gather(lit(0, dtype=Int64))",
                After(|| gather(Written::Integer(0).expression(Some("Int64")))),
            ),
            (
                "gather(int_range(0, 1))",
                After(|| {
                    gather(doc::expression_from(
                        call(
                            "polars.int_range",
                            json!({
                                "start": doc::integer_literal(0),
                                "end": doc::integer_literal(1),
                            }),
                        ),
                        Vec::new(),
                    ))
                }),
            ),
            (
                "gather(n - n)",
                After(|| {
                    gather(then(
                        column("n"),
                        [call("Expr.sub", json!({ "other": column("n") }))],
                    ))
                }),
            ),
            (
                "gather(n.first() - 1)",
                After(|| {
                    gather(then(
                        first_n(),
                        [call(
                            "Expr.sub",
                            json!({ "other": doc::integer_literal(1) }),
                        )],
                    ))
                }),
            ),
            ("head(1)", After(|| one_integer("Expr.head", "n", 1))),
            ("tail(1)", After(|| one_integer("Expr.tail", "n", 1))),
            ("limit(1)", After(|| one_integer("Expr.limit", "n", 1))),
            (
                "slice(0, 1)",
                After(|| {
                    call(
                        "Expr.slice",
                        json!({
                            "offset": doc::integer_literal(0),
                            "length": doc::integer_literal(1),
                        }),
                    )
                }),
            ),
            ("top_k(1)", After(|| one_integer("Expr.top_k", "k", 1))),
            ("drop_nulls()", After(|| call("Expr.drop_nulls", json!({})))),
            ("unique()", After(|| call("Expr.unique", json!({})))),
            ("sort()", After(|| call("Expr.sort", json!({})))),
            ("get(0)", After(|| one_integer("Expr.get", "index", 0))),
            ("implode()", After(|| call("Expr.implode", json!({})))),
            ("gather_every(1)", After(|| gather_every(None))),
            ("gather_every(1, offset=1)", After(|| gather_every(Some(1)))),
            ("replace_strict()", After(|| replaced_strictly(None))),
            (
                "replace_strict(default=lit(1))",
                After(|| replaced_strictly(Some(typed(1)))),
            ),
            (
                "replace_strict(default=n)",
                After(|| replaced_strictly(Some(column("n")))),
            ),
            ("sort_by(n)", After(|| sorted_by(column("n")))),
            ("sort_by(n.first())", After(|| sorted_by(first_n()))),
            (
                "is_between(None, n)",
                After(|| between(null_literal(), column("n"))),
            ),
            (
                "is_between(lit(None, dtype=Int64), n)",
                After(|| between(Written::Null.expression(Some("Int64")), column("n"))),
            ),
            (
                "is_between(n, None)",
                After(|| between(column("n"), null_literal())),
            ),
            (
                "is_between(0, 2)",
                After(|| between(doc::integer_literal(0), doc::integer_literal(2))),
            ),
            (
                "sum_horizontal(n.first(), nth([]))",
                Alone(|| summed(picks_nothing(Vec::new()))),
            ),
            (
                "sum_horizontal(n.first(), nth([]).sum())",
                Alone(|| summed(picks_nothing(vec![call("Expr.sum", json!({}))]))),
            ),
            (
                "coalesce(n.first(), col(^zzz$))",
                Alone(|| {
                    call(
                        "polars.coalesce",
                        json!({ "exprs": first_n(), "more_exprs": many(vec![column("^zzz$")]) }),
                    )
                }),
            ),
            (
                "lit([1, 2], dtype=List(Int64)).list.concat([that list, nth([])])",
                Whole(|| {
                    then(
                        typed_list(),
                        [call(
                            "Expr.list.concat",
                            json!({ "other": many(vec![typed_list(), picks_nothing(Vec::new())]) }),
                        )],
                    )
                }),
            ),
            (
                "when(n.first().is_null(), nth([]))",
                Whole(|| condition(joined_with_nothing())),
            ),
            (
                "when(n.first().is_null()).when(n.first().is_null(), nth([]))",
                Whole(|| second_condition(joined_with_nothing())),
            ),
            (
                "when(n.first().is_null(), n=nth([]))",
                Whole(|| condition(constrained_by("n", picks_nothing(Vec::new())))),
            ),
            (
                "when(n.first().is_null()).when(n.first().is_null(), n=nth([]))",
                Whole(|| second_condition(constrained_by("n", picks_nothing(Vec::new())))),
            ),
            (
                "when(n.first().is_null(), n=col(^zzz$))",
                Whole(|| condition(constrained_by("n", column("^zzz$")))),
            ),
            (
                "when(n.first().is_null(), ^zzz$=n.first())",
                Whole(|| condition(constrained_by("^zzz$", first_n()))),
            ),
            (
                "when(n.first().is_null(), n=n.first())",
                Whole(|| condition(constrained_by("n", first_n()))),
            ),
            ("arg_sort_by(n.first())", Alone(|| arg_sort_by(first_n()))),
            ("arg_sort_by(n)", Alone(|| arg_sort_by(column("n")))),
        ],
    )
}

/// What follows `rolling`, which shows the dtype that execution gives where it differs from that of
/// schema resolution.
fn after_rolling() -> Choices<bool> {
    Choices::of("after", [("nothing", false), ("list.len()", true)])
}

#[derive(Default)]
struct Optioned {
    receiver: Receiver,
    call: Option<Following>,
    listed: bool,
    rows: Rows,
    engine: Option<Engine>,
}

fn optioned_case(point: &Optioned) -> Result<Case, String> {
    let held = World::get().column("Int64");
    let receiver = match point.receiver {
        Receiver::Column => column(&held.name),
        Receiver::FirstValue => column_then(&held.name, vec![first()]),
    };
    let expression = match point.call.ok_or("no call")? {
        Following::After(method) => then(receiver, [method()]),
        Following::Alone(function) => doc::expression_from(function(), Vec::new()),
        Following::Whole(expression) => expression(),
    };
    let mut methods = vec![over_m()];
    if point.listed {
        methods.push(call("Expr.list.len", json!({})));
    }
    Case::of_step(
        "LazyFrame.select",
        json!({ "exprs": many(vec![then(expression, methods)]) }),
        rows_of(World::get().of(&[held.label.as_str()]), point.rows),
        Connections::new(),
    )
}

#[test]
fn every_option_and_count_that_changes_the_schema_of_rolling_is_what_polars_says() {
    Grid::<Optioned>::new("expression-rolling-scalar-options")
        .axis(
            Choices::of(
                "receiver",
                [
                    ("a column", Receiver::Column),
                    ("its first value", Receiver::FirstValue),
                ],
            ),
            |point, receiver| point.receiver = *receiver,
        )
        .axis(calls(), |point, call| point.call = Some(*call))
        .axis(after_rolling(), |point, listed| point.listed = *listed)
        .axis(received_rows(), |point, rows| point.rows = *rows)
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            question(point.engine.unwrap_or(Engine::Auto))
                .with_dtypes()
                .cannot_tell(|_| true)
                .judge(optioned_case(point))
        })
        .assert_agree(&known_of_options(), 100);
}

fn known_of_options() -> Vec<Known<Kind>> {
    let listed = || Pattern::new().is("after", "list.len()");
    let first_value = |call: &'static str| {
        Pattern::new()
            .is("call", call)
            .is("receiver", "its first value")
    };
    vec![
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of("call", ["is_between(None, n)", "is_between(n, None)"]),
            "the walk does not read the dtype of a bound that is `None`, so it says nothing of \
             what follows; after a first value, schema resolution gives a `List` there and \
             execution gives the scalar (a Polars bug candidate, #292)",
        )
        .saying("the dtype of an argument of `Expr.is_between` is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("call", "over(k, join)"),
            "the walk tells no dtype of `over` that joins the values of each group, so it says \
             nothing of what follows",
        )
        .saying_one_of(&[
            "the dtype of the expression before `Expr.rolling` is not known",
            "the dtype of the expression before `Expr.list.len` is not known",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            first_value("replace_strict(default=n)").is("rows", "none"),
            NO_WINDOW,
        )
        .saying("rule replacement-values-match-in-number"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("call", "replace_strict()")
                .is("receiver", "a column")
                .is("rows", "three"),
            "`replace_strict` with no `default` maps 1 to 2, and the column holds another value: \
             what the data decide",
        )
        .saying("incomplete mapping"),
        Known::new(
            Kind::PolarsRefusesOnly,
            listed()
                .is("call", "gather_every(1)")
                .is("receiver", "its first value"),
            "schema resolution gives a `List` for `gather_every(1)` of a first value and \
             execution gives the scalar, so that a call of a list after `rolling` refuses the \
             rows (a Polars bug candidate, #292)",
        )
        .saying("expected List data type for list operation"),
        Known::new(
            Kind::PolarsRefusesOnly,
            first_value("sort_by(n)")
                .is("after", "list.len()")
                .is("rows", "none")
                .is("engine", "in memory"),
            "schema resolution gives a `List` for a first value that is sorted by a column, and \
             Polars' in-memory engine gives the scalar on a table of no rows (a Polars bug \
             candidate, #292)",
        )
        .saying("expected `List`, got `i64`"),
        Known::new(
            Kind::PolarsRefusesOnly,
            first_value("sort_by(n)").is("rows", "three"),
            "Polars refuses a first value that is sorted by a column, which is of another length; \
             the walk does not compare the length of a key of `sort_by` with that of the value \
             that it sorts (#430)",
        )
        .saying("expressions in 'sort_by' must have matching group lengths"),
        Known::new(
            Kind::PolarsRefusesOnly,
            first_value("sort_by(n)")
                .is("after", "list.len()")
                .is("rows", "three")
                .is("engine", "streaming"),
            "Polars' streaming engine raises either the length error of `sort_by` or the error of \
             the call of a list, which is given the scalar there, and which of the two it raises \
             varies from run to run (a Polars bug candidate, #292; the walk's gap is #430)",
        )
        .saying("expected `List`, got `i64`")
        .shared(),
    ]
}
