//! The limits the engine holds a request to.
//!
//! The engine owns what one request may make it hold. A caller that asks for more is
//! refused with a [`LimitExceeded`] before the work starts, and the engine goes on serving
//! the requests that follow. A limit is a fixed number, so it is the same for every client:
//! the host does not repeat it, it asks the engine's own functions.
//!
//! The budget of what one call may make is held beside them. Polars builds a range, a repeat, a
//! padded text or a split text at once and refuses no size first, so that a call whose count a
//! number decides can ask for more than a machine holds. A call that makes values of a count, a
//! length, an interval or bounds is therefore refused before Polars is asked, in two parts:
//!
//! - each count or length of one value (one range, one repeat, one padding width, one split's
//!   fields) is held to the most a column holds, and `str.zfill` to what Polars writes zeros for;
//!   where one value of the typed arguments passes it the walk refuses the call by the rule
//!   `values-fit-the-budget`;
//! - what one call makes in all in one run, across every row, group and batch, is held in bytes
//!   to the bytes of one set of working rows ([`Limit::MadeBytes`]), counted at no less than
//!   Polars makes (a padded text and its fill, a value of a range at the width of its dtype and at
//!   eight bytes at the least, a field of a split by its view, its name and the text it is cut
//!   from). The engine refuses the run where it builds the call, before the call makes a value.
//!   The memory is what the total guards, so that a short padding of many rows is taken and a long
//!   one is not.
//!
//! The limits on what the engine keeps for its caller (leases, windows and working-row bytes) are
//! checked against what is live when a request is admitted, and requests in flight are not
//! counted. The engine can therefore pass each of them, by at most one lease, one window or one
//! worst-case set of working rows for each of its [`MAX_OUTSTANDING_REQUESTS`](crate::wire::MAX_OUTSTANDING_REQUESTS) outstanding requests.
//! The limits on bytes are checked as the data is built or announced: they bound what the engine
//! streams and holds, not the allocation of the one request that builds it.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::EngineError;
use crate::SampleSpec;
use crate::wire::MAX_BLOCK_BYTES;

/// The most keys a working window may hold. A window lives in memory, so it has to stay a
/// sample.
pub const MAX_WINDOW_KEYS: u32 = 50_000;
/// The most rows one block may hold. A block is what is near the screen.
pub const MAX_BLOCK_ROWS: usize = 10_000;
/// The most rows one collection of working rows may ask for.
pub const MAX_WORKING_ROWS: usize = 100_000;
/// The most values one connected column may hold.
pub const MAX_COLUMN_VALUES: usize = 1_000_000;
/// The most values, characters or fields one call may make: a range, a repeat, a linear space, a
/// padded text or a split text. It is the most values a column holds, so that no call makes more
/// than a column.
pub const MAX_MADE_VALUES: u64 = MAX_COLUMN_VALUES as u64;
/// The most fields one split makes of a text. A field of a struct takes from 1.7 KB for a table of
/// one row to 11 KB for one of eight and more at eight threads (19 KB at sixteen and 31 KB at
/// thirty-two), measured of Python Polars 2.2.0, so that a split into 8,192 fields takes about 90 MB
/// of eight rows at eight threads, and one into a million would take over a gigabyte. The bytes
/// are counted by the threads of the pool, so that on a pool of more than eight threads a split of
/// the most fields over seven rows or more passes `MAX_WORKING_ROWS_BYTES` and is refused where it
/// is run.
pub const MAX_SPLIT_FIELDS: u64 = 8_192;
/// The most characters `str.zfill` pads a text to. Polars writes the zeros by a width that a format
/// holds in 16 bits, and panics on a longer one, so that it is the budget of `zfill`.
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
pub const MAX_LIVE_WINDOWS: usize = 8;

/// What a request asked for more of than the engine allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Limit {
    /// The keys of a working window.
    WindowKeys,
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
    LiveWindows,
    /// The estimated bytes of all live working rows.
    LiveWorkingBytes,
    /// The values one range, repeat or linear space makes.
    MadeValues,
    /// The characters one padded text holds.
    MadeCharacters,
    /// The characters one text padded with zeros holds.
    MadeZeros,
    /// The fields of one struct a text is split into.
    MadeFields,
    /// The estimated bytes one call makes in all in one run.
    MadeBytes,
}

impl Limit {
    /// The most the engine allows of this.
    #[must_use]
    pub const fn maximum(self) -> u64 {
        match self {
            Self::WindowKeys => MAX_WINDOW_KEYS as u64,
            Self::BlockRows => MAX_BLOCK_ROWS as u64,
            Self::BlockBytes => MAX_BLOCK_BYTES,
            Self::WorkingRows => MAX_WORKING_ROWS as u64,
            Self::WorkingRowsBytes => MAX_WORKING_ROWS_BYTES as u64,
            Self::ColumnValues => MAX_COLUMN_VALUES as u64,
            Self::SampleKeys => MAX_SAMPLE_KEYS as u64,
            Self::SampleFillerColumns => MAX_SAMPLE_FILLER_COLUMNS as u64,
            Self::LiveLeases => MAX_LIVE_LEASES as u64,
            Self::LiveWindows => MAX_LIVE_WINDOWS as u64,
            Self::LiveWorkingBytes => MAX_LIVE_WORKING_BYTES as u64,
            Self::MadeValues | Self::MadeCharacters => MAX_MADE_VALUES,
            Self::MadeFields => MAX_SPLIT_FIELDS,
            Self::MadeZeros => MAX_ZFILL_CHARACTERS,
            Self::MadeBytes => MAX_WORKING_ROWS_BYTES as u64,
        }
    }

    /// What one call makes that this limit counts, where it is the budget of a call.
    #[must_use]
    pub const fn made(self) -> Option<Made> {
        match self {
            Self::MadeValues => Some(Made::Values),
            Self::MadeCharacters => Some(Made::Characters),
            Self::MadeZeros => Some(Made::Zeros),
            Self::MadeFields => Some(Made::Fields),
            Self::MadeBytes => Some(Made::Bytes),
            _ => None,
        }
    }

    /// Refuses `requested` of this when it is more than the engine allows.
    ///
    /// # Errors
    ///
    /// A [`LimitExceeded`] error naming this limit and the amount asked for.
    pub fn check(self, requested: u64) -> Result<(), EngineError> {
        if requested > self.maximum() {
            return Err(EngineError::limit_exceeded(LimitExceeded::new(
                self, requested,
            )));
        }
        Ok(())
    }
}

impl fmt::Display for Limit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let maximum = self.maximum();
        match self {
            Self::WindowKeys => write!(f, "a working window holds at most {maximum} keys"),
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
            Self::LiveWindows => write!(
                f,
                "the engine keeps at most {maximum} working windows at a time"
            ),
            Self::LiveWorkingBytes => write!(
                f,
                "the engine keeps at most {maximum} bytes of working rows at a time"
            ),
            Self::MadeValues => write!(f, "one call makes at most {maximum} values"),
            Self::MadeCharacters => {
                write!(f, "one call pads a text to at most {maximum} characters")
            }
            Self::MadeZeros => write!(
                f,
                "one call pads a text with zeros to at most {maximum} characters"
            ),
            Self::MadeFields => write!(f, "one call splits a text into at most {maximum} fields"),
            Self::MadeBytes => write!(
                f,
                "one call makes at most {maximum} estimated bytes in all in one run"
            ),
        }
    }
}

/// What one call makes that the budget of a call counts: the only limits a call is held to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Made {
    /// The values of one range, repeat or linear space.
    Values,
    /// The characters of one padded text.
    Characters,
    /// The characters of one text padded with zeros, which Polars cannot write past a width of 16
    /// bits.
    Zeros,
    /// The fields of one struct a text is split into.
    Fields,
    /// The estimated bytes that the values, texts and fields one call makes hold in all, across
    /// every row, group and batch of one run.
    Bytes,
}

impl Made {
    /// The limit of a call that this is held to.
    #[must_use]
    pub const fn limit(self) -> Limit {
        match self {
            Self::Values => Limit::MadeValues,
            Self::Characters => Limit::MadeCharacters,
            Self::Zeros => Limit::MadeZeros,
            Self::Fields => Limit::MadeFields,
            Self::Bytes => Limit::MadeBytes,
        }
    }

    /// Refuses a call that asks to make `requested` of this where that is more than it may. Unlike
    /// [`Limit::check`] it gives the refusal itself, which a refusal of a call carries until the
    /// engine answers with it.
    ///
    /// # Errors
    ///
    /// A [`LimitExceeded`] that names the limit and the count.
    pub const fn check(self, requested: u64) -> Result<(), LimitExceeded> {
        let limit = self.limit();
        if requested > limit.maximum() {
            return Err(LimitExceeded::new(limit, requested));
        }
        Ok(())
    }

    /// The word that names what is made, as the words of a refusal and an error of a run say it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Values => "values",
            Self::Characters => "characters",
            Self::Zeros => "zeros",
            Self::Fields => "fields",
            Self::Bytes => "bytes",
        }
    }

    /// What is made that a word names.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [
            Self::Values,
            Self::Characters,
            Self::Zeros,
            Self::Fields,
            Self::Bytes,
        ]
        .into_iter()
        .find(|made| made.name() == name)
    }

    const fn words(self) -> &'static str {
        match self {
            Self::Values => "values",
            Self::Characters | Self::Zeros => "characters",
            Self::Fields => "fields",
            Self::Bytes => "bytes",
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
        // What a call asks to make is said with its count, which is the point of refusing it.
        match self.limit.made() {
            Some(Made::Bytes) => write!(
                f,
                "asks for {} bytes, more than the budget of {} bytes that one call may make in \
                 all in one run",
                self.requested,
                self.limit.maximum()
            ),
            Some(made) => write!(
                f,
                "asks for {} {}, more than the budget of {} that one call may make",
                self.requested,
                made.words(),
                self.limit.maximum()
            ),
            None => self.limit.fmt(f),
        }
    }
}

impl std::error::Error for LimitExceeded {}

/// Refuses a working window of `keys` whole keys when it is more than a window may hold.
///
/// # Errors
///
/// A [`LimitExceeded`] error for [`Limit::WindowKeys`].
pub fn check_window_keys(keys: u32) -> Result<(), EngineError> {
    Limit::WindowKeys.check(u64::from(keys))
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
    fn a_request_at_a_limit_is_taken_and_one_past_it_is_refused_in_the_limit_s_words() {
        assert!(check_window_keys(MAX_WINDOW_KEYS).is_ok());
        let error = check_window_keys(MAX_WINDOW_KEYS + 1).unwrap_err();
        assert_eq!(
            error.limit(),
            Some(LimitExceeded::new(
                Limit::WindowKeys,
                u64::from(MAX_WINDOW_KEYS) + 1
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

    #[test]
    fn a_call_at_its_budget_is_taken_and_one_past_it_is_refused_with_its_count_in_the_words() {
        for (made, words) in [
            (Made::Values, "values"),
            (Made::Characters, "characters"),
            (Made::Zeros, "characters"),
            (Made::Fields, "fields"),
        ] {
            let limit = made.limit();
            assert_eq!(limit.made(), Some(made));
            assert_eq!(Made::from_name(made.name()), Some(made));
            let most = limit.maximum();
            assert_eq!(made.check(0), Ok(()), "{limit:?}");
            assert_eq!(made.check(most), Ok(()), "{limit:?}");
            let over = made.check(most + 1).unwrap_err();
            assert_eq!(over, LimitExceeded::new(limit, most + 1));
            assert_eq!(
                over.to_string(),
                format!(
                    "asks for {} {words}, more than the budget of {most} that one call may make",
                    most + 1
                )
            );
            let error = limit.check(most + 1).unwrap_err();
            assert_eq!(error.limit(), Some(over));
        }
        assert_eq!(MAX_MADE_VALUES, MAX_COLUMN_VALUES as u64);
        assert_eq!(Limit::MadeZeros.maximum(), 65_535);
    }

    #[test]
    fn what_a_call_makes_in_all_is_held_to_the_bytes_of_one_set_of_working_rows() {
        let most = MAX_WORKING_ROWS_BYTES as u64;
        assert_eq!(Limit::MadeBytes.maximum(), most);
        assert_eq!(Limit::MadeBytes.made(), Some(Made::Bytes));
        assert_eq!(Made::from_name("bytes"), Some(Made::Bytes));
        assert_eq!(Made::Bytes.check(most), Ok(()));
        let over = Made::Bytes.check(most + 1).unwrap_err();
        assert_eq!(over, LimitExceeded::new(Limit::MadeBytes, most + 1));
        assert_eq!(
            over.to_string(),
            format!(
                "asks for {} bytes, more than the budget of {most} bytes that one call may make \
                 in all in one run",
                most + 1
            )
        );
        assert_eq!(
            Limit::MadeBytes.check(most + 1).unwrap_err().limit(),
            Some(over)
        );
    }

    #[test]
    fn a_split_makes_no_more_fields_than_the_memory_each_takes_leaves_one_set_of_working_rows() {
        // Each field of a struct takes 1.7 KB of memory for a table of one row and 11 KB for one of
        // eight, measured of Python Polars 2.2.0, so that a split of more than 8,192 fields makes
        // more than a set of working rows holds.
        assert_eq!(Limit::MadeFields.maximum(), 8_192);
        assert_eq!(MAX_SPLIT_FIELDS, 8_192);
    }
}
