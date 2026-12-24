//! How a method of an expression decides how many values it gives, where the result is neither a
//! scalar nor one value per row.
//!
//! The tables of allowed combinations measure a call on three rows and cannot say a count such as
//! the first two values, or the values of a column that differ, or the values of a range, for the
//! count is what the data and the arguments make it, and three rows decide it by chance. The
//! catalogue says which methods decide it, and by what; the walk works the count out of the
//! arguments a call is given.

use super::Entry;

/// What decides how many values a method gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Counting {
    /// The first or last values, as many as the count the named parameter holds, or fewer where
    /// the value it follows has fewer: `head`, `tail`, `limit`, `top_k`, `bottom_k`, `top_k_by` and
    /// `bottom_k_by`.
    AtMost(&'static str),
    /// The values from an offset, for a length: `slice`. Without a length, every value after the
    /// offset.
    FromAnOffset,
    /// Every nth value from an offset: `gather_every`.
    EveryNth,
    /// The values the data decide: the different ones, the ones that occur most often, their
    /// indices or their counts. At most as many as the value it follows has.
    TheData,
    /// The runs of equal values the data decide: at most as many as the value it follows has.
    /// The runs of one value are one run, which is a count of exactly one and not a scalar: Polars
    /// takes that run for a column of one row, which it refuses beside a column and as the input
    /// of a window. `rle` is counted so.
    TheRuns,
    /// The values where a condition holds, as many as the condition's values that are true: the
    /// predicate broadcasts even a scalar to each of its own. `arg_where` gives the indices of
    /// them, as `arg_true` does.
    TheCondition,
    /// As many as the values of an argument: the indices `gather` takes, the elements that
    /// `search_sorted` looks for, one index for each.
    TheArgument(&'static str),
    /// As many as the value it follows has less the rows the first values it drops take:
    /// `diff` that is told to drop what has no value before it.
    TheRowsLess(&'static str),
    /// The values it follows and then the values of the named parameter, in one column: `append`.
    Followed(&'static str),
    /// The values it follows and then a value repeated as many times as the named parameter says:
    /// `extend_constant`.
    Extended(&'static str),
    /// One value for each element of the lists or the arrays it follows, which is more values than
    /// it follows where they hold more than one element, and fewer where they hold none: an empty
    /// list, and an array of width 0, gives no value or, told so, one null, and a null list or
    /// array gives one null or, told so, none. The data decide how many, and no count of the walk
    /// is exact, not even of arrays, for a null array gives one value whatever its width and an
    /// array of width 0 gives one null that `empty_as_null` asks for: `explode`, `list.explode`
    /// and `arr.explode`.
    TheElements,
    /// The values in another shape, as the dimensions the named parameter holds say: as many as
    /// the first dimension where that is not negative, those of a column that is no list or array
    /// for the dimensions that keep them, and otherwise as many as the data decide, which no count
    /// of the walk says. One value is a count of exactly one and not a scalar: `reshape`.
    Reshaped(&'static str),
    /// The bins of a histogram: as many as `bin_count` says, one fewer than the edges a list of
    /// `bins` holds, ten where neither is given, and, for edges that are an expression, as many as
    /// the data decide. One bin is a count of exactly one and not a scalar: `hist`.
    Binned,
    /// As many values as `n` says, or one where neither `n` nor a `fraction` is given, exactly,
    /// from an expression of at least one value, with replacement or without it (without it,
    /// Polars refuses a count above what it follows, and with it an empty expression gives no
    /// value): `sample`. A fraction, and an `n` that is not an integer literal without an explicit
    /// dtype or with an integer dtype, give a count that the walk does not say.
    Sampled,
    /// As many values as the arguments fix, where a function is the root of an expression: the
    /// bounds and the step or interval of a range, the number of samples of a linear space, the
    /// times a value is repeated, and the ones or the zeros made. The walk works the count out
    /// of the literal arguments.
    TheArguments,
}

impl Counting {
    /// What decides how many values the call of `entry` gives, with the options it is given set
    /// as `(parameter, word)` pairs, if the result is not a scalar or one value per row.
    #[must_use]
    pub fn of(entry: &Entry, options: &[(&str, &str)]) -> Option<Self> {
        Some(match entry.id().as_str() {
            "Expr.head" | "Expr.limit" | "Expr.tail" => Self::AtMost("n"),
            "Expr.top_k" | "Expr.bottom_k" | "Expr.top_k_by" | "Expr.bottom_k_by" => {
                Self::AtMost("k")
            }
            "Expr.slice" => Self::FromAnOffset,
            "Expr.gather_every" => Self::EveryNth,
            "Expr.unique" | "Expr.mode" | "Expr.arg_unique" | "Expr.unique_counts"
            | "Expr.value_counts" => Self::TheData,
            "Expr.rle" => Self::TheRuns,
            "Expr.explode" | "Expr.list.explode" | "Expr.arr.explode" => Self::TheElements,
            "Expr.filter" | "Expr.arg_true" | "polars.arg_where" => Self::TheCondition,
            "Expr.append" => Self::Followed("other"),
            "Expr.extend_constant" => Self::Extended("n"),
            "Expr.sample" => Self::Sampled,
            "Expr.reshape" => Self::Reshaped("dimensions"),
            "Expr.hist" => Self::Binned,
            "Expr.gather" => Self::TheArgument("indices"),
            "Expr.search_sorted" => Self::TheArgument("element"),
            "Expr.diff"
                if options
                    .iter()
                    .any(|(name, word)| *name == "null_behavior" && *word == "drop") =>
            {
                Self::TheRowsLess("n")
            }
            "polars.int_range"
            | "polars.date_range"
            | "polars.datetime_range"
            | "polars.time_range"
            | "polars.linear_space"
            | "polars.ones"
            | "polars.repeat"
            | "polars.zeros" => Self::TheArguments,
            _ => return None,
        })
    }
}
