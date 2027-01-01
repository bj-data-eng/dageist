//! The grids of this file hold to Polars the thirteen methods of the `bin` namespace and
//! `str.decode`. They check that the walk and Polars both allow or both refuse the step of each
//! cell, and that the dtype the walk gives is the one Polars gives.
//!
//! The methods are `bin.contains`, `starts_with` and `ends_with`, which give a `Boolean`, `find`
//! and `find_many`, which give byte offsets, `decode` and `str.decode`, which give a `Binary`,
//! `encode`, which gives a `String`, `size`, a `UInt32` or a `Float64`, `reinterpret`, the dtype
//! it is given, `slice`, `head` and `tail`, a part of the value, and `get`, one byte as a `UInt8`.
//!
//! What Python does before it asks Polars, as `expr/binary.py` and `expr/string.py` read: it
//! raises a `ValueError` for an `encoding` other than `hex` and `base64`, for a `unit` of `size`
//! that `scale_bytes` does not take and for `overlapping` and `leftmost` together in `find_many`,
//! and its binding for an `endianness` other than `little` and `big` in any case. It reads a
//! string given to `contains`, `starts_with`, `ends_with` and `find` as a literal, and one given to
//! the patterns of `find_many` and to a count or an index as a column name.
//!
//! What the grids cross:
//!
//! - the receiver of each method: a column of every class and dtype of the world, lists, arrays and
//!   structs included, in each of its forms: the column, a scalar of it, its first row, a literal,
//!   a null with an explicit dtype and an integer literal without a dtype;
//! - in `bin-contexts`, the contexts of the tables, a window that does not join and one that does,
//!   and a pivot's aggregate. Its context axis names each one that it leaves out. An argument is a
//!   literal or a column. In a pivot's aggregate, it is `element()` in place of the column, because
//!   Polars refuses a column reference there;
//! - what `contains`, `starts_with`, `ends_with` and `find` look for: a column of every class in
//!   each form, a string literal at the edges of the strings given each dtype word or none, a
//!   numeric literal at the edges and a null;
//! - the patterns of `find_many`: a column of every class, as it is and imploded once and twice,
//!   the list literals, a string and a null, with each subset of its Boolean parameters;
//! - the index of `get`, the count of `head` and `tail`, and the offset and the length of `slice`:
//!   a column of every class in each form, the integers and the floats at their edges given each
//!   dtype or none, floats that a cast truncates to zero or to a negative count, Booleans, strings
//!   that are and are not integers, and a null, with `null_on_oob` of `get` set and not;
//! - the arguments of another count than the receiver: a column, its first one to three rows, its
//!   first value, its different values and its values that are not null, beside the receiver as a
//!   column, a scalar and its first two rows, alone and beside another column, in a `select`, a
//!   `group_by`/`agg` and a window;
//! - the options: each word of `encoding` and each value of `strict` on values that each encoding
//!   reads and on values that neither does, each unit of `size`, and each dtype word of
//!   `reinterpret` in each byte order, on values of every width, alone and followed by a call that
//!   reads the time unit and the time zone of what it gives.
//!
//! Each grid crosses the in-memory engine and the streaming engine. Polars is asked as a step, in
//! the rows of a table and of a table with no rows, as the tables count a combination. A cell is
//! agreed on where the walk and Polars both allow it with the dtype Polars gives, or both refuse
//! it, and the dtype of schema resolution is compared even where the execution then fails.
//!
//! What the axes leave out, and why:
//!
//! - a literal of bytes, which a document does not hold: a string literal is what a document writes
//!   there, and one given the dtype `Binary` is a `Binary`;
//! - the engine that Polars picks for a lazy frame, which is the streaming engine;
//! - the contexts other than a `select`, in most grids: `bin-contexts` holds them, except those
//!   that its context axis leaves out by name;
//! - what each axis that chooses its own values leaves out, which it names itself.

use dageist_catalog::allowed::Representative;
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{self, call, column, expression_from, many, then};
use dageist_polars_fuzz::judge::{
    Case, Connections, Depth, Kind, Outcome, Question, exact_end_dtype_difference,
};
use dageist_polars_fuzz::lists::{self, Listed};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{Column as FrameColumn, DataFrame, Engine, NamedFrom, Series, df};
use serde_json::{Map, Value, json};

use super::rolling::{
    ExpressionContext, Form, KEYS, given, known_unbuildable, select, where_a_literal_does_not_cast,
};
use super::shared_lines::no_value_to_cast;
use super::value_methods::{Operand, integers, operands};

/// A method of the batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    Contains,
    StartsWith,
    EndsWith,
    Find,
    FindMany,
    Decode,
    Encode,
    Size,
    Reinterpret,
    Slice,
    Head,
    Tail,
    Get,
    StrDecode,
}

impl Which {
    const ALL: [Self; 14] = [
        Self::Contains,
        Self::StartsWith,
        Self::EndsWith,
        Self::Find,
        Self::FindMany,
        Self::Decode,
        Self::Encode,
        Self::Size,
        Self::Reinterpret,
        Self::Slice,
        Self::Head,
        Self::Tail,
        Self::Get,
        Self::StrDecode,
    ];

    const fn id(self) -> &'static str {
        match self {
            Self::Contains => "Expr.bin.contains",
            Self::StartsWith => "Expr.bin.starts_with",
            Self::EndsWith => "Expr.bin.ends_with",
            Self::Find => "Expr.bin.find",
            Self::FindMany => "Expr.bin.find_many",
            Self::Decode => "Expr.bin.decode",
            Self::Encode => "Expr.bin.encode",
            Self::Size => "Expr.bin.size",
            Self::Reinterpret => "Expr.bin.reinterpret",
            Self::Slice => "Expr.bin.slice",
            Self::Head => "Expr.bin.head",
            Self::Tail => "Expr.bin.tail",
            Self::Get => "Expr.bin.get",
            Self::StrDecode => "Expr.str.decode",
        }
    }

    /// The parameter that names what a method looks for, where it is one value.
    const fn sought(self) -> Option<&'static str> {
        match self {
            Self::Contains | Self::Find => Some("literal"),
            Self::StartsWith => Some("prefix"),
            Self::EndsWith => Some("suffix"),
            _ => None,
        }
    }

    /// The arguments a call is given where a cell varies nothing.
    fn base(self) -> Map<String, Value> {
        let mut arguments = Map::new();
        let mut set = |name: &str, value: Value| {
            arguments.insert(name.to_owned(), value);
        };
        if let Some(sought) = self.sought() {
            set(sought, doc::string_literal("1"));
        }
        match self {
            Self::FindMany => set(
                "patterns",
                Listed::of(vec![Written::String("1".to_owned())]).expression(None),
            ),
            Self::Decode | Self::Encode | Self::StrDecode => set("encoding", doc::choice("hex")),
            Self::Reinterpret => set("dtype", doc::dtype("Int8")),
            Self::Slice => set("offset", doc::integer_literal(1)),
            Self::Get => {
                set("index", doc::integer_literal(0));
                set("null_on_oob", doc::boolean(true));
            }
            _ => {}
        }
        arguments
    }

    /// Whether the rows of the receiver are decoded, which must be in the encoding.
    const fn decodes(self) -> bool {
        matches!(self, Self::Decode | Self::StrDecode)
    }
}

/// Every method as an axis named `name`, with `keep` of them.
fn methods(name: &'static str, keep: impl Fn(Which) -> bool) -> Choices<Which> {
    let mut axis = Choices::new(name);
    for which in Which::ALL {
        axis = if keep(which) {
            axis.with(which.id(), which)
        } else {
            axis.leave_out(
                which.id(),
                "the grid crosses what the method reads; the other grids of the file hold the rest",
            )
        };
    }
    axis
}

/// The values of a column that a cell replaces, where it replaces them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rows {
    /// The values of the world.
    World,
    /// Values that hex and base64 both read, and a null.
    Encoded,
    /// Values that neither hex nor base64 reads, and a null.
    NotEncoded,
    /// An empty value, one of one byte and a null.
    Short,
    /// Values of 1, 2, 4, 8 and 16 bytes, the last of which are all ones, so that a `Date` and a
    /// `Datetime` of them are out of range, and a null.
    Widths,
}

impl Rows {
    /// The column named `name` of the class `class`, which is `String` or `Binary`.
    fn column(self, name: &str, class: Representative) -> Option<FrameColumn> {
        let values: Vec<Option<Vec<u8>>> = match self {
            Self::World => return None,
            Self::Encoded => vec![Some(b"abcd".to_vec()), None, Some(b"1234".to_vec())],
            Self::NotEncoded => vec![Some(b"zz!".to_vec()), None, Some(b"1".to_vec())],
            Self::Short => vec![Some(Vec::new()), None, Some(b"a".to_vec())],
            Self::Widths => vec![
                Some(vec![1]),
                Some(vec![1, 2]),
                Some(vec![1, 2, 3, 4]),
                Some(vec![0xff; 4]),
                Some(vec![0x7f; 8]),
                Some(vec![0xff; 16]),
                None,
            ],
        };
        match class {
            Representative::Binary => {
                let values: Vec<Option<&[u8]>> = values.iter().map(Option::as_deref).collect();
                Some(Series::new(name.into(), values).into())
            }
            Representative::String => {
                let values: Vec<Option<&str>> = values
                    .iter()
                    .map(|value| {
                        value
                            .as_deref()
                            .and_then(|bytes| str::from_utf8(bytes).ok())
                    })
                    .collect();
                Some(Series::new(name.into(), values).into())
            }
            _ => None,
        }
    }
}

/// An argument of a call.
#[derive(Debug, Clone)]
enum Held {
    /// What the call is given where a cell varies nothing.
    Base,
    /// A column of the world, and how it is given.
    Column(Column, Form),
    /// A literal value, and the dtype it is given where it has one.
    Literal(Written, Option<String>),
    /// A list literal made with `polars.lit`, and the dtype it is given where it has one.
    ListLiteral(Listed, Option<String>),
    /// A column of the world, imploded that many times.
    Imploded(Column, usize),
    /// A column of the world, its first rows, its first value, its different values or its values
    /// that are not null.
    Counted(Column, Cut),
}

/// Which values of a column an argument takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cut {
    All,
    Head(i64),
    First,
    Unique,
    DropNulls,
}

impl Cut {
    fn methods(self) -> Vec<Value> {
        match self {
            Self::All => Vec::new(),
            Self::Head(kept) => vec![call(
                "Expr.head",
                json!({ "n": doc::integer_literal(kept) }),
            )],
            Self::First => vec![call("Expr.first", json!({}))],
            Self::Unique => vec![call("Expr.unique", json!({}))],
            Self::DropNulls => vec![call("Expr.drop_nulls", json!({}))],
        }
    }

    /// Every cut as an axis named `name`.
    fn axis(name: &'static str) -> Choices<Self> {
        Choices::of(
            name,
            [
                ("the column", Self::All),
                ("its first row", Self::Head(1)),
                ("its first two rows", Self::Head(2)),
                ("its first three rows", Self::Head(3)),
                ("its first value", Self::First),
                ("its different values", Self::Unique),
                ("its values that are not null", Self::DropNulls),
            ],
        )
    }
}

impl Held {
    fn reads(&self) -> Option<&Column> {
        match self {
            Self::Column(column, _) | Self::Imploded(column, _) | Self::Counted(column, _) => {
                Some(column)
            }
            Self::Base | Self::Literal(..) | Self::ListLiteral(..) => None,
        }
    }

    fn expression(&self, expression_context: ExpressionContext) -> Result<Option<Value>, String> {
        let what = "as the argument";
        Ok(Some(match self {
            Self::Base => return Ok(None),
            Self::Column(column, form) => {
                let (root, methods) = given(column, *form, expression_context, what)?;
                expression_from(root, methods)
            }
            Self::Literal(written, word) => written.expression(word.as_deref()),
            Self::ListLiteral(list, word) => list.expression(word.as_deref()),
            Self::Imploded(column, times) => {
                let (root, mut methods) = given(column, Form::Column, expression_context, what)?;
                for _ in 0..*times {
                    methods.push(call("Expr.implode", json!({})));
                }
                expression_from(root, methods)
            }
            Self::Counted(column, cut) => {
                let (root, mut methods) = given(column, Form::Column, expression_context, what)?;
                methods.extend(cut.methods());
                expression_from(root, methods)
            }
        }))
    }
}

impl From<Operand> for Held {
    fn from(operand: Operand) -> Self {
        match operand {
            Operand::Column(column, form) => Self::Column(column, form),
            Operand::Literal(written, word) => Self::Literal(written, word),
        }
    }
}

/// A method that follows the call of a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Then {
    Sort,
    First,
    OffsetByADay,
}

impl Then {
    fn call(self) -> Value {
        match self {
            Self::Sort => call("Expr.sort", json!({})),
            Self::First => call("Expr.first", json!({})),
            Self::OffsetByADay => call(
                "Expr.dt.offset_by",
                json!({ "by": doc::string_literal("1d") }),
            ),
        }
    }
}

/// What a cell asks: one call of a method, in a context.
#[derive(Debug, Clone)]
struct Spec {
    which: Which,
    arguments: Map<String, Value>,
    /// The argument a cell varies, by the parameter that holds it.
    varied: Option<(&'static str, Held)>,
    receiver: Column,
    form: Form,
    /// The first rows of the receiver that a cell keeps.
    cut: Cut,
    /// A method that follows the call, where a cell has one.
    after: Option<Then>,
    rows: Rows,
    beside: bool,
    expression_context: ExpressionContext,
}

/// The expression the cell asks.
fn expression(spec: &Spec) -> Result<Value, String> {
    let (root, mut methods) = given(
        &spec.receiver,
        spec.form,
        spec.expression_context,
        "as the receiver",
    )?;
    methods.extend(spec.cut.methods());
    let mut arguments = spec.arguments.clone();
    if let Some((parameter, held)) = &spec.varied
        && let Some(value) = held.expression(spec.expression_context)?
    {
        arguments.insert((*parameter).to_owned(), value);
    }
    methods.push(call(spec.which.id(), Value::Object(arguments)));
    methods.extend(spec.after.map(Then::call));
    Ok(expression_from(root, methods))
}

/// The case of the cell: the expression in its context, on a table of the columns the cell holds.
fn case_of(spec: &Spec) -> Result<Case, String> {
    let held = expression(spec)?;
    let mut labels = vec![spec.receiver.label.as_str()];
    if let Some(argument) = spec.varied.as_ref().and_then(|(_, held)| held.reads()) {
        labels.push(argument.label.as_str());
    }
    let mut working = World::get().of(&labels);
    // The other table of a join, whose key holds the call too.
    let mut other = World::get().other().clone();
    if let Some(class) = spec.receiver.class
        && spec.rows != Rows::World
    {
        let receiver = &spec.receiver;
        working = with_values(&working, &receiver.name, spec.rows, class)?;
        other = with_values(&other, &receiver.other_name(), spec.rows, class)?;
    }
    let beside = spec.beside.then(|| column("n"));
    let select_with = |held: Value, working| {
        let mut items = vec![held];
        items.extend(beside.clone());
        Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(items) }),
            working,
            Connections::new(),
        )
    };
    match spec.expression_context {
        context if context == select() => select_with(held, working),
        ExpressionContext::Context(context) => contexts::at_with(context, held, working, other),
        ExpressionContext::Window | ExpressionContext::WindowThatJoins => {
            let mut over = json!({ "partition_by": many(vec![column("k")]) });
            if spec.expression_context == ExpressionContext::WindowThatJoins {
                over["mapping_strategy"] = json!({ "choice": "join" });
            }
            select_with(then(held, [call("Expr.over", over)]), working)
        }
        ExpressionContext::PivotAggregate => Case::of_step(
            "LazyFrame.pivot",
            json!({
                "on": { "columns": ["k"] },
                "on_columns": { "table": "on_k" },
                "index": { "columns": ["n"] },
                "values": { "columns": [spec.receiver.name] },
                "aggregate_function": held,
            }),
            working,
            Connections::new().table("on_k", df!("k" => ["a", "b"]).expect("the values")),
        ),
    }
}

/// The table `frame` with the values of `rows` in its column `name`, of the class `class`, and its
/// other columns cut or repeated to as many rows.
fn with_values(
    frame: &DataFrame,
    name: &str,
    rows: Rows,
    class: Representative,
) -> Result<DataFrame, String> {
    let values = rows
        .column(name, class)
        .ok_or("the values are of a string or of a binary column alone")?;
    let height = values.len();
    let columns: Vec<FrameColumn> = frame
        .columns()
        .iter()
        .map(|column| {
            if column.name() == name {
                values.clone()
            } else {
                column.cycled_to(height)
            }
        })
        .collect();
    DataFrame::new(height, columns).map_err(|error| format!("the values cannot be set: {error}"))
}

/// A column of `height` rows made of the rows of a column, cut or repeated from the first, so that
/// a table holds it beside a column of that many values.
trait CycledTo {
    fn cycled_to(&self, height: usize) -> FrameColumn;
}

impl CycledTo for FrameColumn {
    fn cycled_to(&self, height: usize) -> FrameColumn {
        if height <= self.len() {
            return self.slice((0_i64, height));
        }
        let mut longer = self.clone();
        while longer.len() < height {
            let missing = (height - longer.len()).min(self.len());
            longer
                .append_owned(self.slice((0_i64, missing)))
                .expect("rows of one column");
        }
        longer
    }
}

fn question(engine: Engine) -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_the_empty_table()
        .with_dtypes_beyond_the_rows()
        .cannot_tell(|_| true)
        .on(engine)
}

/// The in-memory and the streaming engine.
fn engines() -> Choices<Engine> {
    axes::engines().keep_unless(|_, engine| {
        (*engine == Engine::Auto).then(|| {
            "the engine Polars picks for a lazy frame is the streaming engine, which the axis \
             asks by its name"
                .to_owned()
        })
    })
}

/// One cell of the grids.
struct Point {
    engine: Engine,
    which: Option<Which>,
    arguments: Map<String, Value>,
    varied: Option<(&'static str, Held)>,
    receiver: Column,
    form: Form,
    cut: Cut,
    after: Option<Then>,
    rows: Rows,
    beside: bool,
    expression_context: Option<ExpressionContext>,
}

impl Default for Point {
    fn default() -> Self {
        Self {
            engine: Engine::Auto,
            which: None,
            arguments: Map::new(),
            varied: None,
            receiver: World::get().column("Binary").clone(),
            form: Form::Column,
            cut: Cut::All,
            after: None,
            rows: Rows::World,
            beside: false,
            expression_context: None,
        }
    }
}

impl Point {
    fn spec(&self) -> Result<Spec, String> {
        Ok(Spec {
            which: self.which.ok_or("no method")?,
            arguments: self.arguments.clone(),
            varied: self.varied.clone(),
            receiver: self.receiver.clone(),
            form: self.form,
            cut: self.cut,
            after: self.after,
            rows: self.rows,
            beside: self.beside,
            expression_context: self.expression_context.unwrap_or_else(select),
        })
    }

    /// The method is the one given, with the arguments it is given where a cell varies nothing, on
    /// the values it decodes where it decodes them.
    fn call(&mut self, which: Which) {
        self.which = Some(which);
        self.arguments = which.base();
        if which.decodes() {
            self.rows = Rows::Encoded;
        }
    }

    fn set(&mut self, parameter: &str, value: Value) {
        self.arguments.insert(parameter.to_owned(), value);
    }

    /// The receiver is `column`, and its values are those of the world where it is neither a
    /// string nor a binary column.
    fn receive(&mut self, column: &Column) {
        self.receiver = column.clone();
        if !matches!(
            column.class,
            Some(Representative::String | Representative::Binary)
        ) {
            self.rows = Rows::World;
        }
    }
}

/// The dtype Polars gives where both allow the call in a select, compared in full with the walk's.
fn judged(point: &Point) -> Judged<Outcome> {
    let question = question(point.engine);
    let spec = point.spec();
    let held = spec
        .as_ref()
        .is_ok_and(|spec| spec.expression_context == select());
    let case = spec.and_then(|spec| case_of(&spec));
    let held_to_polars = case
        .as_ref()
        .ok()
        .filter(|_| held)
        .map(exact_end_dtype_difference);
    let judged = question.judge(case);
    match (judged.outcome(), held_to_polars.flatten()) {
        (Outcome::BothAllow, Some(difference)) => Judged::new(Outcome::DtypeDiffers(difference)),
        _ => judged,
    }
}

const SELECT_ONLY: &str =
    "the grid stays in a select: `bin-contexts` puts each method in the contexts that it holds";

fn grid_of(name: &'static str) -> Grid<Point> {
    Grid::<Point>::new(name).axis(engines(), |point, engine| point.engine = *engine)
}

fn receivers() -> Choices<Column> {
    World::get().columns_of_run("receiver")
}

/// The grid of every class of receiver in every form, for each method with its base arguments.
fn receivers_grid() -> Verdicts<Outcome> {
    grid_of("bin-receivers")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(methods("method", |_| true), |point, which| {
            point.call(*which);
        })
        .axis(receivers(), |point, column| point.receive(column))
        .axis(Form::axis("form"), |point, form| point.form = *form)
        .judge(judged)
}

/// The receivers of the grids that cross an argument: the classes the methods take and one that
/// none takes.
fn own_receivers() -> Choices<Column> {
    let mut axis = Choices::new("receiver");
    for label in ["Binary", "String", "Int64"] {
        axis = axis.with(label, World::get().column(label).clone());
    }
    axis.leave_out(
        "every other class",
        "the grid crosses the classes the methods take and one that none takes: the grid of the \
         receivers crosses every class",
    )
}

/// Whether the argument of a method is a column of the dtype it takes or a literal.
fn argument_kinds() -> Choices<bool> {
    Choices::of("argument", [("a literal", false), ("a column", true)])
}

/// The grid of every context, for each method with its base arguments or a column as its argument.
fn contexts_grid() -> Verdicts<Outcome> {
    grid_of("bin-contexts")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(methods("method", |_| true), |point, which| {
            point.call(*which);
        })
        .axis(own_receivers(), |point, column| point.receive(column))
        .axis(Form::axis("form"), |point, form| point.form = *form)
        .axis(argument_kinds(), |point, of_column| {
            if !of_column {
                return;
            }
            let which = point.which.expect("a method is given before its argument");
            let integers = World::get().column("Int64").clone();
            point.varied = if let Some(sought) = which.sought() {
                let binary = World::get().column("Binary").clone();
                Some((sought, Held::Column(binary, Form::Column)))
            } else {
                match which {
                    Which::FindMany => Some((
                        "patterns",
                        Held::Imploded(World::get().column("Binary").clone(), 1),
                    )),
                    Which::Slice => Some(("offset", Held::Column(integers, Form::Column))),
                    Which::Head | Which::Tail => Some(("n", Held::Column(integers, Form::Column))),
                    Which::Get => Some(("index", Held::Column(integers, Form::Column))),
                    _ => Some(("none", Held::Base)),
                }
            };
        })
        .judge(judged)
}

/// The string literals at the edges of the strings, each given every dtype word or none, and the
/// strings `"a"` and `"1"`, which stand in the values.
fn strings() -> Choices<Held> {
    let mut axis = Choices::new("operand");
    let edges = literals::of_run(literals::edge_strings(), 4);
    let mut written: Vec<Written> = edges.iter().map(|(_, value)| value.clone()).collect();
    for string in ["1", "a", "-1"] {
        let string = Written::String(string.to_owned());
        if !written.contains(&string) {
            written.push(string);
        }
    }
    for value in written {
        for (word_label, word) in literals::dtype_words_of_run().iter() {
            axis = axis.with(
                format!("a string {} as {word_label}", value.label()),
                Held::Literal(value.clone(), word.clone()),
            );
        }
    }
    axis
}

/// What `contains`, `starts_with`, `ends_with` and `find` look for.
fn looked_for() -> Choices<Held> {
    let mut axis = strings();
    for (label, operand) in operands("operand").iter() {
        axis = axis.with(label.to_owned(), Held::from(operand.clone()));
    }
    axis
}

/// The forms of the receiver beside an argument a cell varies.
fn receiver_forms() -> Choices<(Column, Form)> {
    let binary = World::get().column("Binary").clone();
    Choices::of(
        "receiver",
        [
            ("Binary a column", (binary.clone(), Form::Column)),
            ("Binary a scalar", (binary.clone(), Form::Scalar)),
            ("Binary a literal", (binary, Form::Literal)),
        ],
    )
    .leave_out(
        "every other class and form",
        "the form of the receiver and its class do not change what an argument is read as: the \
         grid of the receivers crosses every class and form",
    )
}

/// The grid of what is looked for in a binary value.
fn operands_grid() -> Verdicts<Outcome> {
    grid_of("bin-operands")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods("method", |which| which.sought().is_some()),
            |point, which| point.call(*which),
        )
        .axis(receiver_forms(), |point, (column, form)| {
            point.receiver = column.clone();
            point.form = *form;
        })
        .axis(looked_for(), |point, held| {
            let which = point.which.expect("a method is given before its argument");
            let sought = which.sought().expect("a method that looks for a value");
            point.varied = Some((sought, held.clone()));
        })
        .judge(judged)
}

/// The patterns `find_many` is given.
fn patterns() -> Choices<Held> {
    let mut axis = Choices::new("patterns");
    for (label, column) in World::get().columns_of_run("patterns").iter() {
        axis = axis.with(
            format!("{label} a column"),
            Held::Column(column.clone(), Form::Column),
        );
        for times in [1_usize, 2] {
            axis = axis.with(
                format!("{label} imploded {times} times"),
                Held::Imploded(column.clone(), times),
            );
        }
    }
    for (label, list) in lists::sequences_of_run(2).iter() {
        axis = axis.with(
            format!("list literal {label}"),
            Held::ListLiteral(list.clone(), None),
        );
    }
    for class in Representative::ALL {
        if let Some((list, word)) = lists::one_of_class(class) {
            axis = axis.with(
                format!("list literal {}", list.label_as(Some(&word))),
                Held::ListLiteral(list, Some(word)),
            );
        }
    }
    for (label, list) in lists::of_each_value().iter() {
        axis = axis.with(
            format!("list literal {label} at an edge"),
            Held::ListLiteral(list.clone(), None),
        );
    }
    axis.with(
        "a string",
        Held::Literal(Written::String("1".to_owned()), None),
    )
    .with("a null", Held::Literal(Written::Null, None))
    .with(
        "a null as List(String)",
        Held::Literal(Written::Null, Some("List(String)".to_owned())),
    )
    .leave_out(
        "a list of lists",
        "a document holds a list literal, one deep; a column imploded twice is a list of lists",
    )
    .leave_out(
        "a list of more than two elements",
        "a third element adds no class of element that the lists of two do not hold",
    )
}

/// Each subset of the Boolean parameters of `find_many`, each set true.
fn boolean_subsets() -> Choices<Vec<&'static str>> {
    let names = ["ascii_case_insensitive", "overlapping", "leftmost"];
    let mut axis = Choices::new("Boolean parameters");
    for bits in 0_u8..8 {
        let kept: Vec<&'static str> = names
            .into_iter()
            .enumerate()
            .filter(|(at, _)| bits & (1 << at) != 0)
            .map(|(_, name)| name)
            .collect();
        let label = if kept.is_empty() {
            "none".to_owned()
        } else {
            kept.join(" and ")
        };
        axis = axis.with(label, kept);
    }
    axis
}

/// The grid of the patterns of `find_many`, with each subset of its Boolean parameters.
fn patterns_grid() -> Verdicts<Outcome> {
    grid_of("bin-patterns")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods("method", |which| which == Which::FindMany),
            |point, which| point.call(*which),
        )
        .axis(receiver_forms(), |point, (column, form)| {
            point.receiver = column.clone();
            point.form = *form;
        })
        .axis(patterns(), |point, held| {
            point.varied = Some(("patterns", held.clone()));
        })
        .axis(boolean_subsets(), |point, set| {
            for name in set {
                point.set(name, doc::boolean(true));
            }
        })
        .judge(judged)
}

/// The parameters that hold a count or an index, each with its method, and `null_on_oob` of `get`
/// where it is set.
fn counted_parameters() -> Choices<(Which, &'static str, bool)> {
    Choices::of(
        "parameter",
        [
            ("get(index)", (Which::Get, "index", false)),
            ("get(index) with null_on_oob", (Which::Get, "index", true)),
            ("head(n)", (Which::Head, "n", false)),
            ("tail(n)", (Which::Tail, "n", false)),
            ("slice(offset)", (Which::Slice, "offset", false)),
            ("slice(length)", (Which::Slice, "length", false)),
        ],
    )
}

/// What a count or an index is given: every operand, floats that a cast truncates to zero or to a
/// negative count, Booleans and strings.
fn counts() -> Choices<Held> {
    let mut axis = Choices::new("count");
    for (label, operand) in operands("count").iter() {
        axis = axis.with(label.to_owned(), Held::from(operand.clone()));
    }
    for float in [-1.5, -1.0, -0.5, 0.5, 1.5] {
        let written = Written::Float(float);
        for (word_label, word) in [
            ("none", None),
            ("Float32", Some("Float32".to_owned())),
            ("Float16", Some("Float16".to_owned())),
        ] {
            axis = axis.with(
                format!("a fraction {float:?} as {word_label}"),
                Held::Literal(written.clone(), word),
            );
        }
    }
    for (label, written) in literals::booleans_and_null().iter() {
        axis = axis.with(
            format!("a Boolean or null {label}"),
            Held::Literal(written.clone(), None),
        );
    }
    for string in ["1", "-1", "a"] {
        for (word_label, word) in [("none", None), ("Int64", Some("Int64".to_owned()))] {
            axis = axis.with(
                format!("a string {string:?} as {word_label}"),
                Held::Literal(Written::String(string.to_owned()), word),
            );
        }
    }
    for (label, written) in integers().iter() {
        if let Written::Integer(number) = written
            && *number < 0
        {
            axis = axis.with(
                format!("a negative count {label}"),
                Held::Literal(written.clone(), None),
            );
        }
    }
    axis
}

/// The grid of every index, count, offset and length, with `null_on_oob` of `get` set and not.
fn counts_grid() -> Verdicts<Outcome> {
    grid_of("bin-counts")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            counted_parameters(),
            |point, (which, parameter, null_on_oob)| {
                point.call(*which);
                point.arguments.remove("null_on_oob");
                if *null_on_oob {
                    point.set("null_on_oob", doc::boolean(true));
                }
                point.varied = Some((parameter, Held::Base));
            },
        )
        .axis(receiver_forms(), |point, (column, form)| {
            point.receiver = column.clone();
            point.form = *form;
        })
        .axis(counts(), |point, held| {
            let (parameter, _) = point.varied.take().expect("a parameter is given before it");
            point.varied = Some((parameter, held.clone()));
        })
        .judge(judged)
}

/// The arguments of another count than the receiver: each parameter that holds an expression,
/// given each cut of a column, the patterns of `find_many` as each cut of a column of lists, and
/// the patterns as the one list that a column imploded gives.
fn counted_arguments() -> Choices<(Which, &'static str, Held)> {
    let mut axis = Choices::new("argument");
    for (which, parameter) in [
        (Which::Contains, "literal"),
        (Which::StartsWith, "prefix"),
        (Which::EndsWith, "suffix"),
        (Which::Find, "literal"),
        (Which::Get, "index"),
        (Which::Head, "n"),
        (Which::Tail, "n"),
        (Which::Slice, "offset"),
        (Which::Slice, "length"),
        (Which::FindMany, "patterns"),
    ] {
        let column = |label: &str| World::get().column(label).clone();
        let values = if which.sought().is_some() {
            column("Binary")
        } else if which == Which::FindMany {
            column("List(Binary)")
        } else {
            column("Int64")
        };
        for (label, cut) in Cut::axis("cut").iter() {
            axis = axis.with(
                format!("{}({parameter}) {label}", which.id()),
                (which, parameter, Held::Counted(values.clone(), *cut)),
            );
        }
    }
    let binary = World::get().column("Binary").clone();
    axis.with(
        IMPLODED_PATTERNS,
        (Which::FindMany, "patterns", Held::Imploded(binary, 1)),
    )
}

/// The argument that gives `find_many` one list of patterns for every row.
const IMPLODED_PATTERNS: &str = "Expr.bin.find_many(patterns) the column imploded";

/// The contexts of the grid of the counts.
fn counting_contexts() -> Choices<(ExpressionContext, bool)> {
    use dageist_catalog::allowed::{Context, Outer};
    let aggregate = ExpressionContext::Context(Context::step(Outer::Aggregate));
    Choices::of(
        "context",
        [
            ("select, alone", (select(), false)),
            ("select, beside a column", (select(), true)),
            ("agg", (aggregate, false)),
            ("over", (ExpressionContext::Window, false)),
        ],
    )
    .leave_out(
        "every other context",
        "the other contexts hold the result to one value for each row as a select beside a column \
         does, or aggregate as `agg` does: `bin-contexts` crosses the contexts that it holds",
    )
}

/// The grid of the arguments of another count than the receiver.
fn lengths_grid() -> Verdicts<Outcome> {
    grid_of("bin-lengths")
        .axis(counting_contexts(), |point, (context, beside)| {
            point.expression_context = Some(*context);
            point.beside = *beside;
        })
        .axis(counted_arguments(), |point, argument| {
            let (which, parameter, held) = argument;
            point.call(*which);
            point.varied = Some((parameter, held.clone()));
        })
        .axis(
            Choices::of(
                "receiver",
                [
                    ("the column", (Cut::All, Form::Column)),
                    ("its first two rows", (Cut::Head(2), Form::Column)),
                    ("a scalar", (Cut::All, Form::Scalar)),
                ],
            ),
            |point, (cut, form)| {
                point.cut = *cut;
                point.form = *form;
            },
        )
        .judge(judged)
}

/// The words of `encoding`: those Python takes and some it refuses.
fn encodings() -> Choices<&'static str> {
    Choices::of(
        "encoding",
        [
            ("hex", "hex"),
            ("base64", "base64"),
            ("HEX", "HEX"),
            ("utf8", "utf8"),
            ("empty", ""),
        ],
    )
}

/// `decode` and `str.decode` with each value of `strict`, and `encode`, which has none.
fn encoding_calls() -> Choices<(Which, Option<bool>)> {
    let mut axis = Choices::new("call");
    for which in [Which::Decode, Which::StrDecode] {
        for (label, strict) in [
            ("strict omitted", None),
            ("strict=True", Some(true)),
            ("strict=False", Some(false)),
        ] {
            axis = axis.with(format!("{} {label}", which.id()), (which, strict));
        }
    }
    axis.with(Which::Encode.id(), (Which::Encode, None))
}

/// The grid of `decode` and `str.decode`, with each word of `encoding` and each value of
/// `strict`, on values that are and are not in the encoding, and of `encode`.
fn encodings_grid() -> Verdicts<Outcome> {
    grid_of("bin-encodings")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(encoding_calls(), |point, (which, strict)| {
            point.call(*which);
            if let Some(strict) = strict {
                point.set("strict", doc::boolean(*strict));
            }
        })
        .axis(encodings(), |point, word| {
            point.set("encoding", doc::choice(word));
        })
        .axis(own_receivers(), |point, column| point.receive(column))
        .axis(
            Choices::of(
                "rows",
                [
                    ("in the encoding", Rows::Encoded),
                    ("in no encoding", Rows::NotEncoded),
                    ("short", Rows::Short),
                ],
            ),
            |point, rows| {
                if matches!(
                    point.receiver.class,
                    Some(Representative::String | Representative::Binary)
                ) {
                    point.rows = *rows;
                }
            },
        )
        .axis(Form::axis("form"), |point, form| point.form = *form)
        .judge(judged)
}

/// The units of `size`: those the catalogue offers and the other spellings Python takes.
fn units() -> Choices<Option<&'static str>> {
    Choices::of(
        "unit",
        [
            ("omitted", None),
            ("b", Some("b")),
            ("kb", Some("kb")),
            ("mb", Some("mb")),
            ("gb", Some("gb")),
            ("tb", Some("tb")),
            ("bytes", Some("bytes")),
            ("kilobytes", Some("kilobytes")),
            ("KB", Some("KB")),
        ],
    )
}

/// The grid of each unit of `size`.
fn units_grid() -> Verdicts<Outcome> {
    grid_of("bin-units")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods("method", |which| which == Which::Size),
            |point, which| point.call(*which),
        )
        .axis(units(), |point, unit| {
            if let Some(unit) = unit {
                point.set("unit", doc::choice(unit));
            }
        })
        .axis(own_receivers(), |point, column| point.receive(column))
        .axis(Form::axis("form"), |point, form| point.form = *form)
        .judge(judged)
}

/// The dtype words `reinterpret` is given: every dtype a list of a document offers, a `Datetime`
/// and a `Duration` of each time unit, a `Datetime` in two time zones and lists.
fn dtype_words() -> Choices<String> {
    let mut words: Vec<String> = dageist_engine_contract::DocumentDtype::listed()
        .iter()
        .map(ToString::to_string)
        .collect();
    for unit in ["ms", "ns"] {
        words.push(format!("Datetime(time_unit='{unit}', time_zone=None)"));
        words.push(format!("Duration(time_unit='{unit}')"));
    }
    for zone in ["UTC", "Europe/Berlin"] {
        words.push(format!("Datetime(time_unit='ms', time_zone='{zone}')"));
    }
    words.push("List(Int8)".to_owned());
    let mut axis = Choices::new("dtype");
    for word in words {
        axis = axis.with(word.clone(), word);
    }
    axis.leave_out(
        "an `Array`, a `Decimal`, a `Categorical` and an `Enum`",
        "a document has no word for them",
    )
}

/// The grid of each dtype word of `reinterpret` in each byte order, on values of every width.
fn reinterpret_grid() -> Verdicts<Outcome> {
    grid_of("bin-reinterpret")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods("method", |which| which == Which::Reinterpret),
            |point, which| point.call(*which),
        )
        .axis(dtype_words(), |point, word| {
            point.set("dtype", doc::dtype(word));
        })
        .axis(
            Choices::of(
                "endianness",
                [
                    ("omitted", None),
                    ("little", Some("little")),
                    ("big", Some("big")),
                    ("Little", Some("Little")),
                ],
            ),
            |point, endianness| {
                if let Some(endianness) = endianness {
                    point.set("endianness", doc::choice(endianness));
                }
            },
        )
        .axis(
            Choices::of(
                "rows",
                [
                    ("of every width", Rows::Widths),
                    ("of the world", Rows::World),
                ],
            ),
            |point, rows| point.rows = *rows,
        )
        .axis(
            Choices::of(
                "then",
                [
                    ("nothing", None),
                    ("sort", Some(Then::Sort)),
                    ("first", Some(Then::First)),
                    ("dt.offset_by", Some(Then::OffsetByADay)),
                ],
            ),
            |point, after| point.after = *after,
        )
        .axis(receiver_forms(), |point, (column, form)| {
            point.receiver = column.clone();
            point.form = *form;
        })
        .judge(judged)
}

/// What the walk and Polars say apart.
fn known() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.extend(
        [
            Known::new(
                Kind::Unbuildable,
                Pattern::new().one_of("encoding", ["HEX", "utf8", "empty"]),
                "a choice holds the words Python reads and no other, so a document cannot write \
                 a word in another case, an empty word or another word, which Python refuses with \
                 a ValueError before it asks Polars",
            )
            .saying("has no option"),
            Known::new(
                Kind::Unbuildable,
                Pattern::new().one_of("unit", ["bytes", "kilobytes"]),
                "Python's `scale_bytes` takes the word as another spelling of `b` or `kb`, which \
                 the catalogue leaves out, as `left_out.rs` says",
            )
            .saying("has no option"),
            Known::new(
                Kind::Unbuildable,
                Pattern::new().is("unit", "KB"),
                "a choice holds the words Python reads, and Python reads no `KB`: it raises a \
                 ValueError before it asks Polars",
            )
            .saying("has no option"),
            Known::new(
                Kind::Unbuildable,
                Pattern::new().is("endianness", "Little"),
                "Python's binding takes the word in any case, which the catalogue leaves out, as \
                 `left_out.rs` says",
            )
            .saying("has no option"),
        ]
        .map(Known::shared),
    );
    known
}

/// The reason of the lines of the cells where the walk refuses a first row beside other values.
const FIRST_ROW: &str = "the first row is one row on every table that has one, which Polars \
     broadcasts to the rows of the other operands. The walk reads it as a count the data decide, \
     which is neither a scalar nor the table's rows, and refuses it beside other values: stricter \
     by design (#232)";

/// The words of the walk's refusals of a count that is not the rows.
const OF_A_COUNT: [&str; 2] = [
    "rule values-meet-in-count",
    "neither 1 nor the height of the table, cannot end in",
];

/// Why Polars refuses a value that is not in the encoding.
const NOT_ENCODED: &str = "a value that is not in the encoding is refused at execution where \
     `strict` is true, which the values decide: the walk reads no value of the rows or of a \
     literal";

/// The cells of the grid of the receivers.
fn known_receivers() -> Vec<Known<Kind>> {
    let mut known = known();
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("method", ["Expr.bin.decode", "Expr.str.decode"])
                .is("form", "a literal"),
            NOT_ENCODED,
        )
        .saying("encoding found"),
    );
    known
}

/// The cells of the grid of the contexts.
fn known_contexts() -> Vec<Known<Kind>> {
    let mut known = known();
    known.extend([
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("form", "the first row"),
            FIRST_ROW,
        )
        .saying_one_of(&OF_A_COUNT),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("context", "pivot aggregate"),
            "Polars lets an aggregate that gives one value per row of its group stand in a pivot \
             where the walk refuses it: stricter by design",
        )
        .saying("rule pivot-aggregate-gives-one-value"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("context", "filter > condition.value"),
            "the walk refuses a condition that gives the predicate of a filter and a null for the \
             other rows by the rule filter-predicate-is-boolean, whatever the call is: Polars \
             accepts the condition as a Boolean, and the call is not why it is refused",
        )
        .saying("rule filter-predicate-is-boolean"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("context", KEYS)
                .one_of("form", ["a scalar", "a literal"])
                .one_of("receiver", ["Binary", "String", "Int64"]),
            "a key that is wholly a scalar, a literal or the first value of a column, is taken \
             whole by Polars whatever calls it holds, as a sort key or an order key of a window, \
             and is not evaluated: the walk refuses a call of such a key by what it refuses when \
             it is run",
        )
        .saying("invalid series dtype"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("method", ["Expr.bin.decode", "Expr.str.decode"])
                .is("form", "a literal"),
            NOT_ENCODED,
        )
        .saying("encoding found"),
    ]);
    known
}

/// The lines of the cells where a literal is given a dtype that its value does not cast to.
fn known_typed_literals() -> Vec<Known<Kind>> {
    where_a_literal_does_not_cast(
        Kind::BuildRefusesOnly,
        "the value does not cast to the dtype it is given: an integer out of its range, a float \
         that overflows it, a string that is no number or a value given the dtype Null. The step \
         engine refuses the step when it builds the literal, as Python's lit does, and the walk \
         allows it, though it could foretell it by casting the value as the catalogue does (#225)",
        &["conversion from"],
    )
}

/// The cells of the grid of what is looked for.
fn known_looked_for() -> Vec<Known<Kind>> {
    let mut known = known();
    known.extend(known_typed_literals());
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of("operand", [" the first row"]),
            FIRST_ROW,
        )
        .saying_one_of(&OF_A_COUNT),
    );
    known
}

/// The cells of the grid of the indices, counts, offsets and lengths.
fn known_counts() -> Vec<Known<Kind>> {
    let mut known = known();
    known.extend(known_typed_literals());
    known.extend([
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of("count", [" the first row"]),
            FIRST_ROW,
        )
        .saying_one_of(&OF_A_COUNT),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("parameter", "get(index)"),
            "an index out of the bounds of a value is refused at execution where `null_on_oob` \
             is not set, which the values decide",
        )
        .saying("get index is out of bounds"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of("count", ["String", "a string"]),
            "Polars casts a string to the integer a count, an index or a length is, and takes \
             one that is an integer. The tables measured a string with `1d`, which is none, and \
             refuse a string: stricter than Polars",
        )
        .saying_one_of(&["conversion from `str`"]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of(
                "count",
                ["Binary a null with an explicit dtype", "null as Binary"],
            ),
            "Polars takes a null of `Binary` as an index, a count, an offset or a length and \
             gives a null; the tables measured the cast of the values of `Binary`, which Polars \
             refuses (#228)",
        )
        .saying("casting from BinaryView to"),
        no_value_to_cast(Pattern::new().one_of(
            "count",
            [
                "Categorical a null with an explicit dtype",
                "null as Categorical",
            ],
        )),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .contains_one_of("count", [" as none", "a fraction "])
                .one_of(
                    "parameter",
                    [
                        "get(index)",
                        "get(index) with null_on_oob",
                        "head(n)",
                        "tail(n)",
                        "slice(offset)",
                        "slice(length)",
                    ],
                ),
            "the walk tells no dtype of a float literal without one given as an index, a count, an \
             offset or a length, which Polars truncates to an integer (#227)",
        )
        .saying("is not known"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().contains_one_of("count", [" as Float16"]),
            "a `Float16` literal of a value past its range is an infinity, which Polars casts to \
             no integer at execution; the walk reads no value of a count (#229)",
        )
        .saying_one_of(&["[inf]", "[-inf]"]),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new().contains_one_of("count", [" as Date"]),
            "a `Date` literal out of range is no count, and Polars panics as it writes the date \
             in its refusal of it: the value decides it (#292)",
        )
        .saying("out-of-range date"),
    ]);
    known
}

/// The labels of the arguments of the grid of the counts whose cut is one of `cuts`.
fn arguments_cut(cuts: &[&str]) -> Vec<String> {
    counted_arguments()
        .iter()
        .map(|(label, _)| label.to_owned())
        .filter(|label| cuts.iter().any(|cut| label.ends_with(&format!(") {cut}"))))
        .collect()
}

/// The arguments of `bin.get` and `bin.slice` whose cut is `cut`.
fn silent_arguments(cut: &str) -> Vec<String> {
    arguments_cut(&[cut])
        .into_iter()
        .filter(|label| label.starts_with("Expr.bin.get") || label.starts_with("Expr.bin.slice"))
        .collect()
}

/// The cells of the grid of the arguments of another count than the receiver.
fn known_lengths() -> Vec<Known<Kind>> {
    let mut known = known();
    let silent = "the in-memory engine takes `bin.get` and `bin.slice` given an index, an \
         offset or a length of another count than the values, where the call stands alone in a \
         `select`, with no error: `bin.get` gives as many rows as the shorter of the two, and \
         `bin.slice` gives one row. The streaming engine refuses the counts (#292). The walk \
         refuses them by the rule values-meet-in-count";
    let by_chance = "the counts that the data decide are equal by chance on the sample, whose \
         column has three rows of three different values and two that are not null, in groups of \
         two rows and of one, or one of them is one value, which Polars broadcasts: the walk \
         refuses counts it does not know to be equal (#232)";
    let data_decide = "the rows decide how many values are left, or two counts that the data \
         decide differ on the sample: the walk takes the values that are not null to be one for \
         each row and two counts that are not fixed to be equal, and Polars refuses the lengths";
    known.extend([
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("engine", "in memory")
                .is("context", "select, alone")
                .is("receiver", "the column")
                .one_of("argument", silent_arguments("its first two rows")),
            silent,
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("engine", "in memory")
                .is("context", "select, alone")
                .is("receiver", "its first two rows")
                .one_of("argument", silent_arguments("the column")),
            silent,
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("context", ["agg", "over"])
                .is("receiver", "the column")
                .one_of("argument", arguments_cut(&["its first two rows"])),
            by_chance,
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("context", ["agg", "over"])
                .is("receiver", "its first two rows")
                .one_of("argument", arguments_cut(&["the column"])),
            by_chance,
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("receiver", "its first two rows")
                .one_of("argument", arguments_cut(&["its values that are not null"])),
            by_chance,
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("receiver", ["the column", "a scalar"])
                .one_of(
                    "argument",
                    arguments_cut(&["its first three rows", "its different values"]),
                ),
            by_chance,
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("receiver", "the column")
                .one_of("argument", arguments_cut(&["its first row"])),
            FIRST_ROW,
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("engine", "streaming")
                .is("context", "select, beside a column")
                .is("receiver", "a scalar")
                .one_of("argument", arguments_cut(&["its first row"])),
            "the streaming engine broadcasts the one row that the call gives to the rows beside \
             it, where the in-memory engine refuses it, as the walk does (#430)",
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("context", "over"),
            "the walk refuses a count that the data decide as the input of a window; Polars takes \
             it where it is as long as each group or one value, as on the sample's groups of two \
             rows and of one (#232)",
        )
        .saying("rule window-input-is-not-counted"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of("argument", arguments_cut(&["its values that are not null"])),
            data_decide,
        )
        .saying("lengths don't match"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("receiver", "its first two rows").one_of(
                "argument",
                arguments_cut(&["its first three rows", "its different values"]),
            ),
            data_decide,
        )
        .saying("lengths don't match"),
    ]);
    known
}

/// The cells of the grid of the dtypes of `reinterpret`.
fn known_reinterpret() -> Vec<Known<Kind>> {
    let mut known = known();
    known.extend([
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new()
                .is("then", "dt.offset_by")
                .contains_one_of("dtype", ["Europe/Berlin"]),
            "after a method of the `dt` namespace, the walk gives a time-zone-aware `Datetime` \
             in the zone of the class's example, `UTC`, whatever the zone of what it follows \
             (#425)",
        )
        .saying("the walk gives"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("then", "dt.offset_by")
                .is("rows", "of every width")
                .contains_one_of("dtype", ["Europe/Berlin"]),
            "eight bytes of `0x7f` are a `Datetime` past the calendar, and Polars panics where \
             `dt.offset_by` adds a day to it in a time zone other than `UTC`: the values decide it \
             (#292)",
        )
        .saying("out-of-range datetime"),
    ]);
    known.push(
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new()
                .one_of("then", ["sort", "first"])
                .contains_one_of("dtype", ["'ms'", "'ns'", "Europe/Berlin"]),
            "after a call that keeps the dtype of what it follows, the walk gives the example \
             of the class, a time unit of `us` and the zone `UTC`, whatever the time unit and the \
             time zone of what it follows (#425)",
        )
        .saying("the walk gives"),
    );
    known
}

/// The cells of the grid of the encodings.
fn known_encodings() -> Vec<Known<Kind>> {
    let mut known = known();
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().contains_one_of("call", ["strict omitted", "strict=True"]),
            NOT_ENCODED,
        )
        .saying("encoding found"),
    );
    known
}

#[test]
fn each_class_of_receiver_is_what_polars_says() {
    receivers_grid().assert_agree(&known_receivers(), 1000);
}

#[test]
fn each_context_of_a_bin_method_is_what_polars_says() {
    contexts_grid().assert_agree(&known_contexts(), 1000);
}

#[test]
fn what_a_bin_method_looks_for_is_what_polars_says() {
    operands_grid().assert_agree(&known_looked_for(), 500);
}

#[test]
fn the_patterns_of_bin_find_many_are_what_polars_says() {
    patterns_grid().assert_agree(&known(), 500);
}

#[test]
fn each_index_count_offset_and_length_is_what_polars_says() {
    counts_grid().assert_agree(&known_counts(), 500);
}

#[test]
fn an_argument_of_another_count_is_what_polars_says() {
    lengths_grid().assert_agree(&known_lengths(), 500);
}

#[test]
fn each_encoding_of_decode_and_encode_is_what_polars_says() {
    encodings_grid().assert_agree(&known_encodings(), 300);
}

#[test]
fn each_unit_of_bin_size_is_what_polars_says() {
    units_grid().assert_agree(&known(), 100);
}

#[test]
fn each_dtype_and_byte_order_of_reinterpret_is_what_polars_says() {
    reinterpret_grid().assert_agree(&known_reinterpret(), 300);
}
