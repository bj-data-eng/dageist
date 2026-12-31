# Omitted Forms

The catalogue keeps a form out in three ways. Each way has one owner in the
source. This page maps the owners and holds the list of panics that no rule
refuses.

## The Three Lists

- A whole item has no entry. [`left_out.rs`](../../../../crates/dageist-catalog/src/left_out.rs)
  lists the item with its `Reason`. The comment before `LEFT_OUT` gives the
  reason of each `NeverOffered` item, the forms of a catalogued parameter that
  wait, and the other spellings of a choice that are not offered, such as
  `kilobytes` for `kb` of `unit` of `bin.size`.
- A form of one parameter is omitted, and the entry stands.
  [`omitted.rs`](../../../../crates/dageist-catalog/src/omitted.rs) lists the
  form with its Polars issue and its rule. [omit-a-deprecated-form.md](omit-a-deprecated-form.md)
  gives the procedure.
- A form on which Polars panics is refused by a rule, and the entry stands. The
  table below lists these rules.

[The catalogue reference](../../../../docs/reference/catalogue.md) lists the
[left-out items](../../../../docs/reference/catalogue.md#left-out-items) and the
[omitted forms](../../../../docs/reference/catalogue.md#omitted-forms) in full.
Its generator reads them from the source.

## The Rules For Forms That Panic

The `Rule` enum in
[`refusal.rs`](../../../../crates/dageist-engine-contract/src/refusal.rs) says
what Polars does with each form. The words that the refusal gives are in
`rule_statement` in
[`rules.rs`](../../../../crates/dageist-catalog/src/allowed/rules.rs). The walk
applies the rules in
[`forms.rs`](../../../../crates/dageist-editor/src/document/walk/forms.rs).
Each grid holds its rule to Polars. The walk and Polars agree on each cell,
except the cells that a `Known` line names.

| Rule | The form that it refuses | Grid |
| --- | --- | --- |
| `cat-method-takes-categories` | `cat.len_bytes`, `len_chars`, `starts_with`, `ends_with` and `slice` of a value that is no `Categorical` and no `Enum`. Polars panics at execution. | [`cat_methods.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/cat_methods.rs) |
| `cat-to-takes-codes` | `cat.to` of a `String` or a `Struct`. Polars takes a `String` as codes, so that a string that is no number becomes a null with no error. It panics at execution on a `Struct` with rows. | [`cat_methods.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/cat_methods.rs) |
| `external-compression-level-fits-the-compression` | `compression_level` from 10 to `2^32 - 2` of `sink_csv` or `sink_ndjson` with `compression="gzip"`. Polars panics as it writes. | [`writers_csv.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/writers_csv.rs), [`writers_ndjson.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/writers_ndjson.rs) |
| `float-precision-fits` | `float_precision` of 65536 or more of `sink_csv`. Polars panics where a float column has a value. | [`writers_csv.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/writers_csv.rs) |
| `size-in-rows-fits-the-index` | `row_group_size` of `sink_parquet` or `record_batch_size` of `sink_ipc` of 2^32 or more. Polars panics as it writes. | [`writers.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/writers.rs), [`writers_ipc.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/writers_ipc.rs) |
| `json-lines-hold-no-binary` | `sink_ndjson` of a table that holds `Binary` at any depth. Polars panics as it writes a row. | [`writers_ndjson.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/writers_ndjson.rs) |
| `array-interpolate-keeps-its-dtype` | A linear `interpolate` of an `Array` that holds a dtype that Polars stores as another dtype. Polars gives the stored values under the dtype of its schema, or panics. | [`interpolate.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/interpolate.rs) |
| `asof-nearest-needs-a-distance` | `strategy="nearest"` of `join_asof` beside a `Boolean`, `String`, `Binary` or `Categorical` key. Polars panics where `by` is given. | [`join_asof.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/join_asof.rs) |
| `asof-tolerance-fits-the-key` | A duration string as `tolerance` of `join_asof` beside a key that is not temporal, among other keys that do not fit. Polars panics at schema resolution. | [`join_asof.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/join_asof.rs) |
| `is-in-takes-a-list` | `is_in` of a collection nested as deeply as the value it follows. Polars deprecates this form. | [`membership.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/membership.rs) |
| `json-encode-takes-no-binary` | `struct.json_encode` of a value that holds `Binary` at any depth. Polars panics at execution. | [`json_encode.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/json_encode.rs) |
| `lookup-list-is-typed` | `is_in` of a value made of literals alone, or of an integer other than `Int32`, in a list of numeric literals without an explicit dtype. | [`lookup_without_dtype.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/lookup_without_dtype.rs) |
| `open-number-is-not-floor-divided-by-a-null` | `floordiv` or `truncdiv` of a numeric literal without an explicit dtype by a null without a numeric dtype. | [`floor_division.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/floor_division.rs) |
| `moment-is-not-shifted-in-an-open-number` | `shift` of a `Date`, `Datetime`, `Duration` or `Time` with a fill that is a numeric literal without an explicit dtype. | [`shift_fill.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/shift_fill.rs), [`shift_contexts.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/shift_contexts.rs) |
| `shift-fill-meets-the-shifted-dtype` | `shift` with a fill that has no supertype with the shifted dtype, such as a numeric literal without an explicit dtype as the fill of a `Struct`. | [`literal.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/literal.rs), [`frame_fills.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/frame_fills.rs) |
| `struct-is-no-bound-of-a-literal` | `clip` of a literal with a `Struct` as a bound. | [`struct_clip.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/struct_clip.rs) |
| `struct-key-is-not-filled-with-a-number` | `fill_null` of a `Struct` key of a grouping with a numeric literal without an explicit dtype. | [`struct_fill_key.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/struct_fill_key.rs) |

The tables never run the form that `is-in-takes-a-list` refuses. They measure
the current form: a list or an array given to the value. The fuzz target draws
`is_in` only where a focus names it, so that no case it draws holds the omitted
form.

## Panics That No Rule Refuses

The worker answers each of these as "Polars panicked". The grid that holds the
cells names the outcome in a `Known` line.

- `sink_csv` of a `Date` or a `Datetime` outside the calendar that Polars
  formats by. The values decide it. The `Known` lines are in
  [`writers_csv.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/writers_csv.rs).
- `struct.json_encode` of a value that Polars plans with an unknown part, so that the planned dtype
  does not show its `Binary`. An example is a `coalesce` of a `Binary` and a condition of a `Date`
  and an integer literal without a dtype
  ([#227](https://github.com/bj-data-eng/dageist/issues/227)). The walk cannot tell its dtype, and
  [`json_encode.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/json_encode.rs) counts the
  cells. `json-lines-hold-no-binary` reads the planned dtype too, and refuses an unknown part.

- `sink_ndjson` of a `Date` or a `Datetime` outside the calendar that Polars
  formats by, or of the smallest `Duration` of `ms`. The values decide it. The
  `Known` lines are in
  [`writers_ndjson.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/writers_ndjson.rs).

- `is_in` with a literal receiver and a literal argument that are both numeric
  literals without an explicit dtype, whatever the values are. The `Known` line
  is in [`kernels.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/kernels.rs).
- `floordiv` or `truncdiv` of a float literal by a column of `Boolean`. The
  kernel borrows the column as a `Series` of floats. The `Known` line is in
  [`literal.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/literal.rs).
- `interpolate` with `method="nearest"` of a `Boolean`, a `String`, a `Null` or an `Array`.
  `nearest` has no implementation for these dtypes, and Polars panics where it calls the kernel
  on them, such as in the aggregates and the `having` of a group by, in a window and in a
  `select` of the in-memory engine. Whether it does depends on the context, the engine, the count
  of threads and the rows. The `Known` lines are in
  [`interpolate.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/interpolate.rs).
- A linear `interpolate` of a `Boolean`. The call gives the `Boolean` values under the `Float64`
  of the schema, and Polars panics where it reads them as that dtype, such as in the aggregates
  and the `having` of a group by and in a window of the in-memory engine. Whether it does depends
  on the context, the engine, the count of threads and the rows. `LazyFrame.interpolate` does the
  same to the columns of `Boolean`. The `Known` lines are in
  [`interpolate.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/interpolate.rs).
- `interpolate` of a column that is claimed as sorted and holds a null between two values, so
  that the claim is false. A release build can panic where `interpolate` reads such a column by
  the claim, such as on a `Date` or a `Float64` column in the in-memory engine, and a debug build
  asserts the claim
  ([#292](https://github.com/bj-data-eng/dageist/issues/292)). The `Known` lines are in
  [`set_sorted.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/set_sorted.rs).
- `product` or `cum_prod` of a float literal without an explicit dtype. Polars
  resolves the schema as `Int64` and executes it as `Float64`. It panics where
  a kernel reads the resolved dtype. A floor division in a select is such a
  kernel, and so is each group by or window that holds the product. The grids
  leave the cells out with the reason, in
  [`floor_division.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/floor_division.rs)
  and [`shift_fill.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/shift_fill.rs).
  The grid in
  [`literals_without_dtype.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/literals_without_dtype.rs)
  holds the mismatch of the two dtypes in a `Known` line.
- `join_asof` by two or more `by` columns, one of them a `List`, an `Array` or a `Struct`, where
  Polars knows both tables as sorted by the `by` columns, as after `sort` or `set_sorted`. The
  streaming engine panics (`ordering for ... dtype is not supported`) where it compares two values
  of the nested column, which takes values in both tables, also where the other `by` column holds
  nulls alone in both. The in-memory engine answers. The `Known` line is in
  [`join_asof.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/join_asof.rs).
- `!=` over the pairs of a cross join, in `join_where` or in a `filter` after a cross join, in the
  in-memory engine, of a `Struct` column and a `Null` column, or of two `Struct` columns of nulls
  alone, at two or more threads; and of a `Struct` column of the first table that holds a null and a
  `Struct` column, at a lowest thread count that depends on the counts of rows and on where the null
  is: on three rows a table, two threads or more where the first row is null and three or more where
  a later row is; one thread or more where the first table is one null row and the second has two
  rows or more. The `Known` lines of the first two forms are in
  [`join_where.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/join_where.rs); no grid
  holds the third, as the world has no null `Struct`.
- A `Date` or a `Datetime` out of range as an operand of `concat_list` or
  `format`. The `Known` lines are in
  [`gathering.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/gathering.rs),
  [`horizontal.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/horizontal.rs)
  and [`lengths.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/lengths.rs).
- `concat_arr` of a time-zone-aware `Datetime` field in an item of `struct.eval`
  or `struct.with_fields` over no row. A `select` of `concat_arr` alone answers.
  The `Known` line is in
  [`struct_bodies.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/struct_bodies.rs).
- A `struct.eval` or `struct.with_fields` in an item of another one after a
  selection of several columns (`all`, `exclude`, `col` of several names or a
  pattern, `nth` of several indices), where a column that is no `Struct` is
  selected too. The walk cannot tell the fields after such a selection. The test
  of `ask.rs` that asks struct bodies after an aggregation names it.
- A `Date` out of range as a bound, a replacement or a fill. A `Duration` at the
  extremes of `Int64` added to or subtracted from a `Date`. A `Datetime` at the
  edge of `Int64` cast to `String`. The `Known` lines are in
  [`literal.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/literal.rs),
  in `known_polars_panics_on_a_value` and
  `known_datetime_out_of_range_in_string_fill`.

## Panics Of A Debug Build Alone

The application's worker is a release build, so it answers these with no panic.

- A slice from the end after `scan_ipc` with a row index, such as `tail`, `last` or `slice` with
  a negative offset, where `row_index_offset` and the count of rows before the slice come to more
  than `2^32 - 1`. A debug build asserts the addition. A release build wraps the row index and
  gives it with no error ([#292](https://github.com/bj-data-eng/dageist/issues/292)). The `Known`
  line is in
  [`readers_ipc.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/readers_ipc.rs).
- `str.json_decode` of a column of strings of no value that Polars holds as a constant, such as
  in a key of a window, in the streaming engine. A debug build asserts that the call gives one
  value. A release build does not check it. It gives the step with every row, the decoded values
  null, and no error, where the in-memory engine refuses these strings
  ([#292](https://github.com/bj-data-eng/dageist/issues/292)). The `Known` line is in
  [`json_decode.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/json_decode.rs).
- `interpolate_by` by a `by` of an unsigned dtype that is claimed as sorted and is not. A debug
  build panics on a subtraction that overflows where Polars reads the claim, such as in the
  in-memory engine; whether it does depends on the engine and the count of threads. A release
  build gives wrong values
  ([#292](https://github.com/bj-data-eng/dageist/issues/292)). The `Known` line is in
  [`sorted_and_shuffled.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/sorted_and_shuffled.rs).
