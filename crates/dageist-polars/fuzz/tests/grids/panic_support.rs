//! This file holds the code that the grids of the calls that make Polars panic share.
//!
//! The shared code holds:
//!
//! - a call written two times, as a step document says it and by hand as Polars is asked of it;
//! - the context where the call stands;
//! - what the engine does with the document, and what Polars does with the query written by hand;
//! - how the two results are sorted.
//!
//! Polars is asked by hand because the engine's own plan holds the checks that refuse what Polars
//! panics on, which would hide what Polars does: the asker of the harness builds through the same
//! functions. A size is counted before Polars is asked of it, and a cell is run only where the
//! call makes a few hundred thousand values at most.

use dageist_catalog::allowed::{Context, Nested, Outer, boolean_needed};
use dageist_editor::document::{Document, Outcome as RunOutcome, Report};
use dageist_engine_contract::limits::Limit;
use dageist_engine_contract::{Inputs, ListOrigin, RefusalSource, RunCause, StepRows};
use dageist_fuzz::grid::{Grid, Judged, Kind as GridKind, Outcome};
use dageist_polars_fuzz::ask::{Connected, collect, collect_on};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{call, expression_from, integer_literal};
use dageist_polars_fuzz::judge::{Case, Connections, Depth};
use dageist_polars_fuzz::panics;
use dageist_polars_fuzz::parity::{self, Difference};
use dageist_polars_fuzz::world::World;
use dageist_polars_fuzz::{fixture_engine, with_engine};
use polars::prelude::{
    DataFrame, Engine, Expr, IntoLazy, JoinArgs, JoinType, LazyFrame, NamedFrom, Series,
    SortMultipleOptions, SortOptions, WindowMapping, col, len, lit, when,
};
use serde_json::{Value, json};

/// The name the table a join takes is connected under.
const OTHER: &str = "other";

/// What the tally of a grid says of where its cells are asked, where the whole run is in a process
/// of its own: a cell may panic Polars, and the process has no hook to print each panic.
pub(super) const ASKED_IN_A_PROCESS_OF_ITS_OWN: &str =
    "the whole grid in a process of its own, with no panic hook, for Polars panics on some cells";

/// A grid named `name` that says in its tally that it is run in a process of its own, as the grids
/// built beside [`support::in_fresh_process`](dageist_test_support::process::in_fresh_process) are.
pub(super) fn grid_in_a_process_of_its_own<P: Default + 'static>(name: &'static str) -> Grid<P> {
    Grid::new(name).asked(ASKED_IN_A_PROCESS_OF_ITS_OWN)
}

/// A call written twice: as the document says it, and by hand for Polars, which is given the
/// prefix the names of the table's columns have where it stands on the table a join takes.
pub(super) struct Made {
    pub(super) json: Value,
    pub(super) native: Box<dyn Fn(&str) -> Expr + Send + Sync>,
    /// Whether what it gives is a string, for the test that makes it a predicate where one is
    /// needed.
    pub(super) is_string: bool,
}

impl Made {
    /// The same, made a predicate: Boolean, as a filter, a having and a condition's predicate read
    /// one.
    fn predicate(self) -> Self {
        let Self {
            json,
            native,
            is_string,
        } = self;
        let json = if is_string {
            with_method(json, call("Expr.str.len_chars", json!({})))
        } else {
            json
        };
        Self {
            json: predicate_of(json),
            native: Box::new(move |prefix| {
                let made = native(prefix);
                if is_string {
                    made.str().len_chars().gt(lit(0))
                } else {
                    made.gt(lit(0))
                }
            }),
            is_string: false,
        }
    }
}

/// The expression `expression` followed by the call `method`.
fn with_method(expression: Value, method: Value) -> Value {
    let mut methods = expression["expression"]["methods"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    methods.push(method);
    expression_from(expression["expression"]["root"].clone(), methods)
}

/// The expression `expression` made a predicate, by comparing it with 0: Boolean, as a filter, a
/// having and a condition's predicate read one.
fn predicate_of(expression: Value) -> Value {
    with_method(
        expression,
        call("Expr.gt", json!({ "other": integer_literal(0) })),
    )
}

/// The table of a cell and the table a join takes, with the columns `extras` added to both, the
/// second under the names a join reads them by. `rows` of 0 empties both.
pub(super) fn tables(labels: &[&str], extras: &[Series], rows: usize) -> (DataFrame, DataFrame) {
    let world = World::get();
    let mut table = world.of(labels);
    let mut other = world.other().clone();
    for extra in extras {
        table
            .with_column(extra.clone().into())
            .expect("a column of as many rows as the world has");
        other
            .with_column(
                extra
                    .clone()
                    .with_name(format!("r{}", extra.name()).into())
                    .into(),
            )
            .expect("a column of as many rows as the world has");
    }
    if rows == 0 {
        table = table.head(Some(0));
        other = other.head(Some(0));
    }
    (table, other)
}

/// What the cell is made of, in a context.
pub(super) struct Cell {
    pub(super) document: Document,
    pub(super) table: DataFrame,
    pub(super) other: DataFrame,
    /// The query written for Polars by hand, where the cell has one, and otherwise Polars is asked
    /// of the document by the harness's asker, which builds through the catalogue's functions and
    /// holds none of the engine's refusals of what Polars panics on in the context a call is
    /// built.
    pub(super) native: Option<LazyFrame>,
    /// Whether the rows both give are compared in their values, which the engine's own query of
    /// the document makes: not where Polars is given a query written by hand that the
    /// document's does not match, as a list the engine takes as a literal series is.
    pub(super) compares_values: bool,
    /// The step that makes the keys of a group by a column, with how many keys there are, where
    /// the cell holds Polars' keys to what Polars gives of the same keys as a column of a
    /// table: a key of a group by that is not the values of that column is a value Polars
    /// never wrote.
    pub(super) reference: Option<Reference>,
}

/// What a group by's keys are held to: the document that makes them a column of a table, and the
/// number of keys, which are the first columns Polars gives of the group by.
pub(super) struct Reference {
    pub(super) document: Document,
    pub(super) keys: usize,
}

/// The cell of the call `made` standing at `context`, run on `table`.
pub(super) fn at(
    context: Context,
    made: Made,
    table: DataFrame,
    other: DataFrame,
) -> Result<Cell, String> {
    let made = if boolean_needed(context) {
        made.predicate()
    } else {
        made
    };
    let case = contexts::at(context, made.json.clone(), table.clone())?;
    let native = native_at(context, &made, &table, &other)?;
    Ok(Cell {
        document: case.document,
        table,
        other,
        native: Some(native),
        compares_values: true,
        reference: None,
    })
}

/// The cell of the call written as `json` standing at `context`, run on `table`, which Polars is
/// asked of by the harness's asker: the call is given none of the engine's refusals of what Polars
/// ends on, panics on or answers wrongly, for none is built where the asker builds.
///
/// At the key of a group by the cell holds Polars' keys to the same expression made a column.
pub(super) fn asked_at(
    context: Context,
    json: Value,
    table: DataFrame,
    other: DataFrame,
) -> Result<Cell, String> {
    let json = if boolean_needed(context) {
        predicate_of(json)
    } else {
        json
    };
    let case = contexts::at(context, json.clone(), table.clone())?;
    let reference = if context.outer() == Outer::GroupKey {
        let select = Context::all()
            .into_iter()
            .find(|held| held.outer() == Outer::Select && held.nested() == context.nested())
            .ok_or_else(|| format!("no select stands for the context {context}"))?;
        Some(Reference {
            document: contexts::at(select, json, table.clone())?.document,
            keys: 1,
        })
    } else {
        None
    };
    Ok(Cell {
        document: case.document,
        table,
        other,
        native: None,
        compares_values: true,
        reference,
    })
}

/// The column of the table `prefix` names, the one the context hosts the call on.
fn hosted(outer: Outer, prefix: &str) -> Expr {
    col(format!(
        "{prefix}{}",
        match outer {
            Outer::Filter | Outer::Having => "f",
            _ => "n",
        }
    ))
}

/// The query of the call in the context, written for Polars by hand as [`contexts::at`] writes the
/// step.
fn native_at(
    context: Context,
    made: &Made,
    table: &DataFrame,
    other: &DataFrame,
) -> Result<LazyFrame, String> {
    let outer = context.outer();
    let host = |prefix: &str| -> Result<Expr, String> {
        let expression = (made.native)(prefix);
        let boolean = |name: &str| col(format!("{prefix}{name}"));
        Ok(match context.nested() {
            None => expression,
            Some(Nested::PartitionBy) => hosted(outer, prefix)
                .over([expression])
                .map_err(|error| error.to_string())?,
            Some(Nested::OrderBy) => hosted(outer, prefix)
                .over_with_options(
                    None::<Vec<Expr>>,
                    Some((
                        vec![expression],
                        SortOptions {
                            maintain_order: true,
                            ..SortOptions::default()
                        },
                    )),
                    WindowMapping::GroupsToRows,
                )
                .map_err(|error| error.to_string())?,
            Some(Nested::ConditionPredicate) => when(expression)
                .then(hosted(outer, prefix))
                .otherwise(match outer {
                    Outer::Filter | Outer::Having => boolean("f").not(),
                    _ => boolean("m"),
                }),
            Some(Nested::ConditionValue) => when(boolean("f"))
                .then(expression)
                .otherwise(lit(polars::prelude::NULL)),
        })
    };
    let frame = table.clone().lazy();
    Ok(match outer {
        Outer::Select => frame.select([host("")?]),
        Outer::Filter => frame.filter(host("")?),
        Outer::Sort => frame.sort_by_exprs([host("")?], SortMultipleOptions::default()),
        Outer::JoinLeft => frame
            .join(
                other.clone().lazy(),
                [host("")?],
                [host("r")?],
                JoinArgs::new(JoinType::Inner),
            )
            .map_err(|error| error.to_string())?,
        Outer::GroupKey => frame.group_by([host("")?]).agg([len()]),
        Outer::Aggregate => frame.group_by([col("k")]).agg([host("")?.alias("out")]),
        Outer::Having => frame.group_by([col("k")]).having(host("")?).agg([len()]),
        Outer::JoinRight | Outer::PivotAggregate => {
            return Err(format!("the context {context} is left out of the grids"));
        }
    })
}

/// The list a cell's document reads as the input `items`: three integers.
pub(super) fn items() -> Series {
    Series::new("items".into(), [1_i64, 2, 3])
}

/// The inputs a cell's document is run with: the table a join takes, and the list `items`.
pub(super) fn inputs_of(other: &DataFrame) -> Inputs {
    let mut inputs = Inputs::new();
    inputs
        .add_list(
            "items",
            ListOrigin::Parameter,
            fixture_engine().connected_column_from_native(items()),
        )
        .expect("a first list");
    inputs
        .add_frame(
            OTHER,
            OTHER,
            &fixture_engine().frame_from_lazy(other.clone().lazy()),
        )
        .expect("a first input");
    inputs
}

/// What the engine did of a document run on the rows of a table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Came {
    /// The step ran and kept this many rows.
    Rows(usize),
    /// The walk refused it: by the rule of this name, or in these words.
    Walk(String),
    /// The run was refused for passing a limit, which Polars was not asked to make.
    Limit(Limit, u64),
    /// The run failed with these words.
    Failed(String),
    /// A panic reached the caller of the run.
    Panicked(String),
    /// The process the run was made in ended, in the words of how it ended.
    Ended(String),
}

impl Came {
    /// Whether the engine refused the document by a rule of the walk or by a limit, which Polars
    /// was not asked to pass: not in words of Polars' own, which may be a panic made into an
    /// error.
    pub(super) fn refused_before_polars(&self) -> bool {
        matches!(self, Self::Walk(_) | Self::Limit(..))
    }
}

fn panic_words(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| {
            payload
                .downcast_ref::<&str>()
                .map(|text| (*text).to_owned())
        })
        .unwrap_or_default()
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// What the engine says of the document of the cell: it walks it and executes it.
pub(super) fn ran(cell: &Cell) -> Came {
    let inputs = inputs_of(&cell.other);
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        with_engine(|context| {
            cell.document.run_on(
                &inputs,
                &fixture_engine().working_rows_from_native(cell.table.clone()),
                context,
            )
        })
    }));
    match run {
        Ok(Ok(report)) => came(&report),
        Ok(Err(error)) => Came::Failed(format!("the run failed: {error}")),
        Err(payload) => Came::Panicked(panic_words(&*payload)),
    }
}

fn came(report: &Report) -> Came {
    let step = &report.steps()[0];
    if let Some(refusal) = step.walk().refusal() {
        return Came::Walk(match refusal.refusal().source() {
            RefusalSource::Rule(rule) => rule.name().to_owned(),
            other => format!("{other:?}: {}", refusal.refusal().reason()),
        });
    }
    // The engine refuses a call by a rule where it builds the call, which the worker's gate
    // allowed.
    if let RunOutcome::Refused(refused) = step.outcome()
        && let RunCause::NotAllowed(refusal) = refused.cause()
    {
        return Came::Walk(match refusal.source() {
            RefusalSource::Rule(rule) => rule.name().to_owned(),
            other => format!("{other:?}: {}", refusal.reason()),
        });
    }
    match step.rows() {
        StepRows::Counted(rows) => Came::Rows(rows.kept()),
        StepRows::Failed(error) => match error.limit() {
            Some(exceeded) => Came::Limit(exceeded.limit(), exceeded.requested()),
            None => Came::Failed(error.to_string()),
        },
        other => Came::Failed(format!("{other:?}")),
    }
}

/// What Polars says of the query written by hand.
pub(super) enum Said {
    Rows(DataFrame),
    Refuses(String),
    Panics(String),
    /// The process Polars was asked in ended, in the words of how it ended: it was asked in a
    /// process of its own, which a panic that cannot be caught, as a segmentation fault is, ends.
    Ends(String),
    /// Polars gave rows, and the keys of its group by are not the values of the same keys made a
    /// column of the table, in the words of what differs.
    Wrong(String),
}

/// What Polars says of the query: its rows, its refusal, or that it panicked, on this thread or on
/// one of its own where it caught the panic itself and made it a refusal.
pub(super) fn polars_says(plan: &LazyFrame) -> Said {
    match panics::watch(|| plan.clone().collect()) {
        Ok(Ok(rows)) => Said::Rows(rows),
        Ok(Err(error)) => Said::Refuses(
            error
                .to_string()
                .lines()
                .next()
                .unwrap_or_default()
                .to_owned(),
        ),
        Err(panic) => Said::Panics(panic.to_string()),
    }
}

/// What Polars says of the cell: of the query written by hand where the cell has one, and otherwise
/// of the document as the harness's asker builds it, which holds no check of what Polars panics on
/// of the keys of a group by.
pub(super) fn polars_of(cell: &Cell) -> Said {
    match polars_asked(cell) {
        Said::Rows(rows) => match &cell.reference {
            Some(reference) => match keys_differ(cell, reference, &rows) {
                Some(why) => Said::Wrong(why),
                None => Said::Rows(rows),
            },
            None => Said::Rows(rows),
        },
        other => other,
    }
}

/// Why the keys of the group by that Polars gave are not the values of the same keys made a column,
/// or `None` where they are, or where Polars cannot make the column.
fn keys_differ(cell: &Cell, reference: &Reference, grouped: &DataFrame) -> Option<String> {
    let other = cell.other.clone();
    let tables = |name: &str| (name == OTHER).then(|| other.clone().lazy());
    let literals = |name: &str| (name == "items").then(|| lit(items()));
    let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        collect(
            &reference.document.steps()[0],
            0,
            &cell.table,
            Connected::new(&tables, &literals),
            usize::MAX,
        )
    }))
    .ok()?
    .ok()?;
    if made.width() < reference.keys || grouped.width() < reference.keys {
        return None;
    }
    let distinct = |frame: &DataFrame, width: usize| {
        let names: Vec<String> = frame
            .get_column_names()
            .iter()
            .take(width)
            .map(ToString::to_string)
            .collect();
        let mut keys = frame.select(names.clone()).ok()?;
        let positional: Vec<String> = (0..keys.width()).map(|at| format!("c{at}")).collect();
        keys.set_column_names(&positional).ok()?;
        keys.unique_stable(None, polars::prelude::UniqueKeepStrategy::First, None)
            .ok()?
            .sort(
                positional,
                SortMultipleOptions::default().with_nulls_last(true),
            )
            .ok()
    };
    let (kept, written) = (
        distinct(grouped, reference.keys)?,
        distinct(&made, reference.keys)?,
    );
    // Two frames of zero keys are the same keys, whatever dtype each column of one is given.
    if kept.height() == 0 && written.height() == 0 {
        return None;
    }
    (!kept.equals_missing(&written)).then(|| {
        format!(
            "the group by gives {} keys and the same keys made a column hold {}",
            kept.height(),
            written.height()
        )
    })
}

fn polars_asked(cell: &Cell) -> Said {
    if let Some(native) = &cell.native {
        return polars_says(native);
    }
    let other = cell.other.clone();
    let tables = |name: &str| (name == OTHER).then(|| other.clone().lazy());
    let literals = |name: &str| (name == "items").then(|| lit(items()));
    let asked = panics::watch(|| {
        collect(
            &cell.document.steps()[0],
            0,
            &cell.table,
            Connected::new(&tables, &literals),
            usize::MAX,
        )
    });
    match asked {
        Ok(Ok(rows)) => Said::Rows(rows),
        Ok(Err(said)) => Said::Refuses(said),
        Err(panic) => Said::Panics(panic.to_string()),
    }
}

/// What Polars says of the cell in whichever engine it picks: where it does not panic when it
/// chooses, which is what [`polars_of`] asks, the document is asked of the in-memory and of the
/// streaming engine. Polars picks one by what the query holds and falls back from the one to the
/// other, so a call that panics in either is a call the engine may hand it. Asking each engine
/// counts a panic in an engine that Polars might not pick for the query, where `Engine::Auto` would
/// not reach it: that only makes the rule that refuses the call stricter, never unsafe. Only a
/// query asked of the harness's asker is executed in both: one written by hand is asked once.
pub(super) fn polars_of_every_engine(cell: &Cell) -> Said {
    let chosen = polars_of(cell);
    if cell.native.is_some() || matches!(chosen, Said::Panics(_) | Said::Ends(_)) {
        return chosen;
    }
    let other = cell.other.clone();
    let tables = |name: &str| (name == OTHER).then(|| other.clone().lazy());
    let literals = |name: &str| (name == "items").then(|| lit(items()));
    for engine in [Engine::InMemory, Engine::Streaming] {
        let asked = panics::watch(|| {
            collect_on(
                engine,
                &cell.document.steps()[0],
                0,
                &cell.table,
                Connected::new(&tables, &literals),
                usize::MAX,
            )
        });
        if let Err(panic) = asked {
            return Said::Panics(format!("{engine:?}: {panic}"));
        }
    }
    chosen
}

/// Whether the rows the engine's own query of the step gives are those Polars gives of the query
/// written by hand, row for row where the context gives the rows an order and as sets of rows where
/// a group or a join makes it.
pub(super) fn values_agree(
    cell: &Cell,
    polars: &DataFrame,
    context: Context,
) -> Result<(), String> {
    let other = cell.other.clone();
    let tables = |name: &str| (name == OTHER).then(|| other.clone().lazy());
    let literals = |name: &str| (name == "items").then(|| lit(items()));
    let engine = collect(
        &cell.document.steps()[0],
        0,
        &cell.table,
        Connected::new(&tables, &literals),
        usize::MAX,
    )
    .map_err(|said| format!("the engine's own plan of it says {said}"))?;
    if engine.width() != polars.width() {
        return Err("the engine's columns are not those of Polars".to_owned());
    }
    let by_index = |mut frame: DataFrame| {
        let names: Vec<String> = (0..frame.width()).map(|at| format!("c{at}")).collect();
        frame
            .set_column_names(&names)
            .expect("as many names as columns");
        frame
    };
    let sorted = |frame: DataFrame| {
        let names: Vec<String> = frame
            .get_column_names()
            .iter()
            .map(ToString::to_string)
            .collect();
        frame
            .sort(names, SortMultipleOptions::default().with_nulls_last(true))
            .unwrap_or(frame)
    };
    let (engine, polars) = (by_index(engine), by_index(polars.clone()));
    let ordered = matches!(context.outer(), Outer::Select | Outer::Filter | Outer::Sort);
    let agree = if ordered {
        engine.equals_missing(&polars)
    } else {
        sorted(engine).equals_missing(&sorted(polars))
    };
    if agree {
        Ok(())
    } else {
        Err("the engine's values are not those of Polars".to_owned())
    }
}

/// The outcomes a cell is sorted into.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Kind {
    /// The engine and Polars give the same rows.
    Agreed,
    /// The engine refuses it, and Polars refuses it or panics on it.
    BothRefuse,
    /// The engine refuses it by its typed refusal, and Polars is not asked of it: it makes more
    /// than a cell is run on, which is counted first.
    FromTheCount,
    /// The engine refuses what Polars takes.
    Stricter,
    /// The engine takes what Polars refuses or panics on.
    Takes,
    /// The engine and Polars give different rows, or the engine does not refuse in a typed way.
    Differs,
    /// The cell cannot be made.
    Unbuildable,
    /// The worker, the process the application runs, does not say of the document what the engine
    /// says of it in this process.
    WorkerDiffers,
    /// The engine takes the document, and Polars panicked on it, in this process or in the worker.
    PolarsPanicked,
    /// The engine takes the document, and the process Polars was asked of it in was ended by a
    /// signal, which a cell asked in a child has.
    ChildEnded,
    /// The worker ended on the document, which the engine takes: a crash of the application's
    /// engine.
    WorkerEnded,
    /// Polars did not answer in time, asked in a child or of the worker.
    NotAnswered,
}

impl GridKind for Kind {
    const ALL: &'static [Self] = &[
        Self::Agreed,
        Self::BothRefuse,
        Self::FromTheCount,
        Self::Stricter,
        Self::Takes,
        Self::Differs,
        Self::Unbuildable,
        Self::WorkerDiffers,
        Self::PolarsPanicked,
        Self::ChildEnded,
        Self::WorkerEnded,
        Self::NotAnswered,
    ];

    fn words(self) -> &'static str {
        match self {
            Self::Agreed => "agreed",
            Self::BothRefuse => "both refuse",
            Self::FromTheCount => "judged from its count",
            Self::Stricter => "engine stricter",
            Self::Takes => "engine takes what Polars refuses",
            Self::Differs => "differs",
            Self::Unbuildable => "unbuildable",
            Self::WorkerDiffers => "the worker differs",
            Self::PolarsPanicked => "Polars panicked",
            Self::ChildEnded => "the child was ended by a signal",
            Self::WorkerEnded => "the worker ended",
            Self::NotAnswered => "Polars did not answer",
        }
    }

    fn is_agreed(self) -> bool {
        matches!(self, Self::Agreed | Self::BothRefuse)
    }

    fn is_judged(self) -> bool {
        !matches!(self, Self::Unbuildable | Self::NotAnswered)
    }
}

#[derive(Clone)]
pub(super) struct Verdict(pub(super) Kind, pub(super) String);

impl Outcome for Verdict {
    type Kind = Kind;

    fn kind(&self) -> Kind {
        self.0
    }

    fn said(&self) -> String {
        self.1.clone()
    }
}

/// Sorts what the engine did and what Polars did of the cell. A cell whose query Polars is not
/// asked of, for what it makes is not counted first, is `from_the_count` where the engine refused
/// it in a typed way.
pub(super) fn sort(cell: &Cell, context: Context, engine: &Came, polars: Option<&Said>) -> Verdict {
    let Some(polars) = polars else {
        return if engine.refused_before_polars() {
            Verdict(
                Kind::FromTheCount,
                "the engine refuses it in a typed way".to_owned(),
            )
        } else {
            Verdict(
                Kind::Differs,
                format!("a call that is not run is not refused: {engine:?}"),
            )
        };
    };
    match (engine, polars) {
        (Came::Panicked(said), _) => Verdict(
            Kind::Differs,
            format!("a panic reaches the caller of the run: {said}"),
        ),
        (Came::Ended(said), _) => Verdict(
            Kind::Differs,
            format!("the process the engine runs in ends: {said}"),
        ),
        (Came::Rows(kept), Said::Rows(rows)) if *kept == rows.height() && !cell.compares_values => {
            Verdict(Kind::Agreed, String::new())
        }
        (Came::Rows(kept), Said::Rows(rows)) if *kept == rows.height() => {
            match values_agree(cell, rows, context) {
                Ok(()) => Verdict(Kind::Agreed, String::new()),
                Err(why) => Verdict(Kind::Differs, why),
            }
        }
        (Came::Rows(kept), Said::Rows(rows)) => Verdict(
            Kind::Differs,
            format!("the engine keeps {kept} rows and Polars {}", rows.height()),
        ),
        (Came::Rows(_), Said::Refuses(said)) => Verdict(
            Kind::Takes,
            format!("the engine takes it and Polars refuses it: {said}"),
        ),
        (Came::Rows(_), Said::Panics(said)) => Verdict(
            Kind::PolarsPanicked,
            format!("the engine takes it and Polars panics: {said}"),
        ),
        (Came::Rows(_), Said::Ends(said)) => Verdict(
            Kind::ChildEnded,
            format!("the engine takes it and the process Polars is asked in ends: {said}"),
        ),
        (Came::Rows(_), Said::Wrong(said)) => Verdict(
            Kind::Takes,
            format!("the engine takes it and Polars gives values it never wrote: {said}"),
        ),
        (refused, Said::Rows(_)) => Verdict(
            Kind::Stricter,
            format!("the engine refuses it, {refused:?}, and Polars takes it"),
        ),
        (_, Said::Refuses(_)) => Verdict(Kind::BothRefuse, "Polars refuses it too".to_owned()),
        (refused, Said::Ends(said)) => {
            if refused.refused_before_polars() {
                Verdict(
                    Kind::BothRefuse,
                    "the process Polars is asked in ends".to_owned(),
                )
            } else {
                Verdict(
                    Kind::Differs,
                    format!(
                        "the engine does not refuse before Polars is asked, {refused:?}, and Polars ends: {said}"
                    ),
                )
            }
        }
        (refused, Said::Wrong(_)) => {
            if refused_by_a_panic(refused) {
                Verdict(
                    Kind::Differs,
                    format!("the engine ends in a panic: {refused:?}"),
                )
            } else {
                Verdict(
                    Kind::BothRefuse,
                    "Polars gives values it never wrote".to_owned(),
                )
            }
        }
        (refused, Said::Panics(said)) => {
            if refused_by_a_panic(refused) {
                Verdict(
                    Kind::Differs,
                    format!("the engine ends in the panic of Polars, {said}"),
                )
            } else {
                Verdict(Kind::BothRefuse, "Polars panics on it".to_owned())
            }
        }
    }
}

/// What the worker, which the run may ask of the cell's document, says of it: the judgement as it
/// was where the worker says what the engine says in this process, and a difference where it does
/// not. A cell the engine's run panicked on in this process is asked of the worker alone, and only
/// to say whether it ends it.
pub(super) fn with_worker(cell: &Cell, engine: &Came, judged: Judged<Verdict>) -> Judged<Verdict> {
    let case = Case {
        document: cell.document.clone(),
        working: cell.table.clone(),
        connections: Connections::new()
            .table(OTHER, cell.other.clone())
            .list("items", items()),
    };
    let crashed = matches!(engine, Came::Panicked(_));
    parity::second_judge(&case, Depth::Execution, crashed).apply(judged, |difference| {
        match difference {
            Difference::Differs(said) => Verdict(Kind::WorkerDiffers, said),
            Difference::Panicked(said) => Verdict(Kind::PolarsPanicked, said),
            Difference::Ended(said) => Verdict(Kind::WorkerEnded, said),
            Difference::NotAnswered(said) => Verdict(Kind::NotAnswered, said),
        }
    })
}

/// Whether the engine's refusal is the panic of Polars made into words, not a refusal of its own.
fn refused_by_a_panic(engine: &Came) -> bool {
    matches!(engine, Came::Failed(said) if said.contains("panicked"))
}
