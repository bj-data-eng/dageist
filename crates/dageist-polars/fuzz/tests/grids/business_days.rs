//! The grids of this file hold `Expr.dt.add_business_days`, `Expr.dt.is_business_day` and
//! `polars.business_day_count` to Polars. They check that the walk and Polars both allow or both
//! refuse the step of each cell.
//!
//! The three take a week mask, seven Booleans that Python takes as a sequence of that length, and
//! holidays, which Python makes of an iterable of dates a series of the dtype `List(Date)` and
//! takes of an expression as it is: Polars refuses an expression of another dtype at schema
//! resolution, whatever the values are. The grids cross:
//!
//! - each entry with every class of column as the receiver, as `start` and `end` of a count,
//!   `add_business_days` with each `roll`, which the other two have no parameter of, and in every
//!   context;
//! - `start` and `end` of a count as many values as the rows, a scalar of the column and two values
//!   of it, each beside each;
//! - the number of days `n` of every form an expression parameter takes: a column of every class, a
//!   scalar, the first row, a literal of every class, a null with an explicit dtype and a numeric
//!   literal without an explicit dtype;
//! - the week masks at their edges, all off and all on, and every one that is not seven Booleans,
//!   with a Boolean that is unset;
//! - the holidays, omitted, as a list literal of dates, a list literal of every inner dtype and of
//!   every class, empty and all null, and an expression of every dtype of the world, imploded or
//!   not, and of every class in every form: a scalar, the first row, a literal, a null with an
//!   explicit dtype and a numeric literal without an explicit dtype, beside a receiver of every
//!   form too, so that what Polars refuses of the holidays is held whatever the receiver is.
//!
//! The rows decide a date that is no business day where `roll` is `raise`, a null among the
//! holidays and a date out of the range of `Date`; a cell the rows decide is a line of its own.

use dageist_catalog::allowed::Representative;
use dageist_fuzz::grid::{Choices, Grid, Known, Outcome, Pattern};
use dageist_polars_fuzz::doc::{
    self, boolean, call, column, expression_from, integer_literal, many,
};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Question};
use dageist_polars_fuzz::lists::{self, Listed};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{DataFrame, df};
use serde_json::{Map, Value, json};

use super::rolling::{ExpressionContext, Form, NO_CLASS, given, known_unbuildable, select};

/// Which of the three entries a cell asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    /// `Expr.dt.add_business_days`.
    Add,
    /// `Expr.dt.is_business_day`.
    Is,
    /// `polars.business_day_count`.
    Count,
}

impl Which {
    const fn id(self) -> &'static str {
        match self {
            Self::Add => "Expr.dt.add_business_days",
            Self::Is => "Expr.dt.is_business_day",
            Self::Count => "polars.business_day_count",
        }
    }

    fn axis() -> Choices<Self> {
        Choices::of(
            "entry",
            [
                ("add_business_days", Self::Add),
                ("is_business_day", Self::Is),
                ("business_day_count", Self::Count),
            ],
        )
    }
}

/// A week mask: the Booleans, each true, false or unset.
#[derive(Debug, Clone, PartialEq)]
struct Mask(Vec<Option<bool>>);

impl Mask {
    fn json(&self) -> Value {
        many(
            self.0
                .iter()
                .map(|set| match set {
                    Some(set) => boolean(*set),
                    None => json!({ "boolean": null }),
                })
                .collect(),
        )
    }
}

/// The week masks a cell is given, `None` for one omitted: Python's default, every week mask at its
/// edges, one of every length from 0 to 9, and masks with a Boolean that is unset.
fn masks() -> Choices<Option<Mask>> {
    let week = |set: bool| Mask(vec![Some(set); 7]);
    let mut axis = Choices::new("week_mask")
        .with("omitted", None)
        .with("all on", Some(week(true)))
        .with("all off", Some(week(false)))
        .with(
            "Monday to Friday",
            Some(Mask(
                (0..7)
                    .map(|day| Some(day < 5))
                    .collect::<Vec<Option<bool>>>(),
            )),
        );
    for day in 0..7 {
        axis = axis
            .with(
                format!("day {day} only"),
                Some(Mask((0..7).map(|at| Some(at == day)).collect())),
            )
            .with(
                format!("day {day} off"),
                Some(Mask((0..7).map(|at| Some(at != day)).collect())),
            );
    }
    for length in [0_usize, 1, 6, 8, 9] {
        axis = axis.with(
            format!("{length} Booleans on"),
            Some(Mask(vec![Some(true); length])),
        );
    }
    for at in [0_usize, 6] {
        let mut booleans = vec![Some(true); 7];
        booleans[at] = None;
        axis = axis.with(format!("Boolean {at} unset"), Some(Mask(booleans)));
    }
    axis
}

/// The values of `roll`, `None` for the default.
fn rolls() -> Choices<Option<&'static str>> {
    Choices::of(
        "roll",
        [
            ("omitted", None),
            ("raise", Some("raise")),
            ("forward", Some("forward")),
            ("backward", Some("backward")),
        ],
    )
}

/// How the holidays are given, as the expression, or `Omitted`.
#[derive(Debug, Clone, PartialEq)]
enum Holidays {
    Omitted,
    /// An expression, and the label of the column of the world it reads, where it reads one.
    Expression(Value, Option<String>),
    /// A column of a class given as a scalar, the first row, a literal or a null with its explicit
    /// dtype.
    Form(Column, Form),
    /// A numeric literal without an explicit dtype, whatever its value.
    LiteralWithoutDtype(Written),
}

impl Holidays {
    fn of(value: Value) -> Self {
        Self::Expression(value, None)
    }

    fn of_column(value: Value, label: &str) -> Self {
        Self::Expression(value, Some(label.to_owned()))
    }
}

/// The holidays a cell is given: omitted, a list of a date, a list of every inner dtype and of
/// every class, a null with the explicit dtype of a list of dates, an expression of every dtype of
/// the world, and every form of an expression of every class of it: a scalar, the first row, a
/// literal and a null with an explicit dtype, and a numeric literal without an explicit dtype,
/// integer and float.
fn holidays() -> Choices<Holidays> {
    let mut axis = Choices::new("holidays").with("omitted", Holidays::Omitted);
    let a_date = Listed::of(vec![Written::String("2020-01-06".to_owned())]);
    axis = axis
        .with(
            format!("{} as List(Date)", a_date.label()),
            Holidays::of(a_date.expression(Some("List(Date)"))),
        )
        .with(
            "[] as List(Date)",
            Holidays::of(Listed::of(Vec::new()).expression(Some("List(Date)"))),
        )
        .with(
            "[null] as List(Date)",
            Holidays::of(Listed::of(vec![Written::Null]).expression(Some("List(Date)"))),
        )
        .with(
            "[\"not a date\"] as List(Date)",
            Holidays::of(
                Listed::of(vec![Written::String("not a date".to_owned())])
                    .expression(Some("List(Date)")),
            ),
        )
        .with(
            "a null as List(Date)",
            Holidays::of(Written::Null.expression(Some("List(Date)"))),
        );
    for (label, list) in lists::sequences(2).iter() {
        axis = axis.with(
            format!("a list literal {label}"),
            Holidays::of(list.expression(None)),
        );
    }
    for class in Representative::ALL {
        if let Some((list, word)) = lists::one_of_class(class) {
            axis = axis.with(
                format!("a list literal {} as {word}", list.label()),
                Holidays::of(list.expression(Some(&word))),
            );
        }
    }
    for (label, held) in World::get().columns("holidays").iter() {
        axis = axis
            .with(
                format!("a column of {label}"),
                Holidays::of_column(doc::column(&held.name), &held.label),
            )
            .with(
                format!("a column of {label} imploded"),
                Holidays::of_column(
                    doc::column_then(&held.name, vec![call("Expr.implode", json!({}))]),
                    &held.label,
                ),
            );
    }
    for (label, held) in World::get().classes("holidays").iter() {
        for (form, words) in [
            (Form::Scalar, "a scalar"),
            (Form::FirstRow, "the first row"),
            (Form::Literal, "a literal"),
            (Form::NullWithDtype, "a null"),
        ] {
            axis = axis.with(
                format!("{words} of {label}"),
                Holidays::Form(held.clone(), form),
            );
        }
    }
    axis.with(
        "the literal 1 without an explicit dtype",
        Holidays::LiteralWithoutDtype(Written::Integer(1)),
    )
    .with(
        "the literal 1.5 without an explicit dtype",
        Holidays::LiteralWithoutDtype(Written::Float(1.5)),
    )
}

/// How `n`, the number of days, is given.
#[derive(Debug, Clone)]
enum Days {
    /// A column, a scalar of it, its first row or a literal of its class.
    Of(Column, Form),
    /// A null of the class of the column.
    NullWithDtype(Column),
    /// An integer literal without an explicit dtype.
    IntegerWithoutDtype(i64),
}

fn days() -> Choices<Days> {
    let mut axis = Choices::new("n")
        .with(
            "the literal 1 without an explicit dtype",
            Days::IntegerWithoutDtype(1),
        )
        .with(
            "the literal -1 without an explicit dtype",
            Days::IntegerWithoutDtype(-1),
        );
    for (label, held) in World::get().classes("n").iter() {
        for (form, words) in [
            (Form::Column, "a column"),
            (Form::Scalar, "a scalar"),
            (Form::FirstRow, "the first row"),
            (Form::Literal, "a literal"),
        ] {
            axis = axis.with(format!("{words} of {label}"), Days::Of(held.clone(), form));
        }
        axis = axis.with(
            format!("a null of {label}"),
            Days::NullWithDtype(held.clone()),
        );
    }
    axis
}

fn days_expression(days: &Days) -> Result<Value, String> {
    match days {
        Days::IntegerWithoutDtype(number) => Ok(integer_literal(*number)),
        Days::Of(held, form) => {
            let (root, methods) = given(held, *form, select(), "as the number of days")?;
            Ok(expression_from(root, methods))
        }
        Days::NullWithDtype(held) => {
            let class = held.class.ok_or("the tables have no class of the dtype")?;
            let null = literals::null_of(class)
                .ok_or_else(|| format!("the editor reads no null of {}", held.label))?;
            Ok(null.expression())
        }
    }
}

/// One cell: an entry on a receiver, with the options each is given.
#[derive(Default)]
struct Point {
    which: Option<Which>,
    receiver: Option<Column>,
    /// How the receiver, or `start` of a count, is given: a column where it is `None`.
    receiver_form: Option<Form>,
    end: Option<Column>,
    n: Option<Days>,
    roll: Option<Option<&'static str>>,
    mask: Option<Option<Mask>>,
    holidays: Option<Holidays>,
    expression_context: Option<ExpressionContext>,
    /// The methods that follow `start` and `end` of a count, which say how many values each is.
    start_methods: Vec<Value>,
    end_methods: Vec<Value>,
}

/// The expression the cell asks.
fn expression(point: &Point) -> Result<(Value, Vec<String>), String> {
    let which = point.which.ok_or("no entry")?;
    let receiver = point.receiver.as_ref().ok_or("no receiver")?;
    let mut labels = vec![receiver.label.clone()];
    let mut arguments = Map::new();
    // A pivot's aggregate reads the values of its group, which `element()` stands for.
    let pivot = point.expression_context == Some(ExpressionContext::PivotAggregate);
    let form = point.receiver_form.unwrap_or(Form::Column);
    let (receiver_call, receiver_methods) = if pivot {
        (call("polars.element", json!({})), Vec::new())
    } else {
        given(receiver, form, select(), "as the receiver")?
    };
    if let Some(Some(mask)) = &point.mask {
        arguments.insert("week_mask".to_owned(), mask.json());
    }
    match &point.holidays {
        Some(Holidays::Expression(held, column)) => {
            arguments.insert("holidays".to_owned(), held.clone());
            // A column the holidays read is in the table.
            labels.extend(column.clone());
        }
        Some(Holidays::Form(held, form)) => {
            let (root, methods) = given(held, *form, select(), "as the holidays")?;
            arguments.insert("holidays".to_owned(), expression_from(root, methods));
            if matches!(form, Form::Scalar | Form::FirstRow) {
                labels.push(held.label.clone());
            }
        }
        Some(Holidays::LiteralWithoutDtype(number)) => {
            arguments.insert("holidays".to_owned(), number.expression(None));
        }
        Some(Holidays::Omitted) | None => {}
    }
    // Only `add_business_days` takes a `roll`: the other two have no such parameter.
    if which == Which::Add
        && let Some(Some(word)) = point.roll
    {
        arguments.insert("roll".to_owned(), doc::choice(word));
    }
    match which {
        Which::Add => {
            let n = match &point.n {
                Some(days) => days_expression(days)?,
                None => integer_literal(1),
            };
            if let Some(Days::Of(held, _) | Days::NullWithDtype(held)) = &point.n {
                labels.push(held.label.clone());
            }
            arguments.insert("n".to_owned(), n);
            Ok((
                expression_from(
                    receiver_call,
                    receiver_methods
                        .into_iter()
                        .chain([call(which.id(), Value::Object(arguments))])
                        .collect(),
                ),
                labels,
            ))
        }
        Which::Is => Ok((
            expression_from(
                receiver_call,
                receiver_methods
                    .into_iter()
                    .chain([call(which.id(), Value::Object(arguments))])
                    .collect(),
            ),
            labels,
        )),
        Which::Count => {
            let end = point.end.as_ref().unwrap_or(receiver);
            labels.push(end.label.clone());
            let element = || expression_from(call("polars.element", json!({})), Vec::new());
            let read = |held: &Column| {
                if pivot { element() } else { column(&held.name) }
            };
            let root = if pivot {
                element()
            } else {
                expression_from(receiver_call, receiver_methods)
            };
            arguments.insert(
                "start".to_owned(),
                doc::then(root, point.start_methods.clone()),
            );
            arguments.insert(
                "end".to_owned(),
                doc::then(read(end), point.end_methods.clone()),
            );
            Ok((
                expression_from(call(which.id(), Value::Object(arguments)), Vec::new()),
                labels,
            ))
        }
    }
}

fn working(labels: &[String]) -> DataFrame {
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    World::get().of(&labels)
}

fn case_of(point: &Point) -> Result<Case, String> {
    let (held, labels) = expression(point)?;
    let working = working(&labels);
    match point.expression_context.unwrap_or_else(select) {
        ExpressionContext::Context(context) => {
            dageist_polars_fuzz::contexts::at(context, held, working)
        }
        ExpressionContext::Window | ExpressionContext::WindowThatJoins => Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(vec![dageist_polars_fuzz::doc::then(
                held,
                [call("Expr.over", json!({ "partition_by": many(vec![column("k")]) }))],
            )]) }),
            working,
            Connections::new(),
        ),
        ExpressionContext::PivotAggregate => Case::of_step(
            "LazyFrame.pivot",
            json!({
                "on": { "columns": ["k"] },
                "on_columns": { "table": "on_k" },
                "index": { "columns": ["n"] },
                "values": { "columns": [point.receiver.as_ref().map(|held| held.name.clone())] },
                "aggregate_function": held,
            }),
            working,
            Connections::new().table("on_k", df!("k" => ["a", "b"]).expect("the values")),
        ),
    }
}

fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_dtypes()
        .with_the_empty_table()
}

/// The line for a date that falls on a day the week mask leaves out, which `add_business_days`
/// refuses where `roll` is `raise`, its default, when it reads the rows, and for no other entry or
/// value of `roll`: the data decide. Polars' control is `roll` set to `forward`, on the same rows,
/// which rolls the date and gives it. `pattern` says the grid's own axes for the call and its
/// `roll`, which the grids that give the default name by the call only.
pub(super) fn a_date_that_is_no_business_day<K: dageist_fuzz::grid::Kind>(
    kind: K,
    pattern: Pattern,
) -> Known<K> {
    Known::new(
        kind,
        pattern,
        "a date that falls on a day the week mask leaves out, given to `add_business_days` with \
         `roll` as `raise`, its default, which Polars finds when it reads the rows and refuses; \
         `roll` as `forward` or `backward` rolls it to a business day and gives it: the data decide",
    )
    .saying("is not a business date")
}

/// What the grids name: the cells the rows decide.
fn known() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.push(
        a_date_that_is_no_business_day(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("entry", "add_business_days")
                .one_of("roll", ["omitted", "raise"]),
        )
        .shared(),
    );
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(
                "holidays",
                ["[null] as List(Date)", "a column of Date imploded"],
            ),
            "a null among the holidays, which Polars finds when it reads the rows: the data decide",
        )
        .saying("nulls found in holiday list values")
        .shared(),
    );
    known.extend([
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of("receiver", NO_CLASS),
            "Polars takes only a `Date` or a `Datetime` as the receiver, and refuses Binary, \
             Categorical and Enum, which the tables have no class for, so the walk does not tell \
             what the call takes of one (#237)",
        )
        .saying_one_of(&[
            "expected date or datetime",
            "expected `Date`",
            "dtype of holidays list must be List(Date)",
        ])
        .shared(),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of("start", NO_CLASS),
            "Polars takes only a date as `start` of a count, and refuses Binary, Categorical and \
             Enum, which the tables have no class for, so the walk does not tell what the call \
             takes of one (#237)",
        )
        .saying_one_of(&[
            "expected `Date`",
            "dtype of holidays list must be List(Date)",
        ])
        .shared(),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of("end", NO_CLASS),
            "Polars takes only a date as `end` of a count, and refuses Binary, Categorical and \
             Enum, which the tables have no class for, so the walk does not tell what the call \
             takes of one (#237)",
        )
        .saying_one_of(&[
            "expected `Date`",
            "dtype of holidays list must be List(Date)",
        ])
        .shared(),
    ]);
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .contains_one_of("holidays", ["imploded", "a scalar of", "the first row of"]),
            "Polars takes only a list of dates as the holidays, and refuses a list of lists, of \
             arrays or of structs, which the tables have no class for, that a call made of a \
             column of a dtype with no class, or of a column of lists imploded, gives, so the \
             walk, which reads the dtype in full only of a column or a value with an explicit \
             dtype, does not tell what the call takes of one (#237)",
        )
        .saying("dtype of holidays list must be List(Date)")
        .shared(),
    );
    known.push(
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new().contains_one_of("holidays", ["a list literal", "as List(Date)"]),
            "a value of a dtype the list's given inner dtype casts from, that it cannot hold: a \
             string that is no date, or a numeric literal that is no value of the inner dtype: the \
             engine refuses the step as it builds the list, as Python's constructor of a series \
             does, and the walk does not read the values (#259)",
        )
        .saying_one_of(&[
            "could not find an appropriate format to parse",
            "conversion from",
            "found value of type Int64: ",
        ])
        .shared(),
    );
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is(
                "receiver form",
                "a numeric literal without an explicit dtype of Date",
            ),
            "a numeric literal without an explicit dtype as the receiver of a date method, or \
             `start` of a count: Polars infers it as `Int32` and refuses it, and the walk leaves \
             its dtype not known and allows the call (#227)",
        )
        .saying_one_of(&["expected date or datetime", "expected `Date`"])
        .shared(),
    );
    known.extend(["receiver form", "holidays"].map(|axis| {
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("entry", "business_day_count")
                .contains_one_of(axis, ["the first row of"]),
            "the first row is a scalar on every table that has a row, which Polars broadcasts \
             to the rows of the others or takes as a scalar, and the walk reads it as a \
             count the data decide, which is neither a scalar nor the table's rows: stricter by \
             design (#232)",
        )
        .saying("rule values-meet-in-count")
        .shared()
    }));
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of("n", ["the first row of"]),
            "the first row is a scalar on every table that has a row, which Polars broadcasts to \
             the rows of the others or takes as a scalar, and the walk reads it as a count the \
             data decide, which is neither a scalar nor the table's rows: stricter by design \
             (#232)",
        )
        .saying("rule values-meet-in-count")
        .shared(),
    );
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("context", "filter > condition.value"),
            "the walk refuses a condition that gives the predicate of a filter and a null for the \
             other rows by the rule filter-predicate-is-boolean, whatever the call is: Polars \
             takes the condition as a Boolean, and the call is not why it is refused",
        )
        .saying("rule filter-predicate-is-boolean")
        .shared(),
    );
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("context", "pivot aggregate"),
            "Polars lets an aggregate that gives one value per row of its group stand in a pivot \
             where the walk refuses it: stricter by design",
        )
        .saying("rule pivot-aggregate-gives-one-value")
        .shared(),
    );
    known
}

fn receivers() -> Choices<Column> {
    World::get().columns_of_run("receiver")
}

fn base_grid(name: &'static str, receivers: Choices<Column>) -> Grid<Point> {
    Grid::<Point>::new(name)
        .axis(Which::axis(), |point, which| point.which = Some(*which))
        .axis(receivers, |point, held| point.receiver = Some(held.clone()))
}

#[test]
fn add_business_days_on_every_class_with_each_roll_is_what_polars_says() {
    let question = question();
    Grid::<Point>::new("business-days-receivers-with-a-roll")
        .axis(
            Choices::of("entry", [("add_business_days", Which::Add)]),
            |point, which| point.which = Some(*which),
        )
        .axis(receivers(), |point, held| {
            point.receiver = Some(held.clone())
        })
        .axis(rolls(), |point, roll| point.roll = Some(*roll))
        .judge(|point| question.judge(case_of(point)))
        .assert_agree(&known(), 100);
}

#[test]
fn the_other_two_entries_on_every_class_are_what_polars_says() {
    let question = question();
    Grid::<Point>::new("business-days-receivers")
        .axis(
            Choices::of(
                "entry",
                [
                    ("is_business_day", Which::Is),
                    ("business_day_count", Which::Count),
                ],
            ),
            |point, which| point.which = Some(*which),
        )
        .axis(receivers(), |point, held| {
            point.receiver = Some(held.clone())
        })
        .judge(|point| question.judge(case_of(point)))
        .assert_agree(&known(), 100);
}

/// The control of the line for a date that is no business day: the same dates, rolled forward or
/// backward, run in Polars, so it is `raise` that refuses them, and the line names no other cell.
#[test]
fn a_date_that_is_no_business_day_is_refused_by_raise_and_rolled_by_the_other_rolls() {
    let question = question();
    let verdicts = Grid::<Point>::new("business-days-no-business-date")
        .axis(
            Choices::of("entry", [("add_business_days", Which::Add)]),
            |point, which| point.which = Some(*which),
        )
        .axis(
            Choices::of("receiver", [("Date", World::get().column("Date").clone())]),
            |point, held| point.receiver = Some(held.clone()),
        )
        .axis(rolls(), |point, roll| point.roll = Some(*roll))
        .judge(|point| question.judge(case_of(point)));
    let mut refused: Vec<String> = verdicts
        .listed()
        .map(|cell| {
            assert_eq!(
                cell.outcome.kind(),
                Kind::PolarsRefusesOnly,
                "{}",
                cell.name()
            );
            cell.label("roll").expect("a roll").to_owned()
        })
        .collect();
    refused.sort();
    assert_eq!(refused, ["omitted", "raise"]);
    verdicts.assert_agree(&known(), 4);
}

#[test]
fn the_number_of_days_in_every_form_is_what_polars_says() {
    let question = question();
    Grid::<Point>::new("business-days-number")
        .axis(
            Choices::of("entry", [("add_business_days", Which::Add)]),
            |point, which| {
                point.which = Some(*which);
            },
        )
        .axis(
            World::get().classes("receiver").keep_unless(|_, held| {
                (!matches!(
                    held.class,
                    Some(
                        Representative::Date
                            | Representative::Datetime
                            | Representative::DatetimeZoned
                    )
                ))
                .then(|| {
                    "the number of days is read beside a `Date` or a `Datetime`, which the grid of \
                         the receivers crosses with every class"
                        .to_owned()
                })
            }),
            |point, held| point.receiver = Some(held.clone()),
        )
        .axis(days(), |point, days| point.n = Some(days.clone()))
        .axis(
            Choices::of("roll", [("forward", Some("forward"))]),
            |point, roll| point.roll = Some(*roll),
        )
        .judge(|point| question.judge(case_of(point)))
        .assert_agree(&known(), 100);
}

#[test]
fn the_start_and_the_end_of_a_count_of_every_class_are_what_polars_says() {
    let question = question();
    Grid::<Point>::new("business-days-count-operands")
        .axis(
            Choices::of("entry", [("business_day_count", Which::Count)]),
            |point, which| point.which = Some(*which),
        )
        .axis(World::get().columns_of_run("start"), |point, held| {
            point.receiver = Some(held.clone());
        })
        .axis(World::get().columns_of_run("end"), |point, held| {
            point.end = Some(held.clone());
        })
        .judge(|point| question.judge(case_of(point)))
        .assert_agree(&known(), 100);
}

/// How many values `start` or `end` of a count is: as many as the rows, a scalar of the column or
/// two values of it.
fn counted(name: &'static str) -> Choices<Vec<Value>> {
    Choices::new(name)
        .with("a column", Vec::new())
        .with("a scalar", vec![call("Expr.max", json!({}))])
        .with(
            "two values",
            vec![call("Expr.head", json!({ "n": doc::integer_literal(2) }))],
        )
}

#[test]
fn the_number_of_values_of_the_start_and_the_end_of_a_count_is_what_polars_says() {
    let question = question();
    Grid::<Point>::new("business-days-count-counts")
        .axis(
            Choices::of("entry", [("business_day_count", Which::Count)]),
            |point, which| point.which = Some(*which),
        )
        .axis(
            Choices::of("receiver", [("Date", World::get().column("Date").clone())]),
            |point, held| point.receiver = Some(held.clone()),
        )
        .axis(counted("start"), |point, methods| {
            point.start_methods.clone_from(methods);
        })
        .axis(counted("end"), |point, methods| {
            point.end_methods.clone_from(methods);
        })
        .judge(|point| question.judge(case_of(point)))
        .assert_agree(&known(), 9);
}

#[test]
fn every_week_mask_is_what_polars_says() {
    let question = question();
    base_grid(
        "business-days-week-masks",
        World::get().classes("receiver").keep_unless(|_, held| {
            (!matches!(
                held.class,
                Some(Representative::Date | Representative::Datetime)
            ))
            .then(|| {
                "the week mask is read the same whatever the receiver, which the grid of the \
                     receivers crosses with every class, and with the defaults"
                    .to_owned()
            })
        }),
    )
    .axis(masks(), |point, mask| point.mask = Some(mask.clone()))
    .axis(
        Choices::of("roll", [("forward", Some("forward"))]),
        |point, roll| point.roll = Some(*roll),
    )
    .judge(|point| question.judge(case_of(point)))
    .assert_agree(&known(), 100);
}

#[test]
fn the_holidays_in_every_form_are_what_polars_says_beside_every_class() {
    let question = question();
    base_grid("business-days-holidays", receivers())
        .axis(holidays(), |point, held| {
            point.holidays = Some(held.clone())
        })
        .axis(
            Choices::of("roll", [("forward", Some("forward"))]),
            |point, roll| point.roll = Some(*roll),
        )
        .judge(|point| question.judge(case_of(point)))
        .assert_agree(&known(), 100);
}

/// How the receiver, or `start` of a count, is given: a date as a column, a scalar, the first row,
/// a literal and a null with an explicit dtype, and a numeric literal without an explicit dtype.
fn receiver_forms() -> Choices<(Column, Form)> {
    let date = World::get().column("Date").clone();
    let mut axis = Choices::new("receiver form");
    for (form, words) in [
        (Form::Column, "a column"),
        (Form::Scalar, "a scalar"),
        (Form::FirstRow, "the first row"),
        (Form::Literal, "a literal"),
        (Form::NullWithDtype, "a null"),
        (
            Form::IntegerWithoutDtype,
            "a numeric literal without an explicit dtype",
        ),
    ] {
        axis = axis.with(format!("{words} of Date"), (date.clone(), form));
    }
    axis
}

#[test]
fn the_holidays_in_every_form_are_what_polars_says_beside_a_receiver_of_every_form() {
    let question = question();
    Grid::<Point>::new("business-days-holidays-beside-forms")
        .axis(Which::axis(), |point, which| point.which = Some(*which))
        .axis(receiver_forms(), |point, (held, form)| {
            point.receiver = Some(held.clone());
            point.receiver_form = Some(*form);
        })
        .axis(holidays(), |point, held| {
            point.holidays = Some(held.clone())
        })
        .axis(
            Choices::of("roll", [("forward", Some("forward"))]),
            |point, roll| point.roll = Some(*roll),
        )
        .judge(|point| question.judge(case_of(point)))
        .assert_agree(&known(), 100);
}

#[test]
fn each_entry_is_in_every_context_as_polars_says() {
    let question = question();
    base_grid(
        "business-days-contexts",
        World::get().classes("receiver").keep_unless(|_, held| {
            (held.class != Some(Representative::Date)).then(|| {
                "a context does not read the receiver differently: the grid of the receivers \
                 crosses every class"
                    .to_owned()
            })
        }),
    )
    .axis(
        ExpressionContext::axis("context"),
        |point, expression_context| point.expression_context = Some(*expression_context),
    )
    .axis(
        Choices::of("roll", [("forward", Some("forward"))]),
        |point, roll| point.roll = Some(*roll),
    )
    .judge(|point| question.judge(case_of(point)))
    .assert_agree(&known(), 100);
}
