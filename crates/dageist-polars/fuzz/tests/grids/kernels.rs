//! The grids of this file hold to Polars what a group by evaluates on the values of each group, in
//! `agg` and in `having`. They check that the walk and Polars both allow or both refuse the step of
//! each cell. Each case is also asked in a select. The select shows whether a refusal comes from
//! the group.
//!
//! A group evaluates an expression with kernels of its own, which differ from a select's by what
//! they are given beside the values they follow. Every grid asks Polars the rows.
//!
//! - **Keys of a window**: what a window groups by and what it orders by: a column, a literal, a
//!   condition, and the integers `n` followed by every call of the catalogue.
//! - **Methods given values beside what they follow**: every expression parameter of every method
//!   ([`axes::expression_parameters`]), on a receiver of the class the method first accepts
//!   ([`axes::accepted_class`]) that is a column, a literal, an aggregate or a null, given a
//!   column, an aggregate, a literal, a null or a product of strings the tables refuse.
//! - **A condition** given a predicate the tables refuse, with values the same or different.

use std::sync::LazyLock;

use dageist_catalog::allowed::Representative;
use dageist_catalog::{Applies, Entry};
use dageist_fuzz::grid::{Choices, Grid, Known, Pattern};
use dageist_polars_fuzz::axes::{self, Param};
use dageist_polars_fuzz::doc::{
    call, column, column_then, dtype, expression_from, integer_literal, many, named,
    string_literal, then,
};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Question};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::world::World;
use polars::prelude::{DataFrame, DataType, NamedFrom, Series};
use serde_json::{Value, json};

use super::rolling::{STRING_AS_1D, lines_the_tables_refuse};

/// Where a value is evaluated: the aggregates of a group, its `having`, or a select, the control.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Context {
    Agg,
    Having,
    Select,
}

fn contexts(select: bool) -> Choices<Context> {
    let axis = Choices::of(
        "context",
        [("agg", Context::Agg), ("having", Context::Having)],
    );
    if select {
        axis.with("select", Context::Select)
    } else {
        axis
    }
}

fn keyed() -> Choices<bool> {
    Choices::of("keys", [("a key", true), ("no key", false)])
}

/// The case of `value` evaluated in `context`, grouped by `n` where `keyed`, on the helpers of the
/// world and the columns `labels`.
fn grouped(context: Context, keyed: bool, value: Value, labels: &[&str]) -> Result<Case, String> {
    grouped_in(context, keyed, value, World::get().of(labels))
}

fn grouped_in(
    context: Context,
    keyed: bool,
    value: Value,
    frame: DataFrame,
) -> Result<Case, String> {
    let finish = match context {
        Context::Select => {
            return Case::of_step(
                "LazyFrame.select",
                json!({ "named_exprs": named(vec![("out", value)]) }),
                frame,
                Connections::new(),
            );
        }
        Context::Agg => vec![call(
            "LazyGroupBy.agg",
            json!({ "named_aggs": named(vec![("out", value)]) }),
        )],
        // A predicate gives one value per group: whether every value is no null.
        Context::Having => vec![
            call(
                "LazyGroupBy.having",
                json!({ "predicates": many(vec![then(value, [
                    call("Expr.is_not_null", json!({})),
                    call("Expr.all", json!({})),
                ])]) }),
            ),
            call("LazyGroupBy.len", json!({})),
        ],
    };
    Case::of_grouping(
        if keyed {
            json!({ "by": many(vec![column("n")]) })
        } else {
            json!({})
        },
        finish,
        frame,
        Connections::new(),
    )
}

// ---------------------------------------------------------------------------
// The key of a window

/// A key of a window: a named shape, or `n` followed by a call of the catalogue.
#[derive(Clone)]
enum Key {
    Columns(Vec<&'static str>),
    Literal,
    Condition,
    LiteralThen(&'static Entry),
    AggregateAndN,
    Called(&'static Entry),
    Explicit(Value),
}

/// Window keys whose receiver or arguments differ from the catalogue's generated call.
fn explicit_window_keys() -> [(&'static str, Key); 10] {
    let on =
        |name, entry, arguments| Key::Explicit(column_then(name, vec![call(entry, arguments)]));
    let gt_one = column_then(
        "n",
        vec![call("Expr.gt", json!({ "other": integer_literal(1) }))],
    );
    [
        (
            "n shift 1",
            on("n", "Expr.shift", json!({ "n": integer_literal(1) })),
        ),
        (
            "n head 1",
            on("n", "Expr.head", json!({ "n": integer_literal(1) })),
        ),
        (
            "n replace n by n",
            on(
                "n",
                "Expr.replace",
                json!({ "old": column("n"), "new": column("n") }),
            ),
        ),
        (
            "n replace 1 by 2",
            on(
                "n",
                "Expr.replace",
                json!({ "old": integer_literal(1), "new": integer_literal(2) }),
            ),
        ),
        (
            "n filter",
            on(
                "n",
                "Expr.filter",
                json!({ "predicates": many(vec![gt_one]) }),
            ),
        ),
        (
            "n over n",
            on(
                "n",
                "Expr.over",
                json!({ "partition_by": many(vec![column("n")]) }),
            ),
        ),
        (
            "n eq null",
            on(
                "n",
                "Expr.eq",
                json!({ "other": Written::Null.expression(None) }),
            ),
        ),
        (
            "n cast",
            on("n", "Expr.cast", json!({ "dtype": dtype("Float64") })),
        ),
        (
            "literal head 1",
            Key::Explicit(then(
                integer_literal(1),
                [call("Expr.head", json!({ "n": integer_literal(1) }))],
            )),
        ),
        (
            "k str.to_uppercase",
            on("k", "Expr.str.to_uppercase", json!({})),
        ),
    ]
}

fn window_keys() -> Choices<Key> {
    let mut axis = Choices::of(
        "key",
        [
            ("column k", Key::Columns(vec!["k"])),
            ("column n", Key::Columns(vec!["n"])),
            ("column m", Key::Columns(vec!["m"])),
            ("literal 1", Key::Literal),
            ("a condition", Key::Condition),
            ("n and an aggregate", Key::AggregateAndN),
        ],
    );
    let calls = axes::entries("key", Applies::Expression);
    for (label, entry) in calls.iter() {
        axis = axis.with(format!("n {label}"), Key::Called(entry));
    }
    for (label, entry) in axes::calls_that_do("key", axes::Does::Keeps, &literals::FALLBACKS).iter()
    {
        axis = axis.with(format!("literal {label}"), Key::LiteralThen(entry));
    }
    for (label, key) in explicit_window_keys() {
        axis = axis.with(label, key);
    }
    axes::calls_of_run(axis, |key| match key {
        Key::Called(entry) => Some(("column", *entry)),
        Key::LiteralThen(entry) => Some(("literal", *entry)),
        _ => None,
    })
}

fn keys_of(key: &Key) -> Result<Vec<Value>, String> {
    let n = World::get().column("Int64");
    Ok(match key {
        Key::Columns(names) => names.iter().map(|name| column(name)).collect(),
        Key::Literal => vec![integer_literal(1)],
        Key::Condition => vec![expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![column_then("n", vec![call("Expr.gt", json!({ "other": integer_literal(1) }))])]) }),
            ),
            vec![
                call("When.then", json!({ "statement": integer_literal(1) })),
                call("Then.otherwise", json!({ "statement": integer_literal(2) })),
            ],
        )],
        Key::LiteralThen(entry) => vec![then(integer_literal(1), [axes::call_of(entry, Some(n))?])],
        Key::AggregateAndN => vec![
            column_then("n", vec![call("Expr.sum", json!({}))]),
            column("n"),
        ],
        Key::Called(entry) => vec![column_then("n", vec![axes::call_of(entry, Some(n))?])],
        Key::Explicit(expression) => vec![expression.clone()],
    })
}

#[derive(Default)]
struct Windowed {
    keyed: bool,
    context: Option<Context>,
    order: bool,
    key: Option<Key>,
}

fn windowed_case(point: &Windowed) -> Result<Case, String> {
    let key = point.key.as_ref().ok_or("no key")?;
    let keys = many(keys_of(key)?);
    let over = if point.order {
        call(
            "Expr.over",
            json!({ "partition_by": many(vec![column("k")]), "order_by": keys }),
        )
    } else {
        call("Expr.over", json!({ "partition_by": keys }))
    };
    let windowed = column_then("m", vec![over]);
    let context = point.context.ok_or("no context")?;
    // Test the sum of the window against zero to get one predicate value per group.
    let value = if context == Context::Having {
        then(
            windowed,
            [
                call("Expr.sum", json!({})),
                call("Expr.gt", json!({ "other": integer_literal(0) })),
            ],
        )
    } else {
        windowed
    };
    grouped(context, point.keyed, value, &[])
}

fn windowed_known() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("keys", "a key")
                .is("part", "order_by")
                .starts("key", "literal "),
            "Polars reads a running value, a fill or another call that keeps the order of a literal \
             as a literal where it orders a window, and refuses it where it groups one, as it does \
             the one of a column; the tables measured the call of a column, and the walk does not \
             fold the literal",
        )
        .saying("non-elementwise"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("keys", "a key")
                .is("key", "n Expr.gather_every"),
            "Polars reduces gather_every(1) at offset zero to the input column before it checks \
             the window key. The walk uses the general count of gather_every (#278)",
        )
        .saying("non-elementwise"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("keys", "a key")
                .is("key", "n Expr.sort_by"),
            "Polars eliminates sort_by of a literal sort key before checking the window key. \
             Sorting by another column still fails the elementwise check (#278)",
        )
        .saying("non-elementwise"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("key", "n Expr.replace_strict"),
            "the replacement maps only 1 and has no default, so Polars refuses the key on the \
             uncovered input value 2 at execution",
        )
        .saying("incomplete mapping specified for `replace_strict`"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("keys", "no key")
                .is("part", "order_by")
                .is("key", "n Expr.filter"),
            "the filter used to order the window has an integer predicate. Polars requires \
             a Boolean even when the aggregation uses one keyless group (#278)",
        )
        .saying("expected `Boolean`"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("keys", "a key")
                .is("part", "partition_by")
                .is("key", "literal Expr.shift"),
            "Polars checks the shifted literal as a non-elementwise partition key in a keyed \
             aggregation. The unshifted literal is a valid partition key (#278)",
        )
        .saying("non-elementwise"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("keys", "no key")
                .is("part", "order_by")
                .starts("key", "literal "),
            "a window that orders by fewer values than the rows is refused for its length in a \
             select as well, so with no key the rule for a key that is not elementwise is not what \
             refuses it",
        )
        .saying("order by expression evaluated to a length"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("keys", "no key")
                .is("key", "n replace n by n"),
            "the values of n repeat, so Polars refuses the duplicate replacement keys even \
             when the aggregation uses one keyless group",
        )
        .saying("must not contain duplicates"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("keys", "no key"),
            "a group by with no key is one group that Polars evaluates as it evaluates a select, \
             which accepts a window whose key is not elementwise, where the tables measured the \
             groups of a key",
        )
        .saying("non-elementwise"),
    ]
}

#[test]
fn the_key_of_a_window_in_agg_and_in_having_is_what_polars_says() {
    let question = Question::any_refusal().at(Depth::Execution);
    Grid::<Windowed>::new("kernel-window-keys")
        .axis(contexts(false), |point, context| {
            point.context = Some(*context)
        })
        .axis(keyed(), |point, keyed| point.keyed = *keyed)
        .axis(
            Choices::of("part", [("partition_by", false), ("order_by", true)]),
            |point, order| point.order = *order,
        )
        .axis(window_keys(), |point, key| point.key = Some(key.clone()))
        .judge(|point| question.judge(windowed_case(point)))
        .assert_agree(&windowed_known(), 200);
}

// ---------------------------------------------------------------------------
// Methods given values beside what they follow

/// What a receiver or an argument is: the column, a literal, the first value of the column, which
/// an aggregate gives, a null, or a product of strings that the tables refuse.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Operand {
    Column,
    Literal,
    Aggregate,
    Null,
    StringTimesString,
}

/// The column of the world of a class, an integer apart: `n` for a receiver, `m` for an argument,
/// whose values all differ.
fn column_of(class: Representative, receiver: bool) -> String {
    match class {
        Representative::Int64 if receiver => "n".to_owned(),
        Representative::Int64 => "m".to_owned(),
        other => World::get().column(other.name()).name.clone(),
    }
}

fn operand(class: Representative, kind: Operand, receiver: bool) -> Result<Value, String> {
    let held = column_of(class, receiver);
    Ok(match kind {
        Operand::Column => column(&held),
        Operand::Literal => match literals::one_of(class) {
            Some(literal) => literal.expression(),
            None => return Err(format!("the editor reads no literal of {class}")),
        },
        Operand::Aggregate => column_then(&held, vec![call("Expr.first", json!({}))]),
        Operand::Null => Written::Null.expression(None),
        Operand::StringTimesString => {
            let string = column_of(Representative::String, true);
            column_then(
                &string,
                vec![call("Expr.mul", json!({ "other": column(&string) }))],
            )
        }
    })
}

#[derive(Clone, Copy)]
enum LegacyFamily {
    Numeric,
    String,
    Date,
}

/// The original operands, with non-null string and date columns and literals without an explicit
/// dtype.
fn legacy_operand(family: LegacyFamily, kind: Operand, receiver: bool) -> Value {
    let (name, literal) = match (family, receiver) {
        (LegacyFamily::String, _) => ("t", string_literal("x")),
        (LegacyFamily::Date, true) => (
            "d",
            expression_from(
                call(
                    "polars.date",
                    json!({ "year": integer_literal(2000), "month": integer_literal(1), "day": integer_literal(1) }),
                ),
                vec![],
            ),
        ),
        (_, true) => ("n", integer_literal(5)),
        (_, false) => ("m", integer_literal(1)),
    };
    match kind {
        Operand::Column => column(name),
        Operand::Literal => literal,
        Operand::Aggregate => column_then(name, vec![call("Expr.first", json!({}))]),
        Operand::Null => Written::Null.expression(None),
        Operand::StringTimesString => {
            column_then("t", vec![call("Expr.mul", json!({ "other": column("t") }))])
        }
    }
}

static LEGACY_OPERANDS: LazyLock<DataFrame> = LazyLock::new(|| {
    let mut frame = World::get().of(&[]);
    frame
        .with_column(Series::new("t".into(), ["x", "y", "x"]).into())
        .expect("the legacy string column has three rows")
        .with_column(
            Series::new("d".into(), [1_i32, 2, 3])
                .cast(&DataType::Date)
                .expect("the legacy date column")
                .into(),
        )
        .expect("the legacy date column has three rows");
    frame
});

fn operands(name: &'static str, receiver: bool) -> Choices<Operand> {
    let axis = Choices::of(
        name,
        [
            ("column", Operand::Column),
            ("literal", Operand::Literal),
            ("aggregate", Operand::Aggregate),
            ("null", Operand::Null),
        ],
    );
    if receiver {
        axis
    } else {
        axis.with("string times string", Operand::StringTimesString)
    }
}

/// Every expression parameter of a method, but one that adds more of a parameter before it, which
/// `over`'s `more_exprs` and `sort_by`'s `more_by` are. A method whose only operands are many, as
/// `and_` and `or_` take theirs, keeps them.
fn methods() -> Choices<Param> {
    axes::expression_parameters("method").keep_unless(|_, param| {
        let first = param.entry.parameters().first().map(|first| first.name());
        (param.parameter.variadic().is_some() && first != Some(param.parameter.name()))
            .then(|| "it adds more of a parameter before it, which the grid gives".to_owned())
    })
}

#[derive(Default)]
struct Given {
    keyed: bool,
    goes_on: bool,
    stands_as_an_operand: bool,
    context: Option<Context>,
    method: Option<Param>,
    receiver: Option<Operand>,
    argument: Option<Operand>,
}

fn given_case(point: &Given) -> Result<Case, String> {
    let method = point.method.as_ref().ok_or("no method")?;
    let receiver = point.receiver.ok_or("no receiver")?;
    let argument = point.argument.ok_or("no argument")?;
    let class = axes::accepted_class(method.entry);
    let id = method.method();
    let legacy = if !point.stands_as_an_operand {
        None
    } else if id.starts_with("Expr.str.") {
        Some(LegacyFamily::String)
    } else if id.starts_with("Expr.dt.")
        && !matches!(
            id,
            "Expr.dt.offset_by" | "Expr.dt.round" | "Expr.dt.truncate"
        )
    {
        Some(LegacyFamily::Date)
    } else if class == Representative::Int64 && id != "Expr.filter" {
        Some(LegacyFamily::Numeric)
    } else {
        None
    };
    let given_operand = |kind, receiver| match legacy {
        Some(family) => Ok(legacy_operand(family, kind, receiver)),
        None => operand(class, kind, receiver),
    };
    // Polars looks a null literal up in a literal for ever.
    if id == "Expr.is_in" && receiver == Operand::Null && argument == Operand::Literal {
        return Err("Polars never ends".to_owned());
    }
    let column = World::get().column(class.name());
    let mut given = serde_json::Map::new();
    for parameter in method.entry.parameters() {
        let value = if parameter.name() == method.name() {
            let value = given_operand(argument, false)?;
            if parameter.shape() == dageist_catalog::Shape::Many {
                many(vec![value])
            } else {
                value
            }
        } else if parameter.is_needed() {
            axes::filler(parameter, Some(column))?
        } else {
            continue;
        };
        given.insert(parameter.name().to_owned(), value);
    }
    let mut made = then(
        given_operand(receiver, true)?,
        [call(id, Value::Object(given))],
    );
    // An aggregate, `first`, follows the call and gives a scalar of its result.
    if point.goes_on {
        made = then(made, [call("Expr.first", json!({}))]);
    }
    // The call stands as an operand: the other operand is an aggregate, which Polars broadcasts.
    let value = if point.stands_as_an_operand {
        let (left, combine) = match legacy {
            Some(LegacyFamily::Numeric) => ("m".to_owned(), "Expr.add"),
            Some(LegacyFamily::String) => ("t".to_owned(), "Expr.eq"),
            Some(LegacyFamily::Date) => ("d".to_owned(), "Expr.eq"),
            None => (column_of(class, false), "Expr.eq"),
        };
        let first = column_then(&left, vec![call("Expr.first", json!({}))]);
        then(first, [call(combine, json!({ "other": made }))])
    } else {
        made
    };
    let context = point.context.ok_or("no context")?;
    if legacy.is_some() {
        grouped_in(context, point.keyed, value, LEGACY_OPERANDS.clone())
    } else {
        grouped(
            context,
            point.keyed,
            value,
            &[class.name(), "Int64", "String"],
        )
    }
}

/// The rolling methods that follow a key, as the grid labels the parameter that gives it.
const ROLLING_BY: [&str; 9] = [
    "Expr.rolling_max_by(by)",
    "Expr.rolling_mean_by(by)",
    "Expr.rolling_median_by(by)",
    "Expr.rolling_min_by(by)",
    "Expr.rolling_quantile_by(by)",
    "Expr.rolling_rank_by(by)",
    "Expr.rolling_std_by(by)",
    "Expr.rolling_sum_by(by)",
    "Expr.rolling_var_by(by)",
];

/// The exponentially weighted methods that follow a key, as the grid labels the parameter that
/// gives it.
const EWM_BY: [&str; 2] = ["Expr.ewm_mean_by(by)", "Expr.ewm_sum_by(by)"];

/// The parameters of the methods of the `str` namespace that the committed tables refuse for the
/// string `1d` given as the argument, which are the counts and the lengths of a string.
fn strings_given_a_count_or_a_length() -> Vec<String> {
    let mut parameters: Vec<String> = lines_the_tables_refuse(&STRING_AS_1D)
        .into_iter()
        .filter(|fields| {
            fields.len() == 5
                && fields[0].starts_with("Expr.str.")
                && fields[1] != "-"
                && fields[3] == "String"
        })
        .map(|fields| format!("{}({})", fields[0], fields[1]))
        .collect();
    parameters.sort();
    parameters.dedup();
    parameters
}

fn given_known() -> Vec<Known<Kind>> {
    let paired = || Pattern::new().is("stands", "as an operand");
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("method", "Expr.list.gather(indices)"),
            "an index the grid gives is out of bounds for a list of the table, which the data \
             decide",
        )
        .saying("gather indices are out of bounds")
        .shared(),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("method", "Expr.hist(bins)")
                .is("argument", "null"),
            "Polars refuses a null literal as the edges of `hist` as it reads them, where the \
             walk judges it by its dtype, which the tables measured on values with no null \
             (#228)",
        )
        .saying("nulls not supported in 'bins' argument"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("method", "Expr.list.concat(other)")
                .is("receiver", "null")
                .is("argument", "null"),
            "the tables do not measure the method on a list of `Null` elements, which a null \
             joined to a null makes and Polars may panic on, so the rule element-dtype-is-measured \
             leaves it out: stricter by design",
        )
        .saying("rule element-dtype-is-measured")
        .shared(),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("method", "Expr.list.set_difference(other)")
                .is("argument", "null"),
            "Polars means to accept a set of two lists beside a null, and its kernel reads the \
             validity of the scalar beside the validity of the lists of many groups and panics \
             in some contexts and after some calls, whatever the values (a Polars bug candidate, \
             #292); the grid `list-set-nulls` crosses every context and what follows the call",
        )
        .saying_one_of(&[
            "assertion `left == right` failed",
            "validity mask length must match the number of values",
        ])
        .shared(),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("method", "Expr.str.to_integer(base)"),
            "`str.to_integer` reads `base` from the values of a column, an aggregate or a literal, \
             and parses each string in that base, at execution: Polars refuses a base of 0, 1 or \
             above 36, and a string that does not parse as an integer in the base the values give, \
             as the call is strict: decided by the data, which the walk cannot tell",
        )
        .saying_one_of(&["called with invalid base", "strict integer parsing failed"]),
        Known::new(
            Kind::WorkerDiffers,
            Pattern::new()
                .is("stands", "alone")
                .is("then", "ends")
                .is("context", "agg")
                .starts("method", "Expr.dt.replace(")
                .is("receiver", "literal")
                .is("argument", "aggregate"),
            "beside a literal receiver, Polars takes the first value of one group, and not of \
             each, for every group, and which group's it takes is not the same in every run of \
             one engine, so the rows of a preview of one request are not those of the next",
        )
        .saying("the rows of a preview")
        .shared(),
        Known::new(
            Kind::PolarsPanicked,
            paired()
                .is("method", "Expr.is_in(other)")
                .is("receiver", "literal")
                .is("argument", "literal"),
            "Polars tries to make a series of the scalar lookup value and panics when it \
             casts the two numeric literals without an explicit dtype for is_in, whatever the \
             values are, which the walk does not refuse yet",
        )
        .saying("called `Result::unwrap()`"),
        Known::new(
            Kind::PolarsRefusesOnly,
            paired()
                .one_of(
                    "method",
                    ["Expr.and_(others)", "Expr.or_(others)", "Expr.xor(other)", "Expr.floordiv(other)"],
                )
                .is("receiver", "null")
                .is("argument", "literal"),
            "Polars' bitwise and floor division kernels refuse a null literal as the receiver \
             beside the numeric argument without an explicit dtype (#245)",
        )
        .saying("not supported for dtype `null`"),
        Known::new(
            Kind::PolarsRefusesOnly,
            paired()
                .one_of("method", ["Expr.replace(new)", "Expr.replace_strict(new)"])
                .is("receiver", "literal")
                .is("argument", "column"),
            "Polars requires the replacement column to have as many values as the scalar old \
             value or a scalar, which the walk does not check beside a literal receiver",
        )
        .saying("must have the same length as `old`"),
        Known::new(
            Kind::PolarsRefusesOnly,
            paired()
                .is("method", "Expr.gather(indices)")
                .is("receiver", "literal")
                .is("argument", "null"),
            "Polars requires an integer index or a series of integer indices, and the null literal \
             without an explicit dtype supplies neither",
        )
        .saying_one_of(&["expected integers", "not supported for dtype `null`"]),
        Known::new(
            Kind::PolarsRefusesOnly,
            paired()
                .one_of(
                    "method",
                    [
                        "Expr.approx_quantile(quantile)",
                        "Expr.quantile(quantile)",
                        "Expr.extend_constant(n)",
                        "Expr.extend_constant(value)",
                        "Expr.shift(n)",
                        "Expr.shift(fill_value)",
                    ],
                )
                .is("receiver", "literal")
                .is("argument", "column"),
            "Polars requires a scalar quantile, shift count, fill value or the value and the \
             count that extend_constant adds. The walk does not reach the scalar check where \
             the receiver is a literal without an explicit dtype",
        )
        .saying("must be a scalar value"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("method", "Expr.extend_constant(n)")
                .is("receiver", "null")
                .is("argument", "column"),
            "Polars requires a scalar count of the values that extend_constant adds. The walk does \
             not reach the scalar check where the receiver is a null literal without an explicit \
             dtype (#252)",
        )
        .saying("must be a scalar value"),
        Known::new(
            Kind::PolarsRefusesOnly,
            paired()
                .is("method", "Expr.x_log_y(y)")
                .is("receiver", "literal")
                .is("argument", "null"),
            "Polars refuses a null literal without an explicit dtype as the exponent of a \
             literal, as it does beside a column, and the walk, which reads a null literal as a \
             value of any dtype beside a literal receiver, allows it (#245)",
        )
        .saying("as argument"),
        Known::new(
            Kind::PolarsRefusesOnly,
            paired()
                .is("method", "Expr.shift(n)")
                .is("receiver", "literal")
                .is("argument", "null"),
            "Polars refuses a null shift count on the literal without an explicit dtype",
        )
        .saying("must not be null"),
        Known::new(
            Kind::PolarsRefusesOnly,
            paired()
                .one_of("method", ROLLING_BY)
                .is("argument", "literal"),
            "the window of a method that follows a key is a count of rows (2i) where the key is an \
             integer and a duration (2d) where it is a date or a datetime, and the filler gives \
             every call the duration 1d; a literal beside an operand is an integer literal without \
             an explicit dtype, which Polars infers as `Int32` and refuses the duration beside, \
             where the walk leaves the dtype of such a key not known and does not tell from it \
             whether the window is a count of rows or a duration, as it does for a key that is a \
             column of a known class, which the grids of the rolling methods hold (#374)",
        )
        .saying("duration must be a parsed integer"),
        Known::new(
            Kind::PolarsRefusesOnly,
            paired()
                .one_of("method", ROLLING_BY)
                .is("receiver", "literal")
                .one_of("argument", ["column", "aggregate"]),
            "the window of a method that follows a key is a count of rows (2i) where the key is an \
             integer and a duration (2d) where it is a date or a datetime, and the filler gives \
             every call the duration 1d; the receiver, a literal beside an operand, is an integer \
             literal without an explicit dtype, whose dtype the walk leaves not known (#227) and \
             does not reach the check of the arguments of a call beside, whether the window of a \
             key that is a column of a known class is a count of rows or a duration included, \
             which the grids of the rolling methods hold beside a receiver of a known dtype",
        )
        .saying("duration must be a parsed integer"),
        Known::new(
            Kind::PolarsRefusesOnly,
            paired()
                .one_of("method", EWM_BY)
                .one_of("argument", ["column", "literal", "aggregate"]),
            "the key of a method that follows a key is as many values as the values it follows, \
             and a temporal value or an index; a numeric literal without an explicit dtype beside \
             a column, or a column beside a literal receiver, is a scalar beside many, which \
             Polars refuses; the walk leaves a numeric literal without an explicit dtype not known \
             (#227), and does not compare the count of the key with the values' as it does for a \
             key that is a column of a known class, which the grids of the exponentially weighted \
             methods hold",
        )
        .saying("arguments for `ewm_"),
        Known::new(
            Kind::PolarsRefusesOnly,
            paired()
                .one_of("method", EWM_BY)
                .is("argument", "null"),
            "a null literal without an explicit dtype is a key that Polars cannot read as a \
             temporal value or as an index; the walk takes such a null for a value of any \
             dtype, where it tells the dtype of a key that is a column of a known class, which the \
             grid of the keys of the exponentially weighted methods holds for each dtype of the \
             world (#374)",
        )
        .saying("expected series to be Float64, Float32, Float16"),
        Known::new(
            Kind::PolarsRefusesOnly,
            paired()
                .is("method", "Expr.interpolate_by(by)")
                .one_of("argument", ["column", "literal"]),
            "the key of interpolate_by is as many values as the values it follows; a numeric \
             literal without an explicit dtype beside a column, or a column beside a literal \
             receiver, is one value beside many, which Polars refuses; the walk leaves a numeric \
             literal without an explicit dtype not known (#227), and does not compare the count of \
             the key with the values' as it does for a key that is a column of a known class, \
             which the grid of the keys of interpolate_by holds",
        )
        .saying("`by` column must be the same length as Series"),
        Known::new(
            Kind::PolarsRefusesOnly,
            paired()
                .is("method", "Expr.interpolate_by(by)")
                .is("receiver", "literal")
                .is("argument", "null"),
            "a null literal without an explicit dtype is a key of the dtype Null, which Polars \
             does not take; the walk takes such a null for a value of any dtype beside a literal \
             receiver (#374)",
        )
        .saying("expected series to be Float64, Float32, Int64"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("method", ROLLING_BY)
                .is("argument", "null"),
            "a null literal without an explicit dtype is a key that Polars cannot read as a \
             temporal value or as an index; the walk takes such a null for a value of any \
             dtype, where it tells the dtype of a key that is a column of a known class, which the \
             grid of the keys of the rolling methods holds for each dtype of the world (#374)",
        )
        .saying("unsupported data type: null for temporal/index column"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("method", "Expr.is_in(other)"),
            "the rule is-in-takes-a-list refuses by design the form that Polars deprecates, a value \
             looked up in a collection nested as deeply as it, which Polars still accepts in a \
             select as well",
        )
        .saying("is-in-takes-a-list"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("method", ["Expr.replace(old)", "Expr.replace_strict(old)"])
                .is("argument", "null"),
            "the tables measured the values a replacement replaces as a column of the dtype Null, \
             whose values repeat, which a replacement refuses, and a null literal is a scalar, \
             which Polars takes, in a select as well (#228)",
        )
        .saying("must not contain duplicates"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of("method", strings_given_a_count_or_a_length()),
            "the tables were measured with the string 1d, which is not numeric, and the world's \
             strings are of digits, which Polars casts to the count or the length of a string \
             method, in a select as well (#226); the line names each parameter of a method of the \
             `str` namespace that the committed tables refuse for a string given to it",
        )
        .saying_one_of(&[
            "tables of Polars at Execution: conversion from `str`",
            "tables of Polars at Execution: cannot unpack series of type `str`",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("argument", "string times string"),
            "the tables refuse the multiplication of a string by a string, and Polars allows it as \
             the other side of a comparison and as the value a NaN is filled with, in a select as \
             well: a part that it does not evaluate, which a campaign settles by a probe",
        )
        .saying("mul operation not supported"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("method", "Expr.over(partition_by)")
                .is("keys", "no key"),
            "a group by with no key is one group that Polars evaluates as it evaluates a select, \
             which takes an aggregate as the key of a window, where the tables measured the groups \
             of a key",
        )
        .saying("non-elementwise"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("argument", "null"),
            "the tables measured a count, a share, a fill and a length as a numeric literal, \
             and a null literal casts to a null, which Polars takes, in a select as well (#228)",
        )
        .saying("to `null` failed"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(
                "method",
                ["Expr.quantile(quantile)", "Expr.approx_quantile(quantile)"],
            ),
            "the argument of the grid is a column of the values 3, 4 and 5, or the first of them, \
             and the share of a quantile is between 0 and 1, which only the data tell (the values \
             no table holds are tracked by #224)",
        )
        .saying("should be between"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of("method", ["Expr.gather(indices)", "Expr.get(index)"]),
            "an index that the table's values give is out of bounds for the group the values of \
             which it gathers from or reads one of, which the data decide",
        )
        .saying("out of bounds"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(
                "method",
                ["Expr.replace_strict(old)", "Expr.replace_strict(new)"],
            ),
            "a strict replacement that is given no default refuses a value of the data that it does \
             not list, which the walk cannot know (the limit a-strict-replacement-given-no-default \
             holds it where a campaign meets it)",
        )
        .saying("incomplete mapping"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(
                "method",
                [
                    "Expr.replace_strict(default)",
                    "Expr.str.replace(value)",
                    "Expr.str.replace_all(value)",
                    "Expr.sort_by(by)",
                ],
            ),
            "a scalar beside the values of a group, or the values of a group beside a scalar, are \
             of another length where the group has more than one row, and Polars refuses it then \
             and takes it for a group of one row, which the data decide",
        )
        .saying_one_of(&[
            "must have the same length",
            "does not match string column length",
            "must have matching group lengths",
            "`sort_by` produced different length",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("method", ["Expr.head(n)", "Expr.limit(n)", "Expr.tail(n)"])
                .is("argument", "column"),
            "Polars refuses a count that is given the values of a column, in a select as well, so \
             the cell is not the group's: the catalogue does not take the count of head, limit and \
             tail as a scalar (#252)",
        )
        .saying("must be a scalar value"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("receiver", "literal"),
            "a call that maps a scalar, a literal, given the values of a group, gives fewer values \
             than the group, which Polars refuses in a group and allows in a select, and the walk \
             does not follow the length it gives (#252)",
        )
        .saying("output length of `map`"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("method", "Expr.str.replace_all(value)"),
            "Polars refuses a null as what a replacement of every match puts, given as a null \
             literal or as a column that holds one, which the walk reads as a value of any dtype, \
             in a select as well (the limit a-replacement-of-every-match-given-a-null-value holds \
             it where a campaign meets it)",
        )
        .saying("value cannot be 'null' in 'replace' expression"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new()
                .is("method", "Expr.repeat_by(by)")
                .is("argument", "string times string"),
            "the count `repeat_by` is given is the product of two columns, whose size the guard of \
             the harness cannot read, so that no cell asks Polars of it, which makes every list \
             and refuses no size first",
        )
        .saying("refuses no size first"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("method", "Expr.repeat_by(by)")
                .is("receiver", "null")
                .is("stands", "as an operand"),
            "the walk gives the list `repeat_by` makes of a null without an explicit dtype the \
             dtype `List(Null)`, whose inner dtype the tables do not measure, so that a comparison \
             beside it is refused by element-dtype-is-measured, in a select as well: stricter by \
             design",
        )
        .saying("element-dtype-is-measured"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new()
                .is("method", "Expr.is_in(other)")
                .is("receiver", "null")
                .is("argument", "literal"),
            "Polars never ends on a null literal looked up in a literal, so no cell can ask it",
        )
        .saying("Polars never ends"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().starts("method", "Expr.list."),
            "the editor writes no list literal, which the grid gives the method as its receiver \
             and, as it gives the class the method follows, as the argument; the grids of the list \
             and array methods that take a value give each parameter its own literal",
        )
        .saying("the editor reads no literal of List(")
        .shared(),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().starts("method", "Expr.arr."),
            "the editor writes no array literal, which the grid gives the method as its receiver \
             and, as it gives the class the method follows, as the argument; the grids of the list \
             and array methods that take a value give each parameter its own literal",
        )
        .saying("the editor reads no literal of Array(")
        .shared(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .starts("method", "Expr.list.gather_every(")
                .is("argument", "null"),
            "a null step or offset gives each sub-list a null. At execution, Polars types that \
             result as a list of Null, where the tables, measured with integers, say a list of the \
             inner dtype",
        )
        .saying("the rows give List(Null)")
        .shared(),
    ]
}

#[test]
fn a_method_given_values_beside_what_it_follows_in_a_group_is_what_polars_says() {
    let question = Question::any_refusal().at(Depth::Execution);
    let mut known = given_known();
    known.extend(super::by_and_bounds::known_in_the_grids_of_every_method(
        "method",
    ));
    known.push(super::samples::known_a_sample_the_rows_decide(
        Pattern::new().is("method", "Expr.sample(fraction)"),
    ));
    known.push(super::samples::known_a_sample_given_a_column(
        Pattern::new().is("method", "Expr.sample(fraction)"),
    ));
    Grid::<Given>::new("kernel-methods")
        .axis(keyed(), |point, keyed| point.keyed = *keyed)
        .axis(
            Choices::of("stands", [("alone", false), ("as an operand", true)]),
            |point, operand| point.stands_as_an_operand = *operand,
        )
        .axis(
            Choices::of("then", [("ends", false), ("goes on to an aggregate", true)]),
            |point, goes_on| point.goes_on = *goes_on,
        )
        .axis(contexts(true), |point, context| {
            point.context = Some(*context)
        })
        .axis(
            axes::calls_of_run(methods(), |param| {
                Some((param.parameter.name(), param.entry))
            }),
            |point, param| point.method = Some(*param),
        )
        .axis(operands("receiver", true), |point, receiver| {
            point.receiver = Some(*receiver);
        })
        .axis(operands("argument", false), |point, argument| {
            point.argument = Some(*argument);
        })
        .judge(|point| question.judge(given_case(point)))
        .assert_agree(&known, 3_000);
}

// ---------------------------------------------------------------------------
// A condition

#[derive(Default)]
struct Conditioned {
    keyed: bool,
    context: Option<Context>,
    predicate: Option<Value>,
    same: bool,
}

#[test]
fn a_condition_given_a_predicate_the_tables_refuse_is_what_polars_says_in_a_group() {
    let date = column_of(Representative::Date, true);
    let string = column_of(Representative::String, true);
    let predicates = Choices::of(
        "predicate",
        [
            (
                "a Boolean against a date",
                column_then(
                    "f",
                    vec![call("Expr.ge", json!({ "other": column(&date) }))],
                ),
            ),
            (
                "an integer against a string",
                column_then(
                    "m",
                    vec![call("Expr.ge", json!({ "other": column(&string) }))],
                ),
            ),
            (
                "an integer against an integer",
                column_then(
                    "m",
                    vec![call("Expr.ge", json!({ "other": integer_literal(1) }))],
                ),
            ),
        ],
    );
    let question = Question::any_refusal().at(Depth::Execution);
    Grid::<Conditioned>::new("kernel-conditions")
        .axis(contexts(true), |point, context| point.context = Some(*context))
        .axis(keyed(), |point, keyed| point.keyed = *keyed)
        .axis(predicates, |point, predicate| point.predicate = Some(predicate.clone()))
        .axis(
            Choices::of("values", [("the same", true), ("different", false)]),
            |point, same| point.same = *same,
        )
        .judge(|point| {
            let otherwise = if point.same { column("m") } else { column("n") };
            let condition = expression_from(
                call(
                    "polars.when",
                    json!({ "predicates": many(vec![point.predicate.clone().unwrap_or_default()]) }),
                ),
                vec![
                    call("When.then", json!({ "statement": column("m") })),
                    call("Then.otherwise", json!({ "statement": otherwise })),
                ],
            );
            question.judge(grouped(
                point.context.unwrap_or(Context::Select),
                point.keyed,
                condition,
                &["Date", "String"],
            ))
        })
        .assert_agree(
            &[Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("values", "the same").one_of(
                    "predicate",
                    ["a Boolean against a date", "an integer against a string"],
                ),
                "Polars does not evaluate the predicate of a condition whose two values are one \
                 expression, in a select as well, and the tables refuse the comparison that is its \
                 predicate: a part Polars does not evaluate, where the other cells of the grid, \
                 whose values differ, are refused by both",
            )
            .saying("tables of Polars")],
            30,
        );
}
