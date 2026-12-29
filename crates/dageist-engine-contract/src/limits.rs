//! The limits the engine holds a request to.
//!
//! The engine owns what one request may make it hold. A caller that asks for more gets a
//! [`LimitExceeded`] before the work starts, and the engine goes on serving the requests that
//! follow. A limit is a constant, so it is the same for every client. The host asks the
//! functions of the engine and repeats no limit.
//!
//! Two limits bound a call: [`Limit::ZfillCharacters`] and [`Limit::BinCount`]. The settings of the
//! engine and Polars bound the memory of a request, so no other limit here counts it.
//!
//! The limits on what the engine keeps for its caller (leases, windows and working-row bytes) are
//! checked against what is live when a request is admitted. A request in flight is not counted.
//! Each limit can therefore be passed by at most one lease, one window or one worst-case set of
//! working rows for each of [`MAX_OUTSTANDING_REQUESTS`](crate::wire::MAX_OUTSTANDING_REQUESTS)
//! requests. The limits on bytes are checked as the data is built or announced. They bound what the
//! engine streams and holds, but not the allocation of the one request that builds it.
//!
//! The worker checks a request against the limits when it admits the request. The refusal is typed:
//! it names the limit and the amount asked for. A document in preview mode makes working rows, so
//! [`MAX_LIVE_WORKING_BYTES`] can hold it back. A document in schema resolution mode or counted
//! mode makes none.
//!
//! The worker measures a set of working rows after it builds the set. The length of a connected
//! column is known when the column is read. The adapter reads at most one value past
//! [`MAX_COLUMN_VALUES`] and refuses a longer column. The client retires the generation of a worker
//! that announces more than [`MAX_BLOCK_BYTES`].
//!
//! The host asks these functions before it loads a window or reads a block, and presents a refusal
//! to the view as the `limit` kind. The sample that the host generates is fixed, and a check at
//! compile time holds its keys and filler columns to the sample limits.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::EngineError;
use crate::SampleSpec;
use crate::wire::MAX_BLOCK_BYTES;

/// The most categories of an `Enum` that a schema lists, and by which the walk judges a literal.
///
/// A control message holds at most 8 MiB, and a schema names each category of an `Enum` column.
/// An `Enum` within this bound and [`MAX_WALKED_CATEGORY_BYTES`] takes about 100 KiB of a
/// message at most, where each byte is written as an escape of JSON.
pub const MAX_WALKED_CATEGORIES: usize = 1_000;
/// The most bytes of the categories of one `Enum` that a schema lists, in all.
pub const MAX_WALKED_CATEGORY_BYTES: usize = 16 * 1024;
/// The most keys a working window may hold. A window lives in memory, so it has to stay a
/// sample.
pub const MAX_WORKING_WINDOW_KEYS: u32 = 50_000;
/// The most rows one block may hold. A block is what is near the screen.
pub const MAX_BLOCK_ROWS: usize = 10_000;
/// The most rows one collection of working rows may ask for.
pub const MAX_WORKING_ROWS: usize = 100_000;
/// The most values one connected column may hold.
pub const MAX_COLUMN_VALUES: usize = 1_000_000;
/// The widest `str.zfill` the engine takes, in characters. Polars writes the zeros through a
/// formatting width of 16 bits, and panics where the padding, the width less the length of the
/// string, is wider than this, in every build. A string long enough could be padded to more,
/// but the engine holds the width, which it can tell and the padding it cannot.
pub const MAX_ZFILL_CHARACTERS: u64 = 65_535;
/// The most bins that a count asks of `bin_intervals`, `bin_quantiles` or `bin_ranks`.
///
/// Polars allocates one breakpoint fewer than the count before it reads the column, and does so
/// for each group and each window that the call is evaluated on. A count of `2^32` would take
/// 16 GB of positions alone, and an allocation that fails ends the process. From the types that
/// `binning.rs` of `polars-ops` collects, a bin takes about 110 bytes at most: of
/// `bin_quantiles` of a `Decimal` column with `include_intervals`, which holds a `u32` position
/// of 4 bytes, a `usize` rank of 8, the value at it of 16, an optional copy of it of 32, and the
/// breakpoint and the two bounds that the result reads, of 16 each. A count at this bound thus
/// takes about 11 MB at one time on each thread that evaluates the call. These figures are
/// computed from the source, not measured.
pub const MAX_BIN_COUNT: u64 = 100_000;
/// The most keys a generated sample may have. The application's own sample has 400,000.
pub const MAX_SAMPLE_KEYS: u32 = 1_000_000;
/// The most filler columns a generated sample may add after the document columns. The
/// application's own sample has 292. A partition of 25,000 keys is collected in memory, so this
/// bounds its width. At this limit a partition has about 125,000 rows (at most 200,000), and its
/// filler columns take about 340 MB (at most about 550 MB), besides its intermediate columns and
/// the Parquet writer's buffers. With [`MAX_SAMPLE_KEYS`] the sample has about 5 million rows,
/// about 14 GB before compression and roughly 9 GB of Parquet at an assumed ratio of about two
/// thirds. These figures are computed from the generator's column types and its average of five
/// rows a key, not measured. A generation that is cancelled leaves its `.partial` directory until
/// the next generation of the same sample clears it.
pub const MAX_SAMPLE_FILLER_COLUMNS: u16 = 512;
/// The most estimated bytes one set of working rows may hold.
pub const MAX_WORKING_ROWS_BYTES: usize = 128 * 1024 * 1024;
/// The most estimated bytes of working rows the engine holds for its caller at a time.
///
/// A request that would make working rows is admitted while this much, less the most one set
/// may hold, is free, so the live rows never pass it. Requests in flight are not counted, so
/// the most the engine holds is this and the most one set may hold for each outstanding
/// request.
pub const MAX_LIVE_WORKING_BYTES: usize = 1024 * 1024 * 1024;
/// The most live leases the engine holds for its caller at a time: lazy frames, working
/// rows, connected columns and tables together.
pub const MAX_LIVE_LEASES: usize = 16_384;
/// The most working windows the engine holds for its caller at a time. A window is
/// the largest lease: it holds its rows, and the count is the only bound on it that is known
/// before it is loaded.
pub const MAX_LIVE_WORKING_WINDOWS: usize = 8;

/// What a request asked for more of than the engine allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Limit {
    /// The keys of a working window.
    WorkingWindowKeys,
    /// The rows of one block.
    BlockRows,
    /// The bytes of one block.
    BlockBytes,
    /// The rows of one collection of working rows.
    WorkingRows,
    /// The estimated bytes of one set of working rows.
    WorkingRowsBytes,
    /// The values of one connected column.
    ColumnValues,
    /// The keys of a generated sample.
    SampleKeys,
    /// The filler columns of a generated sample.
    SampleFillerColumns,
    /// The live leases of all kinds.
    LiveLeases,
    /// The live working windows.
    LiveWorkingWindows,
    /// The estimated bytes of all live working rows.
    LiveWorkingBytes,
    /// The characters a string is padded with zeros to by one call of `str.zfill`.
    ZfillCharacters,
    /// The bins that one call of a binning method is told to make by a count.
    BinCount,
}

impl Limit {
    /// The most the engine allows of this.
    #[must_use]
    pub const fn maximum(self) -> u64 {
        match self {
            Self::WorkingWindowKeys => MAX_WORKING_WINDOW_KEYS as u64,
            Self::BlockRows => MAX_BLOCK_ROWS as u64,
            Self::BlockBytes => MAX_BLOCK_BYTES,
            Self::WorkingRows => MAX_WORKING_ROWS as u64,
            Self::WorkingRowsBytes => MAX_WORKING_ROWS_BYTES as u64,
            Self::ColumnValues => MAX_COLUMN_VALUES as u64,
            Self::SampleKeys => MAX_SAMPLE_KEYS as u64,
            Self::SampleFillerColumns => MAX_SAMPLE_FILLER_COLUMNS as u64,
            Self::LiveLeases => MAX_LIVE_LEASES as u64,
            Self::LiveWorkingWindows => MAX_LIVE_WORKING_WINDOWS as u64,
            Self::LiveWorkingBytes => MAX_LIVE_WORKING_BYTES as u64,
            Self::ZfillCharacters => MAX_ZFILL_CHARACTERS,
            Self::BinCount => MAX_BIN_COUNT,
        }
    }

    /// Whether `requested` of this is no more than the engine allows.
    ///
    /// # Errors
    ///
    /// The [`LimitExceeded`] naming this limit and the amount asked for, where it is more.
    pub const fn within(self, requested: u64) -> Result<(), LimitExceeded> {
        if requested > self.maximum() {
            return Err(LimitExceeded::new(self, requested));
        }
        Ok(())
    }

    /// Refuses `requested` of this when it is more than the engine allows.
    ///
    /// # Errors
    ///
    /// A [`LimitExceeded`] error naming this limit and the amount asked for.
    pub fn check(self, requested: u64) -> Result<(), EngineError> {
        self.within(requested).map_err(EngineError::limit_exceeded)
    }
}

impl fmt::Display for Limit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let maximum = self.maximum();
        match self {
            Self::WorkingWindowKeys => write!(f, "a working window holds at most {maximum} keys"),
            Self::BlockRows => write!(f, "a block holds at most {maximum} rows"),
            Self::BlockBytes => write!(f, "a block holds at most {maximum} bytes"),
            Self::WorkingRows => write!(f, "working rows hold at most {maximum} rows"),
            Self::WorkingRowsBytes => write!(f, "working rows hold at most {maximum} bytes"),
            Self::ColumnValues => write!(f, "a column holds at most {maximum} values"),
            Self::SampleKeys => write!(f, "a sample holds at most {maximum} keys"),
            Self::SampleFillerColumns => {
                write!(f, "a sample holds at most {maximum} filler columns")
            }
            Self::LiveLeases => write!(f, "the engine keeps at most {maximum} leases at a time"),
            Self::LiveWorkingWindows => write!(
                f,
                "the engine keeps at most {maximum} working windows at a time"
            ),
            Self::LiveWorkingBytes => write!(
                f,
                "the engine keeps at most {maximum} bytes of working rows at a time"
            ),
            Self::ZfillCharacters => {
                write!(f, "`str.zfill` takes a `length` of at most {maximum}")
            }
            Self::BinCount => write!(f, "a count of bins is at most {maximum}"),
        }
    }
}

/// A request asked for more than a [`Limit`] allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LimitExceeded {
    limit: Limit,
    requested: u64,
}

impl LimitExceeded {
    /// A request for `requested` of what `limit` bounds.
    #[must_use]
    pub const fn new(limit: Limit, requested: u64) -> Self {
        Self { limit, requested }
    }

    /// What the request asked for more of than the engine allows.
    #[must_use]
    pub const fn limit(self) -> Limit {
        self.limit
    }

    /// The amount the request asked for, or the least amount known to be past the limit when
    /// the engine stopped counting.
    #[must_use]
    pub const fn requested(self) -> u64 {
        self.requested
    }
}

impl fmt::Display for LimitExceeded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.limit {
            // What a call asks for is said with its count, which is the point of refusing it. The
            // words name the method and the parameter, so they stand alone where no parameter
            // comes before them.
            Limit::ZfillCharacters | Limit::BinCount => {
                write!(f, "{}, not {}", self.limit, self.requested)
            }
            _ => self.limit.fmt(f),
        }
    }
}

impl std::error::Error for LimitExceeded {}

/// Refuses a working window of `keys` whole keys when it is more than a window may hold.
///
/// # Errors
///
/// A [`LimitExceeded`] error for [`Limit::WorkingWindowKeys`].
pub fn check_working_window_keys(keys: u32) -> Result<(), EngineError> {
    Limit::WorkingWindowKeys.check(u64::from(keys))
}

/// Refuses a block of `rows` rows when it is more than a block may hold.
///
/// # Errors
///
/// A [`LimitExceeded`] error for [`Limit::BlockRows`].
pub fn check_block_rows(rows: usize) -> Result<(), EngineError> {
    Limit::BlockRows.check(rows as u64)
}

/// Refuses a collection of `rows` working rows when it is more than a collection may ask for.
///
/// # Errors
///
/// A [`LimitExceeded`] error for [`Limit::WorkingRows`].
pub fn check_working_rows(rows: usize) -> Result<(), EngineError> {
    Limit::WorkingRows.check(rows as u64)
}

/// Refuses a sample of more keys or filler columns than a sample may have.
///
/// # Errors
///
/// A [`LimitExceeded`] error for [`Limit::SampleKeys`] or [`Limit::SampleFillerColumns`].
pub fn check_sample(spec: SampleSpec) -> Result<(), EngineError> {
    Limit::SampleKeys.check(u64::from(spec.keys))?;
    Limit::SampleFillerColumns.check(u64::from(spec.filler_columns))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_string_padded_with_zeros_to_65535_characters_is_taken_and_one_more_is_refused() {
        assert_eq!(Limit::ZfillCharacters.within(MAX_ZFILL_CHARACTERS), Ok(()));
        let over = Limit::ZfillCharacters
            .within(MAX_ZFILL_CHARACTERS + 1)
            .unwrap_err();
        assert_eq!(
            over,
            LimitExceeded::new(Limit::ZfillCharacters, MAX_ZFILL_CHARACTERS + 1)
        );
        assert_eq!(
            over.to_string(),
            "`str.zfill` takes a `length` of at most 65535, not 65536"
        );
        assert_eq!(
            Limit::ZfillCharacters.check(u64::MAX).unwrap_err().limit(),
            Some(LimitExceeded::new(Limit::ZfillCharacters, u64::MAX))
        );
    }

    #[test]
    fn a_count_of_100000_bins_is_taken_and_one_more_is_refused() {
        assert_eq!(Limit::BinCount.within(100_000), Ok(()));
        let over = Limit::BinCount.within(100_001).unwrap_err();
        assert_eq!(over, LimitExceeded::new(Limit::BinCount, 100_001));
        assert_eq!(
            over.to_string(),
            "a count of bins is at most 100000, not 100001"
        );
    }

    #[test]
    fn a_request_at_a_limit_is_taken_and_one_past_it_is_refused_in_the_limit_s_words() {
        assert!(check_working_window_keys(MAX_WORKING_WINDOW_KEYS).is_ok());
        let error = check_working_window_keys(MAX_WORKING_WINDOW_KEYS + 1).unwrap_err();
        assert_eq!(
            error.limit(),
            Some(LimitExceeded::new(
                Limit::WorkingWindowKeys,
                u64::from(MAX_WORKING_WINDOW_KEYS) + 1
            ))
        );
        assert_eq!(
            error.to_string(),
            "a working window holds at most 50000 keys"
        );

        assert!(check_block_rows(MAX_BLOCK_ROWS).is_ok());
        assert_eq!(
            check_block_rows(MAX_BLOCK_ROWS + 1)
                .unwrap_err()
                .to_string(),
            "a block holds at most 10000 rows"
        );
        assert!(check_working_rows(MAX_WORKING_ROWS).is_ok());
        assert!(check_working_rows(MAX_WORKING_ROWS + 1).is_err());
        assert!(check_block_rows(usize::MAX).is_err());

        let sample = |keys, filler_columns| SampleSpec {
            keys,
            filler_columns,
        };
        assert!(check_sample(sample(MAX_SAMPLE_KEYS, MAX_SAMPLE_FILLER_COLUMNS)).is_ok());
        assert_eq!(
            check_sample(sample(MAX_SAMPLE_KEYS + 1, 0))
                .unwrap_err()
                .limit()
                .map(LimitExceeded::limit),
            Some(Limit::SampleKeys)
        );
        assert_eq!(
            check_sample(sample(1, MAX_SAMPLE_FILLER_COLUMNS + 1))
                .unwrap_err()
                .limit()
                .map(LimitExceeded::limit),
            Some(Limit::SampleFillerColumns)
        );
        assert!(check_sample(sample(u32::MAX, u16::MAX)).is_err());
    }
}
