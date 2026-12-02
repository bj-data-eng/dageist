//! How a call is kept to the budget of what one call may make.
//!
//! Polars builds a range, a repeat, a padded text or a split text at once and refuses no size
//! first, so the builders of those calls hold the budget themselves. The budget has two parts. Each
//! count or length of one value (one range, one repeat, one padding width, one split's fields) is
//! held to the most a column holds. What a call makes in all, across every row, every group and
//! every batch of one run, is held in bytes to the bytes of one set of working rows, which is what
//! the memory it takes comes to: a text is counted by its characters times the width of its fill
//! and the text it keeps, a value of a range or a repeat by the width of its dtype (at the least
//! eight bytes), and a field of a split by its view, its name and the text it is cut from. Each
//! estimate is made to be no less than the bytes Polars makes.
//!
//! A count typed in that one value of passes the budget is refused where the call is built, with a
//! typed [`BuildError`]. Every call is also wrapped, where it is built, in a check that Polars runs
//! on the arguments before the call: it reads what the call is about to make of the rows, the
//! groups or the batch it is given, adds it to what the call has made in the run so far, and ends
//! the run with an error that says the budget where the total passes it. The check is a function of
//! the arguments only, so it holds in every mode and engine of Polars, in the batches of a streamed
//! run as well, and it passes the values on unchanged.
//!
//! The total is a counter made with the call, and named in the plan by a text that the check is
//! given beside its arguments. The engine begins a run by [`collect`], which reads the plan for the
//! names, takes those counters for the run, and starts them from nothing, so that a plan collected
//! twice, a preview and then a replay, or the blocks of one lease, does not carry what it made
//! before. A counter is held by one run until it ends: a plan collected by two threads at once, or
//! two plans that share a call, run one after the other, so that each run is held to the total it
//! makes itself and never to what another makes, and a run cannot be let through by another run
//! starting the count again half way. A run that waits for a counter waits against the deadline and
//! the cancellation of its request, and gives up with them.
//!
//! The error of a check is a Polars error whose words begin with a marker and name what the call
//! made, which [`over_budget_of`] reads back where a run is collected, so that the engine answers
//! with the typed refusal and not with Polars' words.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak};

use dageist_engine_contract::limits::{LimitExceeded, Made};
use dageist_engine_contract::{BuildError, EngineError, RequestContext};
use polars::prelude::{
    AnyValue, Column, DataFrame, DataType, Duration, Expr, Field, LazyFrame, PolarsError,
    PolarsResult, TimeUnit, TimeZone, len, lit,
};

/// How long a run waits for a counter before it looks at its request again.
const WAIT_SLICE: std::time::Duration = std::time::Duration::from_millis(20);

/// The words every error of a check begins with.
const MARKER: &str = "value budget";

/// The bytes a value of a range, a repeat or a linear space is counted as, at the least.
const VALUE_BYTES: u64 = 8;

/// The bytes of the view of a text and of a field of a split, which holds the text it is short
/// enough to hold and otherwise points at the bytes of its own.
const VIEW_BYTES: u64 = 16;

/// The fewest threads a pool is counted as having, which are the threads Polars runs on where the
/// machine has no more, and where the peaks were first measured.
const MIN_POOL_THREADS: u64 = 8;

/// What a field of a split costs for each of the first rows of a table: 1.5 KB measured for each
/// row, counted at 2.25 KB, and no more than [`FIELD_BYTES_BASE`] and [`FIELD_BYTES_PER_THREAD`]
/// for each thread from there on, for the cost of a field stops growing where there are as many
/// rows as threads to cut them. Python Polars 2.2.0, the unit tests state each of the points.
const FIELD_ROW_BYTES: u64 = 2304;

/// What the most counted for a field of a split besides its cells starts from, 7 KiB, and what each
/// thread of the pool adds to it, 1 KiB: 11 KB was measured at eight threads, 19 KB at sixteen and
/// 31 KB at thirty-two, all of them where the rows are as many as the threads, which cost most.
const FIELD_BYTES_BASE: u64 = 7 * 1024;
const FIELD_BYTES_PER_THREAD: u64 = 1024;

/// The bytes counted for each field of each row of a split: 40, where 25 to 40 were measured for
/// each of a thousand rows or more.
const CELL_BYTES: u64 = 40;

/// What a row of a split costs whatever its fields are, 64 bytes, where 90 to 100 were measured
/// of a split into one field of a hundred thousand rows, a part of which is the fixed cost below.
const SPLIT_ROW_BYTES: u64 = 64;

/// What a split costs besides its rows, once in a run: 3 MB measured of a split of twenty thousand
/// rows into one field, counted at 4 MiB.
const SPLIT_BASE_BYTES: u64 = 4 * 1024 * 1024;

/// The text a split cuts is made about four times over by the pieces and the copies of the chunks
/// that are cut in parallel, measured up to 4.1 times, and counted at 5.5.
const CUT_TIMES_TEN: u64 = 55;

/// A split and a padding take 11 to 18 times a long text that they are given besides, from a text of
/// 500 kB: 16 MB of one of 1 MB, 47 MB of 3 MB, 65 MB of 4 MB, and 73 MB of 4 MB on 32 threads,
/// where a table of several long texts takes about five times what it holds. The longest texts of
/// the run, as many as the pool has threads, are counted at twenty times their bytes.
const LONGEST_TEXT_TIMES: u64 = 20;

/// A padded text costs about once what it makes, and the rows that are padded at once, as many as
/// the pool has threads, three times: counted at twice what the rows make, and two and a half
/// times more of the longest rows, as many as the pool has threads.
const PADDED_TIMES_TEN: u64 = 20;
const PADDED_THREADS_TIMES_TEN: u64 = 25;

/// A padded row takes about 70 bytes of its own where it is short (12 to 100 characters), and a
/// row that is null takes a part of what one that is not does: counted at 64 bytes for each row.
const PADDED_ROW_BYTES: u64 = 64;

/// A padding takes some megabytes whatever it makes: 3.5 MB measured of one row of a million
/// characters, and 6 MB of a table of rows too many to pad at once, counted at 8 MiB.
const PADDED_BASE_BYTES: u64 = 8 * 1024 * 1024;

/// The counters of the calls built and not yet dropped, by the number their plans name them by.
static COUNTERS: Mutex<Option<HashMap<u64, Weak<Total>>>> = Mutex::new(None);

/// The number the next counter is named by.
static NEXT: AtomicU64 = AtomicU64::new(0);

/// Collects a plan that a builder made, as a run of its own: what the checks of its calls counted
/// before is not held against it, and no other run of a plan that shares a counter with it begins
/// until it ends, so that a run is held to what it makes itself and never to what another makes.
///
/// A plan is not collected from inside a call of itself, where it would wait for its own run.
///
/// # Errors
///
/// What Polars says of the plan, or the error of a check that the run passed.
pub(crate) fn collect(frame: LazyFrame, request: &RequestContext) -> PolarsResult<DataFrame> {
    let _run = Run::begin(&frame, request).map_err(wait_ended)?;
    frame.collect()
}

/// A run's hold on the counters of the calls in its plan, which it has to itself until it ends.
struct Run {
    held: Vec<Arc<Total>>,
}

impl Run {
    /// Waits for each counter that the plan names to be free, taking them in the order of their
    /// numbers, which is the same for every run so that two runs cannot wait on each other, and
    /// starts each from nothing.
    ///
    /// # Errors
    ///
    /// The deadline or the cancellation of `request`, which a run does not wait past.
    fn begin(frame: &LazyFrame, request: &RequestContext) -> Result<Self, EngineError> {
        let named = frame.describe_plan().ok().map(|text| names_in(&text));
        let mut held: Vec<(u64, Arc<Total>)> = {
            let mut counters = COUNTERS
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(counters) = counters.as_mut() else {
                return Ok(Self { held: Vec::new() });
            };
            counters.retain(|_, total| total.strong_count() > 0);
            counters
                .iter()
                // A plan that cannot be read for its names holds every counter, which holds a call
                // to less than the budget in all and never to more.
                .filter(|(id, _)| named.as_ref().is_none_or(|ids| ids.contains(id)))
                .filter_map(|(id, total)| total.upgrade().map(|total| (*id, total)))
                .collect()
        };
        held.sort_by_key(|(id, _)| *id);
        // A counter taken is released if the wait for a later one ends, as the run is dropped.
        let mut run = Self { held: Vec::new() };
        for (_, total) in held {
            total.acquire(request)?;
            run.held.push(total);
        }
        Ok(run)
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        for total in &self.held {
            total.release();
        }
    }
}

/// The numbers of the counters that a plan, written out, names.
fn names_in(text: &str) -> Vec<u64> {
    let prefix = format!("{MARKER} #");
    let mut names: Vec<u64> = text
        .match_indices(&prefix)
        .filter_map(|(at, _)| {
            let digits: String = text[at + prefix.len()..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            digits.parse().ok()
        })
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// What a call has made in the run.
#[derive(Default)]
struct Total {
    made: AtomicU64,
    /// Whether the fixed cost of the call has been counted in this run, which it is once however
    /// many batches the run is made in.
    based: AtomicBool,
    /// What the batches of the run have counted so far of the parts that do not add up from one
    /// batch to the next.
    carried: Mutex<Carried>,
    /// Whether a run holds the counter, which no other run of a plan that names it begins until it
    /// is released.
    busy: Mutex<bool>,
    free: Condvar,
}

/// The longest rows or texts a run has seen, as many as the pool has threads, and their bytes.
#[derive(Default)]
struct Longest {
    heap: BinaryHeap<Reverse<u64>>,
    sum: u64,
}

impl Longest {
    /// What the `bytes` that are seen add to the sum of the longest, on a pool of `threads`.
    fn added(&mut self, bytes: &[u64], threads: u64) -> u64 {
        let before = self.sum;
        for each in bytes {
            self.heap.push(Reverse(*each));
            self.sum = self.sum.saturating_add(*each);
            if self.heap.len() as u64 > threads
                && let Some(Reverse(least)) = self.heap.pop()
            {
                self.sum -= least;
            }
        }
        self.sum.saturating_sub(before)
    }
}

/// What a run has counted of the parts that are the same however Polars cuts the rows of a table
/// into the batches that a call is made on: the rows of a split, whose fields cost less for each
/// row from a number of rows on, the longest rows of a padding, which run at once, and the longest
/// texts that a split or a padding is given.
#[derive(Default)]
struct Carried {
    rows: u64,
    longest: Longest,
    texts: Longest,
}

impl Carried {
    /// The bytes a split of `fields` fields of `rows` more rows adds, on a pool of `threads`.
    fn fields_added(&mut self, fields: u64, rows: u64, threads: u64) -> u64 {
        let before = self.rows;
        self.rows = before.saturating_add(rows);
        fields.saturating_mul(
            fields_bytes(self.rows, threads).saturating_sub(fields_bytes(before, threads)),
        )
    }

    /// The bytes that the `rows` that are padded add to the longest rows the run has padded, and
    /// the bytes they are counted at.
    fn longest_added(&mut self, rows: &[u64], threads: u64) -> u64 {
        self.longest
            .added(rows, threads)
            .saturating_mul(PADDED_THREADS_TIMES_TEN)
            / 10
    }

    /// The bytes that the `texts` that are given add to the longest texts the run has been given,
    /// and the bytes they are counted at.
    fn texts_added(&mut self, texts: &[u64], threads: u64) -> u64 {
        self.texts
            .added(texts, threads)
            .saturating_mul(LONGEST_TEXT_TIMES)
    }
}

impl Total {
    /// Waits until no run holds the counter, takes it, and starts it from nothing. The wait looks
    /// at the request every few milliseconds and ends with its deadline or its cancellation.
    fn acquire(&self, request: &RequestContext) -> Result<(), EngineError> {
        let mut busy = self
            .busy
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        while *busy {
            request.check()?;
            busy = self
                .free
                .wait_timeout(busy, WAIT_SLICE)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
        *busy = true;
        self.made.store(0, Ordering::Relaxed);
        self.based.store(false, Ordering::Relaxed);
        *self
            .carried
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Carried::default();
        Ok(())
    }

    /// Frees the counter for the next run.
    fn release(&self) {
        *self
            .busy
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = false;
        self.free.notify_one();
    }

    /// A counter that plans can name, and the text that names it, as an argument of a check.
    fn named() -> (Arc<Self>, Expr) {
        let total = Arc::new(Self::default());
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        COUNTERS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get_or_insert_with(HashMap::new)
            .insert(id, Arc::downgrade(&total));
        (total, lit(format!("{MARKER} #{id}")))
    }

    /// Adds what the call is about to make, and gives what it has made in all in this run.
    fn add(&self, count: u64) -> u64 {
        self.made
            .fetch_add(count, Ordering::Relaxed)
            .saturating_add(count)
    }

    /// Adds what a padding or a split is about to make: the part that grows with the rows of each
    /// batch, the parts that count the rows and the longest rows of the run so far, and the fixed
    /// costs, which are counted once in a run, however many batches it is made in.
    fn charge_counted(&self, counted: Counted) -> PolarsResult<()> {
        let mut bytes = counted.variable;
        {
            let mut carried = self
                .carried
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if counted.fields > 0 {
                bytes = bytes.saturating_add(carried.fields_added(
                    counted.fields,
                    counted.rows,
                    counted.threads,
                ));
            }
            if !counted.longest.is_empty() {
                bytes =
                    bytes.saturating_add(carried.longest_added(&counted.longest, counted.threads));
            }
            if !counted.texts.is_empty() {
                bytes = bytes.saturating_add(carried.texts_added(&counted.texts, counted.threads));
            }
        }
        if counted.fixed > 0 && !self.based.swap(true, Ordering::Relaxed) {
            bytes = bytes.saturating_add(counted.fixed);
        }
        self.charge(Made::Bytes, bytes)
    }

    /// Holds the call to the budget of `made` in all.
    fn charge(&self, made: Made, count: u64) -> PolarsResult<()> {
        made.check(self.add(count)).map_err(error_of)
    }
}

/// Refuses a count that is typed in where one value of it passes the budget.
///
/// # Errors
///
/// A [`BuildError::OverBudget`] that names `parameter`.
pub(super) fn refuse_typed(
    parameter: &'static str,
    made: Made,
    count: u64,
) -> Result<(), BuildError> {
    made.check(count)
        .map_err(|exceeded| BuildError::OverBudget {
            parameter: parameter.into(),
            exceeded,
        })
}

/// The number of values the arguments of a check say, as Polars broadcasts them: an argument of
/// one value stands for as many as the others are, an argument of none makes none, and otherwise
/// it is as many as the longest is. An aggregate with no group gives a column of none beside the
/// literals of its call.
fn units(columns: &[Column]) -> usize {
    if columns.iter().any(Column::is_empty) {
        return 0;
    }
    columns.iter().map(Column::len).max().unwrap_or(0)
}

/// The first argument of a check, as the call it is an argument of is to be given it: a value that
/// stands for the groups of an aggregate, a literal that is the same for each of them, is given as
/// many times as there are groups, and as none where there are none, for Polars refuses a column
/// whose length is not that of its arguments.
fn passed_on(columns: &mut [Column], units: usize) -> Column {
    let column = std::mem::take(&mut columns[0]);
    if column.len() == 1 && units != 1 {
        column.new_from_index(0, units)
    } else {
        column
    }
}

/// The counts a column holds, as whole numbers: a null and a number below nothing are none, which
/// Polars refuses, and a number past a `u64` is the largest.
fn counts_of(column: &Column) -> Vec<u64> {
    let Ok(floats) = column.cast(&DataType::Float64) else {
        return Vec::new();
    };
    let Ok(floats) = floats.as_materialized_series().f64().cloned() else {
        return Vec::new();
    };
    floats
        .iter()
        .map(|count| {
            count.map_or(0, |count| {
                if count.is_nan() || count <= 0.0 {
                    0
                } else {
                    // A count past what a `u64` holds is far past the budget.
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    {
                        count.ceil() as u64
                    }
                }
            })
        })
        .collect()
}

/// Refuses a count that Polars refuses, in Polars' own words, where the check has made it a
/// column of rows and no longer a literal: Polars reads a count it is given as a literal by the
/// rules of its in-memory engine, and one it is given as a column by its streaming engine, which
/// takes any number and panics on a null or a number below nothing, which ends the worker.
///
/// A repeat reads the first value of its count: an integer it is, as the in-memory engine says,
/// and not null and not below nothing. A linear space casts its count where it can, so that only
/// a number that is null or below nothing is refused, as its own check says.
fn refuse_unmakeable(parameter: &str, column: &Column) -> PolarsResult<()> {
    let first = column.get(0).ok();
    let negative = |value: &AnyValue| value.extract::<f64>().is_some_and(|count| count < 0.0);
    if parameter == "n" {
        if !column.dtype().is_integer() {
            return Err(PolarsError::SchemaMismatch(
                format!(
                    "expected expression of dtype 'integer', got '{}'",
                    column.dtype()
                )
                .into(),
            ));
        }
        if let Some(value) = first
            && (value.is_null() || negative(&value))
        {
            return Err(PolarsError::ComputeError(
                format!("could not parse value '{value}' as a size.").into(),
            ));
        }
    } else if (column.dtype().is_primitive_numeric() || column.dtype() == &DataType::Null)
        && let Some(value) = first
        && (value.is_null() || negative(&value))
    {
        return Err(PolarsError::ComputeError(
            format!("'{parameter}' must be non-negative integer, got {value}").into(),
        ));
    }
    Ok(())
}

/// The sum of `count` of each of `units` values, those that `counts` holds going round.
fn sum_of(counts: &[u64], units: usize) -> u64 {
    if counts.is_empty() {
        return 0;
    }
    (0..units)
        .map(|at| counts[at % counts.len()])
        .fold(0, u64::saturating_add)
}

/// Wraps `count`, a count of values or the number of samples of a call that makes them, in a
/// check that holds each count to the most one range or repeat makes, adds the bytes the call makes
/// of each of its values to what it has made in the run, and ends the run where that passes the
/// budget. A value is as wide as `value` says where it is given, and eight bytes otherwise. The
/// check reads the number of groups beside the count, so that a count typed in is charged for each
/// group that makes its own. A count typed in that passes the most one call makes is refused where
/// it is built.
///
/// # Errors
///
/// A [`BuildError::OverBudget`] that names `parameter`, for a count typed in that passes the
/// budget.
pub(super) fn counted(
    parameter: &'static str,
    count: Expr,
    value: Option<Expr>,
) -> Result<Expr, BuildError> {
    if let Some(number) = typed_whole(&count)
        && number >= 0
    {
        refuse_typed(
            parameter,
            Made::Values,
            u64::try_from(number).unwrap_or(u64::MAX),
        )?;
    }
    let (total, name) = Total::named();
    let mut inputs = vec![len(), name];
    inputs.extend(value);
    Ok(count.map_many(
        move |columns: &mut [Column]| {
            let units = units(columns);
            refuse_unmakeable(parameter, &columns[0])?;
            let counts = counts_of(&columns[0]);
            if let Some(most) = counts.iter().max() {
                Made::Values.check(*most).map_err(error_of)?;
            }
            let width = columns.get(3).map_or(VALUE_BYTES, value_width);
            total.charge(Made::Bytes, sum_of(&counts, units).saturating_mul(width))?;
            Ok(passed_on(columns, units))
        },
        &inputs,
        |_, fields| passed(&fields[0]),
    ))
}

/// The bytes one value of `column` takes in a column of its dtype, which is no less than a value
/// of a range takes.
fn value_width(column: &Column) -> u64 {
    match column.dtype() {
        DataType::String => {
            let longest = column
                .as_materialized_series()
                .str()
                .ok()
                .and_then(|texts| texts.iter().flatten().map(str::len).max())
                .unwrap_or(0);
            VIEW_BYTES + longest as u64
        }
        // A list, a struct or another value of no fixed width is as wide as the widest of the
        // values the column holds, so that no group is counted for less than it makes.
        dtype => fixed_width(dtype).unwrap_or_else(|| {
            let series = column.as_materialized_series();
            let widest = (0..series.len())
                .map(|at| series.slice((at as i64, 1_usize)).estimated_size() as u64)
                .max()
                .unwrap_or(0);
            VIEW_BYTES + widest
        }),
    }
}

/// The bytes a value of a dtype of a fixed width takes, counted as eight at the least.
fn fixed_width(dtype: &DataType) -> Option<u64> {
    match dtype {
        DataType::Boolean
        | DataType::Int8
        | DataType::Int16
        | DataType::Int32
        | DataType::Int64
        | DataType::UInt8
        | DataType::UInt16
        | DataType::UInt32
        | DataType::UInt64
        | DataType::Float32
        | DataType::Float64
        | DataType::Date
        | DataType::Datetime(..)
        | DataType::Duration(..)
        | DataType::Time => Some(VALUE_BYTES),
        DataType::Int128 | DataType::UInt128 | DataType::Decimal(..) => Some(2 * VALUE_BYTES),
        _ => None,
    }
}

/// The bytes a value of a range of the dtype takes, at the most that a dtype of a range may take.
pub(super) fn range_width(dtype: &DataType) -> u64 {
    fixed_width(dtype).unwrap_or(2 * VALUE_BYTES)
}

/// The threads Polars runs on, at the least [`MIN_POOL_THREADS`]: the pool its calls are made on,
/// which `POLARS_MAX_THREADS` sets and the machine's cores otherwise do, read without making
/// anything of it.
fn pool_threads() -> u64 {
    (polars_core::runtime::THREAD_POOL.current_num_threads() as u64).max(MIN_POOL_THREADS)
}

/// What a padding or a split is counted for: the part that adds up from one batch to the next, the
/// parts that a run counts from all its batches (the fields of a split by its rows, the longest
/// rows of a padding, and the longest texts), and the fixed costs that a run counts once.
struct Counted {
    variable: u64,
    fixed: u64,
    /// The fields of a split, and its rows, which its fields are counted by.
    fields: u64,
    rows: u64,
    /// The longest rows of a padding, as many as the pool has threads at the most.
    longest: Vec<u64>,
    /// The longest texts the batch is given, as many as the pool has threads at the most.
    texts: Vec<u64>,
    /// The threads of the pool the call is counted on.
    threads: u64,
}

impl Counted {
    const NONE: Self = Self {
        variable: 0,
        fixed: 0,
        fields: 0,
        rows: 0,
        longest: Vec::new(),
        texts: Vec::new(),
        threads: 0,
    };

    /// All of it, as the call counts for one batch that is the run.
    #[cfg(test)]
    fn whole(&self) -> u64 {
        let longest = self.longest.iter().sum::<u64>();
        let texts = self.texts.iter().sum::<u64>();
        self.variable
            .saturating_add(self.fixed)
            .saturating_add(texts.saturating_mul(LONGEST_TEXT_TIMES))
            .saturating_add(
                self.fields
                    .saturating_mul(fields_bytes(self.rows, self.threads)),
            )
            .saturating_add(longest.saturating_mul(PADDED_THREADS_TIMES_TEN) / 10)
    }
}

/// The bytes that padding `text`, each to the length that `lengths` holds in turn, with a fill of
/// `fill` bytes makes on a pool of `threads` threads: each text, which the padded text keeps, and
/// the fill that is asked for beside it, whether the text is shorter than the length or not, and
/// once more the longest rows of the run, as many as run at once, and the longest texts it is given
/// at twenty times their bytes, counted as the unit tests of the
/// constants say Polars was measured to take. A null text is a row of the fill alone, which Polars
/// makes room for, and no text makes no padding.
fn padded_counted(text: &Column, lengths: &[u64], fill: u64, threads: u64) -> Counted {
    let Ok(texts) = text.as_materialized_series().str().cloned() else {
        return Counted::NONE;
    };
    if lengths.is_empty() || texts.is_empty() {
        return Counted::NONE;
    }
    let units = text.len().max(lengths.len());
    let (mut payload, mut rows) = (0_u64, 0_u64);
    // The longest rows and texts of the batch, as many as the pool runs at once.
    let (mut longest, mut kept_longest) = (BinaryHeap::new(), BinaryHeap::new());
    for at in 0..units {
        let kept = texts.get(at % texts.len()).map_or(0, str::len) as u64;
        let row = kept.saturating_add(lengths[at % lengths.len()].saturating_mul(fill));
        payload = payload.saturating_add(row);
        rows += 1;
        keep_longest(&mut longest, row, threads);
        keep_longest(&mut kept_longest, kept, threads);
        // Past the budget the total is only needed to say that it is.
        if payload > Made::Bytes.limit().maximum() {
            break;
        }
    }
    Counted {
        variable: payload
            .saturating_mul(PADDED_TIMES_TEN)
            .saturating_div(10)
            .saturating_add(rows.saturating_mul(PADDED_ROW_BYTES)),
        fixed: PADDED_BASE_BYTES,
        longest: longest.into_iter().map(|Reverse(row)| row).collect(),
        texts: kept_longest.into_iter().map(|Reverse(text)| text).collect(),
        threads,
        ..Counted::NONE
    }
}

/// Keeps `bytes` among the longest seen, `most` of them at the most.
fn keep_longest(longest: &mut BinaryHeap<Reverse<u64>>, bytes: u64, most: u64) {
    longest.push(Reverse(bytes));
    if longest.len() as u64 > most {
        longest.pop();
    }
}

/// The bytes of a padding of one batch, as [`padded_counted`] counts it.
#[cfg(test)]
fn padded_bytes(text: &Column, lengths: &[u64], fill: u64, threads: u64) -> u64 {
    padded_counted(text, lengths, fill, threads).whole()
}

/// What each field of a split of `rows` rows costs on a pool of `threads` threads: a field costs
/// [`FIELD_ROW_BYTES`] for each row, and no more than what a pool of that many threads cuts at
/// once, [`FIELD_BYTES_BASE`] and [`FIELD_BYTES_PER_THREAD`] for each thread, besides the cells.
fn fields_bytes(rows: u64, threads: u64) -> u64 {
    FIELD_ROW_BYTES
        .saturating_mul(rows)
        .min(FIELD_BYTES_BASE.saturating_add(FIELD_BYTES_PER_THREAD.saturating_mul(threads)))
        .saturating_add(CELL_BYTES.saturating_mul(rows))
}

/// The bytes that splitting each text of `text` into `fields` fields makes on a pool of `threads`
/// threads: each field of each row, the text the pieces are cut from, the longest texts it is given
/// at twenty times their bytes, each row, and what each
/// field takes whatever the rows hold, which a struct of no row takes too, counted as the unit
/// tests of the constants say Polars was measured to take.
fn split_counted(text: &Column, fields: u64, threads: u64) -> Counted {
    let rows = text.len() as u64;
    if rows == 0 {
        return Counted::NONE;
    }
    let (mut cut, mut longest) = (0_u64, BinaryHeap::new());
    if let Ok(texts) = text.as_materialized_series().str() {
        for text in texts.iter().flatten() {
            cut += text.len() as u64;
            keep_longest(&mut longest, text.len() as u64, threads);
        }
    }
    Counted {
        variable: cut
            .saturating_mul(CUT_TIMES_TEN)
            .saturating_div(10)
            .saturating_add(rows.saturating_mul(SPLIT_ROW_BYTES)),
        fixed: SPLIT_BASE_BYTES,
        fields,
        rows,
        texts: longest.into_iter().map(|Reverse(text)| text).collect(),
        threads,
        ..Counted::NONE
    }
}

/// The bytes of a split of one batch, as [`split_counted`] counts it.
#[cfg(test)]
fn split_bytes(text: &Column, fields: u64, threads: u64) -> u64 {
    split_counted(text, fields, threads).whole()
}

/// Wraps the text that a padding reads in a check that holds the length to the most one text may
/// be padded to, and adds the bytes the call makes of each text to what it has made in the run.
/// `str.zfill` is held to what Polars writes zeros for as well, whatever the rows hold. The fill
/// is `fill` bytes wide. A length typed in that passes the most one text may be padded to is
/// refused where it is built.
///
/// # Errors
///
/// A [`BuildError::OverBudget`] that names `length`, for a length typed in that passes the budget.
pub(super) fn padded(text: Expr, length: Expr, zeros: bool, fill: u64) -> Result<Expr, BuildError> {
    let single = if zeros { Made::Zeros } else { Made::Characters };
    if let Some(number) = typed_whole(&length)
        && number >= 0
    {
        refuse_typed("length", single, u64::try_from(number).unwrap_or(u64::MAX))?;
    }
    let (total, name) = Total::named();
    Ok(text.map_many(
        move |columns: &mut [Column]| {
            if let [text, length, _] = columns
                && text.dtype() == &DataType::String
            {
                let lengths = counts_of(length);
                if let Some(most) = lengths.iter().max() {
                    single.check(*most).map_err(error_of)?;
                }
                total.charge_counted(padded_counted(text, &lengths, fill, pool_threads()))?;
            }
            let units = units(columns);
            Ok(passed_on(columns, units))
        },
        &[length, name],
        |_, fields| passed(&fields[0]),
    ))
}

/// Wraps the text that a split reads in a check that adds the bytes the call makes of each of its
/// rows to what it has made in the run.
pub(super) fn split(text: Expr, fields: u64) -> Expr {
    let (total, name) = Total::named();
    text.map_many(
        move |columns: &mut [Column]| {
            total.charge_counted(split_counted(&columns[0], fields, pool_threads()))?;
            let units = units(columns);
            Ok(passed_on(columns, units))
        },
        &[name],
        |_, fields| passed(&fields[0]),
    )
}

/// How far apart the values of a range are, at the least.
#[derive(Clone, Copy)]
pub(super) enum Step {
    /// A whole number a step of an `int_range` counts by.
    Whole(i64),
    /// An interval, whether the range is made in a time zone other than UTC, where a day and a
    /// week are shorter where the clocks go forward (a bound made in such a zone makes it so too),
    /// and the unit the range is made in where it is given, and otherwise that of its bounds.
    Interval {
        interval: Interval,
        zoned: bool,
        unit: Option<TimeUnit>,
    },
}

/// The amounts of an interval: its months, weeks, days and nanoseconds.
#[derive(Clone, Copy)]
pub(crate) struct Interval {
    months: i64,
    weeks: i64,
    days: i64,
    nanoseconds: i64,
}

impl Interval {
    pub(crate) fn of(interval: &Duration) -> Self {
        Self {
            months: interval.months(),
            weeks: interval.weeks(),
            days: interval.days(),
            nanoseconds: interval.nanoseconds(),
        }
    }

    /// The shortest step this interval makes in a range counted in ticks of `tick` nanoseconds, in
    /// nanoseconds: a month is 28 days, and a day is 23 hours in a time zone other than UTC, where
    /// the clocks may go forward, and 24 otherwise. Polars cuts the nanoseconds of an interval to
    /// the unit its range is made in, by whole division, so that 1500 nanoseconds in microseconds
    /// is one microsecond, and one that is less than a tick steps by nothing, which it refuses.
    pub(crate) fn shortest(self, zoned: bool, tick: i128) -> i128 {
        const HOUR: i128 = 3_600_000_000_000;
        let day = if zoned { 23 } else { 24 } * HOUR;
        let tick = tick.max(1);
        i128::from(self.months) * 28 * 24 * HOUR
            + i128::from(self.weeks) * 7 * day
            + i128::from(self.days) * day
            + i128::from(self.nanoseconds) / tick * tick
    }
}

/// Whether a range is made in a time zone other than UTC, where a day may be shorter: the zone it
/// is given, or where it is given none, a zone its bounds are made in.
pub(crate) fn is_zoned<'a>(
    given: Option<&TimeZone>,
    bounds: impl IntoIterator<Item = &'a DataType>,
) -> bool {
    match given {
        Some(zone) => *zone != TimeZone::UTC,
        None => bounds.into_iter().any(
            |dtype| matches!(dtype, DataType::Datetime(_, Some(zone)) if *zone != TimeZone::UTC),
        ),
    }
}

/// The nanoseconds of a tick of a range made in `unit`, or where none is given in the finest unit
/// of its `bounds`, and otherwise in microseconds, as Polars makes it.
pub(crate) fn tick_of<'a>(
    unit: Option<TimeUnit>,
    bounds: impl IntoIterator<Item = &'a DataType>,
) -> i128 {
    let finest = bounds
        .into_iter()
        .filter_map(|dtype| match dtype {
            DataType::Datetime(unit, _) => Some(*unit),
            _ => None,
        })
        .min_by_key(|unit| match unit {
            TimeUnit::Nanoseconds => 0,
            TimeUnit::Microseconds => 1,
            TimeUnit::Milliseconds => 2,
        });
    match unit.or(finest) {
        Some(TimeUnit::Nanoseconds) => 1,
        Some(TimeUnit::Milliseconds) => 1_000_000,
        Some(TimeUnit::Microseconds) | None => 1_000,
    }
}

/// The field of a column that a check passes on, whose dtype Polars needs to know where it is the
/// dtype of a number typed in that no dtype is chosen for yet.
fn passed(field: &Field) -> PolarsResult<Field> {
    Ok(Field::new(
        field.name().clone(),
        field.dtype().clone().materialize_unknown(true)?,
    ))
}

/// Wraps the bound of a range that is not a number typed in, or `start` where both are, in a check
/// that reads both bounds and the number of groups beside them, holds the values one range makes
/// to the most one range makes, adds the bytes the ranges make of values `width` bytes wide to what
/// it has made in the run, and passes the bound on unchanged. A range of whole
/// numbers whose bounds are both typed in that passes the budget alone is refused where it is
/// built; one beside the count of the rows of the frame is left as it is, for the rows bound it.
///
/// # Errors
///
/// A [`BuildError::OverBudget`] for a range of whole numbers typed in that passes the budget.
pub(super) fn ranged(
    start: Expr,
    end: Expr,
    step: Step,
    width: u64,
) -> Result<(Expr, Expr), BuildError> {
    let (first, last) = (typed_whole(&start), typed_whole(&end));
    if let (Step::Whole(by), Some(first), Some(last)) = (step, first, last) {
        let count = whole_values(first, last, i128::from(by));
        refuse_typed(
            "end",
            Made::Values,
            u64::try_from(count).unwrap_or(u64::MAX),
        )?;
    }
    // The rows of a frame are what bound a range to them, and Polars reads its row count apart
    // from its values.
    if matches!(end, Expr::Len) && first.is_some() {
        return Ok((start, end));
    }
    // A number typed in has no dtype yet, and is left as it is where the other bound can be wrapped.
    let wrap_end = first.is_some() && last.is_none();
    let (wrapped, beside) = if wrap_end { (end, start) } else { (start, end) };
    let (total, name) = Total::named();
    let checked = wrapped.map_many(
        move |columns: &mut [Column]| {
            let units = units(columns);
            if let [wrapped, beside, _, _] = columns {
                let (start, end) = if wrap_end {
                    (&*beside, &*wrapped)
                } else {
                    (&*wrapped, &*beside)
                };
                let (values, most) = values_between(start, end, units, step);
                Made::Values.check(most).map_err(error_of)?;
                total.charge(Made::Bytes, values.saturating_mul(width))?;
            }
            Ok(passed_on(columns, units))
        },
        &[beside.clone(), len(), name],
        |_, fields| passed(&fields[0]),
    );
    Ok(if wrap_end {
        (beside, checked)
    } else {
        (checked, beside)
    })
}

/// The most values a range of whole numbers from `first` up to but not including `last` makes
/// stepping by `by`.
pub(crate) fn whole_values(first: i128, last: i128, by: i128) -> u128 {
    let (distance, by) = if by > 0 {
        (last - first, by)
    } else {
        (first - last, -by)
    };
    if distance > 0 && by > 0 {
        ((distance + by - 1) / by).unsigned_abs()
    } else {
        0
    }
}

/// The most values a range of moments from `first` to `last` makes where no step is shorter than
/// `step`, both counted in the same unit, or none where the range runs backwards.
pub(crate) fn most_values(first: i128, last: i128, step: i128) -> Option<u128> {
    (first <= last).then(|| last.abs_diff(first) / step.unsigned_abs().max(1) + 1)
}

/// What the ranges of the bounds `start` and `end` make in all, and the most that one of them
/// makes, for each of `units` values of them, the shorter of the two going round, as far as their
/// values say: a bound that holds no value, or that no range counts, makes none.
fn values_between(start: &Column, end: &Column, units: usize, step: Step) -> (u64, u64) {
    let (starts, ends, shortest) = match step {
        Step::Whole(by) => (
            readings(start, &DataType::Int128, 1),
            readings(end, &DataType::Int128, 1),
            i128::from(by),
        ),
        Step::Interval {
            interval,
            zoned,
            unit,
        } => {
            let bounds = [start.dtype(), end.dtype()];
            let zoned = zoned || is_zoned(None, bounds);
            // An interval cut to nothing is Polars' to refuse, before it makes a value.
            let tick = tick_of(unit, bounds);
            let shortest = interval.shortest(zoned, tick);
            // Polars cuts the bounds to the unit the range is made in, down, as it cuts the
            // interval, so that a range from 0.9 ms to 10.1 ms in milliseconds is from 0 to 10.
            let cut = |readings: Vec<Option<i128>>| -> Vec<Option<i128>> {
                readings
                    .into_iter()
                    .map(|reading| {
                        reading.map(|moment| moment.div_euclid(tick).saturating_mul(tick))
                    })
                    .collect()
            };
            (
                cut(readings(start, &DataType::Int64, scale_of(start))),
                cut(readings(end, &DataType::Int64, scale_of(end))),
                shortest,
            )
        }
    };
    if shortest == 0 || starts.is_empty() || ends.is_empty() {
        return (0, 0);
    }
    (0..units)
        .map(|at| {
            let (Some(first), Some(last)) = (starts[at % starts.len()], ends[at % ends.len()])
            else {
                return 0;
            };
            let made = match step {
                Step::Whole(_) => whole_values(first, last, shortest),
                Step::Interval { .. } => most_values(first, last, shortest).unwrap_or(0),
            };
            u64::try_from(made).unwrap_or(u64::MAX)
        })
        .fold((0, 0), |(all, most), made| {
            (all.saturating_add(made), most.max(made))
        })
}

/// The nanoseconds in a tick of a bound of moments: a date is a day, a moment of a unit its
/// own, and a time of day nanoseconds.
fn scale_of(column: &Column) -> i128 {
    match column.dtype() {
        DataType::Date => 86_400_000_000_000,
        DataType::Datetime(TimeUnit::Nanoseconds, _) | DataType::Time => 1,
        DataType::Datetime(TimeUnit::Microseconds, _) => 1_000,
        DataType::Datetime(TimeUnit::Milliseconds, _) => 1_000_000,
        _ => 1,
    }
}

/// What a column holds of the physical numbers of a bound, each times `scale`, or none where it
/// holds no number that counts.
fn readings(column: &Column, dtype: &DataType, scale: i128) -> Vec<Option<i128>> {
    let Ok(cast) = column.to_physical_repr().cast(dtype) else {
        return Vec::new();
    };
    (0..cast.len())
        .map(|at| match cast.get(at).ok()? {
            AnyValue::Int128(value) => Some(value * scale),
            AnyValue::Int64(value) => Some(i128::from(value) * scale),
            _ => None,
        })
        .collect()
}

/// The number a literal is, where the expression is one whole number typed in.
fn typed_whole(expression: &Expr) -> Option<i128> {
    let Expr::Literal(value) = expression else {
        return None;
    };
    match value.to_any_value()? {
        AnyValue::Int8(number) => Some(i128::from(number)),
        AnyValue::Int16(number) => Some(i128::from(number)),
        AnyValue::Int32(number) => Some(i128::from(number)),
        AnyValue::Int64(number) => Some(i128::from(number)),
        AnyValue::UInt8(number) => Some(i128::from(number)),
        AnyValue::UInt16(number) => Some(i128::from(number)),
        AnyValue::UInt32(number) => Some(i128::from(number)),
        AnyValue::UInt64(number) => Some(i128::from(number)),
        // A number with no fraction, or a text of a whole number, is the count it says where Polars
        // casts it: a count so written is held to the budget as one written plainly is.
        AnyValue::Float32(number) if number.fract() == 0.0 && number.is_finite() => {
            Some(number as i128)
        }
        AnyValue::Float64(number) if number.fract() == 0.0 && number.is_finite() => {
            Some(number as i128)
        }
        AnyValue::String(text) => text.trim().parse().ok(),
        AnyValue::StringOwned(text) => text.trim().parse().ok(),
        _ => None,
    }
}

/// The error of a check, whose first words say what [`over_budget_of`] reads back.
fn error_of(exceeded: LimitExceeded) -> PolarsError {
    PolarsError::ComputeError(
        format!(
            "{MARKER} [{} {}]: {exceeded}",
            exceeded.limit().made().map_or("bytes", Made::name),
            exceeded.requested()
        )
        .into(),
    )
}

/// What a call was refused for, where `error` is the error of a check, which may be wrapped in the
/// context Polars adds to the error of an expression.
#[must_use]
pub(crate) fn over_budget_of(error: &PolarsError) -> Option<LimitExceeded> {
    match error {
        PolarsError::ComputeError(message) => read(message.as_ref()),
        PolarsError::Context { error, .. }
        | PolarsError::ExprContext { error, .. }
        | PolarsError::Attached { error, .. } => over_budget_of(error),
        _ => None,
    }
}

fn read(message: &str) -> Option<LimitExceeded> {
    let inside = message
        .strip_prefix(MARKER)?
        .strip_prefix(" [")?
        .split_once("]: ")?
        .0;
    let (word, count) = inside.split_once(' ')?;
    Some(LimitExceeded::new(
        Made::from_name(word)?.limit(),
        count.parse().ok()?,
    ))
}

/// The error of a run that gave up waiting for the counters of its plan, as a Polars error that
/// [`engine_error`] reads back as the deadline or the cancellation of the request.
fn wait_ended(error: EngineError) -> PolarsError {
    let which = if error.is_cancelled() {
        "cancelled"
    } else {
        "deadline"
    };
    PolarsError::ComputeError(format!("{MARKER} wait [{which}]").into())
}

/// What a run that gave up waiting was refused for, where `error` is its error.
pub(crate) fn wait_ended_by(error: &PolarsError) -> Option<EngineError> {
    let PolarsError::ComputeError(message) = error else {
        return None;
    };
    match message
        .as_ref()
        .strip_prefix(MARKER)?
        .strip_prefix(" wait [")?
    {
        "cancelled]" => Some(EngineError::cancelled("engine request")),
        "deadline]" => Some(EngineError::deadline_exceeded("engine request")),
        _ => None,
    }
}

/// The error a run is refused with where `error` is the error of a check, or of a wait that its
/// request ended, and otherwise the diagnostic of Polars, under the context of the operation that
/// collected.
pub(crate) fn engine_error(context: &'static str, error: PolarsError) -> EngineError {
    if let Some(ended) = wait_ended_by(&error) {
        return ended;
    }
    match over_budget_of(&error) {
        Some(exceeded) => EngineError::limit_exceeded(exceeded),
        None => EngineError::with_backend(context, error),
    }
}

#[cfg(test)]
mod tests {
    use dageist_engine_contract::limits::{
        Limit, MAX_MADE_VALUES, MAX_SPLIT_FIELDS, MAX_WORKING_ROWS, MAX_WORKING_ROWS_BYTES,
    };
    use polars::prelude::{NamedFrom, Series};

    fn interval(text: &str) -> Interval {
        Interval::of(&Duration::try_parse(text).expect("a duration"))
    }

    const US: i128 = 1_000;
    const MS: i128 = 1_000_000;

    #[test]
    fn the_nanoseconds_of_an_interval_are_cut_to_the_unit_the_range_is_made_in() {
        // 1500 nanoseconds in microseconds is one microsecond: Polars divides whole.
        assert_eq!(interval("1500ns").shortest(false, US), US);
        assert_eq!(interval("1999ns").shortest(false, US), US);
        assert_eq!(interval("2500ns").shortest(false, US), 2 * US);
        assert_eq!(interval("1500us").shortest(false, MS), MS);
        assert_eq!(interval("2999us").shortest(false, MS), 2 * MS);
        // Where the unit is nanoseconds nothing is cut.
        assert_eq!(interval("1500ns").shortest(false, 1), 1_500);
        // An interval below a tick steps by nothing, which Polars refuses.
        assert_eq!(interval("999ns").shortest(false, US), 0);
        assert_eq!(interval("500us").shortest(false, MS), 0);
    }

    #[test]
    fn a_month_is_twenty_eight_days_and_a_day_in_a_zone_twenty_three_hours() {
        const HOUR: i128 = 3_600_000_000_000;
        assert_eq!(interval("1mo").shortest(false, US), 28 * 24 * HOUR);
        assert_eq!(interval("1d").shortest(false, US), 24 * HOUR);
        assert_eq!(interval("1d").shortest(true, US), 23 * HOUR);
        assert_eq!(interval("1w").shortest(false, US), 7 * 24 * HOUR);
        assert_eq!(interval("1w").shortest(true, US), 7 * 23 * HOUR);
        // The parts that are no whole tick are cut, and the rest stays.
        assert_eq!(interval("1d1500ns").shortest(false, US), 24 * HOUR + US);
    }

    #[test]
    fn the_unit_of_a_range_is_the_one_given_or_the_finest_of_its_bounds() {
        let ms = DataType::Datetime(TimeUnit::Milliseconds, None);
        let us = DataType::Datetime(TimeUnit::Microseconds, None);
        assert_eq!(tick_of(Some(TimeUnit::Nanoseconds), [&ms]), 1);
        assert_eq!(tick_of(None, [&ms]), MS);
        assert_eq!(tick_of(None, [&ms, &us]), US);
        // Dates are made in microseconds.
        assert_eq!(tick_of(None, [&DataType::Date, &DataType::Date]), US);
    }

    use super::*;

    /// Collects a plan within a minute, as a request does.
    fn collect(frame: LazyFrame) -> PolarsResult<DataFrame> {
        super::collect(
            frame,
            &RequestContext::within(std::time::Duration::from_secs(60)),
        )
    }

    /// The plan that pads each of `rows` texts to `length` characters, as a document builds it, the
    /// length typed in or held by the column `n`.
    fn padding(rows: usize, length: i64, zeros: bool, by_rows: bool) -> LazyFrame {
        use crate::catalog::{Argument, Arguments, Build, builder};
        use polars::prelude::{IntoLazy, col, df, lit};

        let id = if zeros {
            "Expr.str.zfill"
        } else {
            "Expr.str.pad_start"
        };
        let entry = dageist_catalog::entry(id).expect("an entry");
        let arguments = Arguments::for_entry(
            entry,
            [(
                "length",
                Argument::Expression(if by_rows { col("n") } else { lit(length) }),
            )],
        )
        .expect("a length");
        let Some(Build::Expression(build)) = builder(&entry.id()) else {
            panic!("a method");
        };
        df!("s" => vec!["a"; rows], "n" => vec![length; rows])
            .expect("a table")
            .lazy()
            .select([build(col("s"), &arguments).expect("a padding")])
    }

    /// A plan of a thing that makes no value but charges each of `bytes` to one counter of its own
    /// where it runs, one after the other, the `pause` before each, as the checks of a call do:
    /// what a call makes in a run, without Polars making it.
    fn charging_in_steps(bytes: &[u64], pause: std::time::Duration) -> LazyFrame {
        use polars::prelude::{IntoLazy, col, df};

        let (total, name) = Total::named();
        let bytes = bytes.to_vec();
        let charge = col("n").map_many(
            move |columns: &mut [Column]| {
                for bytes in &bytes {
                    std::thread::sleep(pause);
                    total.charge(Made::Bytes, *bytes)?;
                }
                Ok(std::mem::take(&mut columns[0]))
            },
            &[name],
            |_, fields| passed(&fields[0]),
        );
        df!("n" => [1_i64])
            .expect("a table")
            .lazy()
            .select([charge])
    }

    /// The same, which sends on `started` where its call is begun and holds the counters, so that a
    /// test waits for that and not for a time.
    fn charging_after_signalling(
        started: std::sync::mpsc::Sender<()>,
        bytes: &[u64],
        pause: std::time::Duration,
    ) -> LazyFrame {
        use polars::prelude::{IntoLazy, col, df};

        let (total, name) = Total::named();
        let started = Mutex::new(started);
        let bytes = bytes.to_vec();
        let charge = col("n").map_many(
            move |columns: &mut [Column]| {
                started
                    .lock()
                    .expect("no thread panicked with the sender")
                    .send(())
                    .ok();
                for bytes in &bytes {
                    std::thread::sleep(pause);
                    total.charge(Made::Bytes, *bytes)?;
                }
                Ok(std::mem::take(&mut columns[0]))
            },
            &[name],
            |_, fields| passed(&fields[0]),
        );
        df!("n" => [1_i64])
            .expect("a table")
            .lazy()
            .select([charge])
    }

    fn charging(bytes: &[u64]) -> LazyFrame {
        charging_in_steps(bytes, std::time::Duration::ZERO)
    }

    /// The results of collecting one plan twice, the second `stagger` after the first starts, each
    /// on a thread of its own.
    fn collected_at_once(
        frame: &LazyFrame,
        stagger: std::time::Duration,
    ) -> [PolarsResult<DataFrame>; 2] {
        std::thread::scope(|scope| {
            let first = scope.spawn(|| collect(frame.clone()));
            std::thread::sleep(stagger);
            let second = scope.spawn(|| collect(frame.clone()));
            [
                first.join().expect("a collect that ends"),
                second.join().expect("a collect that ends"),
            ]
        })
    }

    const MEBIBYTE: u64 = 1024 * 1024;

    fn texts(rows: usize) -> Column {
        Series::new("s".into(), vec!["a"; rows]).into()
    }

    #[test]
    fn a_padding_counts_each_text_and_the_fill_it_is_asked_for_beside_it() {
        let texts: Column = Series::new("s".into(), ["a", "bb", "ccc"]).into();
        // What is counted of the payload: the texts and the fills twice over, the longest rows, as
        // many as the pool has threads, two and a half times over besides, sixty-four bytes for
        // each row, the longest texts, as many as the pool has threads, twenty times over, and the
        // fixed cost of a call.
        let counted = |payload: u64, longest: u64, rows: u64, kept: u64| {
            payload * PADDED_TIMES_TEN / 10
                + longest * PADDED_THREADS_TIMES_TEN / 10
                + rows * PADDED_ROW_BYTES
                + kept * LONGEST_TEXT_TIMES
                + PADDED_BASE_BYTES
        };
        // Each text is kept and each length is filled, whether the text is shorter or not.
        assert_eq!(
            padded_bytes(&texts, &[10], 1, 8),
            counted(11 + 12 + 13, 11 + 12 + 13, 3, 1 + 2 + 3)
        );
        assert_eq!(
            padded_bytes(&texts, &[10, 0, 2], 1, 8),
            counted(11 + 2 + 5, 11 + 2 + 5, 3, 1 + 2 + 3)
        );
        // A fill of four bytes is four times as many.
        assert_eq!(
            padded_bytes(&texts, &[10], 4, 8),
            counted(41 + 42 + 43, 41 + 42 + 43, 3, 1 + 2 + 3)
        );
        // Only the longest rows and texts, as many as the pool has threads, are counted once more.
        assert_eq!(
            padded_bytes(&texts, &[10], 1, 2),
            counted(36, 12 + 13, 3, 2 + 3)
        );
        assert_eq!(padded_bytes(&texts, &[10], 1, 1), counted(36, 13, 3, 3));
        // A null text is a row of the fill alone, which Polars makes room for, and no length
        // makes none.
        let nulls: Column = Series::new("s".into(), [Some("a"), None]).into();
        assert_eq!(
            padded_bytes(&nulls, &[3], 1, 8),
            counted(4 + 3, 4 + 3, 2, 1)
        );
        assert_eq!(padded_bytes(&texts, &[], 1, 8), 0);
        let no_rows: Column = Series::new("s".into(), Vec::<&str>::new()).into();
        assert_eq!(padded_bytes(&no_rows, &[3], 1, 8), 0);
        // A long text takes the same terms, and no cost beside them.
        let long: Column = Series::new("s".into(), ["a".repeat(1 << 20)]).into();
        assert_eq!(
            padded_bytes(&long, &[10], 1, 8),
            counted((1 << 20) + 10, (1 << 20) + 10, 1, 1 << 20)
        );
        // The count stops where the total has passed the budget.
        let many: Column = Series::new("s".into(), vec!["a"; 1000]).into();
        assert!(padded_bytes(&many, &[1_000_000], 1, 8) > Made::Bytes.limit().maximum());
    }

    #[test]
    fn a_short_padding_over_the_working_rows_is_taken_and_a_long_one_over_many_rows_is_refused() {
        let working = texts(MAX_WORKING_ROWS);
        // zfill(12) over a hundred thousand rows is 1.3 megabytes, though 1.2 million characters,
        // and counts for about a seventh of what a set of working rows holds.
        let short = padded_bytes(&working, &[12], 1, 8);
        assert!(short < MAX_WORKING_ROWS_BYTES as u64 / 6, "{short}");
        assert!(Total::default().charge(Made::Bytes, short).is_ok());
        // A million characters over ten thousand rows is ten gigabytes, counted from the
        // arguments and never made.
        let long = padded_bytes(&texts(10_000), &[1_000_000], 1, 8);
        assert!(long > MAX_WORKING_ROWS_BYTES as u64);
        let error = Total::default()
            .charge(Made::Bytes, long)
            .expect_err("more than a set of working rows holds");
        let exceeded = over_budget_of(&error).expect("the error of a check");
        assert_eq!(exceeded.limit(), Limit::MadeBytes);
        assert_eq!(exceeded.requested(), long);
    }

    #[test]
    fn what_a_call_makes_in_all_is_taken_at_the_bytes_of_working_rows_and_refused_one_byte_past() {
        let most = Made::Bytes.limit().maximum();
        assert_eq!(most, MAX_WORKING_ROWS_BYTES as u64);
        let total = Total::default();
        assert!(total.charge(Made::Bytes, most - 1).is_ok());
        assert!(total.charge(Made::Bytes, 1).is_ok());
        let error = total.charge(Made::Bytes, 1).expect_err("one past");
        assert_eq!(
            over_budget_of(&error),
            Some(LimitExceeded::new(Limit::MadeBytes, most + 1))
        );
    }

    #[test]
    fn a_split_counts_a_view_for_each_field_of_each_row_the_cut_text_and_each_fields_name() {
        let rows: Column = Series::new("s".into(), ["a,b", "c"]).into();
        // Two rows of three fields, four bytes of text cut and as many given, two rows and the cost
        // of a call.
        assert_eq!(
            split_bytes(&rows, 3, 8),
            3 * (2 * FIELD_ROW_BYTES + 2 * CELL_BYTES)
                + 4 * CUT_TIMES_TEN / 10
                + 4 * LONGEST_TEXT_TIMES
                + 2 * SPLIT_ROW_BYTES
                + SPLIT_BASE_BYTES
        );
        // Only the longest texts, as many as the pool has threads, are counted at the longest.
        assert_eq!(
            split_bytes(&rows, 3, 8) - split_bytes(&rows, 3, 1),
            LONGEST_TEXT_TIMES
        );
        // A struct of no rows takes no cell, and the fields of its own cost nothing without a row.
        assert_eq!(split_bytes(&texts(0), 3, 8), 0);
        // A long text takes the same terms, and no cost beside them.
        let big: Column = Series::new("s".into(), ["a".repeat(1 << 20)]).into();
        assert_eq!(
            split_bytes(&big, 1, 8),
            FIELD_ROW_BYTES
                + CELL_BYTES
                + (1 << 20) * CUT_TIMES_TEN / 10
                + (1 << 20) * LONGEST_TEXT_TIMES
                + SPLIT_ROW_BYTES
                + SPLIT_BASE_BYTES
        );
    }

    #[test]
    fn what_a_field_of_a_split_costs_stops_growing_where_the_rows_are_as_many_as_the_threads() {
        // One row of a field costs what a row does, and the rows from the fourth on cost more
        // than eight threads do, which the pool of sixteen and thirty-two threads grow to.
        let cells = |rows: u64| CELL_BYTES * rows;
        assert_eq!(fields_bytes(1, 8), FIELD_ROW_BYTES + cells(1));
        assert_eq!(fields_bytes(1, 32), FIELD_ROW_BYTES + cells(1));
        assert_eq!(fields_bytes(100, 8), 15 * 1024 + cells(100));
        assert_eq!(fields_bytes(100, 16), 23 * 1024 + cells(100));
        assert_eq!(fields_bytes(100, 32), 39 * 1024 + cells(100));
        assert_eq!(fields_bytes(100_000, 32), 39 * 1024 + cells(100_000));
        // The pool is never counted as smaller than eight threads, and is the pool Polars runs on.
        assert!(pool_threads() >= MIN_POOL_THREADS);
        assert!(pool_threads() >= polars_core::runtime::THREAD_POOL.current_num_threads() as u64);
    }

    #[test]
    fn a_value_is_counted_by_its_dtype_at_eight_bytes_at_the_least() {
        let column = |series: Series| Column::from(series);
        assert_eq!(value_width(&column(Series::new("v".into(), [1_i8]))), 8);
        assert_eq!(value_width(&column(Series::new("v".into(), [1_i64]))), 8);
        assert_eq!(value_width(&column(Series::new("v".into(), [1.5_f64]))), 8);
        assert_eq!(value_width(&column(Series::new("v".into(), [1_i128]))), 16);
        // A text is a view and the bytes of its longest value.
        assert_eq!(
            value_width(&column(Series::new("v".into(), ["ab", "cdefghij"]))),
            16 + 8
        );
        assert_eq!(range_width(&DataType::Int128), 16);
        assert_eq!(range_width(&DataType::Int8), 8);
    }

    #[test]
    fn a_padding_the_rows_make_too_long_is_refused_before_the_text_is_made() {
        // Four texts padded to two million characters: one text is more than a text may be.
        let error = collect(padding(4, 2_000_000, false, true))
            .expect_err("a length past the most one text holds");
        let exceeded = over_budget_of(&error).expect("the error of a check");
        assert_eq!(exceeded.limit(), Limit::MadeCharacters);
        assert_eq!(exceeded.requested(), 2_000_000);
    }

    #[test]
    fn a_padding_within_the_budget_is_made() {
        assert_eq!(
            collect(padding(4, 20_000, false, false))
                .expect("under the budget")
                .height(),
            4
        );
    }

    /// The plan that splits each of `rows` texts of three bytes into `fields` fields, as a document
    /// builds it.
    fn splitting(rows: usize, fields: usize) -> LazyFrame {
        use polars::prelude::{IntoLazy, col, df, lit};

        df!("s" => vec!["a,b"; rows])
            .expect("a table")
            .lazy()
            .select([split(col("s"), fields as u64)
                .str()
                .splitn(lit(","), fields)])
    }

    #[test]
    fn a_padding_is_counted_for_the_table_however_polars_cuts_its_rows_into_batches() {
        // Polars evaluates the rows of a table in as many chunks as its pool has threads, and a
        // chunk's longest rows are not counted again: the longest padding of a thousand rows that
        // counts under the budget as one table, on the pool the machine has, is taken.
        let rows = 1000;
        let table: Column = Series::new("s".into(), vec!["a"; rows]).into();
        let fits = |length: u64| {
            padded_bytes(&table, &[length], 1, pool_threads()) <= Made::Bytes.limit().maximum()
        };
        let (mut low, mut high) = (1_u64, MAX_MADE_VALUES);
        while low < high {
            let middle = low + (high - low).div_ceil(2);
            if fits(middle) {
                low = middle;
            } else {
                high = middle - 1;
            }
        }
        let length = low;
        assert!(fits(length) && !fits(length + 1), "{length}");
        let padded = collect(padding(rows, length as i64, false, false)).expect("under the budget");
        assert_eq!(padded.height(), rows);
    }

    #[test]
    fn a_split_is_counted_for_the_table_however_polars_cuts_its_rows_into_batches() {
        // The most fields of a thousand rows that count under the budget as one table are taken.
        let rows = 1000;
        let table: Column = Series::new("s".into(), vec!["a,b"; rows]).into();
        let fields = (1..=MAX_SPLIT_FIELDS)
            .take_while(|fields| {
                split_bytes(&table, *fields, pool_threads()) <= Made::Bytes.limit().maximum()
            })
            .last()
            .expect("a split that is counted under the budget");
        let split = collect(splitting(rows, fields as usize)).expect("under the budget");
        assert_eq!(split.height(), rows);
    }

    #[test]
    fn a_plan_collected_twice_starts_each_run_with_nothing_made() {
        // A hundred mebibytes is under the budget, and twice it is over: the second run of the
        // same plan would be refused if it carried what the first made.
        let frame = charging(&[100 * MEBIBYTE]);
        assert!(collect(frame.clone()).is_ok());
        assert!(collect(frame.clone()).is_ok());
        // Two of a hundred mebibytes in one run are more than the budget.
        let error = collect(charging(&[100 * MEBIBYTE, 100 * MEBIBYTE]))
            .expect_err("more in all than the budget");
        let exceeded = over_budget_of(&error).expect("the error of a check");
        assert_eq!(exceeded.limit(), Limit::MadeBytes);
    }

    // The two tests below let the runs overlap by pauses inside the call, the elapsed time being what
    // makes them overlap: a run that has begun is half way when the other begins.

    #[test]
    fn a_plan_collected_at_once_by_two_threads_holds_each_run_to_its_own_total() {
        use std::time::Duration;
        // A hundred mebibytes is under the budget for a run, and two hundred are over it: where the
        // two runs share a count, the second is refused for what the first made.
        let frame = charging_in_steps(&[100 * MEBIBYTE], Duration::from_millis(200));
        for result in collected_at_once(&frame, Duration::from_millis(50)) {
            assert!(result.is_ok(), "a run of its own: {result:?}");
        }
    }

    #[test]
    fn a_run_that_makes_more_than_the_budget_is_refused_whatever_another_run_of_its_plan_does() {
        use std::time::Duration;
        // Each run makes two hundred mebibytes in all, in two steps. The second run begins between the
        // first run's steps: if it started the count again, the first would be taken for a hundred.
        let frame = charging_in_steps(
            &[100 * MEBIBYTE, 100 * MEBIBYTE],
            Duration::from_millis(200),
        );
        for result in collected_at_once(&frame, Duration::from_millis(300)) {
            let error = result.expect_err("more in all than the budget");
            let exceeded = over_budget_of(&error).expect("the error of a check");
            assert_eq!(exceeded.limit(), Limit::MadeBytes);
        }
    }

    #[test]
    fn a_plan_that_holds_another_runs_after_it_where_both_are_collected_at_once() {
        use polars::prelude::col;
        use std::time::Duration;
        // The plan of a node that reads another node's plan shares its counters with it: the two
        // runs wait for each other in turn and neither is refused for what the other made.
        let inner = charging_in_steps(&[100 * MEBIBYTE], Duration::from_millis(100));
        let outer = inner.clone().select([col("n")]);
        let results = std::thread::scope(|scope| {
            let first = scope.spawn(|| collect(inner.clone()));
            let second = scope.spawn(|| collect(outer.clone()));
            [first.join().expect("a run"), second.join().expect("a run")]
        });
        for result in results {
            assert!(result.is_ok(), "a run of its own: {result:?}");
        }
    }

    #[test]
    fn two_plans_collected_apart_do_not_start_each_others_counters_again() {
        let first = charging(&[100 * MEBIBYTE]);
        let other = charging(&[MEBIBYTE]);
        assert!(collect(first.clone()).is_ok());
        assert!(collect(other).is_ok());
        assert!(collect(first).is_ok());
    }

    #[test]
    fn a_zfill_is_held_to_the_width_polars_writes_zeros_by_whatever_the_rows_hold() {
        let error = collect(padding(1, 70_000, true, true)).expect_err("a width Polars panics on");
        let exceeded = over_budget_of(&error).expect("the error of a check");
        assert_eq!(exceeded.limit(), Made::Zeros.limit());
    }

    #[test]
    fn the_error_of_a_check_is_read_back_as_what_the_call_made_through_the_context_polars_adds() {
        for over in [
            LimitExceeded::new(Limit::MadeValues, 5_000_000),
            LimitExceeded::new(Limit::MadeZeros, 70_000),
            LimitExceeded::new(Limit::MadeFields, 2_000_001),
            LimitExceeded::new(Limit::MadeCharacters, 1_000_001),
            LimitExceeded::new(Limit::MadeBytes, 10_000_000_000),
        ] {
            let error = error_of(over);
            assert_eq!(over_budget_of(&error), Some(over));
            let wrapped = PolarsError::Context {
                error: Box::new(error),
                msg: "while evaluating".into(),
            };
            assert_eq!(over_budget_of(&wrapped), Some(over));
        }
        assert_eq!(
            over_budget_of(&PolarsError::ComputeError("something else".into())),
            None
        );
    }

    #[test]
    fn a_range_of_whole_numbers_counts_its_steps_up_and_down_and_none_the_wrong_way() {
        assert_eq!(whole_values(0, 10, 2), 5);
        assert_eq!(whole_values(10, 0, -3), 4);
        assert_eq!(whole_values(10, 0, 1), 0);
        assert_eq!(whole_values(0, 10, -1), 0);
        assert_eq!(
            whole_values(i128::from(i64::MIN), i128::from(i64::MAX), 1),
            (1 << 64) - 1
        );
    }

    #[test]
    fn a_range_of_moments_makes_at_most_one_more_than_its_width_in_the_shortest_step() {
        assert_eq!(most_values(0, 999_998, 1), Some(999_999));
        assert_eq!(most_values(0, 999_999, 1), Some(1_000_000));
        assert_eq!(most_values(0, 1_000_000, 1), Some(1_000_001));
        assert_eq!(most_values(5, 5, 7), Some(1));
        assert_eq!(most_values(5, 4, 1), None);
        assert!(most_values(i128::from(i64::MIN), i128::from(i64::MAX), 1).is_some());
    }

    /// What collecting a plan gives, as the text of its rows with their dtypes and values, in the
    /// order of their values where a group or a pivot makes the order, or the first line of what
    /// Polars said.
    fn outcome(result: PolarsResult<DataFrame>) -> Result<String, String> {
        result
            .map(|rows| {
                let names: Vec<String> = rows
                    .get_column_names()
                    .iter()
                    .map(ToString::to_string)
                    .collect();
                rows.sort(names, polars::prelude::SortMultipleOptions::default())
                    .unwrap_or(rows)
                    .to_string()
            })
            .map_err(|error| {
                error
                    .to_string()
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .to_owned()
            })
    }

    /// The plan that pivots a table of `rows` rows with `aggregate` standing as the pivot's
    /// aggregate, which Polars evaluates for each group, however many there are.
    fn pivoted(aggregate: Expr, rows: usize) -> LazyFrame {
        use polars::frame::PivotColumnNaming;
        use polars::prelude::{IntoLazy, cols, df};

        // Rows of two columns and three keys, so that the aggregate is made for several groups.
        df!(
            "g" => (0..rows).map(|at| ["x", "y"][at % 2]).collect::<Vec<_>>(),
            "k" => (0..rows).map(|at| (at / 2) as i64).collect::<Vec<_>>(),
            "a" => vec![2_i64; rows]
        )
        .expect("a table")
        .lazy()
        .pivot(
            cols(["g"]),
            Arc::new(df!("g" => ["x", "y"]).expect("a table")),
            cols(["k"]),
            cols(["a"]),
            aggregate,
            false,
            "_".into(),
            PivotColumnNaming::Auto,
        )
    }

    /// The expression a builder makes of `arguments`, which are expressions.
    fn built(id: &str, arguments: Vec<(&str, Expr)>) -> Expr {
        use crate::catalog::{Argument, Arguments, Build, builder};

        let entry = dageist_catalog::entry(id).expect("an entry");
        let arguments = Arguments::for_entry(
            entry,
            arguments
                .into_iter()
                .map(|(name, expression)| (name, Argument::Expression(expression))),
        )
        .expect("arguments");
        let Some(Build::Function(build)) = builder(&entry.id()) else {
            panic!("{id} makes an expression of its arguments");
        };
        build(&arguments).expect("a call")
    }

    #[test]
    fn a_call_in_a_pivots_aggregate_gives_what_polars_gives_of_an_empty_table_and_of_rows() {
        use polars::lazy::dsl::{date_range, time_range};
        use polars::prelude::{
            ClosedInterval, ClosedWindow, Duration, datetime_range, int_range, linear_space, lit,
            repeat,
        };

        let day = |number: i32| lit(number).cast(DataType::Date);
        let moment =
            |number: i64| lit(number).cast(DataType::Datetime(TimeUnit::Microseconds, None));
        let time = |number: i64| lit(number).cast(DataType::Time);
        let cases: Vec<(&str, Expr, Expr)> = vec![
            (
                "polars.repeat",
                built("polars.repeat", vec![("value", lit(1)), ("n", lit(2))]),
                repeat(lit(1), lit(2)),
            ),
            (
                "polars.int_range",
                built("polars.int_range", vec![("start", lit(0)), ("end", lit(2))]),
                int_range(lit(0), lit(2), 1, DataType::Int64),
            ),
            (
                "polars.linear_space",
                built(
                    "polars.linear_space",
                    vec![("start", lit(0)), ("end", lit(1)), ("num_samples", lit(2))],
                ),
                linear_space(lit(0), lit(1), lit(2), ClosedInterval::Both),
            ),
            (
                "polars.date_range",
                built(
                    "polars.date_range",
                    vec![("start", day(19_000)), ("end", day(19_002))],
                ),
                date_range(
                    Some(day(19_000)),
                    Some(day(19_002)),
                    Some(Duration::parse("1d")),
                    None,
                    ClosedWindow::Both,
                )
                .expect("a date range"),
            ),
            (
                "polars.datetime_range",
                built(
                    "polars.datetime_range",
                    vec![("start", moment(0)), ("end", moment(86_400_000_000 * 2))],
                ),
                datetime_range(
                    Some(moment(0)),
                    Some(moment(86_400_000_000 * 2)),
                    Some(Duration::parse("1d")),
                    None,
                    ClosedWindow::Both,
                    None,
                    None,
                )
                .expect("a datetime range"),
            ),
            (
                "polars.time_range",
                built(
                    "polars.time_range",
                    vec![("start", time(0)), ("end", time(7_200_000_000_000))],
                ),
                time_range(
                    time(0),
                    time(7_200_000_000_000),
                    Duration::parse("1h"),
                    ClosedWindow::Both,
                ),
            ),
        ];
        let mut found = Vec::new();
        for (id, checked, native) in cases {
            for rows in [0, 3, 6] {
                let ours = outcome(collect(pivoted(checked.clone().first(), rows)));
                let polars = outcome(pivoted(native.clone().first(), rows).collect());
                if ours != polars {
                    found.push(format!(
                        "{id} over {rows} rows: {ours:?}, Polars gives {polars:?}"
                    ));
                }
            }
        }
        assert!(found.is_empty(), "{}", found.join("\n"));
    }

    /// The counts a call is given, as the tables give them: a number of each dtype, which is a
    /// literal of it, one below nothing and a null.
    fn counts() -> Vec<(String, Expr)> {
        use polars::prelude::{NULL, lit};

        let mut counts: Vec<(String, Expr)> = [
            DataType::Boolean,
            DataType::Int8,
            DataType::Int16,
            DataType::Int32,
            DataType::Int64,
            DataType::Int128,
            DataType::UInt8,
            DataType::UInt16,
            DataType::UInt32,
            DataType::UInt64,
            DataType::Float32,
            DataType::Float64,
            DataType::String,
            DataType::Date,
            DataType::Datetime(TimeUnit::Microseconds, None),
            DataType::Duration(TimeUnit::Microseconds),
            DataType::Time,
            DataType::Decimal(10, 2),
        ]
        .into_iter()
        .map(|dtype| (dtype.to_string(), lit(2_i64).cast(dtype)))
        .collect();
        counts.push(("a count below nothing".to_owned(), lit(-1_i64)));
        counts.push(("a null count".to_owned(), lit(NULL).cast(DataType::Int64)));
        counts
    }

    #[test]
    fn a_count_of_a_dtype_is_taken_or_refused_as_polars_takes_or_refuses_it_in_words_of_its_own() {
        use polars::prelude::{ClosedInterval, IntoLazy, df, linear_space, lit, repeat};

        let frame = df!("x" => [1_i64]).expect("a table");
        let mut found = Vec::new();
        for (name, count) in counts() {
            let checked = [
                (
                    "repeat",
                    built(
                        "polars.repeat",
                        vec![("value", lit(1)), ("n", count.clone())],
                    ),
                    repeat(lit(1), count.clone()),
                ),
                (
                    "linear_space",
                    built(
                        "polars.linear_space",
                        vec![
                            ("start", lit(0)),
                            ("end", lit(1)),
                            ("num_samples", count.clone()),
                        ],
                    ),
                    linear_space(lit(0), lit(1), count.clone(), ClosedInterval::Both),
                ),
            ];
            for (call, checked, native) in checked {
                let ours = outcome(collect(frame.clone().lazy().select([checked])));
                // Polars panics on a count that is null or below nothing where it is no literal,
                // which ends the process: what the engine says there is its own refusal.
                let polars = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    outcome(frame.clone().lazy().select([native]).collect())
                }));
                let agrees = match &polars {
                    Ok(polars) => ours == *polars,
                    Err(_) => ours.is_err(),
                };
                if !agrees {
                    found.push(format!(
                        "{call} of {name}: {ours:?}, Polars gives {polars:?}"
                    ));
                }
            }
        }
        assert!(found.is_empty(), "{}", found.join("\n"));
    }

    #[test]
    fn a_count_typed_in_past_what_a_u64_holds_is_refused_as_the_largest_there_is() {
        use polars::prelude::lit;

        for count in [lit(1e30_f64), lit(f64::MAX), lit(u64::MAX)] {
            let error = counted("n", count, None).expect_err("past the budget");
            let BuildError::OverBudget { exceeded, .. } = error else {
                panic!("a refusal of the budget: {error:?}");
            };
            assert_eq!(exceeded.limit(), Limit::MadeValues);
        }
    }

    /// The expression a method builds of `receiver` and `arguments`.
    fn built_on(
        id: &str,
        receiver: Expr,
        arguments: Vec<(&str, crate::catalog::Argument)>,
    ) -> Expr {
        use crate::catalog::{Arguments, Build, builder};

        let entry = dageist_catalog::entry(id).expect("an entry");
        let arguments = Arguments::for_entry(entry, arguments).expect("arguments");
        let Some(Build::Expression(build)) = builder(&entry.id()) else {
            panic!("{id} is a method");
        };
        build(receiver, &arguments).expect("a call")
    }

    #[test]
    fn a_literal_text_padded_or_split_gives_what_polars_gives_of_no_group_and_of_groups() {
        use crate::catalog::Argument;
        use polars::prelude::{IntoLazy, col, df, len, lit};

        let literal = || lit("a,b");
        let cases: Vec<(&str, Expr, Expr)> = vec![
            (
                "pad_start",
                built_on(
                    "Expr.str.pad_start",
                    literal(),
                    vec![("length", Argument::Expression(lit(5)))],
                ),
                literal().str().pad_start(lit(5), ' '),
            ),
            (
                "zfill",
                built_on(
                    "Expr.str.zfill",
                    literal(),
                    vec![("length", Argument::Expression(lit(5)))],
                ),
                literal().str().zfill(lit(5)),
            ),
            (
                "splitn",
                built_on(
                    "Expr.str.splitn",
                    literal(),
                    vec![
                        ("by", Argument::Expression(lit(","))),
                        ("n", Argument::Integer(2)),
                    ],
                ),
                literal().str().splitn(lit(","), 2),
            ),
        ];
        let mut found = Vec::new();
        for (id, checked, native) in cases {
            for rows in [0, 3, 6] {
                let table = || {
                    df!("k" => vec![1_i64; rows], "g" => vec!["x"; rows], "a" => vec![2_i64; rows])
                        .expect("a table")
                        .lazy()
                };
                let by = |aggregate: Expr| table().group_by([col("k")]).agg([aggregate.first()]);
                for (place, ours, polars) in [
                    (
                        "an aggregate",
                        outcome(collect(by(checked.clone()))),
                        outcome(by(native.clone()).collect()),
                    ),
                    (
                        "a pivot",
                        outcome(collect(pivoted(checked.clone().first(), rows))),
                        outcome(pivoted(native.clone().first(), rows).collect()),
                    ),
                    (
                        "a select",
                        outcome(collect(table().select([checked.clone().first(), len()]))),
                        outcome(table().select([native.clone().first(), len()]).collect()),
                    ),
                ] {
                    if ours != polars {
                        found.push(format!(
                            "{id} in {place} over {rows} rows: {ours:?}, Polars gives {polars:?}"
                        ));
                    }
                }
            }
        }
        assert!(found.is_empty(), "{}", found.join("\n"));
    }

    #[test]
    fn bounds_finer_than_the_unit_are_cut_to_it_before_a_range_is_counted_as_polars_does() {
        use polars::prelude::{NamedFrom, Series};

        let moment = |name: &str, microseconds: i64, unit: TimeUnit| -> Column {
            Series::new(name.into(), [microseconds])
                .cast(&DataType::Datetime(unit, None))
                .expect("a moment")
                .into()
        };
        let step = |unit| Step::Interval {
            interval: Interval::of(&Duration::parse("1ms")),
            zoned: false,
            unit: Some(unit),
        };
        // Polars cuts 0.9 ms and 10.1 ms to 0 and 10 ms, and makes the eleven milliseconds between.
        let (made, most) = values_between(
            &moment("a", 900, TimeUnit::Microseconds),
            &moment("b", 10_100, TimeUnit::Microseconds),
            1,
            step(TimeUnit::Milliseconds),
        );
        assert_eq!((made, most), (11, 11));
        // Bounds that are whole milliseconds, and a unit that is the bounds' own, are counted as ever.
        let (made, _) = values_between(
            &moment("a", 1_000, TimeUnit::Microseconds),
            &moment("b", 10_000, TimeUnit::Microseconds),
            1,
            step(TimeUnit::Milliseconds),
        );
        assert_eq!(made, 10);
        let (made, _) = values_between(
            &moment("a", 900, TimeUnit::Microseconds),
            &moment("b", 10_100, TimeUnit::Microseconds),
            1,
            step(TimeUnit::Microseconds),
        );
        assert_eq!(made, 10);
        // A bound before 1970 is cut down, as Polars floors it.
        let (made, _) = values_between(
            &moment("a", -100, TimeUnit::Microseconds),
            &moment("b", 1_100, TimeUnit::Microseconds),
            1,
            step(TimeUnit::Milliseconds),
        );
        assert_eq!(made, 3);
    }

    /// What Python Polars 2.2.0 takes of resident memory to make `str.splitn(",", fields)` of `rows`
    /// rows of a text of `text` bytes, on a pool of `threads` threads (`POLARS_MAX_THREADS`, 8 of
    /// them where it is not set on the machine measured on, and 16 and 32 as a stand-in for a larger
    /// pool, never above 32): the greater of two measures, each of a process of its own for each
    /// point. A is the peak resident set (`ru_maxrss`) of a fresh process that makes the table and
    /// collects the call once, less that of a process that collects a call of one field of one
    /// row. C is the growth of that peak over the `collect()`, with no warm-up, less the growth of
    /// the same trivial collect. The bytes of each point were worked out first and kept under about
    /// 70 MB as counted. The points measured before these, whose bytes the bound refuses now, are
    /// of a warm-up method and are kept as they were measured.
    ///
    /// The cost of a field is not smooth in the rows: about 1.5 KB for each row up to as many rows as
    /// the pool has threads, where it peaks (11 KB at 8 threads, 19 KB at 16, 31 KB at 32), and a
    /// part of that from there on. Rows of 1 to 16, 20 to 150 and 300 to 10,000 are all here.
    const SPLIT_PEAKS: [(u64, usize, u64, usize, u64); 197] = [
        (8, 1, 1_000, 5, 1_998_848),
        (8, 1, 4_000, 5, 6_963_200),
        (8, 1, 5_000, 5, 8_454_144),
        (8, 1, 16_384, 5, 27_312_128),
        (8, 1, 20_000, 5, 32_768_000),
        (8, 1, 50_000, 5, 89_141_824),
        (8, 1, 100_000, 5, 151_745_088),
        (8, 2, 4_000, 5, 13_500_416),
        (8, 3, 4_000, 5, 18_989_056),
        (8, 3, 20_000, 5, 83_112_512),
        (8, 4, 4_000, 5, 24_756_224),
        (8, 5, 4_000, 5, 30_425_088),
        (8, 5, 8_000, 5, 55_000_000),
        (8, 6, 4_000, 5, 36_012_032),
        (8, 7, 4_000, 5, 41_418_752),
        (8, 7, 8_000, 5, 80_000_000),
        (8, 8, 2_000, 5, 25_083_904),
        (8, 8, 4_000, 5, 47_136_768),
        (8, 8, 6_000, 5, 59_162_624),
        (8, 8, 8_000, 5, 89_500_000),
        (8, 9, 4_000, 5, 27_246_592),
        (8, 10, 4_000, 5, 26_509_312),
        (8, 12, 4_000, 5, 31_129_600),
        (8, 16, 2, 600_000, 26_148_864),
        (8, 16, 4_000, 5, 40_452_096),
        (8, 20, 2, 1_000_000, 39_321_600),
        (8, 20, 2_000, 5, 19_791_872),
        (8, 30, 2_000, 5, 22_380_544),
        (8, 32, 2, 300_000, 28_672_000),
        (8, 50, 2, 400_000, 38_010_880),
        (8, 50, 2_000, 5, 23_642_112),
        (8, 80, 2_000, 5, 23_789_568),
        (8, 100, 2, 200_000, 35_717_120),
        (8, 100, 2_000, 5, 26_624_000),
        (8, 100, 2_900, 5, 34_095_104),
        (8, 100, 5_000, 5, 50_033_216),
        (8, 150, 2_000, 5, 28_639_232),
        (8, 200, 2, 100_000, 36_126_720),
        (8, 300, 1_000, 5, 18_120_704),
        (8, 500, 500, 5, 10_993_664),
        (8, 1_000, 2, 10_000, 28_065_792),
        (8, 1_000, 1_000, 5, 28_672_000),
        (8, 1_000, 2_000, 5, 52_441_664),
        (8, 5_000, 2, 2_000, 27_197_440),
        (8, 10_000, 100, 5, 22_216_704),
        (8, 20_000, 1, 5, 3_670_016),
        (8, 50_000, 1, 5, 5_079_040),
        (8, 100_000, 1, 5, 8_552_448),
        (8, 1, 2, 3_000_000, 47_120_384),
        (8, 1, 4, 8_000_000, 75_104_256),
        (8, 2, 2, 3_000_000, 34_357_248),
        (8, 2, 2, 8_000_000, 32_915_456),
        (8, 3, 2, 5_000_000, 61_030_400),
        (8, 4, 2, 4_000_000, 65_044_480),
        (8, 5, 2, 3_000_000, 61_227_008),
        (8, 6, 2, 1_200_000, 39_354_368),
        (8, 10, 2, 2_000_000, 31_145_984),
        (16, 1, 16_384, 5, 27_262_976),
        (16, 16, 2, 600_000, 42_139_648),
        (16, 32, 2, 300_000, 24_887_296),
        (16, 100, 2_900, 5, 43_253_760),
        (16, 300, 1_000, 5, 25_034_752),
        (16, 1_000, 1_000, 5, 39_452_672),
        (16, 10_000, 100, 5, 23_445_504),
        (16, 20_000, 1, 5, 4_882_432),
        (16, 50_000, 1, 5, 5_537_792),
        (16, 100_000, 1, 5, 8_536_064),
        (16, 1, 2, 3_000_000, 45_907_968),
        (16, 2, 2, 3_000_000, 34_586_624),
        (16, 6, 2, 1_200_000, 39_043_072),
        (32, 1, 16_384, 5, 27_312_128),
        (32, 16, 2, 600_000, 44_711_936),
        (32, 32, 2, 300_000, 38_567_936),
        (32, 100, 2_900, 5, 61_751_296),
        (32, 300, 1_000, 5, 31_850_496),
        (32, 1_000, 1_000, 5, 46_301_184),
        (32, 10_000, 100, 5, 25_559_040),
        (32, 20_000, 1, 5, 4_816_896),
        (32, 50_000, 1, 5, 5_849_088),
        (32, 100_000, 1, 5, 9_846_784),
        (32, 1, 2, 3_000_000, 52_641_792),
        (32, 2, 2, 3_000_000, 34_258_944),
        (32, 6, 2, 1_200_000, 39_337_984),
        (8, 24, 2_000, 5, 22_315_008),
        (8, 48, 1_400, 5, 16_400_384),
        (8, 6, 3_000, 5, 27_754_496),
        (8, 12, 2_500, 20, 19_415_040),
        (8, 500, 600, 5, 12_697_600),
        (8, 2_000, 151, 5, 8_830_976),
        (8, 30_000, 3, 80, 11_370_496),
        (8, 20, 2, 400_000, 25_624_576),
        (16, 24, 2_000, 5, 30_523_392),
        (16, 48, 1_400, 5, 24_084_480),
        (16, 6, 3_000, 5, 27_426_816),
        (16, 12, 2_500, 20, 37_060_608),
        (16, 500, 600, 5, 17_711_104),
        (16, 2_000, 151, 5, 10_174_464),
        (16, 30_000, 3, 80, 13_369_344),
        (16, 20, 2, 400_000, 22_249_472),
        (32, 48, 1_400, 5, 33_832_960),
        (32, 6, 3_000, 5, 27_443_200),
        (32, 500, 600, 5, 21_086_208),
        (32, 2_000, 151, 5, 11_091_968),
        (32, 30_000, 3, 80, 16_138_240),
        (32, 20, 2, 400_000, 35_373_056),
        (8, 1, 2, 500_000, 7_127_040),
        (8, 1, 2, 800_000, 11_255_808),
        (8, 1, 2, 1_040_000, 15_286_272),
        (8, 1, 2, 2_000_000, 31_129_600),
        (8, 1, 2, 4_000_000, 64_471_040),
        (8, 2, 2, 600_000, 7_077_888),
        (8, 4, 2, 520_000, 12_107_776),
        (8, 3, 2, 1_040_000, 18_202_624),
        (8, 4, 2, 1_040_000, 23_609_344),
        (8, 6, 2, 500_000, 16_990_208),
        (8, 16, 2, 250_000, 12_124_160),
        (32, 1, 2, 500_000, 8_404_992),
        (32, 1, 2, 800_000, 14_696_448),
        (32, 1, 2, 1_040_000, 17_612_800),
        (32, 1, 2, 2_000_000, 33_243_136),
        (32, 1, 2, 4_000_000, 72_351_744),
        (32, 2, 2, 600_000, 7_667_712),
        (32, 4, 2, 520_000, 12_042_240),
        (32, 3, 2, 1_040_000, 18_579_456),
        (32, 4, 2, 1_040_000, 24_723_456),
        (32, 6, 2, 500_000, 17_727_488),
        (32, 16, 2, 250_000, 20_611_072),
        (16, 1, 2, 1_040_000, 15_532_032),
        (16, 6, 2, 500_000, 17_121_280),
        (16, 16, 2, 250_000, 19_972_096),
        (16, 32, 2, 120_000, 11_747_328),
        (32, 32, 2, 120_000, 18_710_528),
        (8, 1, 3, 1_040_000, 16_285_696),
        (8, 7, 1_700, 5, 18_857_984),
        (8, 8, 1_700, 5, 21_479_424),
        (8, 9, 1_700, 5, 12_730_368),
        (8, 16, 1_700, 5, 18_448_384),
        (16, 15, 1_300, 5, 27_295_744),
        (16, 16, 1_300, 5, 27_099_136),
        (16, 17, 1_300, 5, 17_170_432),
        (16, 32, 1_300, 5, 21_594_112),
        (32, 31, 1_000, 5, 32_702_464),
        (32, 32, 1_000, 5, 36_306_944),
        (32, 33, 1_000, 5, 21_610_496),
        (32, 64, 1_000, 5, 28_426_240),
        (8, 2, 2, 1_200_000, 14_090_240),
        (8, 1, 3, 1_500_000, 23_052_288),
        (8, 300_000, 1, 5, 19_185_664),
        (8, 150_000, 3, 5, 18_989_056),
        (8, 200_000, 3, 5, 20_627_456),
        (16, 2, 2, 1_200_000, 15_384_576),
        (16, 1, 3, 1_500_000, 23_674_880),
        (16, 300_000, 1, 5, 22_052_864),
        (16, 150_000, 3, 5, 17_498_112),
        (16, 200_000, 3, 5, 22_249_472),
        (32, 2, 2, 1_200_000, 15_056_896),
        (32, 1, 3, 1_500_000, 23_707_648),
        (32, 300_000, 1, 5, 25_788_416),
        (32, 150_000, 3, 5, 17_448_960),
        (32, 200_000, 3, 5, 22_478_848),
        (16, 24, 900, 5, 13_500_416),
        (16, 40, 900, 5, 16_334_848),
        (16, 12, 900, 5, 19_005_440),
        (32, 24, 800, 5, 21_643_264),
        (32, 40, 800, 5, 15_630_336),
        (32, 12, 800, 5, 13_451_264),
        (8, 3, 2, 990_000, 17_137_664),
        (8, 5, 2, 700_000, 19_398_656),
        (8, 2, 2, 1_040_000, 12_713_984),
        (8, 3, 2, 348_000, 6_520_832),
        (32, 2, 2, 1_040_000, 12_976_128),
        (32, 3, 2, 348_000, 6_963_200),
        (8, 1, 2, 40_000, 557_056),
        (8, 1, 2, 100_000, 1_425_408),
        (8, 1, 2, 200_000, 2_785_280),
        (8, 1, 2, 300_000, 3_571_712),
        (8, 1, 2, 1_000_000, 15_024_128),
        (8, 1, 2, 1_048_576, 15_482_880),
        (1, 4, 3_000, 5, 5_144_576),
        (1, 8, 3_000, 5, 5_226_496),
        (1, 2, 5_000, 5, 7_962_624),
        (1, 100, 2_000, 5, 7_553_024),
        (4, 4, 3_000, 5, 18_890_752),
        (4, 8, 3_000, 5, 16_678_912),
        (4, 2, 5_000, 5, 16_023_552),
        (4, 100, 2_000, 5, 16_138_240),
        (32, 60, 900, 5, 22_331_392),
        (32, 128, 850, 5, 23_298_048),
        (32, 200, 800, 5, 22_265_856),
        (32, 500, 650, 5, 23_150_592),
        (32, 3_000, 250, 5, 21_938_176),
        (16, 20, 1_400, 5, 19_415_040),
        (16, 100, 1_300, 5, 22_183_936),
        (16, 1_000, 600, 5, 22_544_384),
        (16, 60, 1_300, 5, 21_348_352),
        (8, 5_000, 100, 5, 12_894_208),
        (32, 33, 1_000, 50, 21_905_408),
    ];

    /// What Python Polars 2.2.0 takes to make `str.pad_end(length, fill)` or the like of `rows` rows of
    /// a text of `text` bytes, by the same two measures: the pool's threads, rows, length, bytes of a
    /// text, bytes of the fill, every how many rows is not null (none where it is 0, and the first
    /// row is the first not null), measured. A padding takes about once what it makes, and the rows
    /// that run at once, as many as the pool has threads, three times over, besides a few megabytes;
    /// a row that is null takes a part of what one that is not does.
    const PAD_PEAKS: [(u64, usize, u64, usize, u64, usize, u64); 190] = [
        (8, 1, 1_040_000, 1, 1, 0, 3_457_024),
        (8, 2, 1_040_000, 1, 1, 0, 7_094_272),
        (8, 3, 1_040_000, 1, 1, 0, 9_895_936),
        (8, 3, 5_000_000, 1, 1, 0, 43_237_376),
        (8, 4, 1_040_000, 1, 1, 0, 12_681_216),
        (8, 5, 1_040_000, 1, 1, 0, 15_794_176),
        (8, 6, 1_040_000, 1, 1, 0, 18_874_368),
        (8, 7, 1_040_000, 1, 1, 0, 21_790_720),
        (8, 8, 1_040_000, 1, 1, 0, 24_576_000),
        (8, 9, 1_040_000, 1, 1, 0, 20_103_168),
        (8, 10, 1_040_000, 1, 1, 0, 21_118_976),
        (8, 12, 1_040_000, 1, 1, 0, 24_952_832),
        (8, 16, 1_040_000, 1, 1, 0, 33_030_144),
        (8, 20, 100_000, 1, 1, 0, 5_914_624),
        (8, 20, 900_000, 1, 1, 0, 31_358_976),
        (8, 24, 1_040_000, 1, 1, 0, 41_189_376),
        (8, 28, 1_040_000, 1, 1, 0, 43_679_744),
        (8, 40, 200_000, 1, 1, 0, 13_156_352),
        (8, 50, 800_000, 1, 1, 0, 53_575_680),
        (8, 64, 200_000, 1, 1, 0, 18_169_856),
        (8, 100, 200_000, 1, 1, 0, 25_444_352),
        (8, 100, 500_000, 1, 1, 0, 57_016_320),
        (8, 150, 100_000, 1, 1, 0, 19_890_176),
        (8, 200, 100_000, 1, 2, 0, 44_662_784),
        (8, 200, 200_000, 1, 1, 0, 44_548_096),
        (8, 300, 65_535, 1, 1, 0, 24_313_856),
        (8, 1_000, 20_000, 1, 1, 0, 24_281_088),
        (8, 1_000, 65_535, 1, 1, 0, 69_419_008),
        (8, 10_000, 2_000, 1, 1, 0, 24_084_480),
        (8, 100_000, 12, 1, 1, 0, 6_062_080),
        (8, 100_000, 12, 50, 1, 0, 16_842_752),
        (8, 100_000, 40, 1, 1, 0, 10_698_752),
        (8, 100_000, 100, 1, 1, 0, 16_941_056),
        (8, 8, 1_040_000, 1, 1, 2, 19_709_952),
        (8, 12, 1_000_000, 1, 1, 2, 24_920_064),
        (8, 16, 800_000, 1, 1, 2, 27_295_744),
        (8, 16, 800_000, 1, 1, 1000, 10_797_056),
        (8, 24, 1_040_000, 1, 1, 3, 31_162_368),
        (8, 50, 600_000, 1, 1, 5, 24_117_248),
        (8, 50, 600_000, 1, 1, 1000, 10_600_448),
        (16, 4, 1_040_000, 1, 1, 0, 13_074_432),
        (16, 8, 700_000, 1, 1, 0, 19_349_504),
        (16, 8, 1_040_000, 1, 1, 0, 24_707_072),
        (16, 12, 700_000, 1, 1, 0, 28_000_256),
        (16, 12, 1_040_000, 1, 1, 0, 36_339_712),
        (16, 15, 1_040_000, 1, 1, 0, 45_187_072),
        (16, 16, 700_000, 1, 1, 0, 36_864_000),
        (16, 16, 1_040_000, 1, 1, 0, 48_087_040),
        (16, 17, 1_040_000, 1, 1, 0, 36_126_720),
        (16, 18, 700_000, 1, 1, 0, 27_574_272),
        (16, 20, 700_000, 1, 1, 0, 30_539_776),
        (16, 20, 1_040_000, 1, 1, 0, 41_091_072),
        (16, 24, 700_000, 1, 1, 0, 36_618_240),
        (16, 24, 1_040_000, 1, 1, 0, 48_873_472),
        (16, 28, 1_040_000, 1, 1, 0, 56_803_328),
        (16, 32, 700_000, 1, 1, 0, 48_250_880),
        (16, 40, 200_000, 1, 1, 0, 16_334_848),
        (16, 40, 700_000, 1, 1, 0, 50_741_248),
        (16, 64, 200_000, 1, 1, 0, 22_102_016),
        (16, 100, 200_000, 1, 1, 0, 29_163_520),
        (16, 150, 100_000, 1, 1, 0, 22_822_912),
        (16, 1_000, 20_000, 1, 1, 0, 27_148_288),
        (16, 10_000, 2_000, 1, 1, 0, 25_903_104),
        (16, 100_000, 12, 50, 1, 0, 16_826_368),
        (16, 100_000, 100, 1, 1, 0, 17_186_816),
        (16, 16, 1_040_000, 1, 1, 2, 34_848_768),
        (16, 24, 700_000, 1, 1, 3, 28_590_080),
        (32, 4, 1_040_000, 1, 1, 0, 13_090_816),
        (32, 8, 700_000, 1, 1, 0, 19_202_048),
        (32, 8, 1_040_000, 1, 1, 0, 24_346_624),
        (32, 16, 700_000, 1, 1, 0, 37_306_368),
        (32, 16, 1_040_000, 1, 1, 0, 48_136_192),
        (32, 24, 700_000, 1, 1, 0, 53_395_456),
        (32, 24, 1_040_000, 1, 1, 0, 71_565_312),
        (32, 28, 700_000, 1, 1, 0, 54_706_176),
        (32, 28, 1_040_000, 1, 1, 0, 74_088_448),
        (32, 31, 700_000, 1, 1, 0, 69_763_072),
        (32, 32, 700_000, 1, 1, 0, 70_680_576),
        (32, 36, 700_000, 1, 1, 0, 55_246_848),
        (32, 40, 200_000, 1, 1, 0, 19_578_880),
        (32, 40, 700_000, 1, 1, 0, 60_964_864),
        (32, 64, 200_000, 1, 1, 0, 26_279_936),
        (32, 100, 200_000, 1, 1, 0, 31_653_888),
        (32, 150, 100_000, 1, 1, 0, 26_361_856),
        (32, 1_000, 20_000, 1, 1, 0, 30_621_696),
        (32, 10_000, 2_000, 1, 1, 0, 25_378_816),
        (32, 100_000, 12, 50, 1, 0, 18_038_784),
        (32, 100_000, 100, 1, 1, 0, 18_644_992),
        (32, 16, 650_000, 1, 1, 2, 31_916_032),
        (32, 32, 650_000, 1, 1, 2, 49_266_688),
        (32, 32, 650_000, 1, 1, 4, 32_309_248),
        (32, 32, 650_000, 1, 1, 1000, 17_301_504),
        (32, 40, 650_000, 1, 1, 5, 31_850_496),
        (8, 7, 900_000, 1, 1, 0, 19_529_728),
        (8, 20, 500_000, 40, 1, 3, 16_859_136),
        (8, 5, 450_000, 1, 2, 0, 14_303_232),
        (8, 33, 600_000, 1, 1, 0, 31_047_680),
        (8, 50_000, 300, 20, 1, 0, 20_692_992),
        (8, 24, 60_000, 3, 1, 0, 5_308_416),
        (16, 7, 900_000, 1, 1, 0, 19_562_496),
        (16, 12, 1_000_000, 1, 1, 2, 28_983_296),
        (16, 20, 500_000, 40, 1, 3, 20_627_456),
        (16, 5, 450_000, 1, 2, 0, 14_647_296),
        (16, 50_000, 300, 20, 1, 0, 21_282_816),
        (16, 24, 60_000, 3, 1, 0, 6_897_664),
        (32, 7, 900_000, 1, 1, 0, 19_709_952),
        (32, 12, 1_000_000, 1, 1, 2, 31_883_264),
        (32, 20, 500_000, 40, 1, 3, 23_756_800),
        (32, 5, 450_000, 1, 2, 0, 14_843_904),
        (32, 50_000, 300, 20, 1, 0, 25_509_888),
        (32, 24, 60_000, 3, 1, 0, 11_599_872),
        (8, 1, 10, 500_000, 1, 0, 6_406_144),
        (8, 1, 10, 1_048_576, 1, 0, 15_630_336),
        (8, 1, 10, 1_500_000, 1, 0, 23_412_736),
        (8, 1, 10, 2_000_000, 1, 0, 31_408_128),
        (8, 1, 10, 3_000_000, 1, 0, 47_464_448),
        (8, 1, 10, 4_000_000, 1, 0, 64_782_336),
        (8, 2, 10, 2_000_000, 1, 0, 23_117_824),
        (8, 4, 10, 900_000, 1, 0, 20_660_224),
        (8, 8, 10, 500_000, 1, 0, 22_298_624),
        (8, 3, 10, 1_200_000, 1, 0, 20_824_064),
        (8, 16, 10, 250_000, 1, 0, 10_403_840),
        (32, 1, 10, 500_000, 1, 0, 9_486_336),
        (32, 1, 10, 1_048_576, 1, 0, 17_154_048),
        (32, 1, 10, 1_500_000, 1, 0, 26_902_528),
        (32, 1, 10, 2_000_000, 1, 0, 39_419_904),
        (32, 1, 10, 3_000_000, 1, 0, 52_936_704),
        (32, 1, 10, 4_000_000, 1, 0, 72_613_888),
        (32, 2, 10, 2_000_000, 1, 0, 23_953_408),
        (32, 4, 10, 900_000, 1, 0, 21_250_048),
        (32, 8, 10, 500_000, 1, 0, 22_331_392),
        (32, 3, 10, 1_200_000, 1, 0, 20_889_600),
        (32, 16, 10, 250_000, 1, 0, 19_365_888),
        (16, 1, 10, 1_500_000, 1, 0, 23_986_176),
        (16, 4, 10, 900_000, 1, 0, 20_725_760),
        (16, 16, 10, 250_000, 1, 0, 19_677_184),
        (16, 32, 10, 120_000, 1, 0, 10_469_376),
        (32, 32, 10, 120_000, 1, 0, 18_104_320),
        (8, 1, 5_000_000, 2_000_000, 1, 0, 43_401_216),
        (8, 1, 10, 6_000_000, 1, 0, 103_000_000),
        (8, 7, 700_000, 2, 1, 0, 16_793_600),
        (8, 8, 700_000, 2, 1, 0, 18_989_056),
        (8, 9, 700_000, 2, 1, 0, 15_220_736),
        (8, 16, 700_000, 2, 1, 0, 24_494_080),
        (16, 15, 450_000, 2, 1, 0, 19_742_720),
        (16, 16, 450_000, 2, 1, 0, 20_873_216),
        (16, 17, 450_000, 2, 1, 0, 15_794_176),
        (16, 32, 450_000, 2, 1, 0, 27_869_184),
        (32, 31, 280_000, 2, 1, 0, 27_525_120),
        (32, 32, 280_000, 2, 1, 0, 28_524_544),
        (32, 33, 280_000, 2, 1, 0, 21_168_128),
        (32, 64, 280_000, 2, 1, 0, 29_278_208),
        (8, 18, 900_000, 2, 1, 2, 19_628_032),
        (16, 36, 600_000, 2, 1, 3, 25_870_336),
        (32, 66, 400_000, 2, 1, 3, 22_183_936),
        (32, 70, 300_000, 2, 1, 7, 11_436_032),
        (8, 60, 500_000, 2, 1, 10, 9_011_200),
        (8, 12, 300_000, 2, 3, 0, 22_331_392),
        (8, 24, 150_000, 2, 3, 0, 17_825_792),
        (8, 250, 65_535, 1, 1, 0, 21_086_208),
        (8, 400, 65_000, 1, 1, 0, 30_834_688),
        (8, 1_000, 40_000, 1, 1, 0, 44_662_784),
        (8, 90, 65_535, 1, 1, 0, 10_190_848),
        (16, 12, 300_000, 2, 3, 0, 32_931_840),
        (16, 24, 150_000, 2, 3, 0, 20_971_520),
        (16, 250, 65_535, 1, 1, 0, 24_608_768),
        (16, 400, 65_000, 1, 1, 0, 33_767_424),
        (16, 1_000, 40_000, 1, 1, 0, 47_202_304),
        (16, 90, 65_535, 1, 1, 0, 13_139_968),
        (32, 12, 300_000, 2, 3, 0, 33_030_144),
        (32, 24, 150_000, 2, 3, 0, 30_801_920),
        (32, 250, 65_535, 1, 1, 0, 24_199_168),
        (32, 400, 65_000, 1, 1, 0, 38_207_488),
        (32, 1_000, 40_000, 1, 1, 0, 54_444_032),
        (32, 90, 65_535, 1, 1, 0, 15_466_496),
        (16, 24, 500_000, 2, 1, 3, 12_271_616),
        (16, 20, 600_000, 2, 1, 2, 22_085_632),
        (32, 40, 300_000, 2, 1, 4, 11_239_424),
        (32, 34, 350_000, 2, 1, 2, 18_481_152),
        (8, 40, 300_000, 2, 1, 5, 8_175_616),
        (8, 12, 1_000_000, 2, 1, 2, 18_104_320),
        (1, 5, 900_000, 2, 1, 0, 6_782_976),
        (1, 8, 800_000, 2, 1, 0, 8_716_288),
        (1, 400, 30_000, 2, 1, 0, 12_959_744),
        (1, 12, 300_000, 2, 1, 2, 3_047_424),
        (4, 5, 900_000, 2, 1, 0, 10_665_984),
        (4, 8, 800_000, 2, 1, 0, 13_844_480),
        (4, 400, 30_000, 2, 1, 0, 14_565_376),
        (4, 12, 300_000, 2, 1, 2, 5_095_424),
        (8, 3, 1_000_000, 1_200_000, 1, 0, 20_725_760),
    ];

    #[test]
    fn a_split_is_counted_for_at_least_a_quarter_more_than_polars_was_measured_to_make_of_it() {
        use polars::prelude::NamedFrom;

        let mut found = Vec::new();
        for (threads, rows, fields, text, measured) in SPLIT_PEAKS {
            let texts: Column = Series::new("s".into(), vec!["x".repeat(text); rows]).into();
            let counted = split_bytes(&texts, fields, threads);
            if counted.saturating_mul(4) < measured.saturating_mul(5) {
                found.push(format!(
                    "{rows} rows of {fields} fields of {text} bytes: counted {counted}, measured \
                     {measured}"
                ));
            }
        }
        assert!(found.is_empty(), "{}", found.join("\n"));
    }

    #[test]
    fn a_padding_is_counted_for_at_least_a_quarter_more_than_polars_was_measured_to_make_of_it() {
        use polars::prelude::NamedFrom;

        let mut found = Vec::new();
        for (threads, rows, length, text, fill, nulls, measured) in PAD_PEAKS {
            let texts: Vec<Option<String>> = (0..rows)
                .map(|at| (nulls == 0 || at % nulls == 0).then(|| "x".repeat(text)))
                .collect();
            let texts: Column = Series::new("s".into(), texts).into();
            let counted = padded_bytes(&texts, &[length], fill, threads);
            if counted.saturating_mul(4) < measured.saturating_mul(5) {
                found.push(format!(
                    "{rows} rows ({nulls}) padded to {length} by {fill} bytes: counted {counted}, \
                     measured {measured}"
                ));
            }
        }
        assert!(found.is_empty(), "{}", found.join("\n"));
    }

    /// The same of tables whose texts are not all of one length: the pool's threads, how many texts
    /// there are of each length in bytes, the length they are padded to, the bytes of the fill,
    /// measured.
    type MixedPad = (u64, &'static [(usize, usize)], u64, u64, u64);

    const MIXED_PAD_PEAKS: [MixedPad; 2] = [
        (
            8,
            &[(1, 200_000), (1, 400_000), (1, 990_000)],
            10,
            1,
            10_944_512,
        ),
        (
            32,
            &[(1, 200_000), (1, 400_000), (1, 990_000)],
            10,
            1,
            11_304_960,
        ),
    ];

    #[test]
    fn a_padding_of_texts_of_different_lengths_is_counted_for_at_least_a_quarter_more_than_measured()
     {
        use polars::prelude::NamedFrom;

        let mut found = Vec::new();
        for (threads, groups, length, fill, measured) in MIXED_PAD_PEAKS {
            let texts: Vec<String> = groups
                .iter()
                .flat_map(|(count, bytes)| std::iter::repeat_n("x".repeat(*bytes), *count))
                .collect();
            let texts: Column = Series::new("s".into(), texts).into();
            let counted = padded_bytes(&texts, &[length], fill, threads);
            if counted.saturating_mul(4) < measured.saturating_mul(5) {
                found.push(format!(
                    "{groups:?} padded to {length}: counted {counted}, measured {measured}"
                ));
            }
        }
        assert!(found.is_empty(), "{}", found.join("\n"));
    }

    #[test]
    fn the_most_fields_one_split_may_make_are_counted_to_fit_one_set_of_working_rows() {
        use polars::prelude::NamedFrom;

        // Eight rows are the shape that costs most for each field, 11 KB measured.
        let most = Limit::MadeFields.maximum();
        for rows in [1, 8] {
            let texts: Column = Series::new("s".into(), vec!["a,b,c"; rows]).into();
            assert!(
                split_bytes(&texts, most, MIN_POOL_THREADS) <= MAX_WORKING_ROWS_BYTES as u64,
                "{most} fields of {rows} rows"
            );
        }
    }

    // The two tests below start the run that holds the counters, wait for it to say it holds them, and
    // give the run that waits a deadline or a cancellation far inside the second the first takes.

    #[test]
    fn a_collect_that_waits_for_another_run_gives_up_at_its_deadline() {
        use std::time::{Duration, Instant};

        let (started, holding) = std::sync::mpsc::channel();
        let frame = charging_after_signalling(started, &[MEBIBYTE], Duration::from_millis(1_000));
        std::thread::scope(|scope| {
            let holder = scope.spawn(|| collect(frame.clone()));
            holding
                .recv_timeout(Duration::from_secs(30))
                .expect("the run that holds the counters begins");
            let started = Instant::now();
            let request = RequestContext::within(Duration::from_millis(150));
            let waiting = super::collect(frame.clone(), &request);
            let waited = started.elapsed();
            let error = engine_error("", waiting.expect_err("the deadline of the request"));
            assert!(error.is_deadline_exceeded(), "{error}");
            // The holder takes a second, so that a wait that gave up on the deadline is far shorter.
            assert!(waited < Duration::from_millis(900), "it waited {waited:?}");
            assert!(holder.join().expect("a run").is_ok());
        });
    }

    #[test]
    fn a_collect_that_waits_for_another_run_gives_up_when_its_request_is_cancelled() {
        use std::time::{Duration, Instant};

        let (started, holding) = std::sync::mpsc::channel();
        let frame = charging_after_signalling(started, &[MEBIBYTE], Duration::from_millis(1_000));
        let request = RequestContext::within(Duration::from_secs(60));
        std::thread::scope(|scope| {
            let holder = scope.spawn(|| collect(frame.clone()));
            holding
                .recv_timeout(Duration::from_secs(30))
                .expect("the run that holds the counters begins");
            let started = Instant::now();
            let canceller = scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(100));
                request.cancel();
            });
            let waiting = super::collect(frame.clone(), &request);
            let waited = started.elapsed();
            canceller.join().expect("a thread");
            let error = engine_error("", waiting.expect_err("the cancellation of the request"));
            assert!(error.is_cancelled(), "{error}");
            assert!(waited < Duration::from_millis(900), "it waited {waited:?}");
            assert!(holder.join().expect("a run").is_ok());
        });
    }

    #[test]
    fn a_wait_that_ends_is_read_back_as_the_deadline_or_the_cancellation_and_nothing_else() {
        let deadline = wait_ended(EngineError::deadline_exceeded("engine request"));
        assert!(wait_ended_by(&deadline).is_some_and(|error| error.is_deadline_exceeded()));
        let cancelled = wait_ended(EngineError::cancelled("engine request"));
        assert!(wait_ended_by(&cancelled).is_some_and(|error| error.is_cancelled()));
        assert!(wait_ended_by(&PolarsError::ComputeError("another".into())).is_none());
    }

    #[test]
    fn a_value_of_no_fixed_width_is_counted_as_wide_as_the_widest_value_the_column_holds() {
        use polars::prelude::NamedFrom;

        let lists = |lengths: &[i64]| -> Column {
            Series::new(
                "v".into(),
                lengths
                    .iter()
                    .map(|length| Series::new("".into(), (0..*length).collect::<Vec<_>>()))
                    .collect::<Vec<_>>(),
            )
            .into()
        };
        let small = value_width(&lists(&[1]));
        let wide = value_width(&lists(&[1, 1_000, 1]));
        // A thousand whole numbers of eight bytes are in the widest value, wherever it stands.
        assert!(wide >= VIEW_BYTES + 8_000, "{wide}");
        assert!(wide > 100 * small, "{wide} against {small}");
        assert_eq!(wide, value_width(&lists(&[1_000, 1, 1])));
    }

    #[test]
    fn a_count_typed_in_past_the_budget_is_refused_where_it_is_built_as_a_float_a_text_or_a_dtype()
    {
        use polars::prelude::{Scalar, lit};

        let past = MAX_MADE_VALUES as i64 + 1;
        let forms = [
            lit(past),
            lit(Scalar::new(DataType::Int64, AnyValue::Int64(past))),
            lit(past as f64),
            lit(past.to_string()),
        ];
        for count in forms {
            for refused in [
                counted("n", count.clone(), None).map(|_| ()),
                ranged(lit(0), count.clone(), Step::Whole(1), 8).map(|_| ()),
            ] {
                let BuildError::OverBudget { exceeded, .. } =
                    refused.expect_err("a count past the budget")
                else {
                    panic!("a refusal of the budget");
                };
                assert_eq!(exceeded.limit(), Limit::MadeValues);
            }
        }
    }

    #[test]
    fn the_fixed_cost_of_a_call_is_counted_once_in_a_run_however_many_batches_it_is_made_in() {
        use polars::prelude::NamedFrom;

        let batch: Column = Series::new("s".into(), vec!["x"; 10]).into();
        let counted = padded_counted(&batch, &[100], 1, 8);
        // The longest rows and texts of the run are the same in each batch, which add nothing twice.
        let longest = counted.longest.iter().sum::<u64>() * PADDED_THREADS_TIMES_TEN / 10
            + counted.texts.iter().sum::<u64>() * LONGEST_TEXT_TIMES;
        let total = Total::default();
        for _ in 0..3 {
            total
                .charge_counted(padded_counted(&batch, &[100], 1, 8))
                .expect("under the budget");
        }
        assert_eq!(
            total.made.load(Ordering::Relaxed),
            3 * counted.variable + PADDED_BASE_BYTES + longest
        );
        // A new run counts it again.
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        total.acquire(&request).expect("a free counter");
        total
            .charge_counted(padded_counted(&batch, &[100], 1, 8))
            .expect("under the budget");
        assert_eq!(
            total.made.load(Ordering::Relaxed),
            counted.variable + PADDED_BASE_BYTES + longest
        );
        total.release();
    }

    #[test]
    fn the_fields_of_a_split_are_counted_by_the_rows_of_the_run_however_its_batches_cut_them() {
        use polars::prelude::NamedFrom;

        // Eight rows in one batch, and in eight batches of a row each, count the same.
        let rows = |count: usize| -> Column { Series::new("s".into(), vec!["a,b"; count]).into() };
        let once = Total::default();
        once.charge_counted(split_counted(&rows(80), 100, 8))
            .expect("under the budget");
        let by_batches = Total::default();
        for _ in 0..8 {
            by_batches
                .charge_counted(split_counted(&rows(10), 100, 8))
                .expect("under the budget");
        }
        let (once, by_batches) = (
            once.made.load(Ordering::Relaxed),
            by_batches.made.load(Ordering::Relaxed),
        );
        assert_eq!(once, by_batches);
        assert_eq!(once, split_bytes(&rows(80), 100, 8));
    }
}
