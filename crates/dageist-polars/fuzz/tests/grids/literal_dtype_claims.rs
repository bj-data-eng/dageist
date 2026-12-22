//! The grids of this file check each concrete dtype that the walk claims for a numeric literal
//! without an explicit dtype. The literal stands beside each representative class.
//!
//! The walk and an independently constructed Polars expression see the same empty schema.
//! The walk may leave a dtype unknown. Each concrete claim must match Polars, including
//! where Polars has no class to give. Only concrete claims count toward the grids' minimums.

use dageist_catalog::Shape;
use dageist_catalog::allowed::Representative;
use dageist_editor::allowed::After;
use dageist_engine_contract::Inputs;
use dageist_fuzz::grid::{self, Choices, Grid, Judged};
use dageist_polars::polars_types::{from_polars_dtype, from_polars_schema};
use dageist_polars_fuzz::axes::{self, Param};
use dageist_polars_fuzz::doc::{call, column, column_call, expression_from, many};
use dageist_polars_fuzz::judge::{Case, Connections, Depth};
use dageist_polars_fuzz::literals::Written;
use dageist_polars_fuzz::parity::{self, Difference};
use dageist_polars_fuzz::polars_example_dtype;
use dageist_polars_fuzz::with_engine;
use polars::prelude::{DataFrame, Expr, Field, IntoLazy, Schema, col, lit};
use serde_json::json;

/// An independently written Polars expression for the same document call.
type Combine = fn(Expr, Expr) -> Expr;

#[derive(Clone, Copy)]
struct Operation {
    param: Param,
    combine: Combine,
}

fn operations(specs: &[(&str, &str, Combine)]) -> Choices<Operation> {
    let axis = axes::expression_parameters("operation").keep_unless(|_, param| {
        (!specs
            .iter()
            .any(|&(entry, name, _)| (param.method(), param.name()) == (entry, name)))
        .then(|| "this sweep does not cross that parameter".to_owned())
    });
    assert_eq!(axis.len(), specs.len(), "the sweep's catalogue parameters");
    axis.map(|param| {
        let combine = specs
            .iter()
            .find(|&&(entry, name, _)| (param.method(), param.name()) == (entry, name))
            .expect("a parameter of the sweep")
            .2;
        Operation { param, combine }
    })
}

fn numbers() -> Choices<Written> {
    // The original sweep includes integers on both sides of the UInt32 limit and a float
    // out of the Float32 range, beside the smaller fitting and non-fitting values.
    Choices::of(
        "numeric literal",
        [
            Written::Integer(1),
            Written::Integer(-1),
            Written::Integer(127),
            Written::Integer(128),
            Written::Integer(255),
            Written::Integer(256),
            Written::Integer(300),
            Written::Integer(70_000),
            Written::Integer(3_000_000_000),
            Written::Integer(5_000_000_000),
            Written::Float(1.5),
            Written::Float(1.0),
            Written::Float(1e40),
        ]
        .into_iter()
        .map(|written| (written.label(), written)),
    )
}

#[derive(Default)]
struct Point {
    class: Option<Representative>,
    number: Option<Written>,
    operation: Option<Operation>,
    literal_first: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Matches,
    NoClaim,
    Differs,
    Unbuildable,
    WorkerDiffers,
    PolarsPanicked,
    WorkerEnded,
    NotAnswered,
}

impl grid::Kind for Kind {
    const ALL: &'static [Self] = &[
        Self::Matches,
        Self::NoClaim,
        Self::Differs,
        Self::Unbuildable,
        Self::WorkerDiffers,
        Self::PolarsPanicked,
        Self::WorkerEnded,
        Self::NotAnswered,
    ];

    fn words(self) -> &'static str {
        match self {
            Self::Matches => "the dtype claim matches",
            Self::NoClaim => "the walk makes no dtype claim",
            Self::Differs => "the dtype claim differs",
            Self::Unbuildable => "unbuildable",
            Self::WorkerDiffers => "the worker differs",
            Self::PolarsPanicked => "Polars panicked",
            Self::WorkerEnded => "the worker ended",
            Self::NotAnswered => "Polars did not answer",
        }
    }

    fn is_agreed(self) -> bool {
        matches!(self, Self::Matches | Self::NoClaim)
    }

    fn is_judged(self) -> bool {
        matches!(
            self,
            Self::Matches
                | Self::Differs
                | Self::WorkerDiffers
                | Self::PolarsPanicked
                | Self::WorkerEnded
        )
    }
}

#[derive(Clone)]
enum Claim {
    Matches,
    Unknown,
    Differs(String),
    Unbuildable(String),
    /// The worker does not say of the document what the engine says in this process.
    WorkerDiffers(String),
    /// The worker answered that Polars panicked on the document.
    PolarsPanicked(String),
    /// The worker ended on the document.
    WorkerEnded(String),
    /// The worker did not answer the document in time.
    NotAnswered(String),
}

impl From<Difference> for Claim {
    fn from(difference: Difference) -> Self {
        match difference {
            Difference::Differs(said) => Self::WorkerDiffers(said),
            Difference::Panicked(said) => Self::PolarsPanicked(said),
            Difference::Ended(said) => Self::WorkerEnded(said),
            Difference::NotAnswered(said) => Self::NotAnswered(said),
        }
    }
}

impl grid::Outcome for Claim {
    type Kind = Kind;

    fn kind(&self) -> Kind {
        match self {
            Self::Matches => Kind::Matches,
            Self::Unknown => Kind::NoClaim,
            Self::Differs(_) => Kind::Differs,
            Self::Unbuildable(_) => Kind::Unbuildable,
            Self::WorkerDiffers(_) => Kind::WorkerDiffers,
            Self::PolarsPanicked(_) => Kind::PolarsPanicked,
            Self::WorkerEnded(_) => Kind::WorkerEnded,
            Self::NotAnswered(_) => Kind::NotAnswered,
        }
    }

    fn said(&self) -> String {
        match self {
            Self::Matches | Self::Unknown => String::new(),
            Self::Differs(words)
            | Self::Unbuildable(words)
            | Self::WorkerDiffers(words)
            | Self::PolarsPanicked(words)
            | Self::WorkerEnded(words)
            | Self::NotAnswered(words) => words.clone(),
        }
    }
}

/// What the walk claims of the dtype of the cell's call and Polars gives, with the case the worker
/// is given where the cell could be built.
fn judge(point: &Point, working: &DataFrame) -> (Claim, Option<Case>) {
    let name = point.class.expect("a column's class").name();
    let number = point
        .number
        .as_ref()
        .expect("a numeric literal without an explicit dtype");
    let operation = point.operation.expect("an operation");
    let polars_number = match number {
        Written::Integer(number) => lit(*number),
        Written::Float(number) => lit(*number),
        _ => unreachable!("the sweep crosses only numeric literals"),
    };
    let (receiver, argument, left, right) = if point.literal_first {
        (number.call(None), column(name), polars_number, col(name))
    } else {
        (
            column_call(name),
            number.expression(None),
            col(name),
            polars_number,
        )
    };
    let argument = match operation.param.parameter.shape() {
        Shape::Many => many(vec![argument]),
        _ => argument,
    };
    let method = call(
        operation.param.method(),
        json!({ operation.param.name(): argument }),
    );
    let item = expression_from(receiver, vec![method]);
    let case = Case::of_step(
        "LazyFrame.select",
        json!({ "exprs": many(vec![item]) }),
        working.clone(),
        Connections::new(),
    );
    let case = match case {
        Ok(case) => case,
        Err(reason) => return (Claim::Unbuildable(reason), None),
    };
    let walk = with_engine(|context| {
        case.document.steps()[0].walk(
            0,
            &from_polars_schema(working.schema()),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
    })
    .expect("the in-process walk");
    let walked = walk
        .expressions()
        .last()
        .and_then(|expression| expression.insertion_points().last().copied().flatten())
        .and_then(|context| match context.after() {
            After::Value { dtype, .. } => Some(dtype),
            _ => None,
        });
    let polars = working
        .clone()
        .lazy()
        .select([(operation.combine)(left, right)])
        .collect_schema()
        .ok()
        .and_then(|schema| {
            let (_, dtype) = schema.iter().next()?;
            Representative::of(&from_polars_dtype(dtype))
        });
    let claim = match walked {
        None => Claim::Unknown,
        Some(class) if Some(class) == polars => Claim::Matches,
        Some(class) => Claim::Differs(format!(
            "the walk gives {}, Polars gives {polars:?}",
            class.name()
        )),
    };
    (claim, Some(case))
}

fn compare(
    name: &'static str,
    specs: &[(&str, &str, Combine)],
    orders: Choices<bool>,
    minimum_claims: usize,
) {
    let classes = Choices::of(
        "column",
        Representative::ALL
            .into_iter()
            .map(|class| (class.name(), class)),
    );
    let schema: Schema = Representative::ALL
        .iter()
        .map(|class| Field::new(class.name().into(), polars_example_dtype(*class)))
        .collect();
    let working = DataFrame::empty_with_schema(&schema);
    Grid::<Point>::new(name)
        .axis(classes, |point, class| point.class = Some(*class))
        .axis(numbers(), |point, number| {
            point.number = Some(number.clone())
        })
        .axis(operations(specs), |point, operation| {
            point.operation = Some(*operation);
        })
        .axis(orders, |point, first| point.literal_first = *first)
        .judge(|point| {
            let (claim, case) = judge(point, &working);
            let judged = Judged::new(claim).decided_by("the schema");
            match case {
                Some(case) => parity::second_judge(&case, Depth::SchemaResolution, false)
                    .apply(judged, Claim::from),
                None => judged,
            }
        })
        .assert_agree(&[], minimum_claims);
}

#[test]
fn a_numeric_literal_beside_any_dtype_is_known_only_as_polars_gives_it() {
    compare(
        "literal-without-dtype-beside-a-column",
        &[
            ("Expr.sub", "other", |left, right| left - right),
            ("Expr.gt", "other", Expr::gt),
            ("Expr.eq", "other", Expr::eq),
        ],
        axes::orders("order"),
        101,
    );
}

#[test]
fn a_numeric_literal_beside_any_dtype_in_arithmetic_and_logic_is_known_only_as_polars_gives_it() {
    compare(
        "literal-without-dtype-in-arithmetic-and-logic",
        &[
            ("Expr.add", "other", |left, right| left + right),
            ("Expr.mul", "other", |left, right| left * right),
            ("Expr.truediv", "other", Expr::true_div),
            ("Expr.floordiv", "other", Expr::floor_div),
            ("Expr.mod", "other", |left, right| left % right),
            ("Expr.pow", "exponent", |left, right| left.pow(right)),
            ("Expr.xor", "other", Expr::xor),
            ("Expr.and_", "others", Expr::and),
            ("Expr.or_", "others", Expr::or),
        ],
        axes::orders("order"),
        501,
    );
}

#[test]
fn a_numeric_literal_as_a_fill_value_is_known_only_as_polars_gives_it() {
    let orders = axes::orders("order").keep_unless(|_, first| {
        first.then(|| "this sweep fills a column's shift with the literal".to_owned())
    });
    compare(
        "literal-without-dtype-as-fill-value",
        &[("Expr.shift", "fill_value", |left, right| {
            left.shift_and_fill(lit(1), right)
        })],
        orders,
        101,
    );
}
