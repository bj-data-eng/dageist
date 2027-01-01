//! The grids of this file hold a list literal, `polars.lit` of a list, to Polars. They check that
//! the walk and Polars both allow or both refuse the step of each cell.
//!
//! Python infers a list as a scalar of the dtype `List(T)`: `lit([1, 2, 3])` is `List(Int64)`,
//! `lit([])` and `lit([None])` are `List(Null)`, and `lit(values, dtype=List(T))` builds the list
//! of that dtype, strictly, as the constructor of a series does. The grids cross:
//!
//! - every sequence of the classes of a list's elements, of zero to four elements, which Python
//!   infers the dtype from by the first element that is not null and by what follows it, with every
//!   dtype a list is given, a list of each scalar dtype, each scalar dtype itself and a list of
//!   lists;
//! - every value at the edges of every class, as the one element of a list, with the same dtypes,
//!   and the strings a `Datetime`, a date or a `Time` is parsed from;
//! - lists of every group in every context, alone in a select and beside a column, in
//!   `with_columns`, as the key of a window, a group by or a join, in an aggregation, a filter, a
//!   condition, over a window and as a pivot's aggregate;
//! - every expression parameter of the catalogue given a list in place of its value, beside a
//!   column of every class, in a select and in a window;
//! - `shift` filled with a list.
//!
//! A list literal is a scalar whatever the table has, so a select of one on a table of zero rows
//! gives a row, as a literal does. Every cell is asked of the rows and of a table of zero rows.
//!
//! What the axes leave out, they say: a list of lists, which a document does not hold, and a dtype
//! of an array, which a document cannot write.
//!
//! One difference with Python Polars 2.2.0 is no outcome of a cell, since the walk and the engine
//! both refuse: a string in a list literal of `Duration` is a null in Python's, and the engine
//! refuses it. A list literal of another dtype reads a string it can read (`Date`, `Time`,
//! `Datetime`, `Decimal`, `String`) and refuses one it cannot, so the null is not what Polars is
//! meant to give. The test `a_string_in_a_list_literal_of_durations_is_refused_by_both` holds
//! those cells as cells both refuse, and the grids cross them with every other.

use dageist_fuzz::grid::Scale;
use dageist_fuzz::grid::{Choices, Grid, Known, Outcome, Pattern};
use dageist_polars_fuzz::axes::{self, Param};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{call, column, column_call, expression_from, integer_literal, many};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Question};
use dageist_polars_fuzz::lists::{self, InnerDtype, Listed};
use dageist_polars_fuzz::world::{Column, World};
use serde_json::{Value, json};

use super::rolling::{ExpressionContext, known_unbuildable};

/// What a list is asked beside: no column, or an integer column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Beside {
    /// The list alone, which is a scalar whatever the table has.
    Alone,
    /// A column, to whose rows Polars broadcasts the list.
    AColumn,
}

fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_dtypes()
        .with_the_empty_table()
}

/// The case of `item` in a select of the world's table, alone or beside a column.
fn select_of(item: Value, beside: Beside) -> Result<Case, String> {
    let mut items = vec![item];
    if beside == Beside::AColumn {
        items.push(column("n"));
    }
    Case::of_step(
        "LazyFrame.select",
        json!({ "exprs": many(items) }),
        World::get().of(&["Int64"]),
        Connections::new(),
    )
}

#[derive(Default)]
struct ListLiteral {
    list: Option<Listed>,
    word: Option<Option<String>>,
    beside: Option<Beside>,
}

fn list_literal_case(point: &ListLiteral) -> Result<Case, String> {
    let list = point.list.as_ref().ok_or("no list")?;
    let word = point.word.as_ref().ok_or("no dtype")?;
    select_of(
        list.expression(word.as_deref()),
        point.beside.ok_or("no neighbour")?,
    )
}

fn beside() -> Choices<Beside> {
    Choices::of(
        "beside",
        [("alone", Beside::Alone), ("a column", Beside::AColumn)],
    )
}

fn list_literal_grid(name: &'static str, lists: Choices<Listed>) -> Grid<ListLiteral> {
    Grid::<ListLiteral>::new(name)
        .axis(lists, |point, list| point.list = Some(list.clone()))
        .axis(lists::dtype_words_of_run(), |point, word| {
            point.word = Some(word.clone());
        })
        .axis(beside(), |point, beside| point.beside = Some(*beside))
}

/// What the grids of the contexts and the parameters name beside the value of a list: where a list
/// literal is a scalar of its dtype that Polars reads as the many values a parameter takes.
fn known_parameters() -> Vec<Known<Kind>> {
    let mut known = known_values();
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("column", "Date")
                .is("parameter", "Expr.dt.add_business_days(holidays)"),
            "a date that is no business day, given `roll` as `raise` by its default, which Polars \
             finds at execution: the data decide",
        )
        .saying("is not a business date")
        .shared(),
    );
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("parameter", "Expr.list.set_difference(other)"),
            "Polars resolves the dtype of a set of two lists as the receiver's at schema \
             resolution and gives the elements of the supertype of both by the rows, so the dtype \
             of its schema is not that of its rows, which the tables record as a refusal and the \
             walk keeps (a Polars bug candidate, #292)",
        )
        .saying("the schema says")
        .shared(),
    );
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("parameter", "Expr.list.set_difference(other)"),
            "Polars casts a list literal to the dtype of the receiver, as a scalar, where the \
             tables, measured with columns, record the cast of a column it refuses (#258)",
        )
        .saying("not supported")
        .shared(),
    );
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of("column", ["List(", "Array("]),
            "the tables do not measure the method on a list or an array of that inner dtype, \
             which Polars may panic on, so the rule element-dtype-is-measured leaves it out: \
             stricter by design",
        )
        .saying("rule element-dtype-is-measured"),
    );
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of("list", ["[]", "[null]", "[null, null]"]),
            "a list of nulls is a list of the dtype Null, which the tables do not measure, so the \
             rule element-dtype-is-measured leaves the method out: stricter by design",
        )
        .saying("rule element-dtype-is-measured"),
    );
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of(
                "parameter",
                [
                    "Expr.approx_quantile(quantile)",
                    "Expr.arr.count_matches(element)",
                    "Expr.replace(old)",
                    "Expr.replace_strict(new)",
                ],
            ),
            "Polars reads a list literal, given where it takes the values to look for or to put, \
             as those values: the quantiles that `approx_quantile` asks, the values `replace` \
             replaces, and the values `replace_strict` gives. The walk reads it through the tables \
             of a column of lists, which they refuse (#258)",
        )
        .saying_one_of(&[
            "casting from Int",
            "must be a scalar value in",
            "failed to determine supertype of list",
        ]),
    );
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("parameter", "Expr.is_in(other)"),
            "Polars accepts a list literal as the collection to look up a list in, as it accepts \
             one given to a list whose elements it nests as deeply, and deprecates it; the form is \
             omitted, so the walk refuses it by design",
        )
        .saying("rule is-in-takes-a-list"),
    );
    // A Boolean or a null divided by a list of Booleans: the two pairs whose schema is not that of
    // their rows. The other two give the dtype they resolve, or panic, and the tables say so.
    let booleans = ["[true]", "[true, true]", "[true, null]", "[null, true]"];
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("column", "Boolean")
                .is("parameter", "Expr.floordiv(other)")
                .one_of("list", booleans),
            "Polars resolves the floor quotient of a Boolean by a list of Booleans as a list of \
             Booleans at schema resolution and gives a list of UInt32 by the rows, so the dtype of \
             its schema is not that of its rows, which the walk refuses (a Polars bug candidate, \
             #292)",
        )
        .saying("the schema says List(Boolean) and the rows give"),
    );
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("column", "Null")
                .is("parameter", "Expr.truediv(other)")
                .one_of("list", booleans),
            "Polars resolves the quotient of a null by a list of Booleans as a list of Booleans at \
             schema resolution and gives a list of floats by the rows, so the dtype of its schema \
             is not that of its rows, which the walk refuses (a Polars bug candidate, #292); the \
             floor quotient of a null by a list of Booleans panics in the in-memory and the \
             streaming engine, which the tables record as a refusal",
        )
        .saying("the schema says List(Boolean) and the rows give"),
    );
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(
                "parameter",
                [
                    "Expr.add(other)",
                    "Expr.floordiv(other)",
                    "Expr.truediv(other)",
                ],
            ),
            "lists added or divided are done element by element, and Polars refuses lists of \
             another length at execution, which the data decide",
        )
        .saying("list lengths differed"),
    );
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().contains_one_of("column", ["Array("]).one_of(
                "parameter",
                ["Expr.extend_constant(value)", "Expr.index_of(element)"],
            ),
            "in `extend_constant(value)` and `index_of(element)` on an `Array`, Polars casts a \
             list literal to the width of that array. It refuses a literal with another count of \
             elements. The walk does not carry the count of elements of a list literal, so it \
             takes each count alike (#259)",
        )
        .saying("not all elements have the specified width"),
    );
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("parameter", "Expr.replace_strict(new)"),
            "Polars reads a list literal as the values `replace_strict` gives: one for each value \
             it replaces, or one in total. It refuses another count. It also refuses a dtype for \
             which it finds no supertype with the column. The walk does not read either fact \
             (#259)",
        )
        .saying_one_of(&[
            "`new` input for `replace` must have the same length",
            "failed to determine supertype of",
        ]),
    );
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("parameter", "Expr.replace(old)"),
            "Polars reads a list literal as the values `replace` replaces and casts them to the \
             dtype of a list column, which it refuses for an integer; the walk does not read them \
             so (#259)",
        )
        .saying("casting from"),
    );
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(
                "parameter",
                ["Expr.eq(other)", "Expr.search_sorted(element)"],
            ),
            "Polars casts a list literal of strings to the dtype of the receiver, a list of \
             Booleans, dates or Datetimes, and refuses that cast. The walk does not tell the \
             dtypes of their elements apart there (#259)",
        )
        .saying_one_of(&[
            "casting from Utf8View to Boolean",
            "casting from string to date",
            "casting from string to datetime",
        ]),
    );
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("column", "List(Struct(x: Int64, y: String))")
                .one_of(
                    "parameter",
                    ["Expr.eq(other)", "Expr.search_sorted(element)"],
                ),
            "Polars casts a list literal of strings to the structs of the receiver, and refuses \
             that cast. The tables measured a column of lists of `String`, which it takes (#259)",
        )
        .saying("must specify one field in the struct"),
    );
    known
}

/// What the grid of the fill of `shift` names.
fn known_fills() -> Vec<Known<Kind>> {
    let mut known = known_values();
    let nested: Vec<String> = World::get()
        .classes("column")
        .iter()
        .map(|(label, _)| label.to_owned())
        .collect();
    let (scalars, nesting): (Vec<_>, Vec<_>) = nested.into_iter().partition(|label| {
        !label.starts_with("List(") && !label.starts_with("Array(") && label != "Null"
    });
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of("column", nesting),
            "the tables measured the fill of a list, an array or a null with a numeric value, \
             which Polars refuses to cast to a list. A list literal is a scalar of the column's \
             dtype, which Polars fills it with, as a list of the receiver's elements (#258)",
        )
        .saying("casting from"),
    );
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("column", scalars)
                .is("context", "window"),
            "a column whose dtype is not `List`, `Array` or `Null`, filled with a list literal, \
             keeps its dtype and drops the fill in a window, in the in-memory and the streaming \
             engine, which the walk refuses (a Polars bug candidate, #292)",
        )
        .saying("casting from"),
    );
    known
}

/// What the grids of the elements name: a value or a string the dtype the list is given cannot hold
/// is refused by the step engine as it builds the list, as Python's constructor refuses it, which
/// the walk does not foretell (#259).
fn known_values() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.push(
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new().starts("dtype", "List("),
            "a value of a group the dtype given to the list reads, that it cannot hold: an integer \
             out of the range of the dtype, or a string that does not parse as a date, a Datetime \
             or a Time: the step engine refuses the step as it builds the list, as Python's \
             constructor of a series does, and the walk does not read the values (#259)",
        )
        .saying_one_of(&[
            "could not find an appropriate format to parse",
            "conversion from",
            "found value of type Int64: ",
        ])
        .shared(),
    );
    known
}

#[test]
fn a_list_of_every_sequence_of_elements_is_what_polars_says_with_every_dtype() {
    let question = question();
    list_literal_grid("list-literal-sequences", lists::sequences_of_run(4))
        .judge(|point| question.judge(list_literal_case(point)))
        .assert_agree(&known_values(), 2_000);
}

/// A string in a list literal of `Duration` is refused by the walk and by the engine, which is a
/// difference with Python Polars 2.2.0 that no cell names, as the two agree: Python makes a null of
/// the string, for a string alone and for one beside nulls, and refuses a string beside an integer.
/// The null is not what Polars is meant to give: a list literal of another dtype reads a string it
/// can read (`Date`, `Time`, `Datetime`, `Decimal`, `String`) and refuses one it cannot, so the
/// engine stays strict, and a change that lets a string through, in the walk or in the engine,
/// turns these cells into ones that disagree.
#[test]
fn a_string_in_a_list_literal_of_durations_is_refused_by_both() {
    let question = question();
    let durations: Vec<Option<String>> = lists::dtype_words_of_run()
        .iter()
        .filter_map(|(_, word)| word.clone())
        .filter(|word| word.starts_with("List(Duration"))
        .map(Some)
        .collect();
    assert!(
        !durations.is_empty(),
        "no list of `Duration` among the dtypes"
    );
    for items in [
        vec![InnerDtype::String],
        vec![InnerDtype::String, InnerDtype::String],
        vec![InnerDtype::String, InnerDtype::Null],
        vec![InnerDtype::Null, InnerDtype::String],
    ] {
        let list = Listed::of(items.iter().map(|item| item.written()).collect());
        for word in &durations {
            for beside in [Beside::Alone, Beside::AColumn] {
                let point = ListLiteral {
                    list: Some(list.clone()),
                    word: Some(word.clone()),
                    beside: Some(beside),
                };
                let judged = question.judge(list_literal_case(&point));
                assert_eq!(
                    judged.outcome().kind(),
                    Kind::BothRefuse,
                    "{}: {}",
                    list.label_as(word.as_deref()),
                    judged.outcome().said()
                );
            }
        }
    }
}

#[test]
fn a_list_of_one_value_at_the_edges_is_what_polars_says_with_every_dtype() {
    let question = question();
    list_literal_grid("list-literal-values", lists::of_each_value())
        .judge(|point| question.judge(list_literal_case(point)))
        .assert_agree(&known_values(), 2_000);
}

#[test]
fn a_list_of_strings_a_temporal_value_is_parsed_from_is_what_polars_says_with_every_dtype() {
    let question = question();
    list_literal_grid("list-literal-datetimes", lists::temporal_strings())
        .judge(|point| question.judge(list_literal_case(point)))
        .assert_agree(&known_values(), 200);
}

/// The lists the grids of the contexts and of the parameters cross: one of each group of the
/// sequences up to two elements, whose first and next elements decide what Python makes of them,
/// and a list of a date, whose dtype is inferred as a list of its dtype.
fn lists_of_each_inner_dtype() -> Choices<(Listed, Option<&'static str>)> {
    let mut axis = Choices::new("list");
    for (label, list) in lists::sequences(2).iter() {
        axis = axis.with(label.to_owned(), (list.clone(), None));
    }
    for (label, list) in lists::temporal_strings().iter().take(1) {
        axis = axis.with(
            format!("{label} as List(Date)"),
            (list.clone(), Some("List(Date)")),
        );
    }
    axis
}

#[derive(Default)]
struct InContext {
    expression_context: Option<ExpressionContext>,
    list: Option<(Listed, Option<&'static str>)>,
}

fn context_case(point: &InContext) -> Result<Case, String> {
    let (list, word) = point.list.as_ref().ok_or("no list")?;
    let held = list.expression(*word);
    let working = World::get().of(&["Int64"]);
    case_at(point.expression_context.ok_or("no context")?, held, working)
}

/// The case of `held` at `expression_context`.
fn case_at(
    expression_context: ExpressionContext,
    held: Value,
    working: polars::prelude::DataFrame,
) -> Result<Case, String> {
    match expression_context {
        ExpressionContext::Context(context) => contexts::at(context, held, working),
        ExpressionContext::Window | ExpressionContext::WindowThatJoins => {
            let mut over = json!({ "partition_by": many(vec![column("k")]) });
            if expression_context == ExpressionContext::WindowThatJoins {
                over["mapping_strategy"] = json!({ "choice": "join" });
            }
            Case::of_step(
                "LazyFrame.select",
                json!({ "exprs": many(vec![dageist_polars_fuzz::doc::then(
                    held,
                    [call("Expr.over", over)],
                )]) }),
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
                "values": { "columns": ["n"] },
                "aggregate_function": held,
            }),
            working,
            Connections::new().table(
                "on_k",
                polars::prelude::df!("k" => ["a", "b"]).expect("the values"),
            ),
        ),
    }
}

#[test]
fn a_list_is_in_every_context_as_polars_says() {
    let question = question();
    Grid::<InContext>::new("list-literal-contexts")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(lists_of_each_inner_dtype(), |point, list| {
            point.list = Some(list.clone());
        })
        .judge(|point| question.judge(context_case(point)))
        .assert_agree(&known_values(), 200);
}

/// A call of a method whose parameter `param` is given the list, on a column of a class.
#[derive(Default)]
struct Parameter {
    column: Option<Column>,
    param: Option<Param>,
    list: Option<(Listed, Option<&'static str>)>,
    window: bool,
}

fn parameter_case(point: &Parameter) -> Result<Case, String> {
    let column_held = point.column.as_ref().ok_or("no column")?;
    let param = point.param.as_ref().ok_or("no parameter")?;
    let (list, word) = point.list.as_ref().ok_or("no list")?;
    let varied = list.expression(*word);
    let item = expression_from(
        column_call(&column_held.name),
        vec![call(
            param.method(),
            axes::arguments(param, &varied, column_held)?,
        )],
    );
    let working = World::get().of(&[&column_held.label]);
    let expression_context = if point.window {
        ExpressionContext::Window
    } else {
        super::rolling::select()
    };
    case_at(expression_context, item, working)
}

/// Every expression parameter of the catalogue, which a quick run keeps one of for each way the
/// walk and Polars tell them apart: the role of the parameter, whether Polars reads it as a scalar,
/// whether Polars broadcasts a receiver of one value to the values the parameter is given, in a
/// window or not, and the family of its method.
fn parameters() -> Choices<Param> {
    axes::expression_parameters("parameter").one_of_each(
        Scale::of_run(),
        "role, reading of a scalar, broadcasting and family of the method",
        |_, param| {
            format!(
                "{:?} {:?} {} {} {:?}",
                param.parameter.role(),
                param.parameter.scalar_form(),
                param.parameter.broadcasts(),
                param.parameter.broadcasts_in_a_window(),
                param.entry.family()
            )
        },
    )
}

fn windows() -> Choices<bool> {
    Choices::of(
        "where",
        [("a select", false), ("a window over a key", true)],
    )
}

#[test]
fn a_list_given_as_any_expression_parameter_is_what_polars_says_in_a_select_and_a_window() {
    let question = question();
    Grid::<Parameter>::new("list-literal-parameters")
        .axis(World::get().classes("column"), |point, held| {
            point.column = Some(held.clone());
        })
        .axis(parameters(), |point, param| point.param = Some(*param))
        .axis(lists_of_each_inner_dtype(), |point, list| {
            point.list = Some(list.clone());
        })
        .axis(windows(), |point, window| point.window = *window)
        .judge(|point| question.judge(parameter_case(point)))
        .assert_agree(&known_parameters(), 2_000);
}

/// `shift` of a column, given a list as its fill value.
#[derive(Default)]
struct Shifted {
    column: Option<Column>,
    list: Option<(Listed, Option<&'static str>)>,
    expression_context: Option<ExpressionContext>,
}

fn shifted_case(point: &Shifted) -> Result<Case, String> {
    let held = point.column.as_ref().ok_or("no column")?;
    let (list, word) = point.list.as_ref().ok_or("no list")?;
    let item = expression_from(
        column_call(&held.name),
        vec![call(
            "Expr.shift",
            json!({ "n": integer_literal(1), "fill_value": list.expression(*word) }),
        )],
    );
    case_at(
        point.expression_context.ok_or("no context")?,
        item,
        World::get().of(&[&held.label]),
    )
}

#[test]
fn a_shift_filled_with_a_list_is_what_polars_says_for_every_column() {
    let question = question();
    Grid::<Shifted>::new("list-literal-shift-fill")
        .axis(World::get().classes("column"), |point, held| {
            point.column = Some(held.clone());
        })
        .axis(lists_of_each_inner_dtype(), |point, list| {
            point.list = Some(list.clone());
        })
        .axis(
            ExpressionContext::select_only(
                "the fill is crossed in a select and in a window: a context does not read it \
                 differently",
            )
            .and(Choices::of(
                "context",
                [("window", ExpressionContext::Window)],
            )),
            |point, expression_context| point.expression_context = Some(*expression_context),
        )
        .judge(|point| question.judge(shifted_case(point)))
        .assert_agree(&known_shift_fills(), 100);
}

/// The lines of the shifts filled with a list: those of the fills, and that of a list of strings
/// that fills an `Enum`.
fn known_shift_fills() -> Vec<Known<Kind>> {
    let mut known = known_fills();
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("column", ["Array(Enum, 2)", "List(Enum)"])
                .one_of(
                    "list",
                    [
                        r#"["1", "1"]"#,
                        r#"["1", null]"#,
                        r#"["1"]"#,
                        r#"[null, "1"]"#,
                    ],
                ),
            "the rule refuses a list of `String` literals that fills a list or an array of an \
             `Enum`, as Polars plans another dtype than it gives for some such fills; Polars takes \
             these, whose strings are categories: stricter by design (a Polars bug candidate, \
             #292)",
        )
        .saying("rule enum-fill-takes-no-string-literal"),
    );
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("column", "List(Struct(x: Int64, y: String))")
                .one_of(
                    "list",
                    [
                        r#"["1", "1"]"#,
                        r#"["1", null]"#,
                        r#"["1"]"#,
                        r#"[null, "1"]"#,
                    ],
                ),
            "Polars casts a list literal of strings to the structs of the column, and refuses that \
             cast. The tables measured the fill as a column of lists of `String`, which it takes \
             (#259)",
        )
        .saying("must specify one field in the struct"),
    );
    known
}
