//! The grids of this file hold `is_in` and `implode` to Polars. They check that the walk and Polars
//! both allow or both refuse the step of each cell.
//!
//! A value of every column of the world, which holds every class the tables know and the dtypes
//! they have no class of, is looked up in every form that can be given for `other`: a column of
//! every class and dtype, each column imploded once and twice, a literal of every class the editor
//! writes and each imploded, a null literal of every class and one without an explicit dtype, a
//! literal followed by each method that keeps its dtype and imploded, a column of empty lists, and
//! a connected list of every class as the run builds it, gathered into one list. Each is asked with
//! `nulls_equal` both ways, as a value and as a join's key, where the walk folds what it accepts
//! for an aggregation; the rows of each step are asked too.
//!
//! The labels of the value and of the form begin with how deeply the dtype nests, and a question
//! mark where no class of the tables is the dtype, which the lines name.
//!
//! `implode` is asked on a column of every dtype, imploded once and twice, with `maintain_order`
//! each way, for where Polars refuses it and for the dtype it gives in each context.

use dageist_catalog::allowed::{Context, Outer, Representative};
use dageist_catalog::{Entry, Kind as ParameterKind};
use dageist_fuzz::grid::{Choices, Grid, Known, Pattern};
use dageist_polars::polars_types::from_polars_dtype;
use dageist_polars_fuzz::axes::{self, Effect};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{boolean, call, column, column_then, expression_from, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Question};
use dageist_polars_fuzz::lists;
use dageist_polars_fuzz::literals;
use dageist_polars_fuzz::polars_example_dtype;
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{DataFrame, DataType, Series, df};
use serde_json::{Value, json};

/// The label of a value or a form that gives `dtype`: how deeply it nests, and a question mark
/// before that where no class of the tables is the dtype.
fn labelled(dtype: &DataType, what: &str) -> String {
    let level = dtype.nesting_level();
    if Representative::of(&from_polars_dtype(dtype)).is_some() {
        format!("{level} {what}")
    } else {
        format!("?{level} {what}")
    }
}

fn gathered(dtype: &DataType) -> DataType {
    DataType::List(Box::new(dtype.clone()))
}

fn implode() -> Value {
    call("Expr.implode", json!({}))
}

/// A form of what is looked up in: the expression the step is given, and the list connected for
/// it where it is one.
#[derive(Clone)]
struct Form {
    other: Value,
    list: Option<(String, Series)>,
    literal_call: Option<&'static Entry>,
}

impl Form {
    const fn of(other: Value) -> Self {
        Self {
            other,
            list: None,
            literal_call: None,
        }
    }
}

/// Every form `other` is given in.
fn forms() -> Choices<Form> {
    let world = World::get();
    let mut axis = Choices::new("form");
    for (label, column) in world.columns("column").iter() {
        let dtype = &column.dtype;
        axis = axis
            .with(
                labelled(dtype, &format!("a column of {label}")),
                Form::of(self::column(&column.name)),
            )
            .with(
                labelled(&gathered(dtype), &format!("a column of {label} imploded")),
                Form::of(column_then(&column.name, vec![implode()])),
            )
            .with(
                labelled(
                    &gathered(&gathered(dtype)),
                    &format!("a column of {label} imploded twice"),
                ),
                Form::of(column_then(&column.name, vec![implode(), implode()])),
            );
    }
    for left in world.columns("column").left_out() {
        axis = axis.leave_out(format!("a column of {}", left.label), left.reason.clone());
    }
    for class in Representative::ALL {
        let dtype = polars_example_dtype(class);
        match literals::one_of(class) {
            Some(literal) => {
                axis = axis
                    .with(
                        labelled(&dtype, &format!("a literal of {class}")),
                        Form::of(literal.expression()),
                    )
                    .with(
                        labelled(&gathered(&dtype), &format!("a literal of {class} imploded")),
                        Form::of(expression_from(literal.call(), vec![implode()])),
                    );
            }
            None => {
                axis = axis.leave_out(
                    format!("a literal of {class}"),
                    "the editor writes no literal of a nested class or a struct",
                );
            }
        }
        match literals::null_of(class) {
            Some(null) => {
                axis = axis.with(
                    labelled(&dtype, &format!("a null with the explicit dtype {class}")),
                    Form::of(null.expression()),
                );
            }
            None => {
                axis = axis.leave_out(
                    format!("a null with the explicit dtype {class}"),
                    "the editor writes no null of a nested class or a struct",
                );
            }
        }
        match world.list_of(class) {
            Some((name, list)) => {
                axis = axis.with(
                    labelled(&gathered(&dtype), &format!("a connected list of {class}")),
                    Form {
                        other: expression_from(json!({ "input": name }), Vec::new()),
                        list: Some((name, list)),
                        literal_call: None,
                    },
                );
            }
            None => {
                axis = axis.leave_out(
                    format!("a connected list of {class}"),
                    "no list of a struct is connected, nor of a class whose values cannot be made",
                );
            }
        }
    }
    // A literal that a method is called on, and then gathered: Polars folds some of these into a
    // literal, which a join's key may hold, and not others.
    let integer = literals::one_of(Representative::Int64).expect("an integer literal");
    let int64 = world.column("Int64");
    let calls = axes::calls_that("call", Effect::Keeps, &[Representative::Int64]);
    for (label, entry) in calls.iter() {
        if entry.family() == dageist_catalog::Family::Rolling && label.ends_with("_by") {
            axis = axis.leave_out(
                format!("a literal of Int64 then {label}, imploded"),
                "the filler gives a rolling method that follows a key the window 1d and an integer \
                 literal without an explicit dtype as the key, which Polars casts to Int32 and \
                 refuses the length beside, after its check of the membership; the walk leaves the \
                 dtype of such a key not known and does not tell the type of window from it, as \
                 it does for a key that is a column of a known class, which the grids of the \
                 rolling methods hold (#374)",
            );
            continue;
        }
        if let Ok(called) = axes::call_of(entry, Some(int64)) {
            axis = axis.with(
                labelled(
                    &gathered(&DataType::Int64),
                    &format!("a literal of Int64 then {label}, imploded"),
                ),
                Form {
                    literal_call: Some(entry),
                    ..Form::of(expression_from(integer.call(), vec![called, implode()]))
                },
            );
        }
    }
    // A list literal is a scalar of the dtype `List(T)`, whose inner dtype is inferred as Python
    // infers it: every sequence of the classes of two elements, empty and all null among them, and
    // the list of one element of every class given the dtype of a list of that class.
    for (label, list) in lists::sequences(2).iter() {
        axis = axis.with(
            labelled(
                &gathered(&DataType::Int64),
                &format!("a list literal {label}"),
            ),
            Form::of(list.expression(None)),
        );
    }
    for class in Representative::ALL {
        if let Some((list, word)) = lists::one_of_class(class) {
            axis = axis.with(
                labelled(
                    &gathered(&polars_example_dtype(class)),
                    &format!("a list literal {} as {word}", list.label()),
                ),
                Form::of(list.expression(Some(&word))),
            );
        }
    }
    let axis = axis
        .with(
            labelled(&DataType::Null, "a null"),
            Form::of(expression_from(
                call("polars.lit", json!({ "value": { "boolean": null } })),
                Vec::new(),
            )),
        )
        .leave_out(
            "a list of lists literals",
            "a document holds a list literal one level deep: its elements are integers, floats, \
             strings, Booleans and nulls",
        );
    axes::calls_of_run(axis, |form| form.literal_call.map(|entry| ((), entry)))
}

/// The original operand expressions and the column of empty lists, exercised with the original
/// right key.
fn original_forms() -> Choices<Form> {
    let integer = literals::one_of(Representative::Int64).expect("an integer literal");
    let cast = || call("Expr.cast", json!({ "dtype": { "dtype": "Int64" } }));
    let empty = World::get().column("empty lists");
    let forms = [
        ("empty lists", column(&empty.name)),
        (
            "a literal cast twice, imploded",
            expression_from(integer.call(), vec![cast(), cast(), implode()]),
        ),
        (
            "a literal added to a literal, imploded",
            expression_from(
                integer.call(),
                vec![
                    call("Expr.add", json!({ "other": integer.expression() })),
                    implode(),
                ],
            ),
        ),
    ];
    let list = gathered(&DataType::Int64);
    Choices::of(
        "form",
        forms
            .into_iter()
            .map(|(what, other)| (labelled(&list, what), Form::of(other))),
    )
}

/// The values, each a column of the world, labelled by how deeply it nests.
fn receivers(name: &'static str) -> Choices<Column> {
    World::get()
        .columns(name)
        .relabel(|label, column| labelled(&column.dtype, label))
}

/// Whether `is_in` is asked as a value or as a join's key. A select stands for every context of a
/// value: the walk judges `is_in` by what it gives, which only a join's key holds to be
/// elementwise.
fn value_or_key() -> Choices<Context> {
    contexts::step_contexts("context")
        .keep_unless(|_, context| {
            (!matches!(context.outer(), Outer::Select | Outer::JoinLeft)).then(|| {
                "the walk judges is_in by what it gives, the same in every context of a value, \
                 which a select stands for"
                    .to_owned()
            })
        })
        .relabel(|_, context| {
            if context.outer() == Outer::Select {
                "select".to_owned()
            } else {
                "key".to_owned()
            }
        })
}

/// The values of a Boolean parameter: true and false.
fn booleans(name: &'static str) -> Choices<bool> {
    Choices::of(name, [("false", false), ("true", true)])
}

#[derive(Default)]
struct Point {
    receiver: Option<Column>,
    form: Option<Form>,
    nulls_equal: bool,
    context: Option<Context>,
}

fn is_in_case(point: &Point, right: &DataFrame) -> Result<Case, String> {
    let receiver = point.receiver.as_ref().ok_or("no receiver")?;
    let form = point.form.as_ref().ok_or("no form")?;
    let looked_up = column_then(
        &receiver.name,
        vec![call(
            "Expr.is_in",
            json!({ "other": form.other, "nulls_equal": boolean(point.nulls_equal) }),
        )],
    );
    let world = World::get();
    let mut connections = Connections::new();
    if let Some((name, list)) = &form.list {
        connections = connections.list(name, list.clone());
    }
    match point.context.expect("a context").outer() {
        Outer::Select => Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(vec![looked_up]) }),
            world.frame().clone(),
            connections,
        ),
        // The key of the other side is its Boolean column, of the dtype `is_in` gives.
        _ => Case::of_step(
            "LazyFrame.join",
            json!({
                "other": { "table": "other" },
                "left_on": many(vec![looked_up]),
                "right_on": many(vec![column("rf")]),
            }),
            world.frame().clone(),
            connections.table("other", right.clone()),
        ),
    }
}

/// What the grid of `is_in` names: the deprecated form and operands the walk cannot type.
fn known() -> Vec<Known<Kind>> {
    let mut known = Vec::new();
    // A list literal whose elements its dtype cannot hold: Python's constructor of a series refuses
    // it, and the walk does not read the values.
    known.push(
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new().contains_one_of("form", ["a list literal"]),
            "a value of a dtype the list's dtype casts, that it cannot hold: an integer out of the \
             range the dtype holds, or a string that parses as no Date, Datetime or Time: the step \
             engine refuses the step as it builds the list, as Python does, and the walk does not \
             read the values (#259)",
        )
        .saying_one_of(&[
            "could not find an appropriate format to parse",
            "conversion from",
            "found value of type Int64: ",
        ])
        .shared(),
    );
    // The deprecated form: what is looked up in is nested as the value is, which Polars accepts
    // with a warning that it is ambiguous (pola-rs/polars#22149). The rule refuses it.
    for level in ["0 ", "1 "] {
        known.push(
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .starts("receiver", level)
                    .starts("form", level),
                "the deprecated form, nested as the value is, which the rule is-in-takes-a-list \
                 refuses and Polars accepts with a warning (pola-rs/polars#22149)",
            )
            .saying("rule is-in-takes-a-list"),
        );
    }
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().starts("form", "?"),
            "what is looked up in is of a dtype with no class of the tables (a list of lists, of \
             structs, a binary, a categorical, an enum), so the walk cannot tell that Polars \
             refuses it and leaves it to the step's execution (#237)",
        )
        .saying("cannot check for"),
    );
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().starts("receiver", "?"),
            "the value is of a dtype with no class of the tables (a binary, a categorical, an \
             enum), so the walk cannot tell what it may be looked up in and leaves it to the \
             step's execution (#237)",
        )
        .saying("cannot check for"),
    );
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("context", "select").one_of(
                "form",
                [
                    "1 a literal of Int64 then Expr.replace_strict, imploded",
                    "1 a literal of Int64 then Expr.sort_by, imploded",
                ],
            ),
            "the walk loses the dtype of the literal through replace_strict with a replacement \
             without an explicit dtype or sort_by with a key without an explicit dtype. Polars \
             resolves the imploded result to List(Int32) or List(Int64), respectively, and refuses \
             incompatible membership (#237)",
        )
        .saying("cannot check for"),
    );
    // The deprecated form where one side is of such a dtype: the walk does not know the dtype, so
    // it cannot tell that the nesting is equal, and only the step's execution refuses it by the
    // rule. Polars injects an implode for the deprecated form, which leaves a join's key not
    // elementwise.
    for (receiver, form) in [("?0", "?0"), ("?0", "0 "), ("0 ", "?0")] {
        known.push(
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new()
                    .is("context", "key")
                    .starts("receiver", receiver)
                    .starts("form", form),
                "the deprecated form with a dtype of no class on one side: Polars gathers what is \
                 looked up in into a list for it, which leaves a join's key not elementwise, and \
                 the walk, which does not know the dtype, cannot tell that it is the deprecated \
                 form (#237)",
            )
            .saying("elementwise"),
        );
    }
    known
}

fn is_in_grid(name: &'static str, forms: Choices<Form>) -> Grid<Point> {
    Grid::<Point>::new(name)
        .axis(receivers("receiver"), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(forms, |point, form| point.form = Some(form.clone()))
        .axis(booleans("nulls_equal"), |point, equal| {
            point.nulls_equal = *equal
        })
        .axis(value_or_key(), |point, context| {
            point.context = Some(*context)
        })
}

#[test]
fn is_in_given_each_form_of_other_is_what_polars_says_as_a_value_and_as_a_key() {
    let question = Question::any_refusal().at(Depth::Execution);
    is_in_grid("is-in", forms())
        .judge(|point| question.judge(is_in_case(point, World::get().other())))
        .assert_agree(&known(), 10_000);
}

#[test]
fn is_in_given_empty_lists_or_a_cast_or_summed_literal_agrees_with_polars() {
    let right = df!("rf" => [true, false, true]).expect("the other table");
    let question = Question::any_refusal().at(Depth::Execution);
    let known: Vec<_> = known().into_iter().map(Known::shared).collect();
    is_in_grid("is-in-original-operands", original_forms())
        .judge(|point| question.judge(is_in_case(point, &right)))
        .assert_agree(&known, 936);
}

/// The column `implode` follows, how many times, and what `maintain_order` is given.
#[derive(Default)]
struct Imploded {
    receiver: Option<Column>,
    times: usize,
    order: Option<bool>,
}

/// The settings of `implode`'s Boolean parameter `maintain_order`: its default, and each way.
fn maintain_order() -> Choices<Option<bool>> {
    let implode = dageist_catalog::entry("Expr.implode").expect("implode");
    let boolean = implode
        .parameters()
        .iter()
        .find(|parameter| parameter.kind() == ParameterKind::Boolean)
        .expect("a flag of implode");
    Choices::of(
        boolean.name(),
        [
            ("default", None),
            ("true", Some(true)),
            ("false", Some(false)),
        ],
    )
}

#[test]
fn implode_is_refused_where_polars_refuses_it_and_gives_the_dtype_polars_gives() {
    let grid = Grid::<Imploded>::new("implode")
        .axis(World::get().columns("receiver"), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(
            Choices::of("times", [("once", 1_usize), ("twice", 2)]),
            |point, times| point.times = *times,
        )
        .axis(maintain_order(), |point, order| point.order = *order);
    let question = Question::any_refusal().at(Depth::Execution).with_dtypes();
    grid.judge(|point| {
        question.judge((|| {
            let receiver = point.receiver.as_ref().ok_or("no receiver")?;
            let method = match point.order {
                None => implode(),
                Some(keep) => call("Expr.implode", json!({ "maintain_order": boolean(keep) })),
            };
            let expression = then(column(&receiver.name), vec![method; point.times]);
            Case::of_step(
                "LazyFrame.select",
                json!({ "exprs": many(vec![expression]) }),
                World::get().frame().clone(),
                Connections::new(),
            )
        })())
    })
    .assert_agree(&[], 100);
}
