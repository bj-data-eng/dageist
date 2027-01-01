//! The grids of this file ask about a numeric literal without an explicit dtype, whose dtype Polars
//! keeps dynamic as `dyn int` or `dyn float`. The literal goes through every method that keeps that
//! dtype, in every context where it can stand. Polars is the judge.
//!
//! Polars does not resolve such a literal where it stands alone: it gives the literal the class it
//! falls back to ([`literals::falls_back_to`]) at schema resolution, and leaves its dtype
//! unresolved as it is passed on through the methods that give back the dtype they follow, through
//! `repeat`, through a condition whose values are unresolved and through a struct. A join's key
//! that holds one is refused against the other table's key where that has an explicit dtype
//! (`datatypes of join keys don't match`), though both give the class the literal falls back to. A
//! select, a filter and a sort key resolve the literal where they end, so none of them is refused
//! for it.
//!
//! The grid of the keys crosses the literal, at the edges of the classes it falls back to and out
//! of their range, with how it stands and the methods that follow it, and puts the expression as a
//! join's key on either side against a key of the literal with an explicit dtype, against a key of
//! it unresolved too, and against a key of it with an explicit dtype on both sides, which is the
//! control. The walk has to tell a key that holds an unresolved literal, in the words of
//! `a-literal-without-dtype-in-a-key`, where Polars refuses it, and to tell the control without
//! them. The grid of the other contexts puts the same expressions in a select, a filter and a sort
//! key, unresolved and with an explicit dtype, where Polars refuses none of them for the literal.
//!
//! The methods are the catalogue's, by what the tables say each does after every class a literal
//! falls back to ([`axes::does`]): every one that keeps it, aggregates it, changes it or keeps it
//! for some, alone; every pair of those that keep or aggregate it; expressions of three methods of
//! one of each family of them and the original expressions of `abs`, `neg`, `max` and `sum`. A
//! struct of the literal is followed by every method that reads a struct, and an integer by every
//! method that only integers take. How the literal stands, and the few methods given an operand or
//! a value, are named cases.
//!
//! A second grid holds the class of a literal that is the root or the argument of a comparison that
//! compares nulls, beside a column of every integer class, in a select and in a join's key.

use dageist_catalog::allowed::Representative;
use dageist_catalog::{Entry, Family};
use dageist_editor::allowed::Unknown;
use dageist_fuzz::grid::{Choices, Grid, Known, Pattern, Scale, Verdicts};
use dageist_polars_fuzz::axes::{self, Does, Param};
use dageist_polars_fuzz::doc::{
    call, column, column_then, expression_from, integer_literal, many, then,
};
use dageist_polars_fuzz::judge::{Case, Connections, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::{self, Literal, Written};
use dageist_polars_fuzz::with_questions;
use dageist_polars_fuzz::world::{Column, World};
use serde_json::{Value, json};

/// The literals a grid writes at the edges of every class, restricted to integers for the methods
/// that only integers take. A quick run keeps one of each group present: an integer `Int32` holds,
/// one out of its range, a float `Float32` holds and one out of its range.
fn numeric_literals(integers_only: bool) -> Choices<Written> {
    let mut numeric_literals = literals::edge_integers()
        .and(literals::edge_floats())
        .named("literal");
    // The original grids also asked these values between the edges and beyond Float32.
    for control in [
        Written::Integer(5),
        Written::Float(1e18),
        Written::Float(9.3e18),
        Written::Float(3.5e38),
        Written::Float(1e40),
        Written::Float(-1e40),
    ] {
        let label = control.label();
        if !numeric_literals.iter().any(|(held, _)| held == label) {
            numeric_literals = numeric_literals.with(label, control);
        }
    }
    numeric_literals
        .keep_unless(|_, written| {
            (integers_only && !matches!(written, Written::Integer(_)))
                .then(|| "a method only integers take is crossed with integers".to_owned())
        })
        .one_of_each(
            Scale::of_run(),
            "group of literals",
            |_, written| match written {
                Written::Integer(value) if i32::try_from(*value).is_ok() => "an integer of Int32",
                Written::Integer(_) => "an integer out of the range of Int32",
                Written::Float(value) if value.abs() <= f64::from(f32::MAX) => "a float of Float32",
                _ => "a float out of the range of Float32",
            },
        )
}

/// How a literal stands: a named case of the forms through which Polars leaves the dtype of an
/// unresolved literal unresolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    Alone,
    Repeated,
    BothValues,
    Scalar,
    NoOtherwise,
    ChainedNoOtherwise,
    BesideANull,
    InAStruct,
    InAStructOfAbs,
    InAStructOfRepeat,
    StructValues,
    StructBesideANull,
    CountedValues,
}

impl Form {
    const fn label(self) -> &'static str {
        match self {
            Self::Alone => "the literal",
            Self::Repeated => "repeat of the literal",
            Self::BothValues => "a condition with both values dynamic",
            Self::Scalar => "a condition with one value dynamic",
            Self::NoOtherwise => "a condition with a dynamic value and no otherwise",
            Self::ChainedNoOtherwise => "a condition with two dynamic values and no otherwise",
            Self::BesideANull => "a condition with a dynamic value and a null",
            Self::InAStruct => "a struct of the literal",
            Self::InAStructOfAbs => "a struct of the absolute literal",
            Self::InAStructOfRepeat => "a struct of repeat of the literal",
            Self::StructValues => "a condition with both values structs of the literal",
            Self::StructBesideANull => "a condition with a struct of the literal and a null",
            Self::CountedValues => "a condition with both values the counts of the literal",
        }
    }

    const fn is_a_struct(self) -> bool {
        matches!(
            self,
            Self::InAStruct
                | Self::InAStructOfAbs
                | Self::InAStructOfRepeat
                | Self::StructValues
                | Self::StructBesideANull
                | Self::CountedValues
        )
    }
}

/// The expression a cell puts the literal in: how it stands and the methods that follow it.
#[derive(Debug, Clone)]
struct CellExpression {
    form: Form,
    calls: Vec<Value>,
}

fn named(entry: &Entry) -> Value {
    call(entry.id().as_str(), json!({}))
}

fn label_of(entries: &[&Entry]) -> String {
    if entries.is_empty() {
        "no call".to_owned()
    } else {
        entries
            .iter()
            .map(|entry| entry.id().as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn the_literal_field() -> Value {
    call(
        "Expr.struct.field",
        json!({ "name": { "field": "literal" } }),
    )
}

fn float_without_dtype() -> Value {
    Written::Float(2.5).expression(None)
}

fn explicit_float() -> Value {
    Written::Float(2.5).expression(Some("Float64"))
}

/// The methods that keep or aggregate what they follow, and the first of each family of them.
fn kept() -> (Vec<&'static Entry>, Vec<&'static Entry>) {
    let kept: Vec<&Entry> = axes::calls_that_do("call", Does::Keeps, &literals::FALLBACKS)
        .and(axes::calls_that_do("call", Does::Aggregates, &literals::FALLBACKS).named("call"))
        .iter()
        .map(|(_, entry)| *entry)
        .collect();
    // The expressions of three methods take one method of each family: every expression three
    // methods deep is the cube of them, which no grid can run.
    let mut families = std::collections::BTreeSet::new();
    let few = axes::calls_that_do("call", Does::Keeps, &literals::FALLBACKS)
        .and(axes::calls_that_do("call", Does::Aggregates, &literals::FALLBACKS).named("call"))
        .iter()
        .map(|(_, entry)| *entry)
        .filter(|entry| families.insert(format!("{:?}", entry.family())))
        .collect();
    (kept, few)
}

/// The methods a literal is followed by, each expression with its label: every method that keeps,
/// aggregates, changes or keeps for some what it follows, alone; every pair of the first two; the
/// first of each family of them three deep; the original keeper and aggregation expressions; and
/// named operand cases.
pub(super) fn calls() -> Vec<(String, Vec<Value>)> {
    let (kept, few) = kept();
    let [abs, neg, max, sum] = ["Expr.abs", "Expr.neg", "Expr.max", "Expr.sum"]
        .map(|name| dageist_catalog::entry(name).expect("an original numeric call"));
    let original = [abs, neg, max, sum];
    let of = |does| -> Vec<&Entry> {
        axes::calls_that_do("call", does, &literals::FALLBACKS)
            .iter()
            .map(|(_, entry)| *entry)
            .collect()
    };
    let changes = of(Does::Changes);
    let some = of(Does::KeepsSome);
    let mut expressions: Vec<Vec<&Entry>> = vec![Vec::new()];
    expressions.extend(
        kept.iter()
            .chain(&changes)
            .chain(&some)
            .map(|entry| vec![*entry]),
    );
    for name in &some {
        for kind in few.iter().copied().chain(original) {
            expressions.push(vec![name, kind]);
            expressions.push(vec![kind, name]);
        }
    }
    for first in &kept {
        for second in &kept {
            expressions.push(vec![first, second]);
        }
    }
    for kind in few.iter().copied().chain(original) {
        for changing in &changes {
            expressions.push(vec![kind, changing]);
            expressions.push(vec![changing, kind]);
        }
    }
    for choices in [few.as_slice(), original.as_slice()] {
        for &first in choices {
            for &second in choices {
                for &third in choices {
                    expressions.push(vec![first, second, third]);
                }
            }
        }
    }
    for keeper in [abs, neg] {
        for aggregate in [max, sum] {
            for &changing in &changes {
                expressions.push(vec![keeper, aggregate, changing]);
            }
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut calls: Vec<(String, Vec<Value>)> = expressions
        .into_iter()
        .filter_map(|entries| {
            let label = label_of(&entries);
            seen.insert(label.clone())
                .then(|| (label, entries.into_iter().map(named).collect()))
        })
        .collect();
    let with = |entry: &str, name: &str, other: Value| call(entry, json!({ name: other }));
    let int64 = World::get().column("Int64").name.clone();
    let cast = || call("Expr.cast", json!({ "dtype": { "dtype": "Float64" } }));
    let abs = || named(abs);
    let max = || named(max);
    // The methods given an operand or a value, and through a cast, a named case each.
    calls.extend([
        (
            "add a dynamic float".to_owned(),
            vec![with("Expr.add", "other", float_without_dtype())],
        ),
        (
            "add a float with an explicit dtype".to_owned(),
            vec![with("Expr.add", "other", explicit_float())],
        ),
        (
            "add a column".to_owned(),
            vec![with("Expr.add", "other", column(&int64))],
        ),
        (
            "eq_missing a column".to_owned(),
            vec![with("Expr.eq_missing", "other", column(&int64))],
        ),
        (
            "fill_null with a dynamic literal".to_owned(),
            vec![with("Expr.fill_null", "value", float_without_dtype())],
        ),
        (
            "Expr.abs, Expr.max, cast to Float64".to_owned(),
            vec![abs(), max(), cast()],
        ),
        (
            "Expr.abs, Expr.sum, cast to Float64".to_owned(),
            vec![abs(), named(sum), cast()],
        ),
        (
            "cast to Float64, Expr.abs, Expr.max".to_owned(),
            vec![cast(), abs(), max()],
        ),
        (
            "Expr.abs, Expr.value_counts, Expr.max".to_owned(),
            vec![abs(), call("Expr.value_counts", json!({})), max()],
        ),
        (
            "Expr.value_counts, field literal, Expr.max".to_owned(),
            vec![
                call("Expr.value_counts", json!({})),
                the_literal_field(),
                max(),
            ],
        ),
    ]);
    calls
}

/// The methods that follow a struct of a literal. Catalogue methods carry their family for
/// thinning. Each named expression is retained in every run.
fn struct_calls() -> Vec<(String, Vec<Value>, Option<Family>)> {
    let reads = axes::calls_on("call", Representative::Struct).keep_unless(|_, (entry, effect)| {
        (entry
            .parameters()
            .iter()
            .any(|parameter| parameter.is_needed())
            || matches!(effect, axes::Effect::Refused | axes::Effect::NotKnown))
        .then(|| "the tables allow it after no struct, or it needs a parameter".to_owned())
    });
    let named_case = |label: &str, calls| (label.to_owned(), calls, None);
    let mut calls = vec![named_case("no call", Vec::new())];
    calls.extend(reads.iter().map(|(_, (entry, _))| {
        (
            entry.id().as_str().to_owned(),
            vec![named(entry)],
            Some(entry.family()),
        )
    }));
    calls.extend([
        named_case("field literal", vec![the_literal_field()]),
        named_case(
            "field literal, abs",
            vec![the_literal_field(), call("Expr.abs", json!({}))],
        ),
        named_case(
            "value_counts, max",
            vec![
                call("Expr.value_counts", json!({})),
                call("Expr.max", json!({})),
            ],
        ),
        named_case(
            "value_counts, field literal, max",
            vec![
                call("Expr.value_counts", json!({})),
                the_literal_field(),
                call("Expr.max", json!({})),
            ],
        ),
    ]);
    calls
}

/// The methods only integers take: those the tables allow after every integer class a literal falls
/// back to and refuse after a float, alone and with the first of each family of those that keep or
/// aggregate what they follow, on either side.
fn integer_calls() -> Vec<(String, Vec<Value>)> {
    let integer = [Representative::Int32, Representative::Int64];
    let only: Vec<&Entry> = axes::entries("call", dageist_catalog::Applies::Expression)
        .iter()
        .map(|(_, entry)| *entry)
        .filter(|entry| {
            entry
                .parameters()
                .iter()
                .all(|parameter| !parameter.is_needed())
                && axes::does(entry, &integer).is_ok()
                && axes::does(entry, &[Representative::Float64]).is_err()
        })
        .collect();
    let (_, few) = kept();
    let mut calls = Vec::new();
    for entry in &only {
        calls.push((label_of(&[entry]), vec![named(entry)]));
        for kind in &few {
            calls.push((label_of(&[entry, kind]), vec![named(entry), named(kind)]));
            calls.push((label_of(&[kind, entry]), vec![named(kind), named(entry)]));
        }
    }
    calls
}

/// The expressions a grid puts in its contexts, each by its form and its methods. A repeated
/// literal stands in a key only: Polars takes its length for the rows of the other table, which the
/// walk cannot.
fn expressions(repeated: bool, integers_only: bool) -> Choices<CellExpression> {
    let mut axis = Choices::new("expression");
    let mut add = |form: Form, label: &str, calls: Vec<Value>, family: Option<Family>| {
        axis = std::mem::replace(&mut axis, Choices::new("expression")).with(
            format!("{}, {label}", form.label()),
            (CellExpression { form, calls }, family),
        );
    };
    if integers_only {
        // What only integers take, which a float literal makes both refuse, so it is crossed with
        // integers alone.
        for form in [Form::Alone, Form::BothValues, Form::Scalar] {
            for (label, calls) in integer_calls() {
                add(form, &label, calls, None);
            }
        }
        return axis.map(|(expression, _)| expression);
    }
    for form in [
        Form::Alone,
        Form::Repeated,
        Form::BothValues,
        Form::Scalar,
        Form::BesideANull,
    ] {
        if form == Form::Repeated && !repeated {
            continue;
        }
        for (label, calls) in calls() {
            add(form, &label, calls, None);
        }
    }
    // No method follows a condition that has no `otherwise`.
    for form in [Form::NoOtherwise, Form::ChainedNoOtherwise] {
        add(form, "alone", Vec::new(), None);
    }
    for form in [
        Form::InAStruct,
        Form::InAStructOfAbs,
        Form::InAStructOfRepeat,
        Form::StructValues,
        Form::StructBesideANull,
        Form::CountedValues,
    ] {
        debug_assert!(form.is_a_struct());
        for (label, calls, family) in struct_calls() {
            add(form, &label, calls, family);
        }
    }
    axis.one_of_each(
        Scale::of_run(),
        "call family within each struct form, with other expressions kept",
        |label, (expression, family)| match family {
            Some(family) => Ok((expression.form.label(), *family)),
            None => Err(label.to_owned()),
        },
    )
    .map(|(expression, _)| expression)
}

/// The context of the expression, and which of it is dynamic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LiteralContext {
    LeftWithoutDtype,
    RightWithoutDtype,
    BothWithoutDtype,
    BothExplicit,
    Select(bool),
    Filter(bool),
    Sort(bool),
}

/// The keys of a join: the expression of the literal unresolved on one side or both, against it
/// with an explicit dtype, and with an explicit dtype on both sides, the control.
fn keys() -> Choices<LiteralContext> {
    Choices::of(
        "context",
        [
            (
                "a left key dynamic, the right with an explicit dtype",
                LiteralContext::LeftWithoutDtype,
            ),
            (
                "a right key dynamic, the left with an explicit dtype",
                LiteralContext::RightWithoutDtype,
            ),
            ("both keys dynamic", LiteralContext::BothWithoutDtype),
            (
                "both keys with an explicit dtype",
                LiteralContext::BothExplicit,
            ),
        ],
    )
}

/// The contexts a literal is resolved in where it ends: a select, a filter and a sort key,
/// unresolved and with an explicit dtype.
fn elsewhere() -> Choices<LiteralContext> {
    Choices::of(
        "context",
        [
            ("a select, dynamic", LiteralContext::Select(false)),
            (
                "a select, with an explicit dtype",
                LiteralContext::Select(true),
            ),
            ("a filter, dynamic", LiteralContext::Filter(false)),
            (
                "a filter, with an explicit dtype",
                LiteralContext::Filter(true),
            ),
            ("a sort key, dynamic", LiteralContext::Sort(false)),
            (
                "a sort key, with an explicit dtype",
                LiteralContext::Sort(true),
            ),
        ],
    )
}

#[derive(Default)]
struct Point {
    number: Option<Written>,
    expression: Option<CellExpression>,
    context: Option<LiteralContext>,
}

/// The literal, unresolved or of the class it falls back to.
fn literal(number: &Written, explicit: bool) -> Value {
    let word = explicit.then(|| {
        literals::falls_back_to(number)
            .expect("a numeric literal")
            .name()
            .to_owned()
    });
    number.call(word.as_deref())
}

/// The expression the literal makes, unresolved or with an explicit dtype.
fn expression(number: &Written, chosen: &CellExpression, explicit: bool) -> Value {
    let own = || expression_from(literal(number, explicit), vec![]);
    let root = match chosen.form {
        Form::Alone => literal(number, explicit),
        Form::Repeated => call(
            "polars.repeat",
            json!({ "value": own(), "n": integer_literal(3) }),
        ),
        Form::InAStruct => call("polars.struct", json!({ "exprs": many(vec![own()]) })),
        Form::InAStructOfRepeat => call(
            "polars.struct",
            json!({ "exprs": many(vec![expression_from(
                call("polars.repeat", json!({ "value": own(), "n": integer_literal(3) })),
                vec![],
            )]) }),
        ),
        Form::InAStructOfAbs => call(
            "polars.struct",
            json!({ "exprs": many(vec![expression_from(literal(number, explicit), vec![call("Expr.abs", json!({}))])]) }),
        ),
        Form::NoOtherwise | Form::ChainedNoOtherwise | Form::BesideANull => {
            let predicates =
                || json!({ "predicates": many(vec![Written::Boolean(true).expression(None)]) });
            let mut methods = vec![call("When.then", json!({ "statement": own() }))];
            match chosen.form {
                Form::ChainedNoOtherwise => methods.extend([
                    call("Then.when", predicates()),
                    call("ChainedWhen.then", json!({ "statement": own() })),
                ]),
                Form::BesideANull => methods.push(call(
                    "Then.otherwise",
                    json!({ "statement": Written::Null.expression(None) }),
                )),
                _ => {}
            }
            methods.extend(chosen.calls.iter().cloned());
            return expression_from(call("polars.when", predicates()), methods);
        }
        Form::BothValues
        | Form::Scalar
        | Form::StructValues
        | Form::StructBesideANull
        | Form::CountedValues => {
            // A value of the condition, with the literal unresolved or with an explicit dtype as
            // asked.
            let value = |explicit: bool| {
                let number = expression_from(literal(number, explicit), vec![]);
                match chosen.form {
                    Form::StructValues | Form::StructBesideANull => expression_from(
                        call("polars.struct", json!({ "exprs": many(vec![number]) })),
                        vec![],
                    ),
                    Form::CountedValues => then(number, [call("Expr.value_counts", json!({}))]),
                    _ => number,
                }
            };
            let second = match chosen.form {
                Form::Scalar => value(true),
                Form::StructBesideANull => Written::Null.expression(None),
                _ => value(explicit),
            };
            let condition = expression_from(
                call(
                    "polars.when",
                    json!({ "predicates": many(vec![Written::Boolean(true).expression(None)]) }),
                ),
                vec![
                    call("When.then", json!({ "statement": value(explicit) })),
                    call("Then.otherwise", json!({ "statement": second })),
                ],
            );
            return then(condition, chosen.calls.iter().cloned());
        }
    };
    expression_from(root, chosen.calls.clone())
}

fn case_of(point: &Point) -> Result<Case, String> {
    let context = point.context.expect("a context");
    let number = point.number.as_ref().expect("a numeric literal");
    let chosen = point.expression.as_ref().expect("an expression");
    let world = World::get();
    let int64 = world.column("Int64");
    let key = |explicit: bool| expression(number, chosen, explicit);
    let (entry, arguments) = match context {
        LiteralContext::LeftWithoutDtype
        | LiteralContext::RightWithoutDtype
        | LiteralContext::BothWithoutDtype
        | LiteralContext::BothExplicit => {
            let (left, right) = match context {
                LiteralContext::LeftWithoutDtype => (key(false), key(true)),
                LiteralContext::RightWithoutDtype => (key(true), key(false)),
                LiteralContext::BothWithoutDtype => (key(false), key(false)),
                _ => (key(true), key(true)),
            };
            // The right key reads the other table, whose columns are the world's under other names.
            let right = dageist_polars_fuzz::contexts::on_the_other_table(&right);
            (
                "LazyFrame.join",
                json!({
                    "other": { "table": "other" },
                    "left_on": many(vec![left]),
                    "right_on": many(vec![right]),
                }),
            )
        }
        LiteralContext::Select(explicit) => (
            "LazyFrame.select",
            json!({ "exprs": many(vec![key(explicit)]) }),
        ),
        LiteralContext::Filter(explicit) => (
            "LazyFrame.filter",
            json!({ "predicates": many(vec![column_then(
                &int64.name,
                vec![call("Expr.gt", json!({ "other": key(explicit) }))],
            )]) }),
        ),
        LiteralContext::Sort(explicit) => {
            ("LazyFrame.sort", json!({ "by": many(vec![key(explicit)]) }))
        }
    };
    Case::of_step(
        entry,
        arguments,
        world.of(&["Int64"]),
        Connections::new().table("other", world.other().clone()),
    )
}

fn grid(
    name: &'static str,
    repeated: bool,
    integers_only: bool,
    contexts: Choices<LiteralContext>,
) -> Grid<Point> {
    Grid::<Point>::new(name)
        .axis(numeric_literals(integers_only), |point, written| {
            point.number = Some(written.clone());
        })
        .axis(expressions(repeated, integers_only), |point, expression| {
            point.expression = Some(expression.clone());
        })
        .axis(contexts, |point, context| point.context = Some(*context))
}

fn question() -> Question {
    Question::any_refusal()
        .cannot_tell(|words| words.contains(&Unknown::ALiteralWithoutDtypeInAKey.to_string()))
}

fn keys_verdicts() -> Verdicts<Outcome> {
    let question = question();
    grid("literals-without-dtype-keys", true, false, keys())
        .judge(|point| question.judge(case_of(point)))
}

fn elsewhere_verdicts() -> Verdicts<Outcome> {
    let question = Question::any_refusal().with_dtypes();
    grid(
        "literals-without-dtype-elsewhere",
        false,
        false,
        elsewhere(),
    )
    .judge(|point| question.judge(case_of(point)))
}

fn integer_verdicts() -> Verdicts<Outcome> {
    let question = question().with_dtypes();
    grid(
        "integers-without-dtype",
        false,
        true,
        keys().and(elsewhere()),
    )
    .judge(|point| question.judge(case_of(point)))
}

/// The methods that are not elementwise by the tables of contexts: a key of a join refuses them
/// after an integer, which the walk refuses in a key.
fn not_elementwise() -> Vec<String> {
    use dageist_catalog::allowed::{Context, Outer, ResultLength};
    use dageist_editor::allowed::{self, After, Chosen, InsertionPoint as WalkedCall};
    let context = WalkedCall::new(
        Context::step(Outer::JoinLeft),
        After::Value {
            dtype: Representative::Int64,
            result_length: ResultLength::FrameLength,
        },
    );
    axes::calls_on("call", Representative::Int64)
        .iter()
        .filter(|(_, (entry, _))| {
            matches!(
                with_questions(|questions| allowed::offer(
                    entry,
                    &context,
                    &Chosen::default(),
                    questions
                ))
                .expect("the in-process offer"),
                allowed::Verdict::Refused(_)
            )
        })
        .map(|(label, _)| label.to_owned())
        .collect()
}

/// What the walk refuses of `item` in an input that Polars does not evaluate.
fn known_bounds_of_an_item() -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new()
            .is("context", "both keys with an explicit dtype")
            .one_of(
                "expression",
                [
                    "repeat of the literal, Expr.item, Expr.lower_bound",
                    "repeat of the literal, Expr.item, Expr.upper_bound",
                ],
            ),
        "`lower_bound` and `upper_bound` give a bound of the dtype of what they follow and do not \
         evaluate it, so Polars skips the count of `item` there; the walk holds every part of an \
         expression to its count, stricter by design",
    )
    .saying("rule item-takes-one-value")
}

/// What the grid of the keys leaves, with the reason. A key the walk cannot tell for another reason
/// than the unresolved literal it holds is one it neither refuses nor says is unresolved: the grid
/// counts it as allowed, and names it where Polars refuses it.
fn known_keys() -> Vec<Known<Kind>> {
    let refused_for_the_number = |pattern: Pattern, reason: &'static str| {
        Known::new(Kind::PolarsRefusesOnly, pattern, reason).saying("datatypes of join keys")
    };
    vec![
        known_bounds_of_an_item(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().has_one_of("expression", not_elementwise()),
            "a key made wholly of a scalar, a literal or a condition of literals, is a scalar \
             that Polars takes whole whatever methods it holds, and the walk refuses the methods \
             that are not elementwise, a cumulative value, a difference, a rank, a fill, a shift, \
             a reverse and a sort (the limit of a key that is wholly a scalar)",
        )
        .saying("must be elementwise"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("context", "both keys dynamic"),
            "the walk judges each key apart, so where a key holds an unresolved literal it cannot \
             tell the key, though Polars matches the two keys that hold the same unresolved \
             literal, as `dyn float` is `dyn float` on both sides",
        )
        .saying("keeps a dynamic dtype"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .one_of(
                    "context",
                    [
                        "a left key dynamic, the right with an explicit dtype",
                        "a right key dynamic, the left with an explicit dtype",
                    ],
                )
                .one_of(
                    "expression",
                    [
                        "a struct of the absolute literal, Expr.struct.eval",
                        "a struct of the literal, Expr.struct.eval",
                    ],
                ),
            "`struct.eval` of no item gives a struct of no field, which holds no literal, where \
             the walk keeps the dynamic dtype of the struct before it, so it cannot tell the key, \
             which Polars takes (#885)",
        )
        .saying("keeps a dynamic dtype"),
        refused_for_the_number(
            Pattern::new()
                .contains_one_of(
                    "expression",
                    [
                        "a condition with both values structs of the literal",
                        "a condition with both values the counts of the literal",
                    ],
                )
                .contains_one_of("expression", [", field literal"]),
            "the walk does not carry the fields of a condition whose values are structs, so it \
             cannot tell a field read from it, though the field is as unresolved as the structs \
             are",
        ),
        refused_for_the_number(
            Pattern::new().starts(
                "expression",
                "a condition with a struct of the literal and a null",
            ),
            "the walk takes a condition that holds a struct of the literal as unresolved only \
             where each of its values is, and a null is not, so it does not say that the key is \
             unresolved, though Polars leaves the field of the struct unresolved (#459)",
        ),
        refused_for_the_number(
            Pattern::new()
                .starts("expression", "a condition with a dynamic value and a null")
                .is(
                    "context",
                    "a right key dynamic, the left with an explicit dtype",
                ),
            "the left key is a condition of a value with an explicit dtype and a null, whose dtype \
             the walk does not tell where a method follows it. The walk keeps the reason of the \
             left key, so it does not say that the right key keeps a dynamic dtype (#227)",
        ),
        refused_for_the_number(
            Pattern::new().has_one_of("expression", ["Expr.product"]),
            "Polars resolves the schema of the product of a float literal without an explicit \
             dtype as Int64 and executes it as Float64, a mismatch of its own between the dtype of \
             schema resolution and of execution (for the literal with an explicit dtype both are \
             Float64), so the keys differ in the resolved dtype for the literal and not for being \
             unresolved",
        ),
    ]
}

/// What the grid of the other contexts leaves, with the reason.
fn known_elsewhere() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().starts("context", "a filter,").one_of(
                "expression",
                [
                    "a struct of repeat of the literal, Expr.arg_unique",
                    "a struct of repeat of the literal, Expr.unique_counts",
                ],
            ),
            "the repeated struct has one distinct value, so Polars broadcasts the single index or \
             count across the filter's rows. The walk requires a compatible count before \
             execution, which these data-dependent methods do not give",
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().starts("context", "a sort key,").one_of(
                "expression",
                [
                    "a struct of repeat of the literal, Expr.arg_unique",
                    "a struct of repeat of the literal, Expr.mode",
                    "a struct of repeat of the literal, Expr.unique",
                    "a struct of repeat of the literal, Expr.unique_counts",
                    "a struct of repeat of the literal, Expr.value_counts",
                ],
            ),
            "the repeated struct has one distinct value, so Polars accepts the resulting \
             scalar sort key. The walk requires a compatible count before execution, which \
             these data-dependent methods do not give",
        )
        .saying("cannot end in `sort"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().starts("context", "a sort key,").one_of(
                "expression",
                [
                    "a struct of repeat of the literal, Expr.bottom_k",
                    "a struct of repeat of the literal, Expr.head",
                    "a struct of repeat of the literal, Expr.limit",
                    "a struct of repeat of the literal, Expr.tail",
                    "a struct of repeat of the literal, Expr.top_k",
                ],
            ),
            "the default `k` and `n` keep all three repeats, matching the table's rows, so Polars \
             accepts the sort key. The walk refuses a counted sort key whose length is not known \
             to match the table's rows",
        )
        .saying("cannot end in `sort"),
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new().has_one_of("expression", ["Expr.product", "Expr.cum_prod"]),
            "Polars resolves the schema of the product, and the cumulative product, of a float \
             literal without an explicit dtype as Int64 and executes it as Float64, a mismatch of \
             its own between the dtype of schema resolution and of execution (for the literal with \
             an explicit dtype both are Float64), so the dtype the walk gives, Float64, is the one \
             the rows have",
        )
        .saying("the walk gives Float"),
    ]
}

#[test]
fn a_literal_without_an_explicit_dtype_stays_unresolved_through_the_methods_that_keep_it_as_a_key()
{
    keys_verdicts().assert_agree(&known_keys(), 80_000);
}

#[test]
fn a_literal_without_an_explicit_dtype_is_judged_as_before_in_a_select_a_filter_and_a_sort_key() {
    elsewhere_verdicts().assert_agree(&known_elsewhere(), 90_000);
}

#[test]
fn an_integer_literal_stays_unresolved_through_the_methods_only_integers_take() {
    let mut known: Vec<Known<Kind>> = known_keys().into_iter().map(Known::shared).collect();
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .has_one_of(
                    "expression",
                    ["Expr.bitwise_and", "Expr.bitwise_or", "Expr.bitwise_xor"],
                )
                .one_of(
                    "context",
                    [
                        "a left key dynamic, the right with an explicit dtype",
                        "a right key dynamic, the left with an explicit dtype",
                    ],
                ),
            "Polars leaves an integer literal without an explicit dtype unresolved through a \
             bitwise aggregation of it, which the walk does not say is unresolved (#227)",
        )
        .saying("datatypes of join keys"),
    );
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(
                "expression",
                [
                    "the literal, Expr.bitwise_and, Expr.lower_bound",
                    "the literal, Expr.bitwise_or, Expr.lower_bound",
                    "the literal, Expr.bitwise_xor, Expr.lower_bound",
                ],
            ),
            "Polars leaves an integer literal without an explicit dtype unresolved through a \
             bitwise aggregation of it, so that it has no lower bound to give, which the walk does \
             not say is unresolved (#227)",
        )
        .saying("cannot determine lower bound"),
    );
    integer_verdicts().assert_agree(&known, 1_000);
}

// ---------------------------------------------------------------------------
// A literal that is the root or the argument of a comparison that compares nulls

#[derive(Default)]
struct Missing {
    column: Option<Column>,
    param: Option<Param>,
    first: bool,
    literal: Literal,
    key: bool,
}

/// The comparisons of the catalogue that compare nulls as values.
fn missing_comparisons() -> Choices<Param> {
    axes::literal_parameters("method").keep_unless(|_, param| {
        (!param.method().ends_with("_missing")).then(|| "it compares no null as a value".to_owned())
    })
}

fn missing_verdicts() -> Verdicts<Outcome> {
    let integer = World::get().classes("column").keep_unless(|_, column| {
        let dtype_group = axes::dtype_group_of_class(column.class.expect("a class"));
        (!dtype_group.ends_with("integer")).then(|| "no integer class".to_owned())
    });
    let numeric_literals = literals::edge_integers()
        .and(literals::edge_floats())
        .named("literal")
        .thin(Scale::of_run(), 2);
    let grid = Grid::<Missing>::new("missing-start")
        .axis(integer, |point, column| point.column = Some(column.clone()))
        .axis(numeric_literals, |point, number| {
            point.literal.value = Some(number.clone());
        })
        .axis(missing_comparisons(), |point, param| {
            point.param = Some(*param)
        })
        .axis(
            Choices::of(
                "order",
                [("the column first", false), ("the literal first", true)],
            ),
            |point, first| point.first = *first,
        )
        .axis(
            Choices::of("context", [("a select", false), ("a join's key", true)]),
            |point, key| point.key = *key,
        );
    let question = Question::any_refusal().with_dtypes();
    grid.judge(|point| {
        question.judge((|| {
            let held = point.column.as_ref().ok_or("no column")?;
            let compared = axes::method_given(
                point.param.as_ref().ok_or("no method")?,
                &point.literal,
                held,
                point.first,
            )?;
            let world = World::get();
            let (entry, arguments) = if point.key {
                (
                    "LazyFrame.join",
                    json!({
                        "other": { "table": "other" },
                        "left_on": many(vec![compared]),
                        "right_on": many(vec![column("rf")]),
                    }),
                )
            } else {
                ("LazyFrame.select", json!({ "exprs": many(vec![compared]) }))
            };
            Case::of_step(
                entry,
                arguments,
                world.of(&[&held.label]),
                Connections::new().table("other", world.other().clone()),
            )
        })())
    })
}

#[test]
fn the_dtype_of_a_missing_comparison_with_a_literal_is_the_dtype_polars_gives() {
    missing_verdicts().assert_agree(&[], 2_000);
}
