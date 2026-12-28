//! Choice words shared by the metadata and backend argument readers.

pub const HOW: &[&str] = &["inner", "left", "right", "full", "semi", "anti", "cross"];
/// The words Python's `concat` and `union` take for `how`.
pub const CONCAT_HOW: &[&str] = &[
    "vertical",
    "vertical_relaxed",
    "diagonal",
    "diagonal_relaxed",
    "horizontal",
    "horizontal_extend",
    "align",
    "align_full",
    "align_inner",
    "align_left",
    "align_right",
];
/// The words Python's `join_where` takes for `how`: the rows without a match that it keeps.
pub const JOIN_WHERE_HOW: &[&str] = &["inner", "left", "right", "full"];
pub const VALIDATE: &[&str] = &["m:m", "m:1", "1:m", "1:1"];
pub const MAINTAIN_ORDER: &[&str] = &["none", "left", "right", "left_right", "right_left"];
/// The words Python's `update` takes for `how`, the join strategy it matches the rows by.
pub const UPDATE_HOW: &[&str] = &["left", "inner", "full"];
/// The words Python's `match_to_schema` takes for `missing_columns`, and for
/// `missing_struct_fields`: what a column of `schema` that the table lacks gives, a column of nulls
/// or an error.
pub const MISSING_COLUMNS: &[&str] = &["insert", "raise"];
/// The words Python's `match_to_schema` takes for `extra_columns`, and for
/// `extra_struct_fields`: what a column of the table that `schema` lacks gives, a table without it
/// or an error.
pub const EXTRA_COLUMNS: &[&str] = &["ignore", "raise"];
/// The words Python's `match_to_schema` takes for `integer_cast` and `float_cast`: whether a column
/// is cast to the wider dtype that `schema` gives it.
pub const UPCAST: &[&str] = &["upcast", "forbid"];
/// The words Python's `sink_csv` and `sink_ndjson` take for `compression`, the codec of the whole
/// file.
pub const EXTERNAL_COMPRESSION: &[&str] = &["uncompressed", "gzip", "zstd"];
/// The words Python's `sink_csv` takes for `quote_style`: which fields it quotes.
pub const CSV_QUOTE_STYLE: &[&str] = &["necessary", "always", "non_numeric", "never"];
/// The words Python's `sink_ipc` takes for `compression`, the codec of its record batches.
pub const IPC_COMPRESSION: &[&str] = &["uncompressed", "lz4", "zstd"];
/// The words Python's `sink_parquet` takes for `compression`, the codec of its data pages.
pub const PARQUET_COMPRESSION: &[&str] =
    &["lz4", "uncompressed", "snappy", "gzip", "brotli", "zstd"];
/// The words Python's `join_asof` takes for `strategy`, which key of `other` it matches: the last
/// that is not above the key of the table, the first that is not below it, or the nearest.
pub const ASOF_STRATEGY: &[&str] = &["backward", "forward", "nearest"];
pub const BUILD_SIDE: &[&str] = &[
    "auto",
    "prefer_left",
    "prefer_right",
    "force_left",
    "force_right",
];
/// The words Python's `TimeUnit` takes: the unit a `Datetime` or a `Duration` counts in.
pub const TIME_UNIT: &[&str] = &["ns", "us", "ms"];
/// The words Python's `epoch` takes for `time_unit`: the three units of a `TimeUnit`, and seconds
/// and days, which `epoch` works out of them.
pub const EPOCH_UNIT: &[&str] = &["ns", "us", "ms", "s", "d"];
/// The words Python's `Ambiguous` takes: which of the two datetimes an ambiguous datetime, at a DST
/// transition, stands for, and what to do where no word is given.
pub const AMBIGUOUS: &[&str] = &["earliest", "latest", "raise", "null"];
/// The words Python's `replace_time_zone` takes for `non_existent`: what a non-existent datetime,
/// at a DST transition, gives.
pub const NON_EXISTENT: &[&str] = &["raise", "null"];
/// The words Python's `add_business_days` takes for `roll`: what a `Date` that is no business day
/// gives, an error, the next business day or the one before.
pub const BUSINESS_ROLL: &[&str] = &["raise", "forward", "backward"];
pub const COLUMN_NAMING: &[&str] = &["auto", "combine"];
pub const MAPPING_STRATEGY: &[&str] = &["group_to_rows", "join", "explode"];
/// The words Python's binding takes for `mode`. Polars' enum also has `to_zero`, which the
/// documentation lists and the binding refuses, as `truncate` does it.
pub const ROUND_MODE: &[&str] = &["half_to_even", "half_away_from_zero"];
/// The units `date_diff` counts in, as Python's `DateDiffUnit` lists them.
pub const DATE_DIFF_UNIT: &[&str] = &[
    "year",
    "quarter",
    "month",
    "week",
    "day",
    "hour",
    "minute",
    "second",
    "millisecond",
    "microsecond",
    "nanosecond",
];
/// The words Python's `is_between` takes for `closed`, which sides of the interval hold their
/// bound.
pub const CLOSED: &[&str] = &["both", "left", "right", "none"];
/// The words of `label` of `group_by_dynamic`.
pub const LABEL: &[&str] = &["left", "right", "datapoint"];
/// The words of `start_by` of `group_by_dynamic`.
pub const START_BY: &[&str] = &[
    "window",
    "datapoint",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];
/// The words Python's `fill_null` takes for `strategy`, which `parse_fill_null_strategy` in the
/// binding reads. `forward` and `backward` are the strategies `limit` bounds.
pub const FILL_STRATEGY: &[&str] = &["forward", "backward", "min", "max", "mean", "zero", "one"];
/// The words Python's `unique` takes for `keep`, which of the rows that repeat it keeps: the first
/// or the last, any one, or none of them.
pub const UNIQUE_KEEP: &[&str] = &["first", "last", "any", "none"];
/// The words Python's `interpolate` takes for `method`, which the binding reads: the value
/// between two values at equal steps, or the nearer of the two.
pub const INTERPOLATION: &[&str] = &["linear", "nearest"];
/// The words Python's `rank` takes for `method`, which the binding reads.
pub const RANK_METHOD: &[&str] = &["average", "min", "max", "dense", "ordinal", "random"];
/// The words Python's `corr` takes for `method`, which Python checks: the correlation of the values
/// or of their ranks.
pub const CORRELATION_METHOD: &[&str] = &["pearson", "spearman"];
/// The words Python's `rolling_rank` takes for `method`, which the binding reads: the ties of
/// `rank` but `ordinal`, which a window does not rank by.
pub const ROLLING_RANK_METHOD: &[&str] = &["average", "min", "max", "dense", "random"];
/// The words Python's `quantile` takes for `interpolation`, which the binding reads, in the order
/// Python's `QuantileMethod` lists them.
pub const QUANTILE_METHOD: &[&str] = &[
    "nearest",
    "higher",
    "lower",
    "midpoint",
    "linear",
    "equiprobable",
];
/// The words Python's `approx_quantile` takes for `method`, which Python checks and Polars reads.
pub const APPROX_QUANTILE_METHOD: &[&str] = &["auto", "kll", "req_lo", "req_hi", "req_both"];
/// The words Python's `approx_quantile` takes for `error_tightness`: `formal` is Polars'
/// `use_formal_bound`.
pub const ERROR_TIGHTNESS: &[&str] = &["empirical", "formal"];
/// The words Python's `search_sorted` takes for `side`: which index among values that are equal to
/// the one looked for, the first, the last or any.
pub const SEARCH_SIDE: &[&str] = &["any", "left", "right"];
/// Python's `diff` takes `ignore` and `drop` for `null_behavior`. `drop` leaves out the values that
/// have none before them, as many as `n` says, so it gives as many values as the rows less `n`, a
/// count the data decide.
pub const NULL_BEHAVIOR: &[&str] = &["ignore", "drop"];
/// The words Python's `normalize` takes for `form`, which Python checks before it asks Polars: the
/// four forms of the Unicode normalization.
pub const UNICODE_FORM: &[&str] = &["NFC", "NFKC", "NFD", "NFKD"];
/// The words Python's `scan_csv` takes for `encoding`: whether bytes that are not UTF-8 are an
/// error or replaced.
pub const CSV_ENCODING: &[&str] = &["utf8", "utf8-lossy"];
/// The words Python's `encode` and `decode` of `str` and `bin` take for `encoding`, Python's
/// `TransferEncoding`, which Python checks before it asks Polars.
pub const TRANSFER_ENCODING: &[&str] = &["hex", "base64"];
/// The words of `unit` of `bin.size`, as Python's `SizeUnit` lists them. Python's `scale_bytes`
/// also takes `bytes`, `kilobytes`, `megabytes`, `gigabytes` and `terabytes`, each the same as one
/// of these.
pub const SIZE_UNIT: &[&str] = &["b", "kb", "mb", "gb", "tb"];
/// The words of `endianness` of `bin.reinterpret`, as Python's `Endianness` lists them. Python's
/// binding also takes them in any case.
pub const ENDIANNESS: &[&str] = &["little", "big"];
