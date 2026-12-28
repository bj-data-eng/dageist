//! The grids of this file ask whether a window refuses a value that a method took of a scalar, as
//! Polars refuses it. They ask this for every parameter of the catalogue that takes an expression.
//!
//! The value `k.first().head(1)` is one value that `head` took of a scalar: no row of a group takes
//! it as the value of the group, so Python Polars 2.2.0 refuses a window over a call that is given
//! it, wherever the call meets it, with "expressions must have matching group lengths", and accepts
//! the same call given `k.first()`. This builds a call of a scalar for each expression parameter of
//! each method and each root function. The call is given the taken value for that parameter, and a
//! scalar like `k.first()` for each other one. This windows the call over `k` and asks Polars and
//! the walk. They must agree. The keys of `sort_by` are
//! asked of the rows of their receiver, which a window sorts by them, and the keys that rank rows,
//! those of `sort_by` and of `arg_sort_by`, are asked again under each way a window gives its
//! values, which a window that joins them or explodes them does not change. A parameter whose call
//! cannot be built is listed with why and checked by name. So is a parameter whose call does not
//! execute in Polars even when given a scalar. The grid says each case that it skips.

use dageist_catalog::{Applies, Counting, Dtypes, Entry, Kind, Parameter};
use dageist_editor::document::{Document, Step};
use dageist_editor::document::{checked_call, checked_expression};
use dageist_engine_contract::DocumentDtype;
use dageist_engine_contract::{Call, Expression, Inputs, Root, StepId, TimeZonePolicy, Value};
use dageist_engine_contract::{RefusalSource, Rule};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern};
use dageist_polars::polars_types::{from_polars_dtype, from_polars_schema};
use dageist_polars_fuzz::ask::{self, Connected};
use dageist_polars_fuzz::axes::{self, Param};
use dageist_polars_fuzz::parity;
use dageist_polars_fuzz::with_engine;
use polars::prelude::*;

/// The sample: a column for each dtype a method takes, of three rows, and `k` to window by.
fn sample() -> DataFrame {
    let ints = |name: &str| Series::new(name.into(), [1_i64, 2, 3]);
    let cast = |name: &str, dtype: DataType| {
        ints(name)
            .cast(&dtype)
            .unwrap_or_else(|error| panic!("integers cast to {dtype}: {error}"))
    };
    DataFrame::new(
        3,
        vec![
            ints("a").into(),
            // Quantiles between 0 and 1, which a quantile takes.
            Series::new("q".into(), [0.1_f64, 0.5, 0.9]).into(),
            Series::new("s".into(), ["1d", "2d", "3d"]).into(),
            cast("bn", DataType::String)
                .cast(&DataType::Binary)
                .expect("strings cast to bytes")
                .into(),
            Series::new("f".into(), [true, false, true]).into(),
            // Two rows in a group of two and one in a group of one, so a value of one row is not
            // the length of every group.
            Series::new("k".into(), [1_i64, 1, 2]).into(),
            cast("ts", DataType::Datetime(TimeUnit::Microseconds, None)).into(),
            cast("d", DataType::Date).into(),
            cast("tm", DataType::Time).into(),
            cast("dur", DataType::Duration(TimeUnit::Microseconds)).into(),
            // A list of dates in each row: the holidays of a business-day call.
            Series::new(
                "dl".into(),
                [
                    cast("x", DataType::Date),
                    cast("x", DataType::Date),
                    cast("x", DataType::Date),
                ],
            )
            .into(),
        ],
    )
    .expect("columns of three rows")
}

/// The columns a receiver is tried on, in order.
const RECEIVERS: [&str; 8] = ["a", "s", "f", "ts", "d", "tm", "dur", "k"];

fn function(id: &str) -> &'static Entry {
    dageist_catalog::entry(id).unwrap_or_else(|| panic!("the catalogue has no {id}"))
}

fn call(id: &str, arguments: Vec<(&'static str, Value)>) -> Call {
    checked_call(function(id), arguments).unwrap_or_else(|error| panic!("{id}: {error}"))
}

fn column(name: &str) -> Call {
    call(
        "polars.col",
        vec![("name", Value::Columns(vec![name.to_owned()]))],
    )
}

fn integer_literal(value: i64) -> Call {
    call("polars.lit", vec![("value", Value::Integer(value))])
}

fn expression_from(root: Call, methods: Vec<Call>) -> Expression {
    checked_expression(Root::Call(root), methods).expect("an expression")
}

/// A scalar that stands for a value of a dtype: the first value of a column, or an integer
/// literal.
fn scalar(column_name: Option<&str>) -> Expression {
    match column_name {
        Some(name) => expression_from(column(name), vec![call("Expr.first", Vec::new())]),
        None => expression_from(integer_literal(1), Vec::new()),
    }
}

/// `expression` with one value taken of it: its first value, by `head(1)`.
fn taken(expression: &Expression) -> Expression {
    let Root::Call(root) = expression.root() else {
        panic!("a root call")
    };
    let mut methods = expression.methods().to_vec();
    methods.push(call(
        "Expr.head",
        vec![(
            "n",
            Value::Expression(expression_from(integer_literal(1), Vec::new())),
        )],
    ));
    checked_expression(Root::Call(root.clone()), methods).expect("an expression")
}

/// The window over `k` that ends the expression, which gives one value per row of a group where
/// `strategy` is `None`, and joins them into a list or explodes them where it says so.
fn over(strategy: Option<&str>) -> Call {
    let mut arguments = vec![(
        "partition_by",
        Value::List(vec![Value::Expression(expression_from(
            column("k"),
            Vec::new(),
        ))]),
    )];
    if let Some(word) = strategy {
        arguments.push(("mapping_strategy", Value::Choice(word.to_owned())));
    }
    call("Expr.over", arguments)
}

/// Whether the parameter is a key of a sort of the rows of a receiver, which a window can give the
/// rows of, or a scalar of.
fn is_a_sort_key(entry: &Entry, parameter: &Parameter) -> bool {
    entry.id().as_str() == "Expr.sort_by" && matches!(parameter.name(), "by" | "more_by")
}

/// A value for a parameter that is not an expression and must be given, if one fits.
fn plain(parameter: &Parameter, receiver_dtype: &DataType) -> Option<Value> {
    Some(match parameter.kind() {
        Kind::Value(dageist_catalog::ValueType::Integer) => Value::Integer(2),
        Kind::Value(dageist_catalog::ValueType::Float) => Value::Float(0.5),
        // The template of `format` holds a placeholder for the one expression it is given.
        Kind::Value(dageist_catalog::ValueType::String) if parameter.name() == "f_string" => {
            Value::String("{}".to_owned())
        }
        Kind::Value(dageist_catalog::ValueType::String) => Value::String("iso".to_owned()),
        Kind::Boolean => Value::Boolean(Some(false)),
        Kind::Choice(words) => Value::Choice((*words.first()?).to_owned()),
        Kind::Dtype => Value::Dtype(
            DocumentDtype::new(from_polars_dtype(receiver_dtype), TimeZonePolicy::Validate).ok()?,
        ),
        Kind::Duration => Value::Duration("1d".to_owned()),
        Kind::Pattern => Value::Pattern("(?<g>a)".to_owned()),
        Kind::TimeZone => Value::TimeZone(Some("UTC".to_owned())),
        _ => return None,
    })
}

/// The arguments of a call of `entry` that give `given` for the expression parameter `tested`,
/// `filler` for each other expression parameter that must be given, and what the others need.
fn arguments(
    entry: &'static Entry,
    tested: &Parameter,
    given: &Expression,
    filler: &Expression,
    receiver_dtype: &DataType,
) -> Option<Vec<(&'static str, Value)>> {
    let mut all = Vec::new();
    for parameter in entry.parameters() {
        let value = if parameter.name() == tested.name() {
            Value::Expression(given.clone())
        } else if !parameter.is_needed() {
            continue;
        } else if matches!(parameter.kind(), Kind::Expression(_)) {
            Value::Expression(filler.clone())
        } else {
            plain(parameter, receiver_dtype)?
        };
        let value = if parameter.shape() == dageist_catalog::Shape::Many {
            Value::List(vec![value])
        } else {
            value
        };
        all.push((parameter.name(), value));
    }
    Some(all)
}

/// The document of one `select` of `expression`.
fn document_of(expression: Expression) -> Document {
    let select = call(
        "LazyFrame.select",
        vec![("exprs", Value::List(vec![Value::Expression(expression)]))],
    );
    let step = Step::new(StepId::new("s").expect("an id"), select).expect("a step");
    Document::new(vec![step]).expect("a document")
}

/// What Polars and the walk say of a document.
#[derive(Debug, PartialEq, Eq)]
enum Said {
    /// Polars executes it, or the walk refuses nothing.
    Accepts,
    /// Polars refuses the lengths of the group, or the walk refuses the window.
    RefusesTheWindow,
    /// Refused for another reason, with the words.
    Other(String),
}

/// What Polars says of the document, asked apart from the step engine, which does not execute a
/// step the walk refuses.
fn polars_says(document: &Document, frame: &DataFrame) -> Said {
    let nothing = |_: &str| None;
    let connected = Connected::tables(&nothing);
    let step = &document.steps()[0];
    ask::guarded(step, || {
        let Some(planned) = ask::resolve_schema(step, 0, frame, connected) else {
            return Said::Other("not run".to_owned());
        };
        if let Err(refused) = planned.schema {
            return Said::Other(format!("at schema resolution: {}", refused.reason));
        }
        match ask::collect(step, 0, frame, connected, 100) {
            Ok(_) => Said::Accepts,
            Err(text) if text.contains("matching group lengths") => Said::RefusesTheWindow,
            Err(text) => Said::Other(format!("while collecting rows: {text}")),
        }
    })
}

fn walk_says(document: &Document, frame: &DataFrame) -> Said {
    let walk = with_engine(|context| {
        document.steps()[0].walk(
            0,
            &from_polars_schema(frame.schema()),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
    })
    .expect("the in-process walk");
    match walk.refusal() {
        None => Said::Accepts,
        Some(refusal)
            if refusal.refusal().source() == RefusalSource::Rule(Rule::WindowInputIsNotCounted) =>
        {
            Said::RefusesTheWindow
        }
        // A rule is named, and Polars' words are given as they were, so what refused it is plain.
        Some(refusal) => Said::Other(match refusal.refusal().source() {
            RefusalSource::Rule(rule) => rule.name().to_owned(),
            _ => refusal.refusal().reason().to_owned(),
        }),
    }
}

/// The groups of dtypes that a method of the catalogue accepts, as the columns that are tried for
/// its receiver, the ones of that dtype first.
fn receivers_of(entry: &Entry) -> Vec<&'static str> {
    let first: &[&str] = match entry.accepts().first() {
        Some(Dtypes::Boolean) => &["f"],
        Some(Dtypes::String) => &["s"],
        Some(Dtypes::Binary) => &["bn"],
        Some(Dtypes::Datetime) => &["ts"],
        Some(Dtypes::Date) => &["d"],
        Some(Dtypes::Time) => &["tm"],
        Some(Dtypes::Duration) => &["dur"],
        Some(Dtypes::Temporal) => &["ts", "d", "tm", "dur"],
        _ => &[],
    };
    first
        .iter()
        .chain(RECEIVERS.iter())
        .copied()
        .fold(Vec::new(), |mut found, name| {
            if !found.contains(&name) {
                found.push(name);
            }
            found
        })
}

/// What was found of one parameter.
#[derive(Debug)]
enum Found {
    BothAllow,
    BothRefuseTheWindow,
    Disagrees(String),
    /// The call of a scalar does not execute in Polars with any receiver and filler tried, or
    /// cannot be built, so the taken value was not asked.
    Unbuildable(String),
    /// The call of a scalar executes, and the taken value gives another refusal than the window's,
    /// in Polars or in the walk.
    TakenRefusedOtherwise {
        walk: String,
        polars: String,
    },
}

/// What was found of one parameter in a window, and as the fill of a `shift`. Polars reads that
/// fill as a scalar, which it must be able to tell before execution.
struct Checked {
    window: Found,
    fill: Found,
}

fn check(
    entry: &'static Entry,
    tested: &Parameter,
    frame: &DataFrame,
    strategy: Option<&str>,
    rows: bool,
) -> Checked {
    // A form the catalogue omits is refused whatever it is given, so a value taken of a scalar
    // cannot be asked of it: the call of a scalar is not one the walk allows. The test of the
    // omitted forms asks the walk for it.
    if dageist_catalog::omitted_forms()
        .iter()
        .any(|form| form.entry() == entry.id().as_str() && form.parameter() == tested.name())
    {
        let why = "its form for a value of one dtype is omitted: the walk refuses it".to_owned();
        return Checked {
            window: Found::Unbuildable(why.clone()),
            fill: Found::Unbuildable(why),
        };
    }
    let is_a_root = entry.applies() == Applies::Function;
    let mut why = String::from("no receiver and filler gave a call that Polars runs");
    let receivers: Vec<Option<&str>> = if is_a_root {
        vec![None]
    } else {
        receivers_of(entry).into_iter().map(Some).collect()
    };
    for receiver in receivers {
        let receiver_dtype = receiver
            .and_then(|name| frame.schema().get(name).cloned())
            .unwrap_or(DataType::Int64);
        // The business-day calls take a date and a list of dates, and the calls that count or
        // make a range between two dates take a date, which no other column of the sample that a
        // filler tries is: the fillers of the other calls stay as they were.
        let takes_dates = entry
            .parameters()
            .iter()
            .any(|parameter| parameter.name() == "holidays")
            || matches!(
                entry.id().as_str(),
                "polars.date_diff" | "polars.date_ranges" | "polars.datetime_ranges"
            );
        let dates: &[Option<&str>] = if takes_dates {
            &[Some("d"), Some("dl")]
        } else {
            &[]
        };
        for filler_column in [
            receiver,
            Some("a"),
            None,
            Some("f"),
            Some("s"),
            Some("dur"),
            Some("tm"),
        ]
        .into_iter()
        .chain(dates.iter().copied())
        {
            let filler = scalar(filler_column);
            // The call of a scalar given `given` for the parameter, windowed or not.
            let make = |given: &Expression, windowed: bool| -> Option<Expression> {
                let given_arguments = arguments(entry, tested, given, &filler, &receiver_dtype)?;
                let called = checked_call(entry, given_arguments).ok()?;
                // The rows of the receiver, which a sort ranks by the key, in the window where the
                // cell asks for them; the fill of a shift is a scalar, and so is the receiver of
                // the call that is its fill.
                let mut methods = if is_a_root || (windowed && rows) {
                    Vec::new()
                } else {
                    vec![call("Expr.first", Vec::new())]
                };
                let root = if is_a_root {
                    Root::Call(called)
                } else {
                    methods.push(called);
                    Root::Call(column(receiver?))
                };
                if windowed {
                    methods.push(over(strategy));
                }
                checked_expression(root, methods).ok()
            };
            let build =
                |given: &Expression| -> Option<Document> { make(given, true).map(document_of) };
            // The call of a scalar, with the call given `given` as the fill of its own shift.
            let as_a_fill = |given: &Expression| -> Option<Document> {
                let control = make(&filler, false)?;
                let mut methods = control.methods().to_vec();
                methods.push(
                    checked_call(
                        function("Expr.shift"),
                        vec![
                            (
                                "n",
                                Value::Expression(expression_from(integer_literal(1), Vec::new())),
                            ),
                            ("fill_value", Value::Expression(make(given, false)?)),
                        ],
                    )
                    .ok()?,
                );
                checked_expression(control.root().clone(), methods)
                    .ok()
                    .map(document_of)
            };
            let Some(control) = build(&filler) else {
                why = "the arguments of the call could not be built".to_owned();
                continue;
            };
            let fill = scalar_found(&as_a_fill, &filler, &taken(&filler), frame);
            match polars_says(&control, frame) {
                Said::Accepts => {}
                Said::Other(text) => {
                    why = text;
                    continue;
                }
                Said::RefusesTheWindow => {
                    why = "Polars refuses the window of the call of a scalar".to_owned();
                    continue;
                }
            }
            if walk_says(&control, frame) != Said::Accepts {
                return Checked {
                    window: Found::Disagrees(format!(
                        "the walk refuses the call of a scalar {receiver:?} {filler_column:?}: {:?}",
                        walk_says(&control, frame)
                    )),
                    fill,
                };
            }
            let Some(taken_document) = build(&taken(&filler)) else {
                return Checked {
                    window: Found::Unbuildable("the taken value could not be given".to_owned()),
                    fill,
                };
            };
            let (polars, walk) = (
                polars_says(&taken_document, frame),
                walk_says(&taken_document, frame),
            );
            let window = match (&polars, &walk) {
                // Both refuse it, by another reason than the window's, which the walk names.
                (Said::Other(polars), Said::Other(walk)) => Found::TakenRefusedOtherwise {
                    walk: walk.clone(),
                    polars: polars.clone(),
                },
                (Said::Accepts, Said::Accepts) => Found::BothAllow,
                (Said::RefusesTheWindow, Said::RefusesTheWindow) => Found::BothRefuseTheWindow,
                _ => Found::Disagrees(format!(
                    "Polars {polars:?} and the walk {walk:?}, with {receiver:?} and {filler_column:?}"
                )),
            };
            return Checked { window, fill };
        }
    }
    Checked {
        window: Found::Unbuildable(why.clone()),
        fill: Found::Unbuildable(why),
    }
}

/// The value of one `shift`'s fill: the call of a scalar given one that a method took of a scalar
/// for its fill, which Polars refuses, as scalar or not; Polars and the walk must say the same.
fn scalar_found(
    as_a_fill: &dyn Fn(&Expression) -> Option<Document>,
    filler: &Expression,
    taken: &Expression,
    frame: &DataFrame,
) -> Found {
    let Some(control) = as_a_fill(filler) else {
        return Found::Unbuildable("the call could not be given as a fill".to_owned());
    };
    match polars_says(&control, frame) {
        Said::Accepts => {}
        Said::Other(text) => return Found::Unbuildable(text),
        Said::RefusesTheWindow => return Found::Unbuildable("a window".to_owned()),
    }
    if walk_says(&control, frame) != Said::Accepts {
        // The tables measure a fill by the integer 1 of the dtype it fills, which a list is not.
        return Found::Unbuildable(format!(
            "the walk refuses the call of a scalar as a fill: {:?}",
            walk_says(&control, frame)
        ));
    }
    let Some(document) = as_a_fill(taken) else {
        return Found::Unbuildable("the taken value could not be given".to_owned());
    };
    let (polars, walk) = (polars_says(&document, frame), walk_says(&document, frame));
    match (&polars, &walk) {
        (Said::Accepts, Said::Accepts) => Found::BothAllow,
        (Said::Other(polars), Said::Other(walk)) => Found::TakenRefusedOtherwise {
            walk: walk.clone(),
            polars: polars.clone(),
        },
        _ => Found::Disagrees(format!("Polars {polars:?} and the walk {walk:?}")),
    }
}

/// The original control experiment distinguishes a refusal caused by the window from another
/// refusal that prevents the window from being evaluated.
#[derive(Clone, Debug)]
enum Verdict {
    Allows,
    Refuses,
    OtherWindowRefusal(String),
    Unavailable(String),
    Disagrees(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum VerdictKind {
    Allows,
    Refuses,
    OtherWindowRefusal,
    Unavailable,
    Disagrees,
}

impl dageist_fuzz::grid::Kind for VerdictKind {
    const ALL: &'static [Self] = &[
        Self::Allows,
        Self::Refuses,
        Self::OtherWindowRefusal,
        Self::Unavailable,
        Self::Disagrees,
    ];

    fn words(self) -> &'static str {
        match self {
            Self::Allows => "both allow",
            Self::Refuses => "both refuse",
            Self::OtherWindowRefusal => "both refuse before judging the window",
            Self::Unavailable => "no compatible control",
            Self::Disagrees => "the results differ from the contract",
        }
    }

    fn is_agreed(self) -> bool {
        matches!(self, Self::Allows | Self::Refuses)
    }

    fn is_judged(self) -> bool {
        matches!(self, Self::Allows | Self::Refuses | Self::Disagrees)
    }
}

impl dageist_fuzz::grid::Outcome for Verdict {
    type Kind = VerdictKind;

    fn kind(&self) -> Self::Kind {
        match self {
            Self::Allows => VerdictKind::Allows,
            Self::Refuses => VerdictKind::Refuses,
            Self::OtherWindowRefusal(_) => VerdictKind::OtherWindowRefusal,
            Self::Unavailable(_) => VerdictKind::Unavailable,
            Self::Disagrees(_) => VerdictKind::Disagrees,
        }
    }

    fn said(&self) -> String {
        match self {
            Self::Allows | Self::Refuses => String::new(),
            Self::OtherWindowRefusal(reason)
            | Self::Unavailable(reason)
            | Self::Disagrees(reason) => reason.clone(),
        }
    }
}

/// Why a parameter of a method of the lists and the arrays is no cell of a grid whose receiver is a
/// column of the sample's, which is neither.
fn left_out_as_nested(param: &Param) -> Option<String> {
    axes::takes_only_nested(param.entry).then(|| {
        "its receiver is a list or an array, which the sample's columns are not: the grids of the \
         list and array methods that take a value give each of its parameters"
            .to_owned()
    })
}

/// Why the patterns of a string method that matches many of them at once, and what `replace_many`
/// replaces them by, are no cell of a grid that gives a parameter a value taken of a scalar: each
/// is a list of strings, which no value of the sample is, whether it is the one list for the whole
/// column that `contains_any` and `replace_many` take or also, as `extract_many` and `find_many`
/// take it, a list for each row, and Polars refuses a single string.
fn left_out_as_a_list_of_strings(param: &Param) -> Option<String> {
    matches!(
        (param.method(), param.parameter.name()),
        (
            "Expr.str.contains_any"
                | "Expr.str.extract_many"
                | "Expr.str.find_many"
                | "Expr.str.replace_many"
                | "Expr.bin.find_many",
            "patterns"
        ) | ("Expr.str.replace_many", "replace_with")
    )
    .then(|| {
        "it is a list of strings, which no value of the sample is: one list for the whole column \
         in `contains_any` and `replace_many`, and in `extract_many` and `find_many` a list for \
         each row as well; the grids of the methods that match many patterns give each of its \
         forms"
            .to_owned()
    })
}

fn parameters() -> Choices<Param> {
    let methods = axes::expression_parameters("parameter")
        .keep_unless(|_, param| left_out_as_nested(param))
        .keep_unless(|_, param| left_out_as_a_list_of_strings(param));
    let functions = axes::entries("function", Applies::Function);
    let roots = functions.iter().flat_map(|(_, &entry)| {
        entry
            .parameters()
            .iter()
            .filter(|parameter| matches!(parameter.kind(), Kind::Expression(_)))
            .map(|parameter| Param { entry, parameter })
            .map(|param| (param.label(), param))
    });
    methods.and(Choices::of("parameter", roots))
}

fn eligible_parameters() -> Choices<Param> {
    let parameters = parameters().keep_unless(|_, param| {
        (param.method() == "Expr.over")
            .then(|| "the outer window holds the call under test".to_owned())
    });
    // This count includes the methods whose own counting makes the argument's result length
    // immaterial.
    assert!(
        parameters.len() > 90,
        "only {} parameters",
        parameters.len()
    );
    parameters.keep_unless(|_, param| {
        Counting::of(param.entry, &[]).is_some().then(|| {
            "the method itself takes a count, so its control already cannot be a window input"
                .to_owned()
        })
    })
}

#[derive(Default)]
struct ParameterPoint {
    parameter: Option<Param>,
}

#[derive(Default)]
struct StrategyPoint {
    parameter: Option<Param>,
    strategy: Option<&'static str>,
    rows: bool,
}

fn parameter_grid(name: &'static str, parameters: Choices<Param>) -> Grid<ParameterPoint> {
    Grid::<ParameterPoint>::new(name).axis(parameters, |point, parameter| {
        point.parameter = Some(*parameter);
    })
}

fn omitted_membership() -> Known<VerdictKind> {
    Known::new(
        VerdictKind::Unavailable,
        Pattern::new().is("parameter", "Expr.is_in(other)"),
        "the catalogue omits the deprecated membership form with the same nesting on both sides",
    )
    .saying("its form for a value of one dtype is omitted")
}

/// These scalar parameters reject the taken value before the window determines the result.
const OTHER_WINDOW_REFUSALS: [&str; 7] = [
    "Expr.approx_quantile(quantile)",
    "Expr.diff(n)",
    "Expr.index_of(element)",
    "Expr.pct_change(n)",
    "Expr.quantile(quantile)",
    "Expr.shift(fill_value)",
    "Expr.shift(n)",
];

fn window_known() -> Vec<Known<VerdictKind>> {
    let mut known = vec![omitted_membership()];
    known.extend(OTHER_WINDOW_REFUSALS.map(|parameter| {
        Known::new(
            VerdictKind::OtherWindowRefusal,
            Pattern::new().is("parameter", parameter),
            "the call itself needs a scalar and refuses head(1) before the window is evaluated",
        )
        .saying("walk: parameter-takes-one-value;")
    }));
    known.push(known_no_key_to_follow());
    known.push(known_no_filler_for_the_holidays());
    known.push(known_no_string_to_read());
    known.push(
        Known::new(
            VerdictKind::Disagrees,
            Pattern::new().is("parameter", "Expr.get(index)"),
            "the grid gives the index `get` reads the string of a column, which Polars refuses as \
             no integer at execution, whatever the walk says of the window: the grids of \
             `value_reads.rs` cross every form of the index",
        )
        .saying("expected integers as index"),
    );
    known.push(
        Known::new(
            VerdictKind::Disagrees,
            Pattern::new().one_of(
                "parameter",
                [
                    "polars.corr(a)",
                    "polars.corr(b)",
                    "polars.cov(a)",
                    "polars.cov(b)",
                ],
            ),
            "the correlation and the covariance of a value beside a value that head took of one \
             are one value per group, which Polars allows a window over where the values are as \
             many as one another, which the data decide; the walk refuses the window over a value \
             taken of a scalar wherever it is met, so it is stricter than Polars by design",
        )
        .saying("Polars Accepts and the walk RefusesTheWindow"),
    );
    known.push(
        Known::new(
            VerdictKind::Disagrees,
            Pattern::new().is("parameter", "Expr.dt.round(every)"),
            "Where the duration of a round is not a string literal, Polars reads it at execution. \
             It divides by the duration in the time unit of a naive Datetime or one in UTC. So the \
             walk refuses it there, as it refuses the column that the window takes the first value \
             of. This is stricter by design, because the walk cannot tell whether that value is a \
             zero duration in the time unit",
        )
        .saying("duration-is-valid"),
    );
    known
}

/// The holidays of a business-day call that also needs a number of days or a start and an end,
/// whose control the grid cannot build. The control gives every other expression parameter the
/// scalar that it gives the parameter under test. One scalar cannot be a list of dates and also a
/// number of days or a date. The holidays of `is_business_day`, whose receiver is no parameter, are
/// held.
fn known_no_filler_for_the_holidays() -> Known<VerdictKind> {
    Known::new(
        VerdictKind::Unavailable,
        Pattern::new().one_of(
            "parameter",
            [
                "Expr.dt.add_business_days(holidays)",
                "polars.business_day_count(holidays)",
            ],
        ),
        "the call needs a number of days, or a start and an end. The control gives them the same \
         scalar as the holidays. A scalar of the sample cannot be a list of dates and also an \
         integer or a date. The grids of the business-day calls hold the holidays beside every \
         class",
    )
}

/// The key of a rolling method that follows a column, which the control the grid builds cannot
/// give: the values of its sample are numeric and its keys are a scalar or the last of its
/// columns tried.
fn known_no_key_to_follow() -> Known<VerdictKind> {
    Known::new(
        VerdictKind::Unavailable,
        Pattern::new().one_of(
            "parameter",
            [
                "Expr.rolling_std_by(by)",
                "Expr.rolling_sum_by(by)",
                "Expr.rolling_var_by(by)",
            ],
        ),
        "no pair of the sample's columns gives a call of a scalar that Polars accepts: the values \
         it follows are numerics, and the last key tried is a Time, which a key cannot be; the \
         grids of the rolling methods hold the keys",
    )
    .saying("`by` argument of dtype `time` is not supported")
}

/// The base of `str.to_integer`, whose receiver the control cannot give.
fn known_no_string_to_read() -> Known<VerdictKind> {
    Known::new(
        VerdictKind::Unavailable,
        Pattern::new().is("parameter", "Expr.str.to_integer(base)"),
        "the control reads the string of the column the window partitions by, `k`: the call makes \
         an integer of it under the name of the column, and Polars then refuses it as the string \
         key of the window, so the grid has no call of a scalar to take the base of; the grid of \
         the bases holds the base of to_integer",
    )
    .saying("invalid series dtype: expected `String`")
}

fn window_verdict(found: Found) -> Verdict {
    match found {
        Found::BothAllow => Verdict::Allows,
        Found::BothRefuseTheWindow => Verdict::Refuses,
        Found::TakenRefusedOtherwise { walk, polars } => {
            Verdict::OtherWindowRefusal(format!("walk: {walk}; Polars: {polars}"))
        }
        Found::Unbuildable(reason) => Verdict::Unavailable(reason),
        Found::Disagrees(reason) => Verdict::Disagrees(reason),
    }
}

/// The parameters whose value is no part of the result of the call, so that the result stays the
/// scalar that a shift fill requires: what a replacement lists, the key that `min_by` and `max_by`
/// pick by, the values `dot` multiplies and those the correlation and the covariance reduce.
const SCALAR_EXCEPTIONS: [&str; 11] = [
    "Expr.min_by(by)",
    "Expr.max_by(by)",
    "Expr.dot(other)",
    "polars.corr(a)",
    "polars.corr(b)",
    "polars.cov(a)",
    "polars.cov(b)",
    "Expr.replace(old)",
    "Expr.replace(new)",
    "Expr.replace_strict(old)",
    "Expr.replace_strict(new)",
];

fn fill_known() -> Vec<Known<VerdictKind>> {
    let mut known = vec![omitted_membership()];
    known.push(
        Known::new(
            VerdictKind::Unavailable,
            Pattern::new().is("parameter", "Expr.get(index)"),
            "the control fills the index `get` reads with the string of a column, which Polars \
             refuses as no integer at execution, so the grid has no call of a scalar to take the \
             index of: the grids of `value_reads.rs` cross every form of the index",
        )
        .saying("expected integers as index"),
    );
    known.extend(
        [
            (
                "Expr.str.split(by)",
                "the call produces a list, and the control of filling a list with that list is refused by the walk",
            ),
            (
                "Expr.list.concat(other)",
                "the call produces a list, and the control of filling a list with that list is refused by the walk",
            ),
            (
                "Expr.str.split_exact(by)",
                "the call produces a struct, and the walk refuses the control at the struct fill",
            ),
            (
                "Expr.str.splitn(by)",
                "the call produces a struct, and the walk refuses the control at the struct fill",
            ),
            (
                "Expr.repeat_by(by)",
                "the call produces a list, and the control of filling a list with that list is refused by the walk",
            ),
            (
                "polars.struct(exprs)",
                "the call produces a struct, and the walk refuses the control at the struct fill",
            ),
            (
                "polars.cum_sum_horizontal(exprs)",
                "the call produces a struct, and the walk refuses the control at the struct fill",
            ),
        ]
        .map(|(parameter, reason)| {
            Known::new(
                VerdictKind::Unavailable,
                Pattern::new().is("parameter", parameter),
                reason,
            )
            .saying("the walk refuses the call of a scalar as a fill")
        }),
    );
    known.push(
        Known::new(
            VerdictKind::Unavailable,
            Pattern::new().one_of(
                "parameter",
                [
                    "polars.date_ranges(end)",
                    "polars.date_ranges(start)",
                    "polars.datetime_ranges(end)",
                    "polars.datetime_ranges(start)",
                    "polars.int_ranges(end)",
                    "polars.int_ranges(start)",
                    "polars.int_ranges(step)",
                    "polars.linear_spaces(end)",
                    "polars.linear_spaces(num_samples)",
                    "polars.linear_spaces(start)",
                    "polars.time_ranges(end)",
                    "polars.time_ranges(start)",
                ],
            ),
            "the call produces a list, and the control of filling a list with that list is \
             refused by the walk",
        )
        .saying("the walk refuses the call of a scalar as a fill"),
    );
    known.push(
        Known::new(
            VerdictKind::Disagrees,
            Pattern::new().one_of(
                "parameter",
                [
                    "polars.all_horizontal(exprs)",
                    "polars.any_horizontal(exprs)",
                    "polars.coalesce(exprs)",
                    "polars.arctan2(x)",
                    "polars.arctan2(y)",
                    "polars.coalesce(more_exprs)",
                    "polars.concat_list(exprs)",
                    "polars.concat_list(more_exprs)",
                    "polars.list(exprs)",
                    "polars.list(more_exprs)",
                    "polars.concat_str(exprs)",
                    "polars.concat_str(more_exprs)",
                    "polars.max_horizontal(exprs)",
                    "polars.mean_horizontal(exprs)",
                    "polars.min_horizontal(exprs)",
                    "polars.rolling_corr(a)",
                    "polars.rolling_corr(b)",
                    "polars.rolling_cov(a)",
                    "polars.rolling_cov(b)",
                    "polars.sum_horizontal(exprs)",
                ],
            ),
            "the filler of the call is a numeric literal without an explicit dtype. A function \
             that coerces its expressions leaves it without a class and a result length that the \
             walk counts on. So the walk misses that the value taken of it is not a scalar for the \
             fill of a shift, which Polars refuses (#227)",
        )
        .saying("must be a scalar value"),
    );
    known.push(
        Known::new(
            VerdictKind::Unavailable,
            Pattern::new().one_of(
                "parameter",
                ["polars.concat_arr(exprs)", "polars.concat_arr(more_exprs)"],
            ),
            "the call gives an array, and Polars cannot fill a shift of an array, so no control of \
             the call as a fill executes",
        )
        .saying("`shift_and_fill` operation not supported"),
    );
    known.push(
        Known::new(
            VerdictKind::Unavailable,
            Pattern::new().one_of(
                "parameter",
                [
                    "polars.arg_sort_by(exprs)",
                    "polars.arg_sort_by(more_exprs)",
                ],
            ),
            "the call gives an index for each row of the table, which Polars refuses as the fill \
             of a shift for it is no scalar, so no control of the call as a fill executes",
        )
        .saying("'fill_value' must be a scalar value"),
    );
    known.push(known_no_key_to_follow());
    known.push(known_no_filler_for_the_holidays());
    known.push(known_no_string_to_read());
    known.push(
        Known::new(
            VerdictKind::Unavailable,
            Pattern::new().is("parameter", "Expr.dt.round(every)"),
            "the duration of a round that is not a string literal is read at execution, and Polars \
             divides by it in the time unit of a naive Datetime or one in UTC, so the walk refuses \
             it there, whatever stands in the shift's fill",
        )
        .saying("duration-is-valid"),
    );
    known
}

fn fill_verdict(found: Found, parameter: &str) -> Verdict {
    let scalar = SCALAR_EXCEPTIONS.contains(&parameter);
    match found {
        Found::BothAllow if scalar => Verdict::Allows,
        Found::BothAllow => {
            Verdict::Disagrees("both allow a fill whose value was taken".to_owned())
        }
        Found::TakenRefusedOtherwise { .. } if !scalar => Verdict::Refuses,
        Found::TakenRefusedOtherwise { walk, polars } => Verdict::Disagrees(format!(
            "both refuse a scalar fill: walk: {walk}; Polars: {polars}"
        )),
        Found::BothRefuseTheWindow => Verdict::Disagrees("the fill probe has no window".to_owned()),
        Found::Unbuildable(reason) => Verdict::Unavailable(reason),
        Found::Disagrees(reason) => Verdict::Disagrees(reason),
    }
}

#[test]
fn a_window_and_a_shift_fill_judge_taken_values_for_each_parameter_as_polars_does() {
    let frame = sample();
    let parameters = eligible_parameters();
    parameter_grid("taken-window", parameters.clone())
        .judge(|point| {
            let param = point.parameter.expect("a parameter");
            let checked = check(param.entry, param.parameter, &frame, None, false);
            Judged::new(window_verdict(checked.window)).second_judge(parity::unwired())
        })
        .assert_agree(&window_known(), 87);
    parameter_grid("taken-shift-fill", parameters)
        .judge(|point| {
            let param = point.parameter.expect("a parameter");
            let checked = check(param.entry, param.parameter, &frame, None, false);
            Judged::new(fill_verdict(checked.fill, &param.label())).second_judge(parity::unwired())
        })
        .assert_agree(&fill_known(), 88);
}

/// The keys that rank the rows of a table: those of a sort of the rows, where the receiver is the
/// rows or a scalar of them, and the indices that the rows take, which a window over a group never
/// has as a scalar.
fn ranking_keys() -> Choices<(Param, bool)> {
    let eligible = eligible_parameters();
    let mut keys = Vec::new();
    for (label, param) in eligible.iter() {
        if is_a_sort_key(param.entry, param.parameter) {
            keys.push((format!("{label} of a scalar"), (*param, false)));
            keys.push((format!("{label} of the rows"), (*param, true)));
        } else if param.method() == "polars.arg_sort_by"
            && matches!(param.parameter.name(), "exprs" | "more_exprs")
        {
            keys.push((label.to_owned(), (*param, false)));
        }
    }
    assert_eq!(keys.len(), 6, "the keys that rank rows: {}", keys.len());
    Choices::of("key", keys)
}

/// The three ways a window gives a value for a group: one value per row, the group's values in a
/// list for each row, and the rows of a group in turn.
fn mapping_strategies() -> Choices<&'static str> {
    Choices::of(
        "strategy",
        dageist_catalog::choices::MAPPING_STRATEGY
            .iter()
            .map(|word| (*word, *word)),
    )
}

/// A key that a method took of a scalar ranks no rows in a window over a group, whatever way the
/// window gives its values: the sort of the rows and the indices they take are refused by Polars
/// there, and the walk must say the same. The sort of a scalar by it is one value, which every way
/// a window gives its values takes.
#[test]
fn a_window_refuses_a_ranking_key_taken_of_a_scalar_under_every_mapping_strategy() {
    let frame = sample();
    Grid::<StrategyPoint>::new("taken-strategies")
        .axis(ranking_keys(), |point, (parameter, rows)| {
            point.parameter = Some(*parameter);
            point.rows = *rows;
        })
        .axis(mapping_strategies(), |point, strategy| {
            point.strategy = Some(strategy);
        })
        .judge(|point| {
            let param = point.parameter.expect("a parameter");
            let strategy = point.strategy.expect("a mapping strategy");
            let checked = check(
                param.entry,
                param.parameter,
                &frame,
                Some(strategy),
                point.rows,
            );
            // The rows ranked by a key that was taken of a scalar, and the indices they take, are
            // refused. A scalar of the receiver, sorted by that key, stays one value, which a
            // window takes.
            let refused = point.rows || param.method() == "polars.arg_sort_by";
            let verdict = match (refused, checked.window) {
                (true, Found::BothRefuseTheWindow) => Verdict::Refuses,
                (false, Found::BothAllow) => Verdict::Allows,
                (_, Found::Disagrees(reason)) => Verdict::Disagrees(reason),
                (_, other) => Verdict::Disagrees(format!(
                    "expected {}, found {other:?}",
                    if refused {
                        "a refusal of the window"
                    } else {
                        "both to allow"
                    }
                )),
            };
            Judged::new(verdict).second_judge(parity::unwired())
        })
        .assert_agree(&[], 18);
}

/// How many values the argument gives, including one value whose result length is known only on
/// the rows.
#[derive(Clone, Copy, Debug)]
enum ArgumentForm {
    One,
    Taken,
    Count,
    Rows,
}

impl ArgumentForm {
    fn expression(self, name: &str) -> Expression {
        match self {
            Self::One => scalar(Some(name)),
            Self::Taken => taken(&scalar(Some(name))),
            Self::Count => expression_from(
                column(name),
                vec![call(
                    "Expr.head",
                    vec![(
                        "n",
                        Value::Expression(expression_from(integer_literal(2), Vec::new())),
                    )],
                )],
            ),
            Self::Rows => expression_from(column(name), Vec::new()),
        }
    }
}

#[derive(Default)]
struct ScalarPoint {
    parameter: Option<Param>,
    form: Option<ArgumentForm>,
    windowed: bool,
}

fn scalar_verdict(point: &ScalarPoint, frame: &DataFrame) -> Verdict {
    let param = point.parameter.expect("a parameter");
    let form = point.form.expect("an argument form");
    let name = if param.name() == "quantile" { "q" } else { "a" };
    let given = form.expression(name);
    let mut methods = vec![call("Expr.first", Vec::new())];
    let mut arguments = vec![(param.name(), Value::Expression(given))];
    if param.method() == "Expr.slice" && param.name() == "length" {
        arguments.push((
            "offset",
            Value::Expression(expression_from(integer_literal(0), Vec::new())),
        ));
    }
    // The key that ranks the values of `top_k_by` and `bottom_k_by`, whose count is tested.
    if matches!(param.method(), "Expr.top_k_by" | "Expr.bottom_k_by") && param.name() == "k" {
        arguments.push((
            "by",
            Value::List(vec![Value::Expression(expression_from(
                column("a"),
                Vec::new(),
            ))]),
        ));
    }
    // The other of the two parameters `extend_constant` needs: the value, or how many times.
    if param.method() == "Expr.extend_constant" {
        let other = if param.name() == "n" { "value" } else { "n" };
        arguments.push((
            other,
            Value::Expression(expression_from(integer_literal(1), Vec::new())),
        ));
    }
    methods.push(checked_call(param.entry, arguments).expect("the call"));
    if point.windowed {
        methods.push(over(None));
    }
    let document = document_of(expression_from(column("a"), methods));
    let (polars, walk) = (polars_says(&document, frame), walk_says(&document, frame));
    // These calls themselves take a count. A window refuses them even given a scalar.
    let takes_a_count = matches!(
        param.method(),
        "Expr.top_k"
            | "Expr.bottom_k"
            | "Expr.slice"
            | "Expr.top_k_by"
            | "Expr.bottom_k_by"
            | "Expr.extend_constant"
    );
    let refused = !matches!(form, ArgumentForm::One) || (point.windowed && takes_a_count);
    match (polars == Said::Accepts, walk == Said::Accepts, refused) {
        (true, true, false) => Verdict::Allows,
        (false, false, true) => Verdict::Refuses,
        _ => Verdict::Disagrees(format!(
            "Polars {polars:?}, the walk {walk:?}, expected {}",
            if refused { "a refusal" } else { "no refusal" }
        )),
    }
}

#[test]
fn a_parameter_that_polars_reads_as_a_scalar_is_given_one_as_polars_asks_in_a_select_and_a_window()
{
    let frame = sample();
    let parameters = axes::expression_parameters("parameter").keep_unless(|_, param| {
        if let Some(reason) = left_out_as_nested(param) {
            return Some(reason);
        }
        if let Some(reason) = left_out_as_a_list_of_strings(param) {
            return Some(reason);
        }
        param
            .parameter
            .scalar_form()
            .is_none()
            .then(|| "the parameter is not declared to take one scalar value".to_owned())
    });
    let forms = Choices::of(
        "argument",
        [
            ("a scalar", ArgumentForm::One),
            ("a value taken of a scalar", ArgumentForm::Taken),
            ("a count", ArgumentForm::Count),
            ("the rows", ArgumentForm::Rows),
        ],
    );
    let contexts = Choices::of("context", [("select", false), ("window", true)]);
    Grid::<ScalarPoint>::new("taken-scalar-parameters")
        .axis(parameters, |point, parameter| {
            point.parameter = Some(*parameter)
        })
        .axis(forms, |point, form| point.form = Some(*form))
        .axis(contexts, |point, windowed| point.windowed = *windowed)
        .judge(|point| Judged::new(scalar_verdict(point, &frame)).second_judge(parity::unwired()))
        .assert_agree(
            &[Known::new(
                VerdictKind::Disagrees,
                Pattern::new().is("parameter", "Expr.get(index)"),
                "the grid gives the index the first value of a column of the sample, which is out \
                 of bounds of the scalar that `get` reads, so Polars refuses it at execution: the \
                 data decide, as for the index of `gather`",
            )
            .saying("out of bounds"),
            Known::new(
                VerdictKind::Disagrees,
                Pattern::new()
                    .one_of("parameter", ["Expr.sample(n)", "Expr.sample(fraction)"])
                    .is("argument", "a scalar")
                    .is("context", "window"),
                "the grid gives the count the first value of a column, a scalar. In a window over \
                 the groups of the sample's rows, that count asks for a larger sample than a group \
                 holds, so Polars refuses it at execution: the rows of each group decide",
            )
            .saying("cannot take a larger sample than the total population")],
            80,
        );
}
