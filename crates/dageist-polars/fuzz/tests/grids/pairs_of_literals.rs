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
//! argument, with another literal, or with a typed operand beside which the literal keeps its
//! dtype. The third grid holds the first value of each column too. The fourth puts the literal and
//! its call beside a column of every class that is not numeric, except the lists, the arrays and
//! the structs, or beside its first value, and adds a numeric column to what that gives, which
//! shows whether the literal is one still. The fifth asks the rows of a pair. The sixth makes such
//! literals the values of a condition, and adds a numeric column to it. The last looks a literal
//! that a call keeps up in a column, and the column in the literal, by `search_sorted`, whose
//! parameter has no role.
//!
//! The walk does not tell what some literals give beside a column, such as an integer that the
//! column cannot hold (#227). `literal.rs` crosses those literals alone. In the second and the
//! third grid, a cell that the walk cannot tell is a difference where the walk tells
//! the same cell with each literal alone in place of the call.

use dageist_catalog::allowed::{Context, Outer, Representative, is_numeric};
use dageist_catalog::{Entry, Kind as ParameterKind, Role};
use dageist_fuzz::grid::{Choices, Grid, Known, Pattern, Scale, Verdicts};
use dageist_polars_fuzz::axes::{self, Does, Param};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{call, column, column_call, expression_from, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::Engine;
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
            "role, call family and table behaviour, and the methods of `JOINS`",
            |_, param| of_run_beside_a_value(param, &axes::behaviour(param.entry)),
        )
}

/// The method that looks a value up in the one it follows by a parameter with no role. Polars
/// casts the two to a supertype.
fn searches() -> Choices<Param> {
    let label = "Expr.search_sorted(element)";
    let all = axes::expression_parameters("outer");
    let (_, param) = all
        .iter()
        .find(|(found, _)| *found == label)
        .expect("the catalogue has the parameter");
    Choices::of("outer", [(label, *param)]).leave_out(
        "every other parameter",
        "the other grids put a literal that a call keeps beside a column by the parameters that \
         stand beside the value the method follows. This parameter has no role",
    )
}

/// The methods beside a value that a quick run keeps each, whatever their role: each puts the two
/// values in one column, fills with one, or looks one up in the other.
const JOINS: [&str; 6] = [
    "Expr.append",
    "Expr.extend_constant",
    "Expr.fill_nan",
    "Expr.fill_null",
    "Expr.index_of",
    "Expr.shift",
];

/// What a quick run keeps one of among the methods beside a value: each method of [`JOINS`], and of
/// the others one of each role and `behaviour`.
fn of_run_beside_a_value(param: &Param, behaviour: &str) -> String {
    let method = param.method();
    let joins = JOINS.contains(&method);
    format!(
        "{:?} {behaviour} {}",
        param.role(),
        if joins { method } else { "" }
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
/// they follow, one given another literal, another call and such a call as its operand, and those
/// given a typed operand beside which what they follow keeps its dtype.
fn calls_after_a_literal(name: &'static str) -> Choices<Vec<Value>> {
    let one = || Written::Integer(1).expression(Some("Int8"));
    let plus = |other: Value| call("Expr.add", json!({ "other": other }));
    let plus_one = || plus(Written::Integer(1).expression(None));
    let sum = expression_from(Written::Integer(1).call(None), vec![plus_one()]);
    calls_that_keep(name)
        .map(|entry| vec![call(entry.id().as_str(), json!({}))])
        .with("Expr.add of a literal", vec![plus_one()])
        .with("Expr.add of a literal, twice", vec![plus_one(), plus_one()])
        .with("Expr.add of a sum of literals", vec![plus(sum)])
        .with(
            "Expr.clip by an Int8",
            vec![call(
                "Expr.clip",
                json!({ "lower_bound": one(), "upper_bound": one() }),
            )],
        )
        .with(
            "Expr.replace of an Int8 by one",
            vec![call("Expr.replace", json!({ "old": one(), "new": one() }))],
        )
        .with(
            "Expr.extend_constant by an Int8",
            vec![call(
                "Expr.extend_constant",
                json!({ "value": one(), "n": Written::Integer(0).expression(None) }),
            )],
        )
        .with(
            "Expr.pow by an Int8",
            vec![call("Expr.pow", json!({ "exponent": one() }))],
        )
        .with(
            "Expr.log to an Int8",
            vec![call("Expr.log", json!({ "base": one() }))],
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

/// The case of a select of `expression` on the columns `labels`.
fn selected(expression: Value, labels: &[&str]) -> Result<Case, String> {
    Case::of_step(
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression]) }),
        World::get().of(labels),
        Connections::new(),
    )
}

/// What stands beside a column: the column, the method between the two, and which comes first.
#[derive(Default)]
struct Beside {
    outer: Option<Param>,
    column: Option<Column>,
    /// Whether the first value of the column stands in its place.
    one_value: bool,
    column_first: bool,
    added: Option<&'static str>,
}

impl Beside {
    /// The case of a select of `held` beside the column, and of the column added to that.
    fn case(&self, held: Held) -> Result<Case, String> {
        let column = self.column.as_ref().expect("a column");
        let outer = self.outer.as_ref().expect("an outer method");
        let first: Vec<Value> = (self.one_value.then(|| call("Expr.first", json!({}))))
            .into_iter()
            .collect();
        let expression = if self.column_first {
            let arguments = axes::arguments(outer, &held.expression(), column)?;
            let outer = call(outer.method(), arguments);
            expression_from(
                column_call(&column.name),
                first.into_iter().chain([outer]).collect(),
            )
        } else {
            let other = expression_from(column_call(&column.name), first);
            let arguments = axes::arguments(outer, &other, column)?;
            held.then(call(outer.method(), arguments)).expression()
        };
        let labels: Vec<&str> = [column.label.as_str()]
            .into_iter()
            .chain(self.added)
            .collect();
        selected(plus_column(expression, self.added), &labels)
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
        (class.is_nested() || class == Representative::Struct).then(|| {
            "what the walk and Polars say of a numeric value beside a list, an array or a struct is \
             about that column, not about the literal: `literal.rs` crosses them"
                .to_owned()
        })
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

/// What stands beside the literal: the column, or its first value, which a method that takes one
/// value alone takes.
fn others() -> Choices<bool> {
    Choices::of("other", [("the column", false), ("its first value", true)]).leave_out(
        "every other form of the operand",
        "a literal without an explicit dtype stands beside another one in the grids of the pairs. \
         In this file, the `Int8` literals of `calls_after_a_literal` stand beside the literal \
         that their call follows. Of the literals and nulls with an explicit dtype, only the \
         `Int32` literal of `literals-in-a-condition` stands beside what a call gives of a \
         literal. No grid of this file puts the first row or another aggregate of a column there. \
         The grids of a column cross these forms, and the walk reads them here by the same rules",
    )
}

/// The methods beside a numeric column: a quick run keeps one of each role, and those of [`JOINS`].
fn outers() -> Choices<Param> {
    parameters("outer").one_of_each(
        Scale::of_run(),
        "role, and the methods of `JOINS`",
        |_, param| of_run_beside_a_value(param, ""),
    )
}

#[derive(Default)]
struct Pair {
    first: Option<Written>,
    param: Option<Param>,
    second: Option<Written>,
    context: Option<Context>,
    engine: Option<Engine>,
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
    let columns = columns(true).leave_out(
        "the first value of each column",
        "`kept-literal-beside-a-column` puts it beside one literal through a call, which the walk \
         follows as it follows a call of two",
    );
    beside_a_column(grid, outers(), columns).judge(|point| {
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
    pairs("pairs-of-literals-at-the-rows", parameters("method"))
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine);
        })
        .judge(|point| {
            question
                .on(point.engine.expect("an engine"))
                .judge(point.held().and_then(|held| {
                    contexts::at(
                        Context::step(Outer::Select),
                        held.expression(),
                        World::get().of(&["Int64"]),
                    )
                }))
        })
}

/// The columns of one value for each row that are no list, array or struct.
fn columns_that_are_not_nested() -> Choices<Column> {
    World::get().classes("column").keep_unless(|_, column| {
        let class = column.class.expect("a column of a class");
        (class.is_nested() || class == Representative::Struct).then(|| {
            "what the walk and Polars say of a numeric value beside a list, an array or a struct is \
             about that column, not about the literal: `literal.rs` crosses them"
                .to_owned()
        })
    })
}

/// A literal that a call keeps, looked up in a column or the reverse.
fn kept_literal_searched_verdicts() -> Verdicts<Outcome> {
    let question = Question::any_refusal().with_dtypes().cannot_tell(|_| true);
    let grid = kept("kept-literal-searched", numeric_literals("literal"));
    beside_a_column(grid, searches(), columns_that_are_not_nested())
        .judge(|point| question.judge(point.case()))
}

/// The columns that a grid adds to an expression, which a literal that is one still adapts to, or
/// none.
fn columns_added(name: &'static str) -> Choices<Option<&'static str>> {
    Choices::of(
        name,
        [
            ("nothing", None),
            ("UInt8", Some("UInt8")),
            ("Float16", Some("Float16")),
        ],
    )
    .leave_out(
        "every other class",
        "a literal that is settled is an `Int32`, an `Int64` or a `Float64`. The sum of each with \
         the `Float16` column has another dtype than that of an open literal, and the sum of an \
         integer with the `UInt8` column too",
    )
}

/// `expression` plus the column of the class `added`, where there is one.
fn plus_column(expression: Value, added: Option<&str>) -> Value {
    then(
        expression,
        added.map(|class| {
            let other = column(&World::get().column(class).name);
            call("Expr.add", json!({ "other": other }))
        }),
    )
}

#[derive(Default)]
struct Kept {
    literal: Option<Written>,
    calls: Vec<Value>,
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
        .axis(calls_after_a_literal("call"), |point, calls| {
            point.calls.clone_from(calls);
        })
}

impl Kept {
    fn literal(&self) -> &Written {
        self.literal.as_ref().expect("a literal")
    }

    /// The case of the literal through the call beside the column.
    fn case(&self) -> Result<Case, String> {
        let held = Held::literal(self.literal());
        self.beside
            .case(self.calls.iter().cloned().fold(held, Held::then))
    }
}

fn kept_literal_beside_a_column_verdicts() -> Verdicts<Outcome> {
    let grid = kept("kept-literal-beside-a-column", numeric_literals("literal"));
    beside_a_column(grid, outers(), columns(true))
        .axis(others(), |point, one_value| {
            point.beside.one_value = *one_value;
        })
        .judge(|point| {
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
        .axis(others(), |point, one_value| {
            point.beside.one_value = *one_value;
        })
        .axis(columns_added("added"), |point, added| {
            point.beside.added = *added;
        })
        .judge(|point| question.judge(point.case()))
}

/// What the walk and Polars say of an element of another dtype than the literal it is looked up in.
fn known_of_index_of() -> [Known<Kind>; 2] {
    let index_of = || Pattern::new().is("method", "Expr.index_of(element)");
    [
        Known::new(
            Kind::PolarsRefusesOnly,
            index_of(),
            "Polars casts neither of a float and an integer literal without an explicit dtype to \
             the other without a loss, and refuses `index_of` at schema resolution. The tables \
             allow a typed `Int32` or `Int64` element in floats (#504)",
        )
        .saying_one_of(&["losslessly to dyn float", "losslessly from dyn float"]),
        Known::new(
            Kind::WalkRefusesOnly,
            index_of(),
            "one of two integer literals without an explicit dtype is out of the range of `Int32`. \
             Polars resolves the schema of `index_of` and refuses it at execution, because \
             `search_sorted` takes no `Int32` beside an `Int64`. The walk refuses it by the tables, \
             where Polars refuses the typed dtypes at schema resolution (#504)",
        )
        .saying("cannot cast losslessly from i64 to i32"),
    ]
}

/// What `replace_strict` gives where its new value is a literal without an explicit dtype.
fn known_of_a_strict_replacement() -> Known<Kind> {
    Known::new(
        Kind::CannotTellPolarsAllows,
        Pattern::new().is("method", "Expr.replace_strict(old)"),
        "a strict replacement gives the dtype of its new value, which the grid gives as a numeric \
         literal without an explicit dtype. The walk does not tell the dtype of such a literal as a \
         new value, after a typed column either (#227)",
    )
    .saying("is not known")
}

/// The contexts that hold the expression as a join key, or as a value of a condition beside a null
/// that is one.
const KEYS_OF_A_JOIN: [&str; 2] = ["join_left", "join_left > condition.value"];

fn known_of_pairs() -> Vec<Known<Kind>> {
    let mut known = vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("context", "filter > condition.value"),
            "the walk refuses a condition that gives the predicate of a filter and a null for the \
             other rows by the rule filter-predicate-is-boolean, whatever the call is: Polars \
             takes the condition as a Boolean, and the call is not why it is refused",
        )
        .saying("rule filter-predicate-is-boolean"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of("context", KEYS_OF_A_JOIN),
            "the walk judges each key apart, so where a key holds an unresolved literal it cannot \
             tell the key, though Polars matches the two keys, which hold the same pair (#227)",
        )
        .saying("keeps a dynamic dtype"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("method", "Expr.shift(fill_value)")
                .is("context", "join_left"),
            "a key made wholly of literals is a scalar that Polars takes whole whatever methods it \
             holds, and the walk refuses a shift, which is not elementwise",
        )
        .saying("must be elementwise"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("method", "Expr.shift(fill_value)")
                .one_of(
                    "context",
                    [
                        "aggregate > over.order_by",
                        "aggregate > over.partition_by",
                        "having > over.order_by",
                        "having > over.partition_by",
                    ],
                ),
            "Polars does not evaluate a key of a window that is made wholly of literals, whatever \
             methods it holds. The walk refuses a shift there, which is not elementwise: stricter \
             by design",
        )
        .saying("window expression with non-elementwise"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of(
                    "method",
                    ["Expr.and_(others)", "Expr.or_(others)", "Expr.xor(other)"],
                )
                .contains_one_of("context", ["sort", "over.order_by"]),
            "one of the two literals is a float, for which Polars has no bitwise operation. Polars \
             does not evaluate a sort key made wholly of literals, so it does not refuse the call \
             there. The walk judges the call in each context: stricter by design",
        )
        .saying("operation not supported for dtype `f64`"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("method", "Expr.or_(others)")
                .is("context", "filter > over.partition_by"),
            "the two floats are equal, and Polars simplifies `x | x` to `x` in the predicate of a \
             filter, a key of a window in it included, before it evaluates the bitwise operation \
             that it has none of for floats. The walk judges the call in each context: stricter by \
             design",
        )
        .saying("operation not supported for dtype `f64`"),
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new()
                .is("method", "Expr.extend_constant(value)")
                .contains_one_of("context", ["aggregate", "having"]),
            "the grid extends the literal by no value, so it stays one value, which the walk counts. \
             Polars resolves the schema as a list of the values for each group whatever the count \
             is, for a typed literal too (#244)",
        )
        .saying("Polars gives List("),
        known_of_a_strict_replacement(),
    ];
    known.extend(known_of_index_of());
    known
}

/// Two integer literals, one of which is out of the range of `Int32`.
pub(super) const TWO_WIDTHS: &str = "one of two integer literals without an explicit dtype is out of the \
     range of `Int32`. Polars resolves the dtype that holds both and then gives each literal the \
     dtype it has alone at execution, so that the kernel gets an `Int32` and an `Int64`. It casts \
     the same two literals with explicit dtypes, and a literal beside a column, so it is meant to \
     accept the call (a Polars bug candidate, #292)";

/// The labels of the integers of an axis of [`numeric_literals`] that an `Int32` holds, or of the
/// others.
fn integers(held_by_int32: bool) -> Vec<String> {
    numeric_literals("integers")
        .iter()
        .filter(|(_, written)| match written {
            Written::Integer(value) => i32::try_from(*value).is_ok() == held_by_int32,
            _ => false,
        })
        .map(|(label, _)| label.to_owned())
        .collect()
}

/// The lines of the calls of two integer literals that Polars gives two dtypes at execution.
fn known_of_two_widths() -> Vec<Known<Kind>> {
    let mut known = vec![
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("method", "Expr.floordiv(other)")
                .one_of("first", integers(false))
                .is("second", "0"),
            TWO_WIDTHS,
        )
        .saying("cannot get ref"),
    ];
    for (kind, method, words) in [
        (
            Kind::PolarsRefusesOnly,
            "Expr.append(other)",
            "is incompatible with expected type",
        ),
        (
            Kind::PolarsRefusesOnly,
            "Expr.x_log_y(y)",
            "expects inputs of the same dtype",
        ),
        (
            Kind::PolarsPanicked,
            "Expr.truncdiv(other)",
            "cannot get ref",
        ),
    ] {
        for first_is_held in [true, false] {
            let pattern = Pattern::new()
                .is("method", method)
                .one_of("first", integers(first_is_held))
                .one_of("second", integers(!first_is_held));
            known.push(Known::new(kind, pattern, TWO_WIDTHS).saying(words));
        }
    }
    known
}

fn known_of_pairs_at_the_rows() -> Vec<Known<Kind>> {
    let mut known = known_of_two_widths();
    known.extend([
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("method", "Expr.index_of(element)"),
            "one of two integer literals without an explicit dtype is out of the range of `Int32`, \
             and `search_sorted` takes no `Int32` beside an `Int64` at execution. The walk refuses \
             the pairs that the tables refuse (#504) and allows the others, which Polars casts with \
             explicit dtypes (a Polars bug candidate, #292)",
        )
        .saying("search_sorted operation not supported"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("method", "Expr.pow(exponent)"),
            "Polars casts the exponent of an integer to `UInt32` at execution and refuses a value \
             that it cannot hold, for a typed exponent too. The walk does not read the value (#224)",
        )
        .saying("to `u32` failed"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(
                "method",
                [
                    "Expr.clip(lower_bound)",
                    "Expr.clip(upper_bound)",
                    "Expr.replace(old)",
                    "Expr.replace(new)",
                ],
            ),
            "Polars casts a bound, an old value and a new value strictly to the dtype of what they \
             stand beside at execution and refuses a value that this dtype cannot hold, for typed \
             literals too. The walk does not read the value (#225)",
        )
        .saying("failed in column 'literal'"),
        known_of_a_strict_replacement(),
    ]);
    if cfg!(debug_assertions) {
        known.push(
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new().is("method", "Expr.pow(exponent)"),
                "the power overflows the integer dtype, which panics in a debug build of Polars \
                 alone. A release build wraps the value",
            )
            .saying("attempt to exponentiate with overflow"),
        );
    }
    let [refused_at_the_schema, _] = known_of_index_of();
    known.push(refused_at_the_schema);
    known
}

/// What the walk and Polars say of the dtype that a call gives a literal beside a value that is not
/// numeric. They say it of a literal with an explicit dtype too.
fn known_beside_another_dtype() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("column", ["Categorical", "Enum"])
                .is("outer", "Expr.extend_constant(value)")
                .is("order", "the column first"),
            "the grid gives `extend_constant` a count of 0, so that Polars adds no value and casts \
             none, where the tables measured a count that adds the value and recorded that Polars \
             casts no number to a category: the count decides",
        )
        .saying_one_of(&["to cat is not supported", "to enum is not supported"]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("column", ["Binary", "Categorical", "Enum"])
                .one_of(
                "outer",
                [
                    "Expr.add(other)",
                    "Expr.and_(others)",
                    "Expr.append(other)",
                    "Expr.dot(other)",
                    "Expr.fill_nan(value)",
                    "Expr.floordiv(other)",
                    "Expr.mod(other)",
                    "Expr.mul(other)",
                    "Expr.or_(others)",
                    "Expr.sub(other)",
                    "Expr.truncdiv(other)",
                ],
            ),
            "Polars plans an unknown dtype for these calls of a `Binary`, a `Categorical` or an \
             `Enum` and a numeric literal without an explicit dtype that a call keeps, and \
             refuses them only where it runs them; the walk, which follows the literal's dtype \
             through the call, refuses them at the schema: the verdict is the same, and its \
             stage is not (#227)",
        )
        .saying("tables of Polars at SchemaResolution: failed to determine supertype of"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("column", ["Binary", "Categorical", "Enum"])
                .is("outer", "Expr.shift(fill_value)"),
            "a `Binary`, a `Categorical` or an `Enum` and a numeric literal that a call keeps \
             have no supertype, and the rule refuses the fill at the schema, where Polars plans \
             the column and refuses or panics only where the shift fills a row: stricter at the \
             schema by design (a Polars bug candidate, #292)",
        )
        .saying("rule shift-fill-meets-the-shifted-dtype"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("outer", "Expr.shift(fill_value)")
                .is("order", "the literal first")
                .is("other", "its first value")
                .contains_one_of("column", ["Date", "Datetime", "Duration", "Time"]),
            "Polars finds no supertype of a numeric literal without an explicit dtype and a \
             temporal value, and resolves the shift as of an unknown dtype. Its in-memory \
             engine and its streaming engine then give two dtypes. The walk says that it does not \
             know the dtype (#292)",
        )
        .saying("the dtype of the expression before `Expr.shift` is not known"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("outer", "Expr.shift(fill_value)")
                .is("order", "the literal first")
                .is("other", "its first value")
                .is("column", "Null"),
            "Polars takes a null as the fill of a shift. The tables refuse it at schema resolution, \
             after a column and a literal with an explicit dtype too (#228)",
        )
        .saying("conversion from `i64` to `null` failed"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("outer", "Expr.shift(fill_value)")
                .is("order", "the column first")
                .contains_one_of("column", ["Date", "Datetime", "Duration", "Time"]),
            "Polars panics where a shift keeps some of the rows of a temporal column and fills the \
             others with a numeric literal without an explicit dtype. The walk requires a fill with an \
             explicit dtype for every shift of such a column: stricter by design",
        )
        .saying("moment-is-not-shifted-in-an-open-number"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("column", "String")
                .is("order", "the literal first"),
            "the tables were measured with the string 1d, which is not numeric, so they refuse at \
             execution a numeric string that Polars casts to the dtype of the other operand (#226)",
        )
        .saying_one_of(&[
            "tables of Polars at Execution: conversion from `str`",
            "tables of Polars at Execution: cannot unpack series of type `str`",
        ]),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("outer", "Expr.append(other)")
                .contains_one_of("column", ["Date", "Datetime", "Duration", "Time"])
                .one_of("added", ["UInt8", "Float16"]),
            "Polars finds no supertype of a temporal column and a numeric literal without an \
             explicit dtype. It resolves a sum with their append as of an unknown dtype and \
             refuses it at execution. The walk does not know what the append gives (#227)",
        )
        .saying("is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("outer", "Expr.shift(fill_value)")
                .one_of("added", ["UInt8", "Float16"]),
            "the tables do not say what a shift gives that is filled with a value of another dtype \
             than what it shifts, so the walk does not know what the column is added to, for a fill with \
             an explicit dtype too",
        )
        .saying("the dtype of the expression before `Expr.add` is not known"),
    ]
}

/// The values of a condition that are literals without an explicit dtype.
const INTEGERS: [&str; 4] = [
    "an integer literal",
    WIDE,
    "a sum of integer literals",
    "an integer literal through abs",
];
/// An integer literal out of the range of `Int32`.
const WIDE: &str = "an integer literal that needs an Int64";
const FLOATS: [&str; 2] = [
    "a float literal",
    "a sum of a float literal and an integer one",
];

/// The choices of [`seconds`] whose value is one of `values`.
fn as_second(values: Vec<&'static str>) -> Vec<String> {
    let chained = values.iter().filter(|value| CHAINED.contains(value));
    let chained: Vec<String> = chained.map(|value| format!("then {value}")).collect();
    values
        .into_iter()
        .map(str::to_owned)
        .chain(chained)
        .collect()
}

/// The other values of a condition that have another dtype than `value`, which is one of an axis
/// of [`values`], and that it does not adapt to.
fn of_another_dtype(value: &str) -> Vec<&'static str> {
    let numeric = ["an Int32 literal", "an Int8 column"];
    let others = ["a Date column", "a List column"];
    let mut found: Vec<&str> = others.into_iter().filter(|other| *other != value).collect();
    if FLOATS.contains(&value) || value == WIDE {
        found.extend(numeric);
    } else if numeric.contains(&value) {
        found.extend(FLOATS);
        found.push(WIDE);
        found.extend(numeric.into_iter().filter(|other| *other != value));
    } else if others.contains(&value) {
        found.extend(numeric);
        found.extend(INTEGERS);
        found.extend(FLOATS);
    }
    found
}

/// The conditions of a column that is no number and a number without an explicit dtype, which the
/// walk cannot tell and on whose value Polars panics.
fn known_panics_of_a_condition_of_unknown_dtype() -> Vec<Known<Kind>> {
    let columns = ["a Date column", "a List column"];
    let numbers = [INTEGERS.as_slice(), &FLOATS].concat();
    [
        Pattern::new()
            .one_of("then", columns)
            .one_of("second", as_second(numbers.clone())),
        Pattern::new()
            .one_of("then", numbers)
            .one_of("second", as_second(columns.to_vec())),
    ]
    .into_iter()
    .flat_map(|pattern| {
        let mut known = vec![
            Known::new(
                Kind::PolarsPanicked,
                pattern.clone(),
                "the walk cannot tell the dtype of a condition of a `Date` or a `List` column and \
                 a number without an explicit dtype, which Polars plans as unknown, and its \
                 streaming engine panics where it sorts, groups by or collects the value. The \
                 same cell gives the panic in one run and an error of Polars in another (a Polars \
                 bug, #824)",
            )
            .saying_one_of(&[
                "Unsupported in row encoding",
                "called `Option::unwrap()` on a `None` value",
                "should not fail: SchemaMismatch",
            ])
            .shared(),
        ];
        // Polars asserts the dtypes of keys against the plan in a debug build alone.
        if cfg!(debug_assertions) {
            known.push(
                Known::new(
                    Kind::PolarsPanicked,
                    pattern,
                    "a debug build of Polars asserts the dtypes of the keys of a group, a window \
                     or a join against the plan, which the unknown dtype of this condition \
                     breaks; a release build answers, or panics where it encodes the keys. The \
                     same cell gives the panic in one run and an error of Polars in another \
                     (#824)",
                )
                .saying("assertion failed: df.columns()")
                .shared(),
            );
        }
        known
    })
    .collect()
}

fn known_of_conditions() -> Vec<Known<Kind>> {
    let mut known = Vec::new();
    let is_a_literal = |value: &str| INTEGERS.contains(&value) || FLOATS.contains(&value);
    for (value, _) in values("then").iter() {
        if value == "a null" {
            continue;
        }
        let others = of_another_dtype(value);
        // A list has a supertype with none of them.
        if value != "a List column" {
            known.push(
                Known::new(
                    Kind::CannotTellPolarsAllows,
                    Pattern::new()
                        .is("then", value)
                        .one_of("second", as_second(others.clone())),
                    "the two values have two dtypes, and Polars gives their supertype, which the \
                     tables do not say",
                )
                .saying("is not known"),
            );
        }
        if !is_a_literal(value) {
            let typed = others.into_iter().filter(|other| !is_a_literal(other));
            known.push(
                Known::new(
                    Kind::PolarsRefusesOnly,
                    Pattern::new()
                        .is("then", value)
                        .one_of("second", as_second(typed.collect())),
                    "both values have an explicit dtype and no supertype, for which Polars refuses \
                     the condition at execution. The walk has no rule for it, and the tables \
                     measured conditions of one dtype",
                )
                .saying("failed to determine supertype"),
            );
        }
    }
    let typed = [
        "an Int32 literal",
        "an Int8 column",
        "a Date column",
        "a List column",
    ];
    let beside_a_null = "Polars gives a condition of a null and a value with an explicit dtype that \
         dtype, which the walk does not tell";
    for pattern in [
        Pattern::new()
            .is("then", "a null")
            .one_of("second", as_second(typed.to_vec())),
        Pattern::new().one_of("then", typed).is("second", "a null"),
    ] {
        known.push(
            Known::new(Kind::CannotTellPolarsAllows, pattern, beside_a_null).saying("is not known"),
        );
    }
    known.extend(known_panics_of_a_condition_of_unknown_dtype());
    let of_integers = [INTEGERS.as_slice(), &["a null"]].concat();
    for pattern in [
        Pattern::new().is("then", WIDE).one_of(
            "second",
            as_second(of_integers.clone())
                .into_iter()
                .chain(["nothing".to_owned()]),
        ),
        Pattern::new()
            .one_of("then", of_integers)
            .one_of("second", as_second(vec![WIDE])),
    ] {
        known.push(
            Known::new(
                Kind::CannotTellPolarsAllows,
                pattern.one_of("added", ["UInt8", "Float16"]),
                "the condition gives an integer literal without an explicit dtype that needs an \
                 `Int64`. The walk does not tell what such a literal gives beside a column that \
                 cannot hold it, for the literal alone too (#227)",
            )
            .saying("is not known"),
        );
    }
    known.push(
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .one_of("then", INTEGERS.into_iter().filter(|value| *value != WIDE))
                .is("second", format!("then {WIDE}"))
                .is("added", "nothing"),
            "the first of two chained values fits an `Int32` and the second needs an `Int64`, \
             neither with an explicit dtype. Polars resolves the schema as `Int64`, and its \
             streaming engine panics on a table with rows, where it gives the first value an \
             `Int32`. Its in-memory engine takes the condition, and both take the two values with \
             explicit dtypes, so it is meant to accept it (a Polars bug candidate, #292)",
        )
        .saying("Polars panicked"),
    );
    let of_a_literal = [INTEGERS.as_slice(), FLOATS.as_slice(), &["a null"]].concat();
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .one_of("context", KEYS_OF_A_JOIN)
                .one_of("then", of_a_literal.clone())
                .one_of(
                    "second",
                    as_second(of_a_literal)
                        .into_iter()
                        .chain(["nothing".to_owned()]),
                )
                .is("added", "nothing"),
            "the walk judges each key apart, so where a key holds an unresolved literal it cannot \
             tell the key, though Polars matches the two keys, which hold the same condition (#227)",
        )
        .saying("keeps a dynamic dtype"),
    );
    known
}

/// What Polars refuses of `index_of` beside a column of a literal without an explicit dtype, or of
/// what a call gives of one.
fn known_of_index_of_beside_a_column() -> [Known<Kind>; 2] {
    let pattern = || {
        Pattern::new()
            .is("outer", "Expr.index_of(element)")
            .is("order", "the column first")
    };
    [
        Known::new(
            Kind::PolarsRefusesOnly,
            pattern(),
            "Polars casts the element of `index_of` to the dtype of the column without a loss, and \
             refuses at schema resolution an integer literal without an explicit dtype that this \
             dtype cannot hold. The walk does not read the value, of the literal alone either \
             (#225, #504)",
        )
        .saying_one_of(&[
            "losslessly to i",
            "losslessly to u",
            "losslessly to f",
            "losslessly to decimal",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            pattern(),
            "Polars casts no float literal without an explicit dtype without a loss to floats of \
             fewer than 64 bits or to a decimal, and refuses `index_of` at schema resolution. The \
             walk allows it, for the literal alone too (#504)",
        )
        .saying("losslessly from dyn float"),
    ]
}

fn known_of_pairs_beside_a_column() -> Vec<Known<Kind>> {
    let mut known = vec![known_of_a_strict_replacement()];
    known.extend(known_of_index_of());
    known.extend(known_of_index_of_beside_a_column());
    known.extend([
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("method", "Expr.replace_strict(old)")
                .is("outer", "Expr.index_of(element)"),
            "a strict replacement gives the dtype of its new value, which the walk does not tell \
             (#227). Polars finds that the dtype of the element is not cast to the other without a \
             loss (#504)",
        )
        .saying_one_of(&[
            "losslessly from i",
            "losslessly from u",
            "losslessly from f",
            "losslessly from decimal",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("method", "Expr.replace_strict(old)")
                .one_of(
                    "outer",
                    ["Expr.index_of(element)", "Expr.shift(fill_value)"],
                )
                .is("order", "the literal first"),
            "Polars takes a scalar as the element of `index_of` and as the fill of a shift, and \
             the column is none. The walk does not reach this check, because it does not tell the \
             dtype that the strict replacement gives (#227)",
        )
        .saying("must be a scalar value"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("outer", "Expr.shift(fill_value)")
                .is("column", "Decimal(10, 2)")
                .is("order", "the column first"),
            "the call compares the two literals, and Polars' streaming engine panics at execution \
             where a shift fills a decimal column with a Boolean, for a Boolean literal too. The \
             walk refuses it by the tables, and the grid asks for the schema alone",
        )
        .saying("is incompatible with expected type Boolean"),
    ]);
    known
}

/// The values of a condition.
fn values(name: &'static str) -> Choices<Value> {
    let one = Written::Integer(1);
    let literal = |written: &Written| Held::literal(written);
    let plus_one = || call("Expr.add", json!({ "other": one.expression(None) }));
    Choices::of(
        name,
        [
            ("an integer literal", literal(&one).expression()),
            (WIDE, literal(&Written::Integer(1 << 40)).expression()),
            (
                "a float literal",
                literal(&Written::Float(1.5)).expression(),
            ),
            (
                "a sum of integer literals",
                literal(&one).then(plus_one()).expression(),
            ),
            (
                "a sum of a float literal and an integer one",
                literal(&Written::Float(1.5)).then(plus_one()).expression(),
            ),
            (
                "an integer literal through abs",
                literal(&one).then(call("Expr.abs", json!({}))).expression(),
            ),
            ("a null", Written::Null.expression(None)),
            ("an Int32 literal", one.expression(Some("Int32"))),
            ("an Int8 column", column(&World::get().column("Int8").name)),
            ("a Date column", column(&World::get().column("Date").name)),
            (
                "a List column",
                column(&World::get().column("List(Int64)").name),
            ),
        ],
    )
    .leave_out(
        "every other value",
        "the axis holds a literal of each class, alone and through a call, a null, a value that \
         such a literal adapts to, one that it has a supertype with and one that it has none with. \
         The integer that needs an `Int64` stands alone, since a call gives it as it gives the other",
    )
}

/// How a condition goes on after its first value.
#[derive(Clone, Default)]
enum Second {
    /// It ends, with no `otherwise`.
    #[default]
    Nothing,
    /// Another predicate with this value, and no `otherwise`.
    Chained(Value),
    Otherwise(Value),
}

/// The ways a condition goes on: with each value as its `otherwise`, with one value of each kind
/// after another predicate, and with nothing.
fn seconds() -> Choices<Second> {
    let mut axis = values("second").map(Second::Otherwise);
    for (label, value) in values("chained").iter() {
        if CHAINED.contains(&label) {
            axis = axis.with(format!("then {label}"), Second::Chained(value.clone()));
        } else {
            axis = axis.leave_out(
                format!("then {label}"),
                "Polars and the walk read the value after another predicate as they read an \
                 `otherwise`, which every value stands in: an integer literal of each dtype, one \
                 value that a literal adapts to and one that it has no supertype with stand there",
            );
        }
    }
    axis.with("nothing", Second::Nothing)
}

/// The values of the axis [`values`] that stand after another predicate too.
const CHAINED: [&str; 4] = [
    "an integer literal",
    WIDE,
    "an Int8 column",
    "a List column",
];

#[derive(Default)]
struct Condition {
    context: Option<Context>,
    first: Option<Value>,
    second: Second,
    added: Option<&'static str>,
    engine: Option<Engine>,
}

impl Condition {
    /// The case of the condition in the context, with the column added to it. The column comes
    /// first where the condition has no `otherwise`, which no method follows.
    fn case(&self) -> Result<Case, String> {
        let boolean = column(&World::get().column("Boolean").name);
        let root = call(
            "polars.when",
            json!({ "predicates": many(vec![boolean.clone()]) }),
        );
        let mut methods = vec![call("When.then", json!({ "statement": self.first }))];
        match &self.second {
            Second::Nothing => {}
            Second::Chained(value) => methods.extend([
                call("Then.when", json!({ "predicates": many(vec![boolean]) })),
                call("ChainedWhen.then", json!({ "statement": value })),
            ]),
            Second::Otherwise(value) => {
                methods.push(call("Then.otherwise", json!({ "statement": value })));
            }
        }
        let condition = expression_from(root, methods);
        let expression = match (&self.second, self.added) {
            (Second::Otherwise(_), added) => plus_column(condition, added),
            (_, None) => condition,
            (_, Some(class)) => then(
                column(&World::get().column(class).name),
                [call("Expr.add", json!({ "other": condition }))],
            ),
        };
        let labels = ["Boolean", "Int8", "Date", "List(Int64)", "UInt8", "Float16"];
        contexts::at(
            self.context.expect("a context"),
            expression,
            World::get().of(&labels),
        )
    }
}

fn condition_verdicts() -> Verdicts<Outcome> {
    let question = Question::any_refusal()
        .with_dtypes()
        .cannot_tell(|_| true)
        .at(Depth::Execution);
    Grid::<Condition>::new("literals-in-a-condition")
        .axis(contexts::contexts("context"), |point, context| {
            point.context = Some(*context);
        })
        .axis(values("then"), |point, value| {
            point.first = Some(value.clone());
        })
        .axis(seconds(), |point, second| point.second = second.clone())
        .axis(columns_added("added"), |point, added| {
            point.added = *added;
        })
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine);
        })
        .judge(|point| {
            question
                .on(point.engine.expect("an engine"))
                .judge(point.case())
        })
}

#[test]
fn a_call_of_two_literals_without_an_explicit_dtype_gives_the_dtype_polars_gives() {
    pair_verdicts().assert_agree(&known_of_pairs(), 100_000);
}

#[test]
fn a_call_of_two_literals_without_an_explicit_dtype_adapts_to_a_column_as_polars_adapts_it() {
    pair_beside_a_column_verdicts().assert_agree(&known_of_pairs_beside_a_column(), 100_000);
}

#[test]
fn a_literal_without_an_explicit_dtype_that_a_call_keeps_adapts_to_a_column_as_polars_adapts_it() {
    let [of_integers, of_floats] = known_of_index_of_beside_a_column();
    let typed_element = Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new()
            .is("outer", "Expr.index_of(element)")
            .is("order", "the literal first")
            .is("other", "its first value"),
        "Polars casts no element with an explicit dtype without a loss to the literal, and refuses \
         `index_of` at schema resolution. The walk does not refuse it (#504)",
    )
    .saying_one_of(&["to dyn int", "to dyn float"]);
    kept_literal_beside_a_column_verdicts()
        .assert_agree(&[of_integers, of_floats, typed_element], 10_000);
}

#[test]
fn a_literal_that_a_call_keeps_is_searched_in_a_column_as_polars_searches_it() {
    kept_literal_searched_verdicts().assert_agree(&[], 1_000);
}

#[test]
fn a_call_that_keeps_a_literal_gives_it_a_dtype_beside_what_is_not_numeric_as_polars_does() {
    kept_literal_beside_another_dtype_verdicts().assert_agree(&known_beside_another_dtype(), 1_000);
}

#[test]
fn a_call_of_two_literals_without_an_explicit_dtype_is_what_polars_says_at_the_rows() {
    pairs_at_the_rows_verdicts().assert_agree(&known_of_pairs_at_the_rows(), 5_000);
}

#[test]
fn a_condition_of_literals_without_an_explicit_dtype_gives_the_dtype_polars_gives() {
    condition_verdicts().assert_agree(&known_of_conditions(), 1_000);
}
