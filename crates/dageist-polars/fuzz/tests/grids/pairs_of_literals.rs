//! The grids of this file ask about a method that follows a numeric literal without an explicit
//! dtype and is given another one. Neither literal has a dtype for the other to adapt to. Polars is
//! the judge.
//!
//! Polars finds the supertype of two such literals, which is one again: a `dyn float` where one of
//! them is a float, and otherwise a `dyn int` of a value that needs the smallest dtype that holds
//! both. A call that gives back the dtype it follows, as `add` and `abs` do, gives that literal,
//! which adapts to a column as a literal does. A call that gives another dtype, as `truediv` and
//! the comparisons do, settles it.
//!
//! The first grid crosses both literals, at the edges of every class, with every method that reads
//! a literal by a role beside the value it follows, in every context. The second puts the call
//! beside a column of every numeric class, before a method of each role and as its argument. The
//! third does the same with one literal and each call that gives back the dtype it follows: with no
//! argument, or with a typed operand beside which the literal keeps its dtype. The fourth puts the
//! literal and its call beside a column of every class that is not numeric. The fifth asks the rows
//! of a pair.
//!
//! The walk does not tell what some literals give beside a column, such as an integer that the
//! column cannot hold (#227). `literal.rs` crosses those literals alone. In the second and the
//! third grid, a cell that the walk cannot tell is a difference where the walk tells the
//! same cell with each literal alone in place of the call.

use dageist_catalog::allowed::{Context, Outer, Representative, is_numeric};
use dageist_catalog::{Entry, Kind as ParameterKind, Role};
use dageist_fuzz::grid::{Choices, Grid, Scale, Verdicts};
use dageist_polars_fuzz::axes::{self, Does, Param};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{call, column_call, expression_from, many};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Outcome, Question};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::world::{Column, World};
use serde_json::{Value, json};

/// The numeric literals at the edges of every class. A quick run keeps one integer of each sign and
/// smallest class, and one float that `Float32` holds and one out of its range.
fn numeric_literals(name: &'static str) -> Choices<Written> {
    literals::edge_integers()
        .and(literals::edge_floats())
        .named(name)
        .one_of_each(
            Scale::of_run(),
            "sign and smallest class of the literals",
            |_, written| match written {
                Written::Integer(value) => {
                    let (sign, class) = literals::sign_and_dtype_of_integer(*value);
                    (sign, class)
                }
                Written::Float(value) if value.abs() <= f64::from(f32::MAX) => (0, "Float32"),
                _ => (0, "Float64"),
            },
        )
}

/// The parameters that stand beside the value the method follows: a literal given to one adapts to
/// that value, or keeps the dtype it has alone beside it.
fn parameters(name: &'static str) -> Choices<Param> {
    axes::literal_parameters(name).keep_unless(|_, param| {
        let why = match param.role() {
            Role::Operand
            | Role::Filler
            | Role::Exponent
            | Role::Divisor
            | Role::RoundedDivisor
            | Role::Base
            | Role::Bound => return None,
            Role::Count | Role::Length => {
                "it counts rows or characters, whatever the dtype of what the method follows is: \
                 `literal.rs` crosses its literals"
            }
            Role::Share => {
                "it is a fraction, whatever the dtype of what the method follows is: `literal.rs` \
                 crosses its literals"
            }
            Role::Plain | Role::Element | Role::Member | Role::Peer => {
                "it is no operand beside the value the method follows"
            }
        };
        Some(why.to_owned())
    })
}

/// The parameters of a run beside a column: a quick run keeps one method of each behaviour for each
/// role, since the first grid holds every method.
fn parameters_of_run(name: &'static str) -> Choices<Param> {
    parameters(name).one_of_each(
        Scale::of_run(),
        "role, call family and table behaviour",
        |_, param| format!("{:?} {}", param.role(), axes::behaviour(param.entry)),
    )
}

/// The parameters of the methods that take no other expression, which would be another literal
/// beside the column.
fn parameters_alone() -> Choices<Param> {
    parameters("outer")
        .keep_unless(|_, param| {
            let expressions = param.entry.parameters().iter().filter(|parameter| {
                matches!(parameter.kind(), ParameterKind::Expression(_))
                    && !parameter.role().is_a_count()
            });
            (expressions.count() > 1).then(|| {
                "the grid gives its other expression a literal, whose dtype the walk does not tell \
                 beside a column that is not numeric (#227)"
                    .to_owned()
            })
        })
        .one_of_each(
            Scale::of_run(),
            "role, call family and table behaviour",
            |_, param| format!("{:?} {}", param.role(), axes::behaviour(param.entry)),
        )
}

/// The calls with no argument that give back the dtype they follow, for each value or for them all.
fn calls_that_keep(name: &'static str) -> Choices<&'static Entry> {
    let keeping = axes::calls_that_do(name, Does::Keeps, &literals::FALLBACKS)
        .and(axes::calls_that_do(
            name,
            Does::Aggregates,
            &literals::FALLBACKS,
        ))
        .named(name);
    axes::calls_of_run(keeping, |entry| Some(((), *entry)))
}

/// The calls after which a literal is still one: those with no argument that give back the dtype
/// they follow, and those given a typed operand beside which what they follow keeps its dtype.
fn calls_after_a_literal(name: &'static str) -> Choices<Value> {
    let one = || Written::Integer(1).expression(Some("Int8"));
    calls_that_keep(name)
        .map(|entry| call(entry.id().as_str(), json!({})))
        .with(
            "Expr.clip by an Int8",
            call(
                "Expr.clip",
                json!({ "lower_bound": one(), "upper_bound": one() }),
            ),
        )
        .with(
            "Expr.pow by an Int8",
            call("Expr.pow", json!({ "exponent": one() })),
        )
        .with(
            "Expr.log to an Int8",
            call("Expr.log", json!({ "base": one() })),
        )
}

/// An expression by its root and the methods that follow it.
#[derive(Clone)]
struct Held {
    root: Value,
    methods: Vec<Value>,
}

impl Held {
    fn literal(written: &Written) -> Self {
        Self {
            root: written.call(None),
            methods: Vec::new(),
        }
    }

    fn then(mut self, method: Value) -> Self {
        self.methods.push(method);
        self
    }

    fn expression(self) -> Value {
        expression_from(self.root, self.methods)
    }
}

/// The first literal followed by the method of `param`, given the second.
fn pair(first: &Written, param: &Param, second: &Written) -> Result<Held, String> {
    let int64 = World::get().column("Int64");
    let arguments = axes::arguments(param, &second.expression(None), int64)?;
    Ok(Held::literal(first).then(call(param.method(), arguments)))
}

/// What stands beside a column: the column, the method between the two, and which comes first.
#[derive(Default)]
struct Beside {
    outer: Option<Param>,
    column: Option<Column>,
    column_first: bool,
}

impl Beside {
    /// The case of a select of `held` beside the column.
    fn case(&self, held: Held) -> Result<Case, String> {
        let column = self.column.as_ref().expect("a column");
        let outer = self.outer.as_ref().expect("an outer method");
        let expression = if self.column_first {
            let arguments = axes::arguments(outer, &held.expression(), column)?;
            expression_from(
                column_call(&column.name),
                vec![call(outer.method(), arguments)],
            )
        } else {
            let other = expression_from(column_call(&column.name), Vec::new());
            let arguments = axes::arguments(outer, &other, column)?;
            held.then(call(outer.method(), arguments)).expression()
        };
        Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression]) }),
            World::get().of(&[&column.label]),
            Connections::new(),
        )
    }

    /// What is asked of a step that holds a call of `literals` beside the column. A walk that
    /// cannot tell the step counts where it tells the step with each of the literals alone in
    /// place of the call.
    fn question(&self, literals: &[&Written]) -> Question {
        let told = literals.iter().all(|written| {
            self.case(Held::literal(written))
                .is_ok_and(|case| case.is_told())
        });
        let question = Question::any_refusal().with_dtypes();
        if told {
            question.cannot_tell(|_| true)
        } else {
            question
        }
    }
}

/// The columns that a literal beside them adapts to, or the others of one value for each row.
fn columns(numeric: bool) -> Choices<Column> {
    World::get().classes("column").keep_unless(|_, column| {
        let class = column.class.expect("a column of a class");
        (is_numeric(class) != numeric).then(|| {
            if numeric {
                "it is not numeric, so no literal adapts to it: the fourth grid crosses it"
            } else {
                "it is numeric: the third grid crosses it"
            }
            .to_owned()
        })
    })
}

/// The columns of the fourth grid.
fn columns_that_are_not_numeric() -> Choices<Column> {
    columns(false).keep_unless(|_, column| {
        let class = column.class.expect("a column of a class");
        (class.is_nested() || matches!(class, Representative::Struct | Representative::Null)).then(
            || {
                "what the walk and Polars say of a number beside a list, an array, a struct or a \
                 null is about that column, not about the literal: `literal.rs` crosses them"
                    .to_owned()
            },
        )
    })
}

/// Adds the axes of what stands beside a column to `grid`.
fn beside_a_column<P: Default + Sync + AsMut<Beside> + 'static>(
    grid: Grid<P>,
    outers: Choices<Param>,
    columns: Choices<Column>,
) -> Grid<P> {
    grid.axis(outers, |point, param| point.as_mut().outer = Some(*param))
        .axis(columns, |point, column| {
            point.as_mut().column = Some(column.clone());
        })
        .axis(axes::orders("order"), |point, literal_first| {
            point.as_mut().column_first = !*literal_first;
        })
}

/// The methods beside a numeric column: a quick run keeps one of each role.
fn outers() -> Choices<Param> {
    parameters("outer").one_of_each(Scale::of_run(), "role", |_, param| {
        format!("{:?}", param.role())
    })
}

#[derive(Default)]
struct Pair {
    first: Option<Written>,
    param: Option<Param>,
    second: Option<Written>,
    context: Option<Context>,
    beside: Beside,
}

impl AsMut<Beside> for Pair {
    fn as_mut(&mut self) -> &mut Beside {
        &mut self.beside
    }
}

impl Pair {
    fn literals(&self) -> [&Written; 2] {
        [&self.first, &self.second].map(|written| written.as_ref().expect("a literal"))
    }

    fn held(&self) -> Result<Held, String> {
        let [first, second] = self.literals();
        pair(first, self.param.as_ref().expect("a method"), second)
    }
}

fn pairs(name: &'static str, parameters: Choices<Param>) -> Grid<Pair> {
    Grid::<Pair>::new(name)
        .axis(numeric_literals("first"), |point, written| {
            point.first = Some(written.clone());
        })
        .axis(parameters, |point, param| point.param = Some(*param))
        .axis(numeric_literals("second"), |point, written| {
            point.second = Some(written.clone());
        })
}

fn pair_verdicts() -> Verdicts<Outcome> {
    let question = Question::any_refusal().with_dtypes().cannot_tell(|_| true);
    pairs("pairs-of-literals", parameters("method"))
        .axis(contexts::contexts("context"), |point, context| {
            point.context = Some(*context);
        })
        .judge(|point| {
            question.judge(point.held().and_then(|held| {
                contexts::at(
                    point.context.expect("a context"),
                    held.expression(),
                    World::get().of(&["Int64"]),
                )
            }))
        })
}

fn pair_beside_a_column_verdicts() -> Verdicts<Outcome> {
    let grid = pairs(
        "pairs-of-literals-beside-a-column",
        parameters_of_run("method"),
    );
    beside_a_column(grid, outers(), columns(true)).judge(|point| {
        let question = point.beside.question(&point.literals());
        question.judge(point.held().and_then(|held| point.beside.case(held)))
    })
}

/// The pairs at the rows of a select, which the first grid asks at schema resolution alone.
fn pairs_at_the_rows_verdicts() -> Verdicts<Outcome> {
    let question = Question::any_refusal()
        .with_dtypes()
        .cannot_tell(|_| true)
        .at(Depth::Execution);
    pairs("pairs-of-literals-at-the-rows", parameters("method")).judge(|point| {
        question.judge(point.held().and_then(|held| {
            contexts::at(
                Context::step(Outer::Select),
                held.expression(),
                World::get().of(&["Int64"]),
            )
        }))
    })
}

#[derive(Default)]
struct Kept {
    literal: Option<Written>,
    call: Option<Value>,
    beside: Beside,
}

impl AsMut<Beside> for Kept {
    fn as_mut(&mut self) -> &mut Beside {
        &mut self.beside
    }
}

fn kept(name: &'static str, literals: Choices<Written>) -> Grid<Kept> {
    Grid::<Kept>::new(name)
        .axis(literals, |point, written| {
            point.literal = Some(written.clone());
        })
        .axis(calls_after_a_literal("call"), |point, call| {
            point.call = Some(call.clone());
        })
}

impl Kept {
    fn literal(&self) -> &Written {
        self.literal.as_ref().expect("a literal")
    }

    /// The case of the literal through the call beside the column.
    fn case(&self) -> Result<Case, String> {
        let call = self.call.clone().expect("a call");
        self.beside.case(Held::literal(self.literal()).then(call))
    }
}

fn kept_literal_beside_a_column_verdicts() -> Verdicts<Outcome> {
    let grid = kept("kept-literal-beside-a-column", numeric_literals("literal"));
    beside_a_column(grid, outers(), columns(true)).judge(|point| {
        point
            .beside
            .question(&[point.literal()])
            .judge(point.case())
    })
}

fn kept_literal_beside_another_dtype_verdicts() -> Verdicts<Outcome> {
    let literals = Choices::of(
        "literal",
        [Written::Integer(1), Written::Float(1.5)].map(|written| (written.label(), written)),
    )
    .leave_out(
        "every other numeric literal",
        "the grid holds the dtype of a literal beside a column that no literal adapts to, which \
         its value does not decide",
    );
    let question = Question::any_refusal().with_dtypes().cannot_tell(|_| true);
    let grid = kept("kept-literal-beside-another-dtype", literals);
    beside_a_column(grid, parameters_alone(), columns_that_are_not_numeric())
        .judge(|point| question.judge(point.case()))
}

#[test]
fn a_call_of_two_literals_without_an_explicit_dtype_gives_the_dtype_polars_gives() {
    pair_verdicts().assert_agree(&[], 100_000);
}

#[test]
fn a_call_of_two_literals_without_an_explicit_dtype_adapts_to_a_column_as_polars_adapts_it() {
    pair_beside_a_column_verdicts().assert_agree(&[], 100_000);
}

#[test]
fn a_literal_without_an_explicit_dtype_that_a_call_keeps_adapts_to_a_column_as_polars_adapts_it() {
    kept_literal_beside_a_column_verdicts().assert_agree(&[], 10_000);
}

#[test]
fn a_call_that_keeps_a_literal_gives_it_a_dtype_beside_what_is_not_numeric_as_polars_does() {
    kept_literal_beside_another_dtype_verdicts().assert_agree(&[], 1_000);
}

#[test]
fn a_call_of_two_literals_without_an_explicit_dtype_is_what_polars_says_at_the_rows() {
    pairs_at_the_rows_verdicts().assert_agree(&[], 5_000);
}
