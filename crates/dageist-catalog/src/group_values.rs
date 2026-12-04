//! What a call that finishes a group by reads, and what a pivot hands to its aggregate.
//!
//! The adapter builds the expressions of these steps against facts of the table that its generic
//! driver cannot take from the arguments alone: whether a finish reads a column of the table, and
//! which dtype the values of a group have. The catalogue says which entries these facts are about,
//! so the driver names none.

use super::Entry;

/// What a call that finishes a group by reads of the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finish {
    /// The aggregates it is given, which read the columns they name: `agg`. Given none, it reads
    /// no column.
    Aggregates,
    /// The rows of each group, counted without a column: `len`.
    Rows,
    /// Every column that is no key, aggregated by the call itself, as `sum`, `first`, `head` and
    /// `tail` do.
    EveryColumn,
}

/// Each call that finishes a group by, with what it reads, ordered by identifier. A test holds it
/// to the entries of that kind.
pub(crate) const FINISHES: [(&str, Finish); 14] = [
    ("LazyGroupBy.agg", Finish::Aggregates),
    ("LazyGroupBy.all", Finish::EveryColumn),
    ("LazyGroupBy.first", Finish::EveryColumn),
    ("LazyGroupBy.head", Finish::EveryColumn),
    ("LazyGroupBy.last", Finish::EveryColumn),
    ("LazyGroupBy.len", Finish::Rows),
    ("LazyGroupBy.max", Finish::EveryColumn),
    ("LazyGroupBy.mean", Finish::EveryColumn),
    ("LazyGroupBy.median", Finish::EveryColumn),
    ("LazyGroupBy.min", Finish::EveryColumn),
    ("LazyGroupBy.n_unique", Finish::EveryColumn),
    ("LazyGroupBy.quantile", Finish::EveryColumn),
    ("LazyGroupBy.sum", Finish::EveryColumn),
    ("LazyGroupBy.tail", Finish::EveryColumn),
];

impl Finish {
    /// What the call of `entry` reads, if it finishes a group by.
    #[must_use]
    pub fn of(entry: &Entry) -> Option<Self> {
        FINISHES
            .iter()
            .find(|(id, _)| *id == entry.id().as_str())
            .map(|&(_, finish)| finish)
    }

    /// Whether the call reads a column of the table of its own: it aggregates every column that
    /// is no key, which is a column read.
    #[must_use]
    pub const fn reads_every_column(self) -> bool {
        matches!(self, Self::EveryColumn)
    }
}

/// How an entry meets the values of a group that an aggregate runs over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupValues {
    /// A step that hands the values it groups to the expression of the named parameter, which
    /// reads them with a function that [`Reads`](Self::Reads) them: `pivot`'s
    /// `aggregate_function`.
    Hands(&'static str),
    /// A function that stands for the values of the group an aggregate runs over: `element`.
    Reads,
}

/// Each entry that meets the values of a group, ordered by identifier. A test holds it to the
/// catalogue.
pub(crate) const GROUP_VALUES: [(&str, GroupValues); 2] = [
    ("LazyFrame.pivot", GroupValues::Hands("aggregate_function")),
    ("polars.element", GroupValues::Reads),
];

impl GroupValues {
    /// How the call of `entry` meets the values of a group, if it does.
    #[must_use]
    pub fn of(entry: &Entry) -> Option<Self> {
        GROUP_VALUES
            .iter()
            .find(|(id, _)| *id == entry.id().as_str())
            .map(|&(_, values)| values)
    }
}
