//! The grids of this file hold `Expr.hist` to Polars. They check that the walk and Polars both
//! allow or both refuse the step of each cell, and that the walk gives the dtype that Polars gives
//! at the end of the expression, the fields of the `Struct` included.
//!
//! `hist` counts the values it follows in bins: ten of them, `bin_count` of them, or one between
//! each two edges of `bins`, which is an expression or a list of numeric literals. Polars makes the
//! bins before it refuses anything, so each cell is asked only where the guard of the harness
//! bounds them: `dageist_polars_fuzz::shape_size`.
//!
//! What the grids cross:
//!
//! - every column of the world as the receiver, one of each dtype group in a quick run, with a few
//!   kinds of `bins`, a count of bins and neither, and each of the options;
//! - every form of a few receivers with every list of edges, with and without a count of bins, and
//!   each of the options;
//! - a few receivers with each count of bins about the edges of what a column holds, and each of
//!   the options;
//! - every column, literal and null as `bins`, and expressions of edges with no null, beside a
//!   receiver of integers, of floats and of strings, with and without a count of bins;
//! - the counted receivers, in a select and in `with_columns`, alone and beside a column;
//! - every context;
//! - the fields of the `Struct` that the options give, read, unnested, renamed and encoded.
//!
//! Each cell asks Polars on a table with rows and on a table with none, in each of its engines.
//!
//! What the axes leave out, and why: in a quick run the grid of every column takes one column of
//! each dtype group, and so does the grid of every `bins` for `bins`, with fewer literals and
//! dtypes. The grids of the forms, of the counts of bins, of the contexts and of the
//! fields cross the dtypes of `two_expressions::own_receivers`, and the grid of every `bins`
//! receivers of integers, of floats and of strings. In the grid of the counted receivers each comes
//! from a `Float64` column or literal, except `a dynamic literal`, an integer literal without an
//! explicit dtype. The rule reads the bins and the dtype of what is counted.

use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{call, column, column_call, expression_from, many, then};
use dageist_polars_fuzz::judge::{
    Case, Connections, Depth, Kind, Outcome, Question, exact_end_dtype_difference,
};
use dageist_polars_fuzz::literals::Written;
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{Engine, df};
use serde_json::{Value, json};

use super::rolling::{ExpressionContext, Form, given, select};
use super::two_expressions::{counts, own_receivers};
use super::value_methods::{Operand, operand_forms, operands};

/// The edges given as `bins`.
#[derive(Debug, Clone)]
enum Bins {
    /// Neither `bins` nor anything in its place.
    Absent,
    /// A list of literals, as the JSON of each item.
    List(Vec<Value>),
    /// An expression.
    Operand(Operand),
    /// An expression made of a column, and the label of the class column it reads, where it reads
    /// one.
    Of(Value, Option<&'static str>),
}

/// Expressions of edges that hold no null, so that Polars takes them and makes bins of them: the
/// column `m`, of three values, which makes two bins, and the column of the integers without its
/// null, of two values, which makes one.
fn edges_with_no_null() -> [(&'static str, Bins); 2] {
    let class = World::get().column("Int64");
    let dropped = expression_from(
        column_call(&class.name),
        vec![call("Expr.drop_nulls", json!({}))],
    );
    [
        ("m, which holds no null", Bins::Of(column("m"), None)),
        (
            "the integers without their null",
            Bins::Of(dropped, Some("Int64")),
        ),
    ]
}

/// The integers `edges` as the items of a list.
fn integers(edges: &[i64]) -> Vec<Value> {
    edges
        .iter()
        .map(|edge| json!({ "integer": edge }))
        .collect()
}

/// The floats `edges` as the items of a list.
fn floats(edges: &[f64]) -> Vec<Value> {
    edges.iter().map(|edge| json!({ "float": edge })).collect()
}

/// The lists of edges: each way a list types, holds a null and increases or does not.
fn lists() -> Vec<(&'static str, Vec<Value>)> {
    let null = json!({ "boolean": null });
    vec![
        ("[]", Vec::new()),
        ("[2]", integers(&[2])),
        ("[0, 2, 4]", integers(&[0, 2, 4])),
        ("[0.0, 1.5, 4.0]", floats(&[0.0, 1.5, 4.0])),
        (
            "[0, 2.5]",
            vec![json!({ "integer": 0 }), json!({ "float": 2.5 })],
        ),
        (
            "[2.5, 3]",
            vec![json!({ "float": 2.5 }), json!({ "integer": 3 })],
        ),
        ("[2, 1]", integers(&[2, 1])),
        ("[1, 1]", integers(&[1, 1])),
        ("[2^53, 2^53 + 1]", integers(&[1 << 53, (1 << 53) + 1])),
        ("[1, null]", vec![json!({ "integer": 1 }), null.clone()]),
        ("[null]", vec![null]),
    ]
}

/// The counts of bins about the edges of what a column holds.
const COUNTS: [i64; 7] = [-1, 0, 1, 3, 1000, 4_294_967_296, i64::MAX];

/// The options of the fields.
const OPTIONS: [(&str, (bool, bool)); 4] = [
    ("no option", (false, false)),
    ("include_category", (true, false)),
    ("include_breakpoint", (false, true)),
    ("both options", (true, true)),
];

fn bins_of(list: &[(&'static str, Vec<Value>)]) -> Vec<(String, Bins)> {
    list.iter()
        .map(|(label, items)| ((*label).to_owned(), Bins::List(items.clone())))
        .collect()
}

/// One cell of the grids of `hist`.
#[derive(Default)]
struct Point {
    receiver: Option<(Operand, Vec<Value>)>,
    bins: Option<Bins>,
    bin_count: Option<Option<i64>>,
    options: Option<(bool, bool)>,
    /// What follows `hist`.
    after: Option<&'static str>,
    /// Whether the step is `with_columns`, and whether a column stands beside the expression.
    step: Option<(bool, bool)>,
    context: Option<ExpressionContext>,
    engine: Option<Engine>,
}

impl Point {
    fn context(&self) -> ExpressionContext {
        self.context.unwrap_or_else(select)
    }

    fn receiver_column(&self) -> Result<Column, String> {
        Ok(match &self.receiver.as_ref().ok_or("no receiver")?.0 {
            Operand::Column(column, _) => column.clone(),
            Operand::Literal(..) => World::get().column("Int64").clone(),
        })
    }

    fn operand(&self, operand: &Operand) -> Result<Value, String> {
        Ok(match operand {
            Operand::Column(column, form) => {
                let (root, methods) = given(column, *form, self.context(), "as an expression")?;
                expression_from(root, methods)
            }
            Operand::Literal(written, word) => written.expression(word.as_deref()),
        })
    }

    fn call(&self) -> Result<Value, String> {
        let mut arguments = serde_json::Map::new();
        match self.bins.as_ref().unwrap_or(&Bins::Absent) {
            Bins::Absent => {}
            Bins::List(items) => {
                arguments.insert("bins".to_owned(), json!({ "list": items }));
            }
            Bins::Operand(operand) => {
                arguments.insert("bins".to_owned(), self.operand(operand)?);
            }
            Bins::Of(expression, _) => {
                arguments.insert("bins".to_owned(), expression.clone());
            }
        }
        if let Some(Some(count)) = self.bin_count {
            arguments.insert("bin_count".to_owned(), json!({ "integer": count }));
        }
        let (category, breakpoint) = self.options.unwrap_or((false, false));
        if category {
            arguments.insert("include_category".to_owned(), json!({ "boolean": true }));
        }
        if breakpoint {
            arguments.insert("include_breakpoint".to_owned(), json!({ "boolean": true }));
        }
        Ok(call("Expr.hist", Value::Object(arguments)))
    }

    fn case(&self) -> Result<Case, String> {
        let (operand, methods) = self.receiver.as_ref().ok_or("no receiver")?;
        let mut held = self.operand(operand)?;
        if !methods.is_empty() {
            held = then(held, methods.clone());
        }
        let mut after = vec![self.call()?];
        match self.after.unwrap_or("nothing") {
            "nothing" => {}
            "count" => after.push(field("count")),
            "breakpoint" => after.push(field("breakpoint")),
            "category" => after.push(field("category")),
            "count + Int8" => {
                after.push(field("count"));
                after.push(call(
                    "Expr.add",
                    json!({ "other": column(&World::get().column("Int8").name) }),
                ));
            }
            "unnest" => after.push(call("Expr.struct.unnest", json!({}))),
            "rename" => after.push(call(
                "Expr.struct.rename_fields",
                json!({ "names": { "list": [{ "string": "p" }, { "string": "q" }, { "string": "r" }] } }),
            )),
            "json" => after.push(call("Expr.struct.json_encode", json!({}))),
            "sum" => after.push(call("Expr.sum", json!({}))),
            _ => return Err("no method".to_owned()),
        }
        let held = then(held, after);
        let receiver = self.receiver_column()?;
        let mut labels = vec![receiver.label.clone()];
        match self.bins.as_ref() {
            Some(Bins::Operand(Operand::Column(column, _))) => labels.push(column.label.clone()),
            Some(Bins::Of(_, Some(label))) => labels.push((*label).to_owned()),
            _ => {}
        }
        if self.after == Some("count + Int8") {
            labels.push("Int8".to_owned());
        }
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        let working = World::get().of(&labels);
        let (with_columns, beside) = self.step.unwrap_or((false, false));
        let beside = beside.then(|| column("n"));
        let select_context =
            dageist_catalog::allowed::Context::step(dageist_catalog::allowed::Outer::Select);
        match self.context() {
            ExpressionContext::Context(context) if context == select_context => {
                let mut items = vec![held];
                items.extend(beside);
                let step = if with_columns {
                    "LazyFrame.with_columns"
                } else {
                    "LazyFrame.select"
                };
                Case::of_step(
                    step,
                    json!({ "exprs": many(items) }),
                    working,
                    Connections::new(),
                )
            }
            ExpressionContext::Context(context) => contexts::at(context, held, working),
            ExpressionContext::Window | ExpressionContext::WindowThatJoins => {
                let mut over = json!({ "partition_by": many(vec![column("k")]) });
                if self.context() == ExpressionContext::WindowThatJoins {
                    over["mapping_strategy"] = json!({ "choice": "join" });
                }
                Case::of_step(
                    "LazyFrame.select",
                    json!({ "exprs": many(vec![then(held, [call("Expr.over", over)])]) }),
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
                    "values": { "columns": [receiver.name] },
                    "aggregate_function": held,
                }),
                working,
                Connections::new().table("on_k", df!("k" => ["a", "b"]).expect("the values")),
            ),
        }
    }
}

fn field(name: &str) -> Value {
    call("Expr.struct.field", json!({ "name": { "field": name } }))
}

fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_the_empty_table()
        .with_dtypes_beyond_the_rows()
        .cannot_tell(|_| true)
}

fn judged(point: &Point) -> Judged<Outcome> {
    let held = point.context() == select() && point.step.is_none_or(|(_, beside)| !beside);
    let case = point.case();
    let difference = case
        .as_ref()
        .ok()
        .filter(|_| held)
        .and_then(exact_end_dtype_difference);
    let judged = question().on(point.engine.expect("an engine")).judge(case);
    match (judged.outcome(), difference) {
        (Outcome::BothAllow, Some(difference)) => Judged::new(Outcome::DtypeDiffers(difference)),
        _ => judged,
    }
}

fn in_a_select() -> Choices<ExpressionContext> {
    ExpressionContext::select_only(
        "the dtypes, the forms and the counts are crossed in a select only: the grid of every \
         context crosses what follows the rule of each context",
    )
}

fn as_receiver(column: &Column) -> (Operand, Vec<Value>) {
    (Operand::Column(column.clone(), Form::Column), Vec::new())
}

/// The kinds of `bins` that the grid of the columns gives.
fn kinds_of_bins() -> Choices<Bins> {
    let n = World::get().column("Int64").clone();
    let mut axis = Choices::of(
        "bins",
        [
            ("none", Bins::Absent),
            ("[]", Bins::List(Vec::new())),
            ("[0, 2, 4]", Bins::List(integers(&[0, 2, 4]))),
            ("a column", Bins::Operand(Operand::Column(n, Form::Column))),
        ],
    );
    for (label, bins) in edges_with_no_null() {
        axis = axis.with(label, bins);
    }
    axis
}

/// Every column of the world in each kind of `bins`, with a count of bins and without.
fn columns_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("hist-columns")
        .axis(in_a_select(), |point, context| {
            point.context = Some(*context)
        })
        .axis(World::get().columns_of_run("receiver"), |point, column| {
            point.receiver = Some(as_receiver(column));
        })
        .axis(kinds_of_bins(), |point, bins| {
            point.bins = Some(bins.clone())
        })
        .axis(
            Choices::of("bin_count", [("none", None), ("3", Some(3))]),
            |point, count| point.bin_count = Some(*count),
        )
        .axis(Choices::of("options", OPTIONS), |point, options| {
            point.options = Some(*options);
        })
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(judged)
}

/// The forms of a receiver: those of a column as an operand, and a literal without an explicit
/// dtype.
fn receiver_forms() -> Choices<Form> {
    operand_forms().with("a dynamic literal", Form::IntegerWithoutDtype)
}

fn set_form(point: &mut Point, form: Form) {
    if let Some((Operand::Column(_, held), _)) = point.receiver.as_mut() {
        *held = form;
    }
}

/// Every form of a few receivers with every list of edges, with and without a count of bins, and
/// each option.
fn forms_grid() -> Verdicts<Outcome> {
    let mut edges = vec![("none".to_owned(), Bins::Absent)];
    edges.extend(bins_of(&lists()));
    Grid::<Point>::new("hist-forms")
        .axis(in_a_select(), |point, context| {
            point.context = Some(*context)
        })
        .axis(own_receivers(), |point, column| {
            point.receiver = Some(as_receiver(column));
        })
        .axis(receiver_forms(), |point, form| set_form(point, *form))
        .axis(Choices::of("bins", edges), |point, bins| {
            point.bins = Some(bins.clone());
        })
        .axis(
            Choices::of("bin_count", [("none", None), ("3", Some(3))]),
            |point, count| point.bin_count = Some(*count),
        )
        .axis(Choices::of("options", OPTIONS), |point, options| {
            point.options = Some(*options);
        })
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(judged)
}

/// Each count of bins about the edges, with each option.
fn counts_of_bins_grid() -> Verdicts<Outcome> {
    let counts = COUNTS.map(|count| (count.to_string(), count));
    Grid::<Point>::new("hist-bin-counts")
        .axis(in_a_select(), |point, context| {
            point.context = Some(*context)
        })
        .axis(own_receivers(), |point, column| {
            point.receiver = Some(as_receiver(column));
        })
        .axis(Choices::of("bin_count", counts), |point, count| {
            point.bin_count = Some(Some(*count));
        })
        .axis(Choices::of("options", OPTIONS), |point, options| {
            point.options = Some(*options);
        })
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(judged)
}

/// The receivers beside which every `bins` is crossed.
fn counted_values() -> Choices<Column> {
    Choices::of(
        "receiver",
        ["Int64", "Float64", "String"]
            .map(|label| (label, World::get().column(label).clone())),
    )
    .leave_out(
        "every other class",
        "what `bins` are refused for reads no receiver: the grid of every column crosses every class",
    )
}

/// Every column in each form, numeric literal and null as `bins`, the two expressions of edges with
/// no null, and string literals. No connected list stands here: the harness gives Polars one
/// gathered into one list, as `is_in` reads it, where a run gives `hist` its values, as it does the
/// values of a list of edges, which the grids of the forms hold.
fn every_bins() -> Choices<Bins> {
    let mut axis = operands("bins")
        .map(|operand| Bins::Operand(operand.clone()))
        .leave_out(
            "a connected list",
            "the harness gives Polars a connected list gathered into one list, as `is_in` reads \
             it, and not its values",
        );
    for (label, bins) in edges_with_no_null() {
        axis = axis.with(label, bins);
    }
    for (label, written) in [
        ("a string literal", Written::String("a".to_owned())),
        ("a numeric string literal", Written::String("2".to_owned())),
    ] {
        axis = axis.with(label, Bins::Operand(Operand::Literal(written, None)));
    }
    axis
}

fn bins_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("hist-bins")
        .axis(in_a_select(), |point, context| {
            point.context = Some(*context)
        })
        .axis(counted_values(), |point, column| {
            point.receiver = Some(as_receiver(column));
        })
        .axis(every_bins(), |point, bins| point.bins = Some(bins.clone()))
        .axis(
            Choices::of("bin_count", [("none", None), ("3", Some(3))]),
            |point, count| point.bin_count = Some(*count),
        )
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(judged)
}

/// The counted receivers.
fn counted() -> Choices<(Operand, Vec<Value>)> {
    counts("receiver").leave_out(
        "every other dtype",
        "each counted receiver comes from a `Float64` column or literal, except `a dynamic \
         literal`, an integer literal without an explicit dtype: the count of values is what the \
         grid crosses, and the grid of every column crosses the dtypes",
    )
}

/// The `bins` that give no bin, one, two, three, ten and as many as the data decide, among them
/// the two expressions of edges with no null.
fn sized_bins() -> Choices<(Bins, Option<i64>)> {
    let n = World::get().column("Int64").clone();
    Choices::of(
        "bins",
        [
            ("none", (Bins::Absent, None)),
            ("one bin", (Bins::Absent, Some(1))),
            ("three bins", (Bins::Absent, Some(3))),
            ("no bin", (Bins::List(integers(&[1])), None)),
            ("edges", (Bins::List(integers(&[0, 2, 4])), None)),
            (
                "a column",
                (Bins::Operand(Operand::Column(n, Form::Column)), None),
            ),
        ]
        .into_iter()
        .chain(edges_with_no_null().map(|(label, bins)| (label, (bins, None))))
        .collect::<Vec<_>>(),
    )
}

fn set_sized(point: &mut Point, sized: &(Bins, Option<i64>)) {
    point.bins = Some(sized.0.clone());
    point.bin_count = Some(sized.1);
}

/// The grid of the counted receivers, in a select and in `with_columns`, alone and beside a column.
fn counts_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("hist-counts")
        .axis(in_a_select(), |point, context| {
            point.context = Some(*context)
        })
        .axis(counted(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(sized_bins(), set_sized)
        .axis(
            Choices::of(
                "step",
                [
                    ("select alone", (false, false)),
                    ("select beside a column", (false, true)),
                    ("with_columns alone", (true, false)),
                    ("with_columns beside a column", (true, true)),
                ],
            ),
            |point, step| point.step = Some(*step),
        )
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(judged)
}

/// The grid of every context.
fn contexts_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("hist-contexts")
        .axis(ExpressionContext::axis("context"), |point, context| {
            point.context = Some(*context);
        })
        .axis(own_receivers(), |point, column| {
            point.receiver = Some(as_receiver(column));
        })
        .axis(operand_forms(), |point, form| set_form(point, *form))
        .axis(sized_bins(), set_sized)
        .axis(Choices::of("options", OPTIONS), |point, options| {
            point.options = Some(*options);
        })
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(judged)
}

/// The grid of the fields of the `Struct` that the options give.
fn fields_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("hist-fields")
        .axis(in_a_select(), |point, context| {
            point.context = Some(*context)
        })
        .axis(own_receivers(), |point, column| {
            point.receiver = Some(as_receiver(column));
        })
        .axis(sized_bins(), set_sized)
        .axis(Choices::of("options", OPTIONS), |point, options| {
            point.options = Some(*options);
        })
        .axis(
            Choices::of(
                "after",
                [
                    "count",
                    "breakpoint",
                    "category",
                    "count + Int8",
                    "unnest",
                    "rename",
                    "json",
                    "sum",
                ]
                .map(|after| (after, after)),
            ),
            |point, after| point.after = Some(after),
        )
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(judged)
}

/// The words of the walk's refusal of a count where a context takes the rows.
const NOT_THE_ROWS: &str = "An expression whose length the data or the arguments decide";

/// The `bins` that give one count: one bin, and one that the walk counts no number for, made by
/// edges that are an expression.
const ONE_COUNT: [&str; 2] = ["one bin", "the integers without their null"];

/// The contexts that take the rows where Polars broadcasts one count: the value of a condition in
/// a sort, and the partitions of a window.
const BROADCASTS_ONE: [&str; 5] = [
    "filter > over.partition_by",
    "group_key > over.partition_by",
    "select > over.partition_by",
    "sort > condition.value",
    "sort > over.partition_by",
];

/// The contexts where Polars' in-memory engine takes three values on the table with no rows,
/// where its streaming engine refuses them.
const THREE_IN_MEMORY_ALONE: [&str; 7] = [
    "filter > over.partition_by",
    "group_key > condition.value",
    "group_key > over.partition_by",
    "select > condition.value",
    "select > over.partition_by",
    "sort > condition.value",
    "sort > over.partition_by",
];

/// The words of the walk's refusal of a count beside the rows.
const BESIDE_THE_ROWS: &str = "rule values-meet-in-count";

/// The counts that the walk takes for a number other than the rows, beside a column, a condition
/// or a key, where the table of three rows equals them by chance or Polars broadcasts one value.
fn counts_that_polars_takes() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("bins", ONE_COUNT)
                .one_of("engine", ["streaming", "the one Polars picks"])
                .one_of(
                    "step",
                    [
                        "select beside a column",
                        "with_columns alone",
                        "with_columns beside a column",
                    ],
                ),
            "one bin is a count of one, not a scalar, and the walk leaves the count of edges that \
             are an expression to the data: it refuses each beside the rows, as Polars' in-memory \
             engine does, where its streaming engine broadcasts the one count (#430)",
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of(
                    "context",
                    ["select > condition.value", "group_key > condition.value"],
                )
                .one_of("bins", ONE_COUNT),
            "what `hist` gives is one count, which Polars broadcasts to the three rows of the \
             table beside which the condition stands: the walk takes a count of one, or one the \
             data decide, for no scalar (#430)",
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("after", "count + Int8")
                .one_of("bins", ONE_COUNT),
            "the field `count` of one bin is one count, which the walk takes for no scalar, and \
             refuses in arithmetic with a column, where Polars broadcasts it (#430)",
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("context", "group_key")
                .is("engine", "in memory")
                .one_of(
                    "bins",
                    [
                        "m, which holds no null",
                        "edges",
                        "no bin",
                        "none",
                        "three bins",
                    ],
                ),
            "a key of a group by that is as many values as the bins, and not the rows, which the \
             walk allows as Polars' streaming engine does and its in-memory engine refuses (#430)",
        )
        .saying("can't broadcast Series"),
    ]
}

/// The counts where a context takes the rows: one count, which Polars broadcasts or one of its
/// engines refuses, and three, which the table of three rows equals by chance.
fn counts_where_the_rows_are_taken() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("context", "sort")
                .one_of("bins", ONE_COUNT)
                .one_of("engine", ["streaming", "the one Polars picks"]),
            "what `hist` gives here is one count, which Polars' streaming engine broadcasts as a \
             key of a sort and its in-memory engine refuses; the walk takes it for no scalar and \
             refuses it in both (#430)",
        )
        .saying(NOT_THE_ROWS),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("context", BROADCASTS_ONE)
                .one_of("bins", ONE_COUNT),
            "what `hist` gives here is one count, which Polars broadcasts to the rows; the walk \
             takes a count of one, or one the data decide, for no scalar (#430)",
        )
        .saying(NOT_THE_ROWS),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of(
                    "context",
                    [
                        "filter > over.order_by",
                        "group_key > over.order_by",
                        "select > over.order_by",
                        "sort > over.order_by",
                    ],
                )
                .is("bins", "three bins"),
            "what `hist` gives here is three values, which equal the rows of the table by chance, \
             as a window's order: the walk takes a count for a number other than the rows (#232)",
        )
        .saying(NOT_THE_ROWS),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("context", THREE_IN_MEMORY_ALONE)
                .is("engine", "in memory")
                .is("bins", "three bins"),
            "what `hist` gives here is three values, which equal the rows of the table by chance. \
             On the table with no rows Polars' in-memory engine takes them, where its streaming \
             engine refuses three values beside none. The walk takes a count for a number other \
             than the rows (#232, #430)",
        )
        .saying_one_of(&[NOT_THE_ROWS, BESIDE_THE_ROWS]),
    ]
}

/// What the walk and Polars say apart of the edges, each with why.
fn what_the_edges_decide() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().contains_one_of("bins", ["a column", "a scalar", "the first row"]),
            "what the column gives as edges holds a null, in a row of it or as what is taken of no \
             rows, which Polars refuses as it reads the edges: what a column holds the data decide",
        )
        .saying("nulls not supported in 'bins' argument"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().contains_one_of(
                "bins",
                [
                    "a null with an explicit dtype",
                    "null as ",
                    "Null a literal",
                ],
            ),
            "Polars refuses a null literal as edges, which the walk judges by its dtype alone \
             (#228)",
        )
        .saying("nulls not supported in 'bins' argument"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of(
                "bins",
                [
                    "as String",
                    "String a literal",
                    "String the first row",
                    "a numeric string literal",
                ],
            ),
            "Polars takes a `String` edge that reads as a numeric value, which `hist` refuses by \
             its dtype, as it panics on one that does not: stricter by design",
        )
        .saying("rule hist-bins-are-no-string-or-struct"),
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new().contains_one_of("bins", [" as "]),
            "the value does not cast to the dtype it is given. The step engine refuses the step \
             when it builds the literal, as Python's lit does, and the walk allows it (#225)",
        )
        .saying("conversion from `"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().contains_one_of("bins", ["a literal", "a null with an explicit dtype"]),
            "the editor writes no literal or null of a list, an array, a struct or a dtype it \
             has no word for",
        )
        .saying_one_of(&[
            "the editor reads no",
            "the tables have no class of the dtype",
        ]),
    ]
}

/// What the walk and Polars say apart, each with why.
fn known() -> Vec<Known<Kind>> {
    let mut known = counts_that_polars_takes();
    known.extend(counts_where_the_rows_are_taken());
    known.extend(what_the_edges_decide());
    known.extend([
        Known::new(
            Kind::Unbuildable,
            Pattern::new().one_of("bin_count", ["4294967296", "9223372036854775807"]),
            "the walk refuses it, and the guard of the harness holds it, as Polars would make \
             that many bins before it refuses anything",
        )
        .saying("the bins of a `hist`"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("context", "group_key")
                .one_of("form", ["a literal", "a null with an explicit dtype"])
                .one_of("engine", ["streaming", "the one Polars picks"]),
            "Polars' streaming engine panics when it builds the query plan of a grouping by the \
             bins of a literal, where its in-memory engine does not. The engine refuses the step \
             by `group-keys-depend-on-the-table` before Polars is asked (#292, #430)",
        )
        .saying("lower_group_by.rs"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("context", "pivot aggregate"),
            "Polars lets an aggregate that gives one value per row of its group, or a count of \
             bins, stand in a pivot where the walk refuses it: stricter by design",
        )
        .saying("rule pivot-aggregate-gives-one-value"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("receiver", "a dynamic literal"),
            "the counted receiver is a numeric literal without an explicit dtype, which has no \
             dtype in the walk, so that it cannot tell what `hist` of it gives (#227)",
        )
        .saying("the dtype of the expression before"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("receiver", "a dynamic literal")
                .one_of("bins", ONE_COUNT)
                .one_of("engine", ["streaming", "the one Polars picks"])
                .one_of(
                    "step",
                    [
                        "select beside a column",
                        "with_columns alone",
                        "with_columns beside a column",
                    ],
                ),
            "the counted receiver is a numeric literal without an explicit dtype, which has no \
             dtype in the walk, so that it cannot tell what `hist` of it gives. Its one count \
             stands beside the rows, which Polars' streaming engine broadcasts and its in-memory \
             engine refuses (#227, #430)",
        )
        .saying("the dtype of the expression before"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("form", "a dynamic literal"),
            "the form of the receiver is a numeric literal without an explicit dtype, which has no \
             dtype in the walk, so that it cannot tell what `hist` of it gives (#227)",
        )
        .saying("the dtype of the expression before"),
    ]);
    // Each grid of this file holds the same list, and names the cells of some of its lines.
    known.into_iter().map(Known::shared).collect()
}

#[test]
fn every_class_given_to_hist_is_what_polars_says() {
    columns_grid().assert_agree(&known(), 100);
}

#[test]
fn every_form_of_a_receiver_of_hist_is_what_polars_says() {
    forms_grid().assert_agree(&known(), 100);
}

#[test]
fn every_count_of_bins_about_the_edges_is_what_polars_says() {
    counts_of_bins_grid().assert_agree(&known(), 50);
}

#[test]
fn every_bins_given_to_hist_is_what_polars_says() {
    bins_grid().assert_agree(&known(), 100);
}

#[test]
fn every_count_of_what_hist_is_given_is_what_polars_says() {
    counts_grid().assert_agree(&known(), 100);
}

#[test]
fn hist_is_what_polars_says_in_every_context() {
    contexts_grid().assert_agree(&known(), 100);
}

#[test]
fn the_fields_of_what_hist_gives_are_what_polars_says() {
    fields_grid().assert_agree(&known(), 100);
}
