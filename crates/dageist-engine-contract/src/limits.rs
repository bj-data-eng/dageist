//! The limits the engine holds a request to.
//!
//! The engine owns what one request may make it hold. A caller that asks for more is
//! refused with a [`LimitExceeded`] before the work starts, and the engine goes on serving
//! the requests that follow. A limit is a fixed number, so it is the same for every client:
//! the host does not repeat it, it asks the engine's own functions.
//!
//! One limit is of a call and not of what the engine keeps: [`Limit::ZfillCharacters`], the width
//! of `str.zfill`, which the engine holds to 65,535 characters where Polars panics on a padding
//! past it. How much memory a request may take is the engine's settings and Polars' own to bound,
//! so no limit here counts the memory of a call.
//!
//! The limits on what the engine keeps for its caller (leases, windows and working-row bytes) are
//! checked against what is live when a request is admitted, and requests in flight are not
//! counted. The engine can therefore pass each of them, by at most one lease, one window or one
//! worst-case set of working rows for each of its
//! [`MAX_OUTSTANDING_REQUESTS`](crate::wire::MAX_OUTSTANDING_REQUESTS) outstanding requests.
//! The limits on bytes are checked as the data is built or announced: they bound what the engine
//! streams and holds, not the allocation of the one request that builds it.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::EngineError;
use crate::SampleSpec;
use crate::wire::MAX_BLOCK_BYTES;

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
            Limit::ZfillCharacters => write!(f, "{}, not {}", self.limit, self.requested),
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
