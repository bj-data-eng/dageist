//! The one judge of a grid's cell: the case of one step, asked of the engine's walk and of Polars,
//! and sorted into one outcome.
//!
//! - both allow it, or both refuse it;
//! - the walk refuses it and Polars allows it, or Polars refuses it and the walk allows it, which
//!   are the disagreements;
//! - the walk panics, or the case cannot be built, with the words of why;
//! - Polars panics, where the walk allows the step or cannot tell it: a panic that unwinds to the
//!   cell's thread, or one that Polars catches on a thread of its own and turns into an error,
//!   which [`panics`] sees and says belongs to the cell. A step the walk refuses is refused
//!   whatever Polars does of it;
//! - the catalogue refuses to build the step, which the engine refuses before the walk is asked,
//!   and the walk allows it;
//! - Polars refuses it for another reason than the one the grid asks about, which sets it aside.
//!
//! Most refusals happen at schema resolution, so a cell is judged from the schema Polars resolves
//! for its query, with no row read. A question that asks for [`Depth::Execution`] executes the
//! query too, which is where a strict cast of a value, a length and a panic of Polars show. So does
//! a cell the walk refuses by a rule, which names no stage, or by what the tables recorded at
//! execution; a cell the walk says Polars refuses at schema resolution is held to schema
//! resolution. A panic of Polars or of the walk is a cell's outcome, and a cell on which Polars
//! panicked is followed by a question Polars is known to answer, in each Polars engine, so that no
//! cell is judged by a Polars that a panic broke: see [`panics`].

use std::time::{Duration, Instant};

use dageist_catalog::allowed::{
    Outer, Representative, class_of_unknown_dtype, dtype_name, unknown_dtype,
};

use dageist_editor::document::{Document, WalkRefusal};
use dageist_engine_contract::{Dtype, Field, Inputs, ListOrigin, ScalarValue};
use dageist_engine_contract::{RefusalSource, Stage};
use dageist_fuzz::grid::{self, Judged};
use dageist_polars::polars_types::{from_polars_dtype, from_polars_schema};
use polars::prelude::{DataFrame, Engine, Expr, IntoLazy, Scalar, Series, lit};
use serde_json::Value;

use crate::ask::{self, Connected};
use crate::parity::{self, Difference};
use crate::{doc, fixture_engine, panics, with_engine};

/// What is connected to a step by name: its tables, its values and its lists.
#[derive(Default, Clone)]
pub struct Connections {
    tables: Vec<(String, DataFrame)>,
    values: Vec<(String, i64)>,
    lists: Vec<(String, Series)>,
}

impl Connections {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The same, with `table` connected as `name`.
    #[must_use]
    pub fn table(mut self, name: &str, table: DataFrame) -> Self {
        self.tables.push((name.to_owned(), table));
        self
    }

    /// The same, with the `Int64` value `value` connected as `name`.
    #[must_use]
    pub fn value(mut self, name: &str, value: i64) -> Self {
        self.values.push((name.to_owned(), value));
        self
    }

    /// The same, with a list connected as `name`: the literal of a `Series` of its values, as the
    /// run builds it. Where `is_in` looks a value up in it, it is gathered into one list.
    #[must_use]
    pub fn list(mut self, name: &str, list: Series) -> Self {
        self.lists.push((name.to_owned(), list));
        self
    }

    /// The tables connected, each by its name.
    pub(crate) fn tables(&self) -> impl Iterator<Item = (&str, &DataFrame)> {
        self.tables
            .iter()
            .map(|(name, table)| (name.as_str(), table))
    }

    /// The lists connected, each by its name.
    pub(crate) fn lists(&self) -> impl Iterator<Item = (&str, &Series)> {
        self.lists.iter().map(|(name, list)| (name.as_str(), list))
    }

    /// The values connected, each by its name.
    pub(crate) fn values(&self) -> impl Iterator<Item = (&str, i64)> {
        self.values
            .iter()
            .map(|(name, value)| (name.as_str(), *value))
    }

    /// The literal that the value or list connected as `name` is, as the run builds it.
    fn literal(&self, name: &str) -> Option<Expr> {
        let value = self.values().find(|(held, _)| *held == name);
        value
            .map(|(_, value)| lit(Scalar::from(value)))
            .or_else(|| {
                let list = self.lists().find(|(held, _)| *held == name);
                list.map(|(_, list)| lit(list.clone()))
            })
    }

    /// The names and schemas of what is connected, which tell the connections of two cells apart.
    pub(crate) fn shapes(&self) -> String {
        let tables = self
            .tables()
            .map(|(name, table)| format!("{name} {:?}", table.schema()));
        let values = self
            .values()
            .map(|(name, value)| format!("{name} = {value}"));
        let lists = self
            .lists()
            .map(|(name, list)| format!("{name} {:?}", list.dtype()));
        tables
            .chain(values)
            .chain(lists)
            .collect::<Vec<_>>()
            .join("; ")
    }

    fn inputs(&self) -> Inputs {
        let mut inputs = Inputs::new();
        for (name, value) in self.values() {
            inputs
                .add_parameter(name, integer_value(value))
                .expect("a value that is connected once");
        }
        for (name, list) in &self.lists {
            inputs
                .add_list(
                    name,
                    ListOrigin::Parameter,
                    fixture_engine().connected_column_from_native(list.clone()),
                )
                .expect("a list that is connected once");
        }
        for (name, table) in &self.tables {
            inputs
                .add_frame(
                    name,
                    name,
                    &fixture_engine().frame_from_lazy(table.clone().lazy()),
                )
                .expect("a table that is connected once");
        }
        inputs
    }
}

/// The connected `Int64` value `value`.
pub(crate) fn integer_value(value: i64) -> dageist_engine_contract::Scalar {
    dageist_engine_contract::Scalar::new(Dtype::Int64, ScalarValue::Integer(value.into()))
        .expect("an `Int64` holds every `i64`")
}

/// One cell's case: a document of one step, the table it runs on, and what is connected to it.
pub struct Case {
    pub document: Document,
    pub working: DataFrame,
    pub connections: Connections,
}

impl Case {
    /// Whether the walk tells the one step of the case: it refuses the step, or it knows all of it.
    #[must_use]
    pub fn is_told(&self) -> bool {
        let inputs = self.connections.inputs();
        with_engine(|context| {
            self.document.steps()[0].walk(
                0,
                &from_polars_schema(self.working.schema()),
                &inputs.facts(context.engine, context.request),
                context.questions(),
            )
        })
        .is_ok_and(|walk| walk.refusal().is_some() || walk.not_known().is_none())
    }

    /// What the walk refuses the step of the case with, where it refuses it. No row is read.
    #[must_use]
    pub fn refused_by(&self) -> Option<RefusalSource> {
        let inputs = self.connections.inputs();
        let walk = with_engine(|context| {
            self.document.steps()[0].walk(
                0,
                &from_polars_schema(self.working.schema()),
                &inputs.facts(context.engine, context.request),
                context.questions(),
            )
        })
        .ok()?;
        Some(walk.refusal()?.refusal().source())
    }

    /// The case of the one step that calls `entry` with `arguments`, run on `working`.
    ///
    /// # Errors
    ///
    /// The words of why the document cannot be read, which makes the cell unbuildable.
    pub fn of_step(
        entry: &str,
        arguments: Value,
        working: DataFrame,
        connections: Connections,
    ) -> Result<Self, String> {
        Self::of_document(
            &doc::document(vec![doc::step("s", entry, arguments)]),
            working,
            connections,
        )
    }

    /// The case of the step that groups by `arguments` and goes on with the calls `then`, the last
    /// of which finishes the grouping, run on `working`.
    ///
    /// # Errors
    ///
    /// The words of why the document cannot be read, which makes the cell unbuildable.
    pub fn of_grouping(
        arguments: Value,
        then: Vec<Value>,
        working: DataFrame,
        connections: Connections,
    ) -> Result<Self, String> {
        Self::of_document(
            &doc::document(vec![doc::grouping("s", arguments, then)]),
            working,
            connections,
        )
    }

    /// The case of the step that groups by windows by the call of `entry` with `arguments` and
    /// goes on with the calls `then`, the last of which finishes the grouping, run on `working`.
    ///
    /// # Errors
    ///
    /// The words of why the document cannot be read, which makes the cell unbuildable.
    pub fn of_windows(
        entry: &str,
        arguments: Value,
        then: Vec<Value>,
        working: DataFrame,
        connections: Connections,
    ) -> Result<Self, String> {
        Self::of_document(
            &doc::document(vec![doc::window_grouping("s", entry, arguments, then)]),
            working,
            connections,
        )
    }

    /// The case of the document `text`, run on `working`.
    ///
    /// # Errors
    ///
    /// The words of why the case is not run: what a guard holds back, or why the document cannot
    /// be read.
    pub fn of_document(
        text: &str,
        working: DataFrame,
        connections: Connections,
    ) -> Result<Self, String> {
        // A constant body of `list.agg`, `arr.agg` or `arr.eval` that a group or a window
        // evaluates reads memory that nothing wrote, panics or ends the process: it is read first,
        // before Polars is asked of anything.
        if crate::constant_body::is_in_a_group(text) {
            return Err(crate::doc::CONSTANT_BODY_NOT_ASKED.to_owned());
        }
        // A window grouping of more windows than the grids and the campaigns ask for is no cell to
        // run: Polars reserves memory for its windows, and can fail to end. The guards after it
        // count an expression once for each window.
        if crate::window_size::of_connections(text, &working, &connections) {
            return Err(crate::doc::WINDOW_NOT_ASKED.to_owned());
        }
        // A sample with replacement that asks Polars for more values than the grids and the
        // campaigns count is no cell to run. It is the first thing read: it needs no entry of the
        // catalogue, and Polars is asked of nothing before it.
        if crate::sample::of_connections(text, &working, &connections) {
            return Err(crate::doc::SAMPLE_NOT_ASKED.to_owned());
        }
        // So is a case of a range for each row, or of a range or a repeat in a body, that can make
        // more values than the grids and the campaigns ask for: Polars makes every value it is
        // told to, and refuses no size first.
        if crate::range_size::of_connections(text, &working, &connections) {
            return Err(crate::doc::RANGE_NOT_ASKED.to_owned());
        }
        // And a case of a `repeat_by` that can make more values than they ask for.
        if crate::repeat_size::of_connections(text, &working, &connections) {
            return Err(crate::doc::REPEAT_NOT_ASKED.to_owned());
        }
        // And a case of a `reshape` or a `hist` that can make more values than they ask for: Polars
        // makes them before it refuses anything.
        if crate::shape_size::of_connections(text, &working, &connections) {
            return Err(crate::doc::SHAPE_NOT_ASKED.to_owned());
        }
        let document = Document::read(text, crate::asked_policy())
            .map_err(|error| format!("not a document: {error}"))?;
        // A count of `extend_constant` that Polars reads, written or calculated, as more than the
        // grids and the campaigns ask it to make is no cell to run.
        let tables = |name: &str| {
            connections
                .tables
                .iter()
                .find(|(held, _)| held == name)
                .map(|(_, table)| table.clone().lazy())
        };
        let literals = |name: &str| connections.literal(name);
        if crate::extension::past_what_is_asked(text, &working, Connected::new(&tables, &literals))
            .is_some()
        {
            return Err(crate::doc::EXTENSION_NOT_ASKED.to_owned());
        }
        Ok(Self {
            document,
            working,
            connections,
        })
    }
}

/// How far Polars is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    /// Only what it says at the schema resolution of the step.
    SchemaResolution,
    /// And, where the schema resolves, the execution of the step on the rows of the table. A cell
    /// is asked this far too where the walk says Polars refuses it at execution, at every depth
    /// but [`Depth::SchemaAlone`].
    Execution,
    /// What it says at the schema resolution of the step, whatever the walk says, so that no cell
    /// is executed.
    SchemaAlone,
}

/// What a grid asks, which sets apart the refusals that answer it from the ones that do not.
#[derive(Clone, Copy)]
pub struct Question {
    /// Whether a refusal by the walk answers the question.
    pub walk_counts: fn(&WalkRefusal) -> bool,
    /// Whether Polars' words are a refusal that answers the question. Another refusal sets the
    /// cell aside, and the grid names those it expects.
    pub polars_counts: fn(&str) -> bool,
    /// How far each cell asks Polars, unless its case says it needs the rows.
    pub depth: Depth,
    /// Whether the class the walk gives at each location of a step that both allow is held to the
    /// dtype Polars gives there: after the root of each expression and after each of its
    /// methods.
    pub dtypes: bool,
    /// Whether the words of what the walk cannot tell of a step are the ones that answer the
    /// question: a walk that refuses nothing and cannot tell a step for them does not allow it, as
    /// one that refuses nothing and tells nothing does.
    pub cannot_tell_counts: fn(&str) -> bool,
    /// Whether Polars is asked of a table with no rows as well, and a refusal there is its
    /// refusal: the tables count a combination as allowed only where Polars executes it on the
    /// rows of a table and on a table with no rows.
    pub empty_table: bool,
    /// Whether the class the walk gives is held to the dtype Polars gives where Polars resolved
    /// the schema of a step the walk allows and then refused or panicked at execution, on the
    /// rows or on the table with no rows: the schema is what Polars said before it read them.
    pub dtypes_beyond_the_rows: bool,
    /// The Polars engine that executes the step: the one Polars picks for the query, unless a grid
    /// asks for a call to be executed by the in-memory or the streaming engine, as the grid of a
    /// call of no key does.
    pub engine: Engine,
    /// Whether the names the walk gives the columns of each expression, after its root and
    /// after each of its methods, are held to the names Polars gives them at schema resolution, in
    /// a step both allow. A name the walk does not know of the columns a step writes is a step it
    /// cannot tell, for the words `cannot_tell_counts` holds.
    pub names: bool,
    /// Whether a step both allow, in which the walk gives an item no expression, is held to what
    /// Polars resolves for the item, where the question counts the words of what the walk cannot
    /// tell: where Polars resolves no column for it the walk and Polars agree, or, where the
    /// question holds names and another name of the step differs, the names differ; and where it
    /// resolves a column the cell is one the walk cannot tell, or one whose names differ.
    pub none_held: bool,
}

/// The words the walk says where an item gives no expression, which it cannot tell the names of.
pub const GIVES_NO_EXPRESSION: &str = "gives no expression";

impl Question {
    /// Every refusal answers: whether the walk and Polars both take a step, whatever the reason.
    #[must_use]
    pub const fn any_refusal() -> Self {
        Self {
            walk_counts: |_| true,
            polars_counts: |_| true,
            depth: Depth::SchemaResolution,
            dtypes: false,
            cannot_tell_counts: |_| false,
            empty_table: false,
            dtypes_beyond_the_rows: false,
            engine: Engine::Auto,
            names: false,
            none_held: false,
        }
    }

    /// The same question, which holds an item the walk gives no expression to what Polars resolves
    /// for it, where it also counts the words of what the walk cannot tell: where Polars resolves
    /// no column for the item the cell agrees, unless the question holds names and another name of
    /// the step differs; where it resolves a column the cell is one the walk cannot tell, or with
    /// names one whose names differ.
    #[must_use]
    pub const fn holding_none(mut self) -> Self {
        self.none_held = true;
        self
    }

    /// The same question, which also holds the names the walk gives the columns of each expression
    /// to the names Polars gives them, where both allow the step.
    #[must_use]
    pub const fn with_names(mut self) -> Self {
        self.names = true;
        self
    }

    /// The same question, which executes the step with `engine` and not with the one Polars picks.
    #[must_use]
    pub const fn on(mut self, engine: Engine) -> Self {
        self.engine = engine;
        self
    }

    /// The same question, which also asks Polars of a table with no rows where it accepted the
    /// step, and takes a refusal there as Polars' refusal of the step.
    #[must_use]
    pub const fn with_the_empty_table(mut self) -> Self {
        self.empty_table = true;
        self
    }

    /// The same question, which holds the class the walk gives to the dtype Polars gives also where
    /// Polars resolved the schema and then refused or panicked at execution, on the rows or on the
    /// table with no rows. It holds the dtypes only where `dtypes` does, and a step the walk
    /// allows.
    #[must_use]
    pub const fn with_dtypes_beyond_the_rows(mut self) -> Self {
        self.dtypes = true;
        self.dtypes_beyond_the_rows = true;
        self
    }

    /// The same question, asked to the depth.
    #[must_use]
    pub const fn at(mut self, depth: Depth) -> Self {
        self.depth = depth;
        self
    }

    /// The same question, which also holds the class the walk gives at each location of a step that
    /// both allow to the dtype Polars gives there.
    #[must_use]
    pub const fn with_dtypes(mut self) -> Self {
        self.dtypes = true;
        self
    }

    /// The same question, where a walk that cannot tell a step for words that `counts` holds is
    /// not taken to allow it.
    #[must_use]
    pub const fn cannot_tell(mut self, counts: fn(&str) -> bool) -> Self {
        self.cannot_tell_counts = counts;
        self
    }

    /// Judges the case a cell built, or names the cell unbuildable with why it could not be.
    ///
    /// A cell that is built is given to a second judge as well, the engine's worker, where the
    /// run asks for it with `DAGEIST_GRID_WORKER`: see [`parity`]. A cell where the worker's
    /// answer is not the in-process engine's is [`Outcome::WorkerDiffers`]. One where the worker
    /// answered that Polars panicked is [`Outcome::PolarsPanicked`], one where it ended is
    /// [`Outcome::WorkerEnded`] and one it did not answer in time is [`Outcome::NotAnswered`]. The
    /// tally says what became of every cell's turn with the worker, or that the run asked for none.
    #[must_use]
    pub fn judge(&self, built: Result<Case, String>) -> Judged<Outcome> {
        match built {
            Ok(case) => {
                let (judged, crashed) = judge_case(&case, self);
                // The worker is asked at the depth the question asks Polars, so that a grid that
                // reads no rows of its cells does not read them through the worker either.
                let second = parity::second_judge(&case, self.depth, crashed);
                second.apply(judged, Outcome::from)
            }
            Err(reason) => Judged::new(Outcome::Unbuildable(reason)).decided_by(SCHEMA),
        }
    }
}

/// What became of a cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    BothAllow,
    BothRefuse,
    /// The walk refuses nothing but cannot tell the step, for the words the question counts, and
    /// Polars refuses it with an error: the step is not allowed as the walk's answer, which is what
    /// Polars says.
    CannotTellPolarsRefuses,
    /// The walk refuses nothing but cannot tell the step, for the words the question counts, and
    /// Polars allows it.
    CannotTellPolarsAllows {
        walk: String,
    },
    /// The walk refuses and Polars allows the step.
    WalkRefusesOnly {
        walk: String,
    },
    /// Polars refuses and the walk allows the step.
    PolarsRefusesOnly {
        polars: String,
    },
    /// The walk panicked.
    WalkPanicked(String),
    /// Polars panicked on a step the walk allows or cannot tell: the panic's words, and where it
    /// was raised. The walk is to refuse an expression that makes Polars panic whatever its
    /// values, and does not refuse a value that makes an otherwise valid expression panic: a grid
    /// names such a value with a line.
    PolarsPanicked(String),
    Unbuildable(String),
    /// The catalogue refuses to build the step, which the engine refuses before the walk is
    /// asked, and the walk allows it: a literal whose value does not cast to its dtype, a count
    /// the catalogue takes in a narrower range than Python does.
    BuildRefusesOnly(String),
    /// Polars refused it for another reason than the one the grid asks about.
    SetAside(String),
    /// Both allow the step, and the class the walk gives at a location is not the dtype Polars
    /// gives there, in words that name the location.
    DtypeDiffers(String),
    /// Both allow the step, and the names the walk gives the columns of an expression are not the
    /// names Polars gives them, in words that name the location.
    NameDiffers(String),
    /// The engine's worker, which runs the document of the cell as the application does, does not
    /// say what the in-process engine says of it, in words that name what differs.
    WorkerDiffers(String),
    /// The worker ended where the document of the cell was given to it alone, by an abort, a
    /// fault, the end of the memory it is allowed or a panic it cannot answer, in words that name
    /// how. A cell the engine takes that ends the worker ends the application's engine, so the
    /// cell is no agreement: a grid names it with a line where a value sets it off.
    WorkerEnded(String),
    /// The worker did not answer the document of the cell in time, in words that name how long it
    /// had. The worker is ended and another started, and the run goes on.
    NotAnswered(String),
}

impl From<Difference> for Outcome {
    fn from(difference: Difference) -> Self {
        match difference {
            Difference::Differs(words) => Self::WorkerDiffers(words),
            Difference::Panicked(words) => Self::PolarsPanicked(words),
            Difference::Ended(ending) => Self::WorkerEnded(ending),
            Difference::NotAnswered(words) => Self::NotAnswered(words),
        }
    }
}

/// The kinds of a cell's outcome, in the order a tally lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    BothAllow,
    BothRefuse,
    CannotTellPolarsRefuses,
    CannotTellPolarsAllows,
    WalkRefusesOnly,
    PolarsRefusesOnly,
    WalkPanicked,
    PolarsPanicked,
    Unbuildable,
    BuildRefusesOnly,
    SetAside,
    DtypeDiffers,
    NameDiffers,
    WorkerDiffers,
    WorkerEnded,
    NotAnswered,
}

impl grid::Kind for Kind {
    const ALL: &'static [Self] = &[
        Self::BothAllow,
        Self::BothRefuse,
        Self::CannotTellPolarsRefuses,
        Self::CannotTellPolarsAllows,
        Self::WalkRefusesOnly,
        Self::PolarsRefusesOnly,
        Self::WalkPanicked,
        Self::PolarsPanicked,
        Self::Unbuildable,
        Self::BuildRefusesOnly,
        Self::SetAside,
        Self::DtypeDiffers,
        Self::NameDiffers,
        Self::WorkerDiffers,
        Self::WorkerEnded,
        Self::NotAnswered,
    ];

    fn words(self) -> &'static str {
        match self {
            Self::BothAllow => "both allow",
            Self::BothRefuse => "both refuse",
            Self::CannotTellPolarsRefuses => "the walk cannot tell, Polars refuses",
            Self::CannotTellPolarsAllows => "the walk cannot tell, Polars allows",
            Self::WalkRefusesOnly => "the walk refuses only",
            Self::PolarsRefusesOnly => "Polars refuses only",
            Self::WalkPanicked => "the walk panicked",
            Self::PolarsPanicked => "Polars panicked",
            Self::Unbuildable => "unbuildable",
            Self::BuildRefusesOnly => "the catalogue refuses only",
            Self::SetAside => "set aside",
            Self::DtypeDiffers => "the dtype differs",
            Self::NameDiffers => "the names differ",
            Self::WorkerDiffers => "the worker differs",
            Self::WorkerEnded => "the worker ended",
            Self::NotAnswered => "Polars did not answer",
        }
    }

    fn is_agreed(self) -> bool {
        matches!(
            self,
            Self::BothAllow | Self::BothRefuse | Self::CannotTellPolarsRefuses
        )
    }

    fn is_judged(self) -> bool {
        matches!(
            self,
            Self::BothAllow
                | Self::BothRefuse
                | Self::CannotTellPolarsRefuses
                | Self::CannotTellPolarsAllows
                | Self::WalkRefusesOnly
                | Self::PolarsRefusesOnly
                | Self::PolarsPanicked
                | Self::DtypeDiffers
                | Self::NameDiffers
                | Self::WorkerDiffers
                | Self::WorkerEnded
        )
    }
}

impl grid::Outcome for Outcome {
    type Kind = Kind;

    fn kind(&self) -> Kind {
        match self {
            Self::BothAllow => Kind::BothAllow,
            Self::BothRefuse => Kind::BothRefuse,
            Self::CannotTellPolarsRefuses => Kind::CannotTellPolarsRefuses,
            Self::CannotTellPolarsAllows { .. } => Kind::CannotTellPolarsAllows,
            Self::WalkRefusesOnly { .. } => Kind::WalkRefusesOnly,
            Self::PolarsRefusesOnly { .. } => Kind::PolarsRefusesOnly,
            Self::WalkPanicked(_) => Kind::WalkPanicked,
            Self::PolarsPanicked(_) => Kind::PolarsPanicked,
            Self::Unbuildable(_) => Kind::Unbuildable,
            Self::BuildRefusesOnly(_) => Kind::BuildRefusesOnly,
            Self::SetAside(_) => Kind::SetAside,
            Self::DtypeDiffers(_) => Kind::DtypeDiffers,
            Self::NameDiffers(_) => Kind::NameDiffers,
            Self::WorkerDiffers(_) => Kind::WorkerDiffers,
            Self::WorkerEnded(_) => Kind::WorkerEnded,
            Self::NotAnswered(_) => Kind::NotAnswered,
        }
    }

    fn said(&self) -> String {
        match self {
            Self::BothAllow | Self::BothRefuse | Self::CannotTellPolarsRefuses => String::new(),
            Self::CannotTellPolarsAllows { walk } => {
                format!("walk cannot tell: {walk}; Polars allows it")
            }
            Self::WalkRefusesOnly { walk } => format!("walk: {walk}; Polars allows it"),
            Self::PolarsRefusesOnly { polars } => format!("Polars: {polars}; the walk allows it"),
            Self::WalkPanicked(reason) => format!("the walk panicked: {reason}"),
            Self::PolarsPanicked(words) => format!("Polars panicked: {words}"),
            Self::BuildRefusesOnly(reason) => {
                format!("the catalogue refuses to build the step: {reason}; the walk allows it")
            }
            Self::WorkerDiffers(reason) => format!("the worker: {reason}"),
            Self::WorkerEnded(ending) => format!("the worker ended on {ending}"),
            Self::NotAnswered(words) => words.clone(),
            Self::Unbuildable(reason)
            | Self::SetAside(reason)
            | Self::DtypeDiffers(reason)
            | Self::NameDiffers(reason) => reason.clone(),
        }
    }
}

/// What decided a cell: Polars' schema, with no row read.
const SCHEMA: &str = "the schema";
/// What decided a cell: the rows of the table, where the schema resolved.
const ROWS: &str = "the rows";
/// What a tally counts of a cell in which Polars panicked.
const POLARS_PANICKED: &str = "Polars panicked";
/// What Polars' words begin with where it refused the table with no rows only.
pub const ON_NO_ROWS: &str = "the table with no rows";

fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or_default().trim().to_owned()
}

fn walk_words(refusal: &WalkRefusal) -> String {
    let source = match refusal.refusal().source() {
        RefusalSource::Rule(rule) => format!("rule {}", rule.name()),
        RefusalSource::Polars(stage) => format!("tables of Polars at {stage:?}"),
        RefusalSource::Structure => "structure".to_owned(),
    };
    format!("{source}: {}", first_line(refusal.refusal().reason()))
}

fn panic_words(payload: &(dyn std::any::Any + Send)) -> String {
    let said = payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "something that is no message".to_owned());
    first_line(&said)
}

/// Judges the case by the walk and by Polars, and says whether either panicked on it.
///
/// The second answer says that Polars or the walk panicked, which the worker is given the cell
/// alone for, to say whether it ends it.
fn judge_case(case: &Case, question: &Question) -> (Judged<Outcome>, bool) {
    let step = &case.document.steps()[0];
    let inputs = case.connections.inputs();
    let walk_started = Instant::now();
    let walked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        with_engine(|context| {
            step.walk(
                0,
                &from_polars_schema(case.working.schema()),
                &inputs.facts(context.engine, context.request),
                context.questions(),
            )
        })
    }));
    let walk_spent = walk_started.elapsed();
    // A refusal the walk does not say Polars gives at schema resolution, one the tables recorded at
    // execution or one of a rule, which names no stage, is held to execution: a rule may say what
    // Polars refuses only at execution. A refusal the walk says Polars gives at schema resolution
    // is held to schema resolution, so a schema that resolves where the walk refuses is a
    // disagreement of stage.
    let (walk_said, walk_said_rows, cannot_tell, walk) = match walked {
        Ok(Ok(walk)) => {
            let rows = walk.refusal().is_some_and(|refusal| {
                !matches!(
                    refusal.refusal().source(),
                    RefusalSource::Polars(Stage::SchemaResolution)
                )
            });
            let said = walk
                .refusal()
                .filter(|refusal| (question.walk_counts)(refusal))
                .map(walk_words);
            let cannot_tell = walk
                .not_known()
                .filter(|words| (question.cannot_tell_counts)(words))
                .map(first_line);
            (said, rows, cannot_tell, walk)
        }
        Ok(Err(error)) => panic!("the in-process walk failed: {error}"),
        Err(payload) => {
            return (
                Judged::new(Outcome::WalkPanicked(panic_words(&*payload)))
                    .decided_by(SCHEMA)
                    .spent("the walk", walk_spent),
                true,
            );
        }
    };
    let tables = |name: &str| {
        case.connections
            .tables
            .iter()
            .find(|(held, _)| held == name)
            .map(|(_, table)| table.clone().lazy())
    };
    let literals = |name: &str| case.connections.literal(name);
    let connected = Connected::new(&tables, &literals);
    let rows = match question.depth {
        Depth::SchemaResolution => walk_said_rows,
        Depth::Execution => true,
        Depth::SchemaAlone => false,
    };
    let decided = std::cell::Cell::new(SCHEMA);
    let polars_started = Instant::now();
    // A panic of Polars is its answer, as a refusal is: one that unwinds to this thread, and one
    // that Polars catches on a thread of its own and turns into an error.
    let asked = panics::watch(|| match ask::schema_of(step, 0, &case.working, connected) {
        None => None,
        Some(Err(refused)) => Some((Some(refused.reason), refused.at_build)),
        Some(Ok(_)) if !rows => Some((None, false)),
        Some(Ok(_)) => {
            decided.set(ROWS);
            Some((
                ask::collect_on(question.engine, step, 0, &case.working, connected, 100).err(),
                false,
            ))
        }
    });
    let polars_spent: Duration = polars_started.elapsed();
    let judged = |outcome: Outcome| {
        Judged::new(outcome)
            .decided_by(decided.get())
            .spent("the walk", walk_spent)
            .spent("Polars", polars_spent)
    };
    let (mut polars, at_build, mut panicked) = match asked {
        // A step that holds what cannot be asked, a hole, is no cell that Polars judged.
        Ok(None) => {
            return (
                judged(Outcome::Unbuildable(
                    "Polars cannot be asked of the step: it holds a hole".to_owned(),
                )),
                false,
            );
        }
        Ok(Some((polars, at_build))) => (polars, at_build, None),
        Err(panic) => (
            Some(format!("Polars panicked: {panic}")),
            false,
            Some(panic),
        ),
    };
    // The table with no rows is asked where Polars executed the step on the rows of the table, as
    // the tables count a combination: what it refuses there it refuses.
    if question.empty_table && polars.is_none() {
        let empty = case.working.clear();
        match panics::watch(|| match ask::schema_of(step, 0, &empty, connected) {
            Some(Err(refused)) => Some(refused.reason),
            Some(Ok(_)) => ask::collect_on(question.engine, step, 0, &empty, connected, 100).err(),
            None => None,
        }) {
            Ok(Some(reason)) => polars = Some(format!("{ON_NO_ROWS}: {reason}")),
            Ok(None) => {}
            Err(panic) => {
                polars = Some(format!("{ON_NO_ROWS}: Polars panicked: {panic}"));
                panicked = Some(panic);
            }
        }
    }
    // What the names of the step are where the walk gives an item no expression and Polars resolves
    // no column for it, when the question holds that.
    let none_names = if question.none_held
        && walk_said.is_none()
        && polars.is_none()
        && cannot_tell
            .as_deref()
            .is_some_and(|words| words.contains(GIVES_NO_EXPRESSION))
    {
        panics::watch(|| {
            let resolved = ask::resolve_schema(step, 0, &case.working, connected)?;
            resolves_no_column(&walk, &resolved).then(|| {
                if question.names {
                    names_difference(&walk, &resolved, question.none_held)
                } else {
                    Names::Agree
                }
            })
        })
        .ok()
        .flatten()
    } else {
        None
    };
    let outcome = match (walk_said, polars) {
        // An expression the walk refuses is refused whatever Polars does of it. Where the walk
        // allows the step or cannot tell it, Polars panicking on it is the cell's outcome.
        (Some(_), Some(_)) if panicked.is_some() => Outcome::BothRefuse,
        (None, Some(_)) if panicked.is_some() => Outcome::PolarsPanicked(
            panicked
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_default(),
        ),
        // The catalogue refuses the step itself where it cannot build it, before the walk is asked
        // and whatever Polars would say: the cell is both refuse where the walk refuses it too, and
        // the catalogue's own kind where the walk allows it.
        (Some(_), Some(_)) if at_build => Outcome::BothRefuse,
        (None, Some(reason)) if at_build => Outcome::BuildRefusesOnly(reason),
        (_, Some(reason)) if !(question.polars_counts)(&reason) => Outcome::SetAside(reason),
        // A step the walk cannot tell, which Polars allows, still has the names the walk does give
        // held to Polars': a root of several columns has no dtype in the walk, and names.
        // Where it gives no names either, that is what it cannot tell first. Where Polars resolves
        // no column for the item the walk gives no expression, the two agree, once the names of the
        // other expressions of the step, which the walk does give, are held to Polars' too.
        (None, None) if none_names.is_some() => match none_names {
            Some(Names::Differ(words)) => Outcome::NameDiffers(words),
            _ => Outcome::BothAllow,
        },
        (None, None) if cannot_tell.is_some() => {
            let names = question
                .names
                .then(|| {
                    panics::watch(|| {
                        let resolved = ask::resolve_schema(step, 0, &case.working, connected)?;
                        Some(names_difference(&walk, &resolved, question.none_held))
                    })
                    .ok()
                    .flatten()
                })
                .flatten();
            match names {
                Some(Names::Differ(words)) if walk.refusal().is_none() => {
                    Outcome::NameDiffers(words)
                }
                Some(Names::NotKnown(words)) if (question.cannot_tell_counts)(&words) => {
                    Outcome::CannotTellPolarsAllows { walk: words }
                }
                // What the walk gives no expression and Polars resolves no column for is agreed on.
                Some(Names::None) => Outcome::BothAllow,
                _ => Outcome::CannotTellPolarsAllows {
                    walk: cannot_tell.unwrap_or_default(),
                },
            }
        }
        (None, Some(_)) if cannot_tell.is_some() => Outcome::CannotTellPolarsRefuses,
        (None, None)
            if (question.dtypes || question.names)
                && walk.refusal().is_none()
                && walk.not_known().is_none() =>
        {
            match panics::watch(|| {
                let resolved = ask::resolve_schema(step, 0, &case.working, connected)?;
                if question.dtypes
                    && let Some(difference) = dtype_difference(step, &walk, &resolved)
                {
                    return Some(Outcome::DtypeDiffers(difference));
                }
                if question.names {
                    return Some(
                        match names_difference(&walk, &resolved, question.none_held) {
                            Names::Agree => Outcome::BothAllow,
                            Names::Differ(words) => Outcome::NameDiffers(words),
                            Names::NotKnown(words) if (question.cannot_tell_counts)(&words) => {
                                Outcome::CannotTellPolarsAllows { walk: words }
                            }
                            Names::NotKnown(_) | Names::None => Outcome::BothAllow,
                        },
                    );
                }
                Some(Outcome::BothAllow)
            }) {
                Ok(difference) => difference.unwrap_or(Outcome::BothAllow),
                Err(panic) => {
                    let words = panic.to_string();
                    panicked = Some(panic);
                    Outcome::PolarsPanicked(words)
                }
            }
        }
        (None, None) => Outcome::BothAllow,
        (Some(_), Some(_)) => Outcome::BothRefuse,
        (Some(walk), None) => Outcome::WalkRefusesOnly { walk },
        (None, Some(polars)) => Outcome::PolarsRefusesOnly { polars },
    };
    // Where Polars resolved the schema of a step the walk allows and then refused or panicked at
    // execution, the dtypes the walk gives are still held to the schema, which is what Polars said
    // before it read the rows.
    let outcome = if question.dtypes_beyond_the_rows
        && matches!(
            outcome,
            Outcome::PolarsRefusesOnly { .. } | Outcome::PolarsPanicked(_)
        )
        && walk.refusal().is_none()
        && walk.not_known().is_none()
    {
        match panics::watch(|| {
            let resolved = ask::resolve_schema(step, 0, &case.working, connected)?;
            resolved.schema.as_ref().ok()?;
            dtype_difference(step, &walk, &resolved)
        }) {
            Ok(Some(difference)) => Outcome::DtypeDiffers(difference),
            Ok(None) | Err(_) => outcome,
        }
    } else {
        outcome
    };
    let judged = judged(outcome);
    if panicked.is_some() {
        (judged.note(POLARS_PANICKED), true)
    } else {
        (judged, false)
    }
}

/// Where the dtype the walk gives after the root of the expression a case's step holds
/// itself, of a case that connects no table, in full, with its unit, its zone, its width and its
/// precision, is not the dtype Polars resolves there, as the tables write it: the words of how.
/// Both are asked of the case alone and no difference is reported for a case the walk refuses or
/// cannot tell, or for a location either gives no dtype of or gives a dtype with a part it does not
/// know.
#[must_use]
pub fn exact_root_dtype_difference(case: &Case) -> Option<String> {
    let step = &case.document.steps()[0];
    let inputs = case.connections.inputs();
    let walk = with_engine(|context| {
        step.walk(
            0,
            &from_polars_schema(case.working.schema()),
            &inputs.facts(context.engine, context.request),
            context.questions(),
        )
    })
    .ok()?;
    if walk.refusal().is_some() || walk.not_known().is_some() {
        return None;
    }
    // The expression the step holds itself, the one whose location is the shortest: the expressions
    // its arguments hold are walked before it and stand deeper.
    let expression = walk
        .expressions()
        .iter()
        .min_by_key(|expression| expression.location().path().len())?;
    let claimed = expression
        .calls()
        .first()?
        .verdict()?
        .allowance()?
        .result()?
        .dtype()?;
    let claimed = dtype_name(claimed);
    // A part of the dtype the walk does not know, which the tables write `?`, is not claimed.
    if claimed.contains('?') {
        return None;
    }
    let no_tables = |_: &str| None;
    let resolved = panics::watch(|| {
        ask::resolve_schema(step, 0, &case.working, Connected::tables(&no_tables))
    })
    .ok()??;
    let trace = resolved
        .traces
        .iter()
        .find(|trace| trace.location == *expression.location())?;
    match &trace.root {
        ask::Said::Dtype(_, said, _) if *said != claimed => {
            Some(format!("the walk gives {claimed}, Polars resolves {said}"))
        }
        _ => None,
    }
}

/// Where the dtype the walk gives for what the last call of a step's expression gives, in full,
/// with its unit, its zone, its width and its precision, is not the dtype Polars resolves after
/// that call, as the tables write it: the words of how. Both are asked of the case alone, and no
/// difference is reported for a case the walk refuses or cannot tell, or for a call whose dtype
/// either gives no part of, or gives a dtype with a part it does not know. What the call follows is
/// not compared: only what the call itself gives, or the root itself where no method follows
/// it.
#[must_use]
pub fn exact_end_dtype_difference(case: &Case) -> Option<String> {
    let step = &case.document.steps()[0];
    let inputs = case.connections.inputs();
    let walk = with_engine(|context| {
        step.walk(
            0,
            &from_polars_schema(case.working.schema()),
            &inputs.facts(context.engine, context.request),
            context.questions(),
        )
    })
    .ok()?;
    if walk.refusal().is_some() || walk.not_known().is_some() {
        return None;
    }
    let expression = walk
        .expressions()
        .iter()
        .min_by_key(|expression| expression.location().path().len())?;
    let claimed = expression
        .calls()
        .last()?
        .verdict()?
        .allowance()?
        .result()?
        .dtype()?;
    let claimed = dtype_name(claimed);
    let no_tables = |_: &str| None;
    let resolved = panics::watch(|| {
        ask::resolve_schema(step, 0, &case.working, Connected::tables(&no_tables))
    })
    .ok()??;
    let trace = resolved
        .traces
        .iter()
        .find(|trace| trace.location == *expression.location())?;
    end_dtype_difference(&claimed, trace)
}

/// What the walk claims of the fields of the `Struct`s that the expressions of a case's first step
/// give, against what Polars resolves there.
#[derive(Debug, Default)]
pub struct FieldClaims {
    /// How each claim of a field that is not what Polars resolves differs, a claimed `Struct`
    /// that Polars resolves as none among them.
    pub differences: Vec<String>,
    /// How many expressions the walk claims a `Struct` of in a step that Polars refuses at its
    /// schema, where Polars gives them no dtype. One in a step that Polars takes is a difference.
    pub unpaired: usize,
    /// How many fields the walk claims in full, as Polars resolves them.
    pub in_full: usize,
    /// How many fields the walk claims with a part it does not know, as of their class alone.
    pub of_the_class_alone: usize,
}

/// What the walk claims of the fields of the `Struct`s that the expressions of a case's first step
/// end in, in full, against what Polars resolves after the last call of each, at any depth of
/// `List`, `Array` and `Struct`. A field whose claim is not known in full, which the tables write
/// `?`, is compared with nothing and counted. The claims of a walk that refuses the step are not
/// read. `None` where Polars resolves no schema of the step.
#[must_use]
pub fn made_field_claims(case: &Case) -> Option<FieldClaims> {
    let step = &case.document.steps()[0];
    let inputs = case.connections.inputs();
    let walk = with_engine(|context| {
        step.walk(
            0,
            &from_polars_schema(case.working.schema()),
            &inputs.facts(context.engine, context.request),
            context.questions(),
        )
    })
    .ok()?;
    let mut claims = FieldClaims::default();
    if walk.refusal().is_some() {
        return Some(claims);
    }
    let no_tables = |_: &str| None;
    let resolved = panics::watch(|| {
        ask::resolve_schema(step, 0, &case.working, Connected::tables(&no_tables))
    })
    .ok()??;
    for expression in walk.expressions() {
        let claimed = expression
            .calls()
            .last()
            .and_then(|call| call.verdict()?.allowance()?.result()?.dtype());
        let trace = resolved
            .traces
            .iter()
            .find(|trace| trace.location == *expression.location());
        let said = trace.map(|trace| trace.methods.last().unwrap_or(&trace.root));
        match (claimed, said) {
            (Some(claimed), Some(ask::Said::Dtype(dtype, ..))) => {
                let resolved = from_polars_dtype(dtype);
                // The walk gives the dtype of the value of one group, and an aggregate that is no
                // single value of its group gives a `List` of it.
                let in_a_group = expression
                    .context()
                    .is_some_and(|context| context.outer() == Outer::Aggregate);
                let of_one_group = match &resolved {
                    Dtype::List(held)
                        if in_a_group
                            && lists_over_a_struct(&resolved)
                                == lists_over_a_struct(claimed).map(|lists| lists + 1) =>
                    {
                        held
                    }
                    _ => &resolved,
                };
                compare_fields(claimed, of_one_group, false, &mut claims);
            }
            (Some(claimed), _) => unanswered(claimed, resolved.schema.is_ok(), &mut claims),
            _ => {}
        }
    }
    Some(claims)
}

/// How many `List` and `Array` dtypes stand around the `Struct` that `dtype` is or holds, `None`
/// where it holds none.
fn lists_over_a_struct(dtype: &Dtype) -> Option<usize> {
    match dtype {
        Dtype::Struct(_) => Some(0),
        Dtype::List(inner) | Dtype::Array(inner, _) => {
            lists_over_a_struct(inner).map(|lists| lists + 1)
        }
        _ => None,
    }
}

/// Adds to `claims` what `claimed`, to which Polars gives no dtype, is to a step that Polars takes
/// at its schema or not: where it holds a `Struct`, a difference in one it takes, and a claim that
/// nothing answers in one it refuses.
fn unanswered(claimed: &Dtype, taken: bool, claims: &mut FieldClaims) {
    if lists_over_a_struct(claimed).is_none() {
        return;
    }
    if taken {
        claims.differences.push(format!(
            "the walk gives {}, Polars gives no one dtype there",
            dtype_name(claimed)
        ));
    } else {
        claims.unpaired += 1;
    }
}

/// Adds to `claims` how `claimed` stands to `resolved` at each field of a `Struct`: `of_a_field`
/// where the two are the dtypes of one.
fn compare_fields(claimed: &Dtype, resolved: &Dtype, of_a_field: bool, claims: &mut FieldClaims) {
    match (claimed, resolved) {
        (Dtype::Struct(claimed), Dtype::Struct(resolved)) => {
            let claimed_names: Vec<&str> = claimed.iter().map(Field::name).collect();
            let resolved_names: Vec<&str> = resolved.iter().map(Field::name).collect();
            if claimed_names != resolved_names {
                claims.differences.push(format!(
                    "the walk gives the fields {claimed_names:?}, Polars resolves {resolved_names:?}"
                ));
                return;
            }
            for (field, held) in claimed.iter().zip(resolved) {
                compare_fields(field.dtype(), held.dtype(), true, claims);
            }
        }
        (Dtype::List(claimed), Dtype::List(resolved)) => {
            compare_fields(claimed, resolved, of_a_field, claims);
        }
        (Dtype::Array(claimed, width), Dtype::Array(resolved, held)) if width == held => {
            compare_fields(claimed, resolved, of_a_field, claims);
        }
        _ if !of_a_field => {
            if lists_over_a_struct(claimed).is_some() {
                claims.differences.push(format!(
                    "the walk gives {}, Polars resolves {}",
                    dtype_name(claimed),
                    dtype_name(resolved)
                ));
            }
        }
        _ => compare_a_field(claimed, resolved, claims),
    }
}

/// Adds to `claims` how `claimed`, the dtype of a field that is not a `Struct`, `List` or `Array`
/// that `resolved` is too, stands to it: one the walk gives the class of alone is held to that
/// class, one it gives nothing of is counted, and any other is held in full, with its categories.
fn compare_a_field(claimed: &Dtype, resolved: &Dtype, claims: &mut FieldClaims) {
    let difference = if let Some(class) = class_of_unknown_dtype(claimed) {
        (Representative::of(resolved) != Some(class)).then(|| {
            format!(
                "the walk gives a field of the class {}, Polars resolves {}",
                class.class_name(),
                dtype_name(resolved)
            )
        })
    } else if *claimed == unknown_dtype() || claimed == resolved {
        None
    } else {
        // Two `Enum` or two `Categorical` of other categories are written alike.
        Some(format!(
            "the walk gives a field of {}, Polars resolves {}",
            dtype_name(claimed),
            dtype_name(resolved)
        ))
    };
    match difference {
        Some(difference) => claims.differences.push(difference),
        None if claimed == resolved => claims.in_full += 1,
        None => claims.of_the_class_alone += 1,
    }
}

/// Where the rows that `engine` gives of a case's first step hold another dtype than the schema
/// of the step plans: the words of how. No difference is reported where Polars refuses the step,
/// at its schema or at its rows.
#[must_use]
pub fn rows_dtype_difference(case: &Case, engine: Engine) -> Option<String> {
    let step = &case.document.steps()[0];
    let tables = |name: &str| {
        case.connections
            .tables
            .iter()
            .find(|(held, _)| held == name)
            .map(|(_, table)| table.clone().lazy())
    };
    let literals = |name: &str| case.connections.literal(name);
    let connected = Connected::new(&tables, &literals);
    let (planned, rows) = panics::watch(|| {
        let planned = ask::schema_of(step, 0, &case.working, connected)?.ok()?;
        let rows = ask::collect_on(engine, step, 0, &case.working, connected, 100).ok()?;
        Some((planned, rows))
    })
    .ok()??;
    planned
        .iter()
        .zip(rows.columns())
        .find(|((_, planned), column)| *planned != column.dtype())
        .map(|((name, planned), column)| {
            format!(
                "the rows give {} for {name}, where Polars plans {planned}",
                column.dtype()
            )
        })
}

/// Where the dtype `claimed` that the walk gives for the end of an expression is not the dtype
/// Polars resolved there, as [`resolved_end`] says: the words of how. No difference is reported
/// where Polars resolved no single column.
#[must_use]
pub fn end_dtype_difference(claimed: &str, trace: &ask::Traced) -> Option<String> {
    match resolved_end(trace) {
        ask::Said::Dtype(_, said, _) => exact_dtype_difference(claimed, said),
        _ => None,
    }
}

/// What Polars resolved for the end of an expression: what it has after the last call, or after the
/// root where no method follows it.
#[must_use]
pub fn resolved_end(trace: &ask::Traced) -> &ask::Said {
    trace.methods.last().unwrap_or(&trace.root)
}

/// Where the dtype the walk gives for what the `link`th method after the root of a step's
/// expression gives, in full, with its unit, its zone, its width and its precision, is not the
/// dtype Polars resolves after that call, as the tables write it: the words of how. No difference
/// is reported for a case the walk refuses or cannot tell, or for a call either gives no dtype of.
#[must_use]
pub fn exact_method_dtype_difference(case: &Case, method: usize) -> Option<String> {
    let step = &case.document.steps()[0];
    let inputs = case.connections.inputs();
    let walk = with_engine(|context| {
        step.walk(
            0,
            &from_polars_schema(case.working.schema()),
            &inputs.facts(context.engine, context.request),
            context.questions(),
        )
    })
    .ok()?;
    if walk.refusal().is_some() || walk.not_known().is_some() {
        return None;
    }
    let expression = walk
        .expressions()
        .iter()
        .min_by_key(|expression| expression.location().path().len())?;
    // The first of the calls is the root of the expression, and its methods follow it.
    let claimed = expression
        .calls()
        .get(method + 1)?
        .verdict()?
        .allowance()?
        .result()?
        .dtype()?;
    let claimed = dtype_name(claimed);
    let no_tables = |_: &str| None;
    let resolved = panics::watch(|| {
        ask::resolve_schema(step, 0, &case.working, Connected::tables(&no_tables))
    })
    .ok()??;
    let trace = resolved
        .traces
        .iter()
        .find(|trace| trace.location == *expression.location())?;
    match trace.methods.get(method)? {
        ask::Said::Dtype(_, said, _) => exact_dtype_difference(&claimed, said),
        _ => None,
    }
}

/// The words of how the dtype the walk claims, in full, is not the dtype Polars resolves, both as
/// the tables write them, where the claim is open only at the positions where it writes `?`; `None`
/// where they agree.
#[must_use]
pub fn exact_dtype_difference(claimed: &str, resolved: &str) -> Option<String> {
    (!agrees_where_open(claimed, resolved))
        .then(|| format!("the walk gives {claimed}, Polars resolves {resolved}"))
}

/// Whether the dtype Polars resolves, written as the tables write it, is what the walk claims,
/// where the claim is open at the positions where it writes `?`: a part of the dtype that the walk
/// does not follow, as the time unit, the time zone or the precision of the inner dtype of a list,
/// which any string there agrees with. Everything else of the claim must be the resolved dtype's,
/// in the order it is written.
#[must_use]
pub fn agrees_where_open(claimed: &str, resolved: &str) -> bool {
    let mut pieces = claimed.split('?');
    let Some(first) = pieces.next() else {
        return claimed == resolved;
    };
    let Some(mut rest) = resolved.strip_prefix(first) else {
        return false;
    };
    let pieces: Vec<&str> = pieces.collect();
    let Some((last, middle)) = pieces.split_last() else {
        return rest.is_empty();
    };
    for piece in middle {
        // What stands for the `?` is any substring, and `piece`, the part after it, is the next
        // that is found.
        let Some(at) = rest.find(piece).filter(|at| *at > 0) else {
            return false;
        };
        rest = &rest[at + piece.len()..];
    }
    rest.len() > last.len() && rest.ends_with(last)
}

/// Whether Polars resolves no column for the item of the step the walk gives no expression, the one
/// whose location is the shortest: it gives an empty list of names after its last call.
#[must_use]
pub fn resolves_no_column(walk: &dageist_editor::document::Walk, resolved: &ask::Resolved) -> bool {
    let Some(item) = walk
        .expressions()
        .iter()
        .filter(|expression| expression.gives_no_expression())
        .min_by_key(|expression| expression.location().path().len())
    else {
        return false;
    };
    item_resolves_no_column(item, resolved)
}

/// Whether Polars gives the expression an empty list of names after its last call.
fn item_resolves_no_column(
    item: &dageist_editor::document::WalkedExpression,
    resolved: &ask::Resolved,
) -> bool {
    resolved
        .traces
        .iter()
        .find(|trace| trace.location == *item.location())
        .is_some_and(|trace| {
            trace
                .method_output_names
                .last()
                .unwrap_or(&trace.root_output_names)
                .as_ref()
                .is_some_and(Vec::is_empty)
        })
}

/// What the names the walk gives are, held to the names Polars gives.
enum Names {
    Agree,
    /// The first location where the walk gives names that are not Polars', in words.
    Differ(String),
    /// The walk gives no names of what the step writes, in words.
    NotKnown(String),
    /// The walk gives the item no expression and Polars resolves no column for it.
    None,
}

/// Where the names the walk gives the columns of an expression, after its root and after each
/// method, are not the names Polars gives at the schema resolution of that much of it, and whether
/// the walk knows the names of the columns the step writes, which are those of the expression whose
/// location is the shortest. A location the walk gives no names of, or Polars gives no names of, is
/// not compared.
fn names_difference(
    walk: &dageist_editor::document::Walk,
    resolved: &ask::Resolved,
    none_held: bool,
) -> Names {
    let mut difference = None;
    for expression in walk.expressions() {
        let Some(trace) = resolved
            .traces
            .iter()
            .find(|trace| trace.location == *expression.location())
        else {
            continue;
        };
        let said = std::iter::once(&trace.root_output_names).chain(&trace.method_output_names);
        for (at, (walked, said)) in expression.names().iter().zip(said).enumerate() {
            let (Some(walked), Some(said)) = (walked, said) else {
                continue;
            };
            if walked != said && difference.is_none() {
                let location = if at == 0 {
                    format!("{} at the root", expression.location())
                } else {
                    format!("{} after method {at}", expression.location())
                };
                difference = Some(format!(
                    "{location}: the walk names {walked:?}, Polars names {said:?}"
                ));
            }
        }
    }
    if let Some(words) = difference {
        return Names::Differ(words);
    }
    let item = walk
        .expressions()
        .iter()
        .min_by_key(|expression| expression.location().path().len());
    match item {
        Some(expression)
            if none_held
                && expression.gives_no_expression()
                && item_resolves_no_column(expression, resolved) =>
        {
            Names::None
        }
        Some(expression)
            if expression.names().last().is_some_and(Option::is_none)
                && resolved
                    .traces
                    .iter()
                    .find(|trace| trace.location == *expression.location())
                    .is_some_and(|trace| {
                        trace
                            .method_output_names
                            .last()
                            .unwrap_or(&trace.root_output_names)
                            .is_some()
                    }) =>
        {
            Names::NotKnown(format!(
                "{}: the names the expression gives are not known",
                expression.location()
            ))
        }
        _ => Names::Agree,
    }
}

/// Where the class the walk gives after the root of an expression or after a method is not
/// the dtype Polars gives there, as the fuzz harness compares them: the words of the first location
/// that differs. A location the walk gives no class of, or Polars no dtype of, is not compared, and
/// what the walk claims is what [`ask::claimed_classes`] says, as the campaign holds it.
fn dtype_difference(
    step: &dageist_editor::document::Step,
    walk: &dageist_editor::document::Walk,
    resolved: &ask::Resolved,
) -> Option<String> {
    for expression in walk.expressions() {
        let Some(trace) = resolved
            .traces
            .iter()
            .find(|trace| trace.location == *expression.location())
        else {
            continue;
        };
        let differs = |what: String,
                       claimed: Option<dageist_catalog::allowed::Representative>,
                       said: &ask::Said| {
            match (claimed, said) {
                (Some(claimed), ask::Said::Dtype(_, name, Some(class))) if claimed != *class => {
                    Some(format!(
                        "{} {what}: the walk gives {}, Polars gives {name}",
                        expression.location(),
                        claimed.name()
                    ))
                }
                _ => None,
            }
        };
        let (root, methods) = ask::claimed_classes(step, expression);
        if let Some(difference) = differs("at the root".to_owned(), root, &trace.root) {
            return Some(difference);
        }
        for (at, said) in trace.methods.iter().enumerate() {
            if let Some(difference) = differs(
                format!("after method {}", at + 1),
                methods.get(at).copied().flatten(),
                said,
            ) {
                return Some(difference);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{FieldClaims, compare_fields, unanswered};
    use dageist_catalog::allowed::{Representative, unknown_dtype_of_class};
    use dageist_engine_contract::{Dtype, Field, TimeUnit};

    #[test]
    fn a_claimed_struct_that_no_resolved_struct_answers_differs() {
        let held = Dtype::Struct(vec![Field::new("x", Dtype::Int64)]);
        let listed = Dtype::List(Box::new(held.clone()));
        for (claimed, resolved, differences) in [
            (&held, &listed, 1),
            (&listed, &held, 1),
            (&listed, &Dtype::List(Box::new(Dtype::Int64)), 1),
            (&listed, &listed, 0),
            (&Dtype::Int64, &listed, 0),
        ] {
            let mut claims = FieldClaims::default();
            compare_fields(claimed, resolved, false, &mut claims);
            assert_eq!(
                claims.differences.len(),
                differences,
                "{claimed:?} beside {resolved:?}"
            );
        }
    }

    #[test]
    fn a_claimed_struct_that_polars_gives_no_dtype_differs_where_polars_takes_the_step() {
        let held = Dtype::Struct(vec![Field::new("x", Dtype::Int64)]);
        let mut taken = FieldClaims::default();
        unanswered(&held, true, &mut taken);
        assert_eq!((taken.differences.len(), taken.unpaired), (1, 0));
        let mut refused = FieldClaims::default();
        unanswered(&held, false, &mut refused);
        assert_eq!((refused.differences.len(), refused.unpaired), (0, 1));
        let mut of_no_struct = FieldClaims::default();
        unanswered(&Dtype::Int64, true, &mut of_no_struct);
        assert_eq!(
            (of_no_struct.differences.len(), of_no_struct.unpaired),
            (0, 0)
        );
    }

    #[test]
    fn a_field_of_a_class_alone_is_held_to_its_class_and_the_names_to_their_order() {
        let of = |fields: &[(&str, Dtype)]| {
            Dtype::Struct(
                fields
                    .iter()
                    .map(|(name, dtype)| Field::new(*name, dtype.clone()))
                    .collect(),
            )
        };
        let datetime = unknown_dtype_of_class(Representative::Datetime);
        let resolved = of(&[
            ("a", Dtype::Datetime(TimeUnit::Milliseconds, None)),
            ("b", Dtype::Int64),
        ]);
        for (claimed, differences, of_the_class_alone) in [
            (of(&[("a", datetime.clone()), ("b", Dtype::Int64)]), 0, 1),
            (
                of(&[("a", datetime.clone()), ("b", datetime.clone())]),
                1,
                1,
            ),
            (of(&[("b", Dtype::Int64), ("a", datetime.clone())]), 1, 0),
            (of(&[("a", datetime)]), 1, 0),
        ] {
            let mut claims = FieldClaims::default();
            compare_fields(&claimed, &resolved, false, &mut claims);
            assert_eq!(
                (claims.differences.len(), claims.of_the_class_alone),
                (differences, of_the_class_alone),
                "{claimed:?}"
            );
        }
    }
}
