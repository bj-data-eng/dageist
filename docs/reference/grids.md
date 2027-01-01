# Grids

This page lists each grid of `dageist-polars-fuzz`, the file that builds it and whether the engine worker judges its cells a second time.

> The module [`api/generator/src/reference/grids.rs`](../../api/generator/src/reference/grids.rs) of the API generator writes this page from the files in [`crates/dageist-polars/fuzz/tests/grids/`](../../crates/dageist-polars/fuzz/tests/grids/). Do not edit it. To refresh it, run `cargo run --offline --locked --manifest-path api/generator/Cargo.toml -- --write-reference`.

The first table gives the number of grids in each file. The second lists each grid by the name that its failures and its tally use.

In the column **Worker**, "Yes" means that the engine worker also judges the cells when a run sets `DAGEIST_GRID_WORKER`. "No" means that the tally says `worker parity: not wired into this grid` when a run sets the variable. "Partly" means that the file has grids of the two kinds.

The folder has 108 grid files with 672 grids. The engine worker judges the cells of 606 of them.

## Grid files

| File | Grids | Worker | Description |
| --- | --- | --- | --- |
| [`array_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/array_bodies.rs) | 11 | Partly | The grids of this file hold `Expr.arr.eval`, `Expr.arr.agg` and the scope of their bodies to Polars. They check that the walk and Polars both allow or both refuse the step of each cell, and that they give the same dtype, and they hold the planned height that the catalogue gives of each call to what Polars plans. |
| [`bin_methods.rs`](../../crates/dageist-polars/fuzz/tests/grids/bin_methods.rs) | 9 | Yes | The grids of this file hold to Polars the thirteen methods of the `bin` namespace and `str.decode`. They check that the walk and Polars both allow or both refuse the step of each cell, and that the dtype the walk gives is the one Polars gives. |
| [`binning.rs`](../../crates/dageist-polars/fuzz/tests/grids/binning.rs) | 8 | Yes | The grids of this file hold to Polars `bin_intervals`, `bin_quantiles` and `bin_ranks`. They check that the walk and Polars both allow or both refuse the step of each cell, and that the dtype the walk gives is the one Polars gives. |
| [`business_days.rs`](../../crates/dageist-polars/fuzz/tests/grids/business_days.rs) | 10 | Yes | The grids of this file hold `Expr.dt.add_business_days`, `Expr.dt.is_business_day` and `polars.business_day_count` to Polars. They check that the walk and Polars both allow or both refuse the step of each cell. |
| [`by_and_bounds.rs`](../../crates/dageist-polars/fuzz/tests/grids/by_and_bounds.rs) | 11 | Yes | The grids of this file hold nine methods to Polars. Each of the methods follows another column, looks for a value or asks what a dtype holds. The grids check that the walk and Polars both allow or both refuse the step of each cell. |
| [`cat_methods.rs`](../../crates/dageist-polars/fuzz/tests/grids/cat_methods.rs) | 5 | Yes | The grids of this file hold to Polars the methods of the `cat` namespace. They check that the walk and Polars both allow or both refuse the step of each cell, and that the dtype the walk gives is the one Polars gives. |
| [`categories.rs`](../../crates/dageist-polars/fuzz/tests/grids/categories.rs) | 17 | Yes | The grids of this file hold to Polars the calls that read a `Categorical` or an `Enum` column, whose outcomes the categories of the dtype decide. They check that the walk and Polars both allow or both refuse the step of each cell, and that the class the walk gives at each location of an allowed step is the dtype Polars resolves there. |
| [`concat.rs`](../../crates/dageist-polars/fuzz/tests/grids/concat.rs) | 8 | Yes | The grids of this file hold to Polars the steps `polars.concat` and `polars.union`, which put the table of the step together with the tables of `items`. They check that the walk and Polars both allow or both refuse the step of each cell, with every word `how` offers. |
| [`cumulative_eval.rs`](../../crates/dageist-polars/fuzz/tests/grids/cumulative_eval.rs) | 8 | Yes | The grids of this file hold `Expr.cumulative_eval` and the scope of its body to Polars. They check that the walk and Polars both allow or both refuse the step of each cell, and that they give the same dtype. |
| [`date_diff.rs`](../../crates/dageist-polars/fuzz/tests/grids/date_diff.rs) | 4 | Yes | The grids of this file hold `polars.date_diff` to Polars: they check that the walk and Polars both allow or both refuse the step of each cell, and that the walk gives the dtype that Polars gives. |
| [`datetime_constants.rs`](../../crates/dageist-polars/fuzz/tests/grids/datetime_constants.rs) | 2 | Partly | The grids of this file ask about a `Datetime` literal that `polars.datetime` makes, in every time unit. The literal stands alone and as the bounds of a range. |
| [`durations.rs`](../../crates/dageist-polars/fuzz/tests/grids/durations.rs) | 1 | No | The grid of this file asks the engine and Polars about a duration string. It asks this on each `Date` and `Datetime` receiver of a method that reads the string. |
| [`empty_table.rs`](../../crates/dageist-polars/fuzz/tests/grids/empty_table.rs) | 3 | Yes | The grids of this file hold `LazyFrame.select` on an empty table to Polars: the table of no column and no row that `pl.LazyFrame()` gives, which a query that starts empty runs on. They check that the walk and Polars both allow or both refuse the step of each cell, run its rows, and compare the name and the dtype of each expression. |
| [`ewm.rs`](../../crates/dageist-polars/fuzz/tests/grids/ewm.rs) | 6 | Yes | The grids of this file hold the exponentially weighted methods of `Expr` to Polars. They check that the walk and Polars both allow or both refuse the step of each cell. |
| [`explode_elements.rs`](../../crates/dageist-polars/fuzz/tests/grids/explode_elements.rs) | 5 | Yes | The grids of this file hold `Expr.explode`, `Expr.list.explode` and `Expr.arr.explode` to Polars. These methods give each element of a `List` or an `Array` as a value of its own. The grids check that the walk and Polars both allow or both refuse the step of each cell. |
| [`expression_rolling.rs`](../../crates/dageist-polars/fuzz/tests/grids/expression_rolling.rs) | 12 | Yes | The grids of this file hold to Polars `Expr.rolling`, which aggregates an expression over one window for each row of an index column. They check that the walk and Polars both allow or both refuse the step of each cell, in each of Polars' engines, and that where the walk says a dtype, Polars plans it. |
| [`expression_rolling_schema.rs`](../../crates/dageist-polars/fuzz/tests/grids/expression_rolling_schema.rs) | 3 | Yes | The grids of this file hold to Polars the dtype that the walk says `Expr.rolling` gives: that of its receiver where schema resolution takes the receiver for a scalar, and a `List` of it elsewhere. |
| [`floor_division.rs`](../../crates/dageist-polars/fuzz/tests/grids/floor_division.rs) | 3 | Yes | The grids of this file ask about a floor division and a division that rounds toward zero, each by what Polars casts to no number beside a numeric literal without an explicit dtype. The first grid divides by a null. The receivers are a numeric literal without an explicit dtype, whose dtype Polars keeps dynamic, and every other receiver beside it. |
| [`frame_aggregates.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_aggregates.rs) | 9 | Yes | The grids of this file hold the ten frame aggregates to Polars. They check that the walk and Polars both allow or both refuse the step of each cell. |
| [`frame_fills.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_fills.rs) | 11 | Yes | The grids of this file hold the frame steps `LazyFrame.shift`, `fill_null`, `clear` and `unique` to Polars. They check that the walk and Polars both allow or both refuse the step of each cell. |
| [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | 28 | Yes | The grids of this file hold the frame steps `LazyFrame.cast`, `explode`, `unnest` and `unpivot` to Polars. They check that the walk and Polars both allow or both refuse the step of each cell. |
| [`frame_rows.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_rows.rs) | 11 | Yes | The grids of this file hold the frame steps `LazyFrame.remove`, `gather`, `select_seq` and `with_columns_seq` to Polars. They check that the walk and Polars both allow or both refuse the step of each cell. |
| [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | 30 | Yes | The grids of this file hold seven functions to Polars. Some of these functions count the rows, gather expressions or write a string from them. Others give the indices where a condition holds, or the order of the rows. The grids check that the walk and Polars both allow or both refuse the step of each cell. |
| [`group.rs`](../../crates/dageist-polars/fuzz/tests/grids/group.rs) | 8 | Yes | The grids of this file hold a group by of a table, and the aggregation of each group, to Polars. They check that the walk and Polars both allow or both refuse the step of each cell. |
| [`group_keys.rs`](../../crates/dageist-polars/fuzz/tests/grids/group_keys.rs) | 1 | Yes | The grid of this file asks about the keys of a group by. Each key stands with every finish that reads a column, a literal or no column. The table has zero rows or three rows. |
| [`group_window.rs`](../../crates/dageist-polars/fuzz/tests/grids/group_window.rs) | 2 | No | The grids of this file ask about a window in the aggregates of a group by, or in the condition of its `having`. The keys make as many groups as the table has rows, or fewer, or more. |
| [`histograms.rs`](../../crates/dageist-polars/fuzz/tests/grids/histograms.rs) | 7 | Yes | The grids of this file hold `Expr.hist` to Polars. They check that the walk and Polars both allow or both refuse the step of each cell, and that the walk gives the dtype that Polars gives at the end of the expression, the fields of the `Struct` included. |
| [`horizontal.rs`](../../crates/dageist-polars/fuzz/tests/grids/horizontal.rs) | 12 | Yes | The grids of this file hold to Polars nine functions that combine several expressions. They check that the walk and Polars both allow or both refuse the step of each cell. |
| [`interpolate.rs`](../../crates/dageist-polars/fuzz/tests/grids/interpolate.rs) | 5 | Yes | The grids of this file hold to Polars `Expr.interpolate` and the step `LazyFrame.interpolate`. They check that the walk and Polars both allow or both refuse the step of each cell, that the walk gives the dtype of a call of `Expr.interpolate` as Polars does, with its unit, its zone, its width and its precision, and that the rows Polars gives are of the dtypes its schema says. |
| [`interpolate_by.rs`](../../crates/dageist-polars/fuzz/tests/grids/interpolate_by.rs) | 2 | Yes | The grids of this file hold to Polars `Expr.interpolate_by`. They check that the walk and Polars both allow or both refuse the step of each cell, and that they give it the same dtype, with its unit, its zone, its width and its precision. |
| [`join_asof.rs`](../../crates/dageist-polars/fuzz/tests/grids/join_asof.rs) | 9 | Yes | The grids of this file hold to Polars the step `LazyFrame.join_asof`. They check that the walk and Polars both allow or both refuse the step of each cell. |
| [`join_keys.rs`](../../crates/dageist-polars/fuzz/tests/grids/join_keys.rs) | 1 | No | The grid of this file asks Polars alone about each join-key case, at schema resolution. The engine tests of the same join keys check the walk's refusal paths, rules and contexts. |
| [`join_where.rs`](../../crates/dageist-polars/fuzz/tests/grids/join_where.rs) | 8 | Partly | The grids of this file hold to Polars the step `LazyFrame.join_where`, and the refusal of an alias in a key of `join` and of `join_asof`. |
| [`json_decode.rs`](../../crates/dageist-polars/fuzz/tests/grids/json_decode.rs) | 5 | Yes | The grids of this file hold to Polars `Expr.str.json_decode`. They check that the walk and Polars both allow or both refuse the call of each cell, and that they give it the same dtype, with its time unit and time zone. |
| [`json_encode.rs`](../../crates/dageist-polars/fuzz/tests/grids/json_encode.rs) | 2 | Yes | The grids of this file hold `Expr.struct.json_encode` to Polars: it writes each row as a JSON string, and Polars has no JSON form for `Binary`. They check that the walk and Polars both allow or both refuse the step of each cell, and that the walk's dtype of the result is the one Polars resolves. |
| [`kernels.rs`](../../crates/dageist-polars/fuzz/tests/grids/kernels.rs) | 3 | Yes | The grids of this file hold to Polars what a group by evaluates on the values of each group, in `agg` and in `having`. They check that the walk and Polars both allow or both refuse the step of each cell. Each case is also asked in a select. The select shows whether a refusal comes from the group. |
| [`keys_and_boolean_parameters.rs`](../../crates/dageist-polars/fuzz/tests/grids/keys_and_boolean_parameters.rs) | 19 | Yes | The grids of this file hold to Polars the lists of keys and of Booleans of five entries. They check that the walk and Polars both allow or both refuse the step of each cell. |
| [`lengths.rs`](../../crates/dageist-polars/fuzz/tests/grids/lengths.rs) | 11 | Yes | The grids of this file hold three methods to Polars. These methods give a column of another length than the column that they follow. The grids check that the walk and Polars both allow or both refuse the step of each cell. |
| [`list_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_bodies.rs) | 13 | Yes | The grids of this file hold `Expr.list.eval`, `Expr.list.agg`, `Expr.list.filter` and the scope of their bodies to Polars. They check that the walk and Polars both allow or both refuse the step of each cell, and that they give the same dtype. |
| [`list_body_plans.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_body_plans.rs) | 6 | No | The grids of this file hold the two checks of a constant body of `Expr.list.agg`, `Expr.arr.agg` and `Expr.arr.eval` with `as_list` against the plans of a step. Each body is built into a `select` of the call followed by another, where Polars simplifies the body twice, as it does in a group. The check of the engine then says whether the plan that Polars converts the step to, or that plan optimized, evaluates a body once for each element. No plan is executed, so no body is evaluated and no grid holds a cell back. |
| [`list_casts.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_casts.rs) | 5 | Yes | The grids of this file hold to Polars what the walk says a cast to a `List` gives, and of the calls that follow it, and what the walk and a run do with a cast of a `Struct`. A call after a cast is judged of the dtype that the walk says, so Polars must plan that dtype and give rows of it: each cell compares both, in Polars' in-memory and streaming engines. Polars executes each step, on rows, through the panic guard, so that a panic is the outcome of its cell. |
| [`list_literals.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_literals.rs) | 6 | Yes | The grids of this file hold a list literal, `polars.lit` of a list, to Polars. They check that the walk and Polars both allow or both refuse the step of each cell. |
| [`list_pairs.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_pairs.rs) | 13 | Yes | The grids of this file hold to Polars the methods of the `list` namespace that take another list. They check that the walk and Polars both allow or both refuse the step of each cell. |
| [`list_set_nulls.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_set_nulls.rs) | 1 | Yes | The grid of this file holds the set operations of two lists, beside a null, to Polars. It checks that the walk and Polars both allow or both refuse the step of each cell. |
| [`lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists.rs) | 16 | Yes | The grids of this file hold the `list` and `arr` namespaces, and `Array` columns of mixed widths, to Polars through step documents. |
| [`lists_of_values.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists_of_values.rs) | 10 | Yes | The grids of this file hold `Expr.repeat_by` to Polars, and what `polars.list` and `Expr.repeat_by` make of a numeric literal without an explicit dtype. They check that the walk and Polars both allow or both refuse the step of each cell, and that the walk gives the dtype that Polars gives. |
| [`literal.rs`](../../crates/dageist-polars/fuzz/tests/grids/literal.rs) | 18 | Yes | The grids of this file ask about each rule that reads the value or the dtype of a literal. They cross each rule with every literal that a document can write. They also cross it with every class of column as the other operand. Polars is the judge. |
| [`literal_dtype_claims.rs`](../../crates/dageist-polars/fuzz/tests/grids/literal_dtype_claims.rs) | 3 | Yes | The grids of this file check each concrete dtype that the walk claims for a numeric literal without an explicit dtype. The literal stands beside each representative class. |
| [`literals_without_dtype.rs`](../../crates/dageist-polars/fuzz/tests/grids/literals_without_dtype.rs) | 4 | Yes | The grids of this file ask about a numeric literal without an explicit dtype, whose dtype Polars keeps dynamic as `dyn int` or `dyn float`. The literal goes through every method that keeps that dtype, in every context where it can stand. Polars is the judge. |
| [`lookup_without_dtype.rs`](../../crates/dageist-polars/fuzz/tests/grids/lookup_without_dtype.rs) | 1 | Yes | The grid of this file asks about `is_in`, which looks up a value in a list gathered from integer literals without an explicit dtype. It asks in every context, on tables of zero rows and of three rows. |
| [`made_field_dtypes.rs`](../../crates/dageist-polars/fuzz/tests/grids/made_field_dtypes.rs) | 1 | Yes | The grid of this file holds to Polars the dtype that the walk claims of each field that a call makes of a value, and of each field of a `Struct` that another call reads, gathers or stores of it. A claim of a field in full is compared with the dtype that Polars resolves, its time unit, time zone, width, precision and categories included. A field of the class alone is no failure, and the tally counts it. The grid asks at the schema only, whatever the walk refuses, so that no step runs on rows. The claims of a walk that refuses the step are not read. A cell where the walk refuses a step that Polars takes, or cannot tell a part of it, is set aside; what the walk claims of a step that it cannot tell is compared first. |
| [`match_to_schema.rs`](../../crates/dageist-polars/fuzz/tests/grids/match_to_schema.rs) | 3 | Yes | The grids of this file hold to Polars the step `LazyFrame.match_to_schema`. They check that the walk and Polars both allow or both refuse the step of each cell. |
| [`membership.rs`](../../crates/dageist-polars/fuzz/tests/grids/membership.rs) | 3 | Yes | The grids of this file hold `is_in` and `implode` to Polars. They check that the walk and Polars both allow or both refuse the step of each cell. |
| [`merge_sorted.rs`](../../crates/dageist-polars/fuzz/tests/grids/merge_sorted.rs) | 3 | Yes | The grids of this file hold to Polars the step `LazyFrame.merge_sorted`. They check that the walk and Polars both allow or both refuse the step of each cell. |
| [`named_and_indexed.rs`](../../crates/dageist-polars/fuzz/tests/grids/named_and_indexed.rs) | 17 | Yes | The grids of this file hold `polars.row_index`, `ones`, `zeros`, `first`, `last` and `nth` to Polars. They check that the walk and Polars both allow or both refuse the step of each cell. They also compare the name and the dtype that each function resolves to. |
| [`null_legacy.rs`](../../crates/dageist-polars/fuzz/tests/grids/null_legacy.rs) | 8 | Yes | The grids of this file ask about nulls, comparisons and expression shapes. Each case is a step document that runs on rows. |
| [`nulls.rs`](../../crates/dageist-polars/fuzz/tests/grids/nulls.rs) | 2 | Yes | The grids of this file ask about a comparison of a column of integers with a literal, as the key of a join. The comparisons include the forms that also compare nulls. The walk refuses a key that is not elementwise, where Polars refuses it. |
| [`output_names.rs`](../../crates/dageist-polars/fuzz/tests/grids/output_names.rs) | 11 | Yes | The grids of this file hold `Expr.alias` and the methods of `Expr.name` to Polars. They check that the walk and Polars both allow or both refuse the step of each cell. They also compare the name and the dtype that each method resolves to. |
| [`pairs_of_literals.rs`](../../crates/dageist-polars/fuzz/tests/grids/pairs_of_literals.rs) | 7 | Yes | The grids of this file ask about a method that follows a numeric literal without an explicit dtype and is given another one. Neither literal has a dtype for the other to adapt to. Polars is the judge. |
| [`range_bounds.rs`](../../crates/dageist-polars/fuzz/tests/grids/range_bounds.rs) | 2 | Yes | The grids of this file hold to Polars the two bounds of a range whose dtypes decide what it gives: each temporal dtype of every time unit, naive, in `UTC` and in zones other than `UTC`, beside each other, and a null, a `Duration`, an integer and a string. |
| [`range_counts.rs`](../../crates/dageist-polars/fuzz/tests/grids/range_counts.rs) | 1 | No | The grid of this file asks about a range of `Date`, `Datetime` or `Time` values between literal bounds. The engine counts the range, and Polars makes it. |
| [`range_intervals.rs`](../../crates/dageist-polars/fuzz/tests/grids/range_intervals.rs) | 1 | No | The grid of this file holds the `interval` of a temporal range to Python: a `date_range`, a `datetime_range`, a `time_range` and their forms for each row take each spelling of an interval as Python does, which makes it lowercase and removes its spaces before it asks Polars. |
| [`ranges.rs`](../../crates/dageist-polars/fuzz/tests/grids/ranges.rs) | 9 | No | This file holds standalone grids of the range functions and of `repeat`. |
| [`ranges_for_each_row.rs`](../../crates/dageist-polars/fuzz/tests/grids/ranges_for_each_row.rs) | 11 | Yes | The grids of this file hold to Polars the five functions that give a range for each row: `polars.date_ranges`, `datetime_ranges`, `time_ranges`, `int_ranges` and `linear_spaces`. They check that the walk and Polars both allow or both refuse the step of each cell, and that the walk gives the dtype that Polars gives. |
| [`reader_dtypes.rs`](../../crates/dageist-polars/fuzz/tests/grids/reader_dtypes.rs) | 1 | No | The grid of this file holds the dtypes of the `schema` and `schema_overrides` of `polars.scan_csv` to Polars, on files of one column `n`. It is judged as the grid of `readers_csv.rs` is: dageist judges the path and the arguments of the reader and reads the opened file, and the harness asks Polars by a scan of its own of the path. |
| [`reader_dtypes_ndjson.rs`](../../crates/dageist-polars/fuzz/tests/grids/reader_dtypes_ndjson.rs) | 1 | No | The grid of this file holds the dtypes of the `schema` and `schema_overrides` of `polars.scan_ndjson` to Polars, on files of one key `n`. It is judged as the grids of `readers_ndjson.rs` are: dageist judges the path and the arguments of the reader and reads the opened file, and the harness asks Polars by a scan of its own of the path. |
| [`readers.rs`](../../crates/dageist-polars/fuzz/tests/grids/readers.rs) | 1 | No | The grid of this file holds `polars.scan_parquet` to Polars. dageist judges the path and each argument of the reader, opens the file and reads the opened file. The harness asks Polars by a scan of its own of the path, as Python's `pl.scan_parquet` with `glob=False` scans it. The two agree where both refuse before the rows, or both give the same schema and the same rows. |
| [`readers_csv.rs`](../../crates/dageist-polars/fuzz/tests/grids/readers_csv.rs) | 1 | No | The grid of this file holds `polars.scan_csv` to Polars. dageist judges the path and each argument of the reader, opens the file and reads the opened file. The harness asks Polars by a scan of its own of the path, as Python's `pl.scan_csv` with `glob=False` scans it. The two agree where both refuse before the rows, or both give the same schema and the same rows. |
| [`readers_ipc.rs`](../../crates/dageist-polars/fuzz/tests/grids/readers_ipc.rs) | 1 | No | The grid of this file holds `polars.scan_ipc` to Polars. dageist judges the path and each argument of the reader, opens the file and reads the opened file. The harness asks Polars by a scan of its own of the path, as Python's `pl.scan_ipc` with `glob=False` scans it. The two agree where both refuse before the rows, or both give the same schema and the same rows. |
| [`readers_lines.rs`](../../crates/dageist-polars/fuzz/tests/grids/readers_lines.rs) | 1 | No | The grid of this file holds `polars.scan_lines` to Polars. dageist judges the path and each argument of the reader, opens the file and reads the opened file. The harness asks Polars by a scan of its own of the path, as Python's `pl.scan_lines` with `glob=False` scans it. The two agree where both refuse before the rows, or both give the same schema and the same rows. |
| [`readers_ndjson.rs`](../../crates/dageist-polars/fuzz/tests/grids/readers_ndjson.rs) | 2 | No | The grids of this file hold `polars.scan_ndjson` to Polars. dageist judges the path and each argument of the reader, opens the file and reads the opened file. The harness asks Polars by a scan of its own of the path, as Python's `pl.scan_ndjson` scans it. `scan_ndjson` has no `glob`, so a path that holds a pattern character is asked with that character in brackets. The two agree where both refuse before the rows, or both give the same schema and the same rows. |
| [`reinterpret.rs`](../../crates/dageist-polars/fuzz/tests/grids/reinterpret.rs) | 3 | Yes | The three grids of this file hold `Expr.reinterpret` to Python and Polars. The method reads the bits of a numeric value as a value of another numeric dtype with the same width. The grids check that the walk and Polars, asked through its Python API, both allow or both refuse the step of each cell. |
| [`repeat_count.rs`](../../crates/dageist-polars/fuzz/tests/grids/repeat_count.rs) | 1 | Yes | The grid of this file asks about the count of `repeat`, and of the other entries that the catalogue counts in the same way. The count is a literal, or read from the rows in every dtype that they hold it in. The grid asks in every context, on tables of zero and of three rows. |
| [`replace.rs`](../../crates/dageist-polars/fuzz/tests/grids/replace.rs) | 11 | Yes | The grids of this file hold `replace` and `replace_strict` to Polars. They check that the walk and Polars both allow or both refuse the step of each cell. |
| [`rolling.rs`](../../crates/dageist-polars/fuzz/tests/grids/rolling.rs) | 6 | Yes | The grids of this file hold the rolling window methods of `Expr` to Polars. They check that the walk and Polars both allow or both refuse the step of each cell. |
| [`round_every.rs`](../../crates/dageist-polars/fuzz/tests/grids/round_every.rs) | 1 | Yes | The grid of this file asks about a round by a duration that is not a literal. The receiver is a naive `Datetime`, or one in UTC. |
| [`round_receivers.rs`](../../crates/dageist-polars/fuzz/tests/grids/round_receivers.rs) | 1 | Yes | The grid of this file asks about a round by a duration that is zero in the time unit of a `Datetime`. The round stands in the element of the aggregate of a pivot. That is the one context where the walk meets a value that no column of the step holds. |
| [`samples.rs`](../../crates/dageist-polars/fuzz/tests/grids/samples.rs) | 5 | Yes | The five grids of this file hold `Expr.sample` and `Expr.list.sample` to Python and Polars. These methods take some values of a column, or of each sub-list, at random. The grids check that the walk and Polars, asked through its Python API, both allow or both refuse the step of each cell. |
| [`seeds.rs`](../../crates/dageist-polars/fuzz/tests/grids/seeds.rs) | 1 | Yes | The grid of this file holds to Python and Polars the seed of each method of the catalogue that takes one. It checks that the walk and Polars, asked through its Python API, both allow or both refuse the step of each cell. |
| [`selections.rs`](../../crates/dageist-polars/fuzz/tests/grids/selections.rs) | 5 | Yes | The grids of this file hold the columns that a selection takes, and their order, to Polars: the names of `polars.col`, a `^...$` pattern, `*`, the indices of `nth`, `first` and `last`, `polars.all`, `polars.exclude` and `Expr.exclude`. They check that the walk and Polars both allow or both refuse the step of each cell, and compare the names and the dtypes that the walk gives after each call with those that Polars resolves. |
| [`set_sorted.rs`](../../crates/dageist-polars/fuzz/tests/grids/set_sorted.rs) | 4 | Partly | The grids of this file hold to Polars the step `LazyFrame.set_sorted` and the catalogued steps that follow it. They check that the walk and Polars both allow or both refuse the steps of each cell. |
| [`shapes.rs`](../../crates/dageist-polars/fuzz/tests/grids/shapes.rs) | 7 | Yes | The grids of this file hold `Expr.reshape` to Polars. They check that the walk and Polars both allow or both refuse the step of each cell, and that the walk gives the dtype that Polars gives at the end of the expression. |
| [`shift_contexts.rs`](../../crates/dageist-polars/fuzz/tests/grids/shift_contexts.rs) | 1 | Yes | The grid of this file asks about a shift of a column, filled with a numeric literal without an explicit dtype. The shift stands in every context, and methods that read the shifted values follow it. |
| [`shift_fill.rs`](../../crates/dageist-polars/fuzz/tests/grids/shift_fill.rs) | 1 | Yes | The grid of this file asks about a shift of a column, filled with a value of a dtype other than that of the column. The fills are a numeric literal without an explicit dtype, whose dtype Polars keeps dynamic, and every other fill beside it. |
| [`single_value.rs`](../../crates/dageist-polars/fuzz/tests/grids/single_value.rs) | 5 | Yes | The grids of this file hold to Polars `Expr.item` and `Expr.list.item`, which give one value: of a column, or of a group, and of each sub-list. They check that the walk and Polars both allow or both refuse the step of each cell, and that they give it the same dtype, with its unit, its zone, its width and its precision. |
| [`sorted_and_shuffled.rs`](../../crates/dageist-polars/fuzz/tests/grids/sorted_and_shuffled.rs) | 5 | Yes | The grids of this file hold `Expr.set_sorted` and `Expr.shuffle` to Polars. The first method marks the values of an expression as sorted, and the second puts them in another order. The grids check that the walk and Polars both allow or both refuse the step of each cell. |
| [`str_many.rs`](../../crates/dageist-polars/fuzz/tests/grids/str_many.rs) | 15 | Yes | The grids of this file hold to Polars the four string methods that match many patterns at once. They check that the walk and Polars both allow or both refuse the step of each cell. |
| [`string_conversions.rs`](../../crates/dageist-polars/fuzz/tests/grids/string_conversions.rs) | 9 | Yes | The grids of this file hold to Polars each parse of a string into a `Date`, a `Datetime`, a `Time`, a `Decimal` or an integer. They check that the walk and Polars both allow or both refuse the step of each cell. |
| [`struct_angle.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_angle.rs) | 1 | No | The grid of this file asks about `arctan2`, the angle of a point, with a `Struct` column as the `y` and as the `x`. The other operand is a column of another class, or the `Struct` column itself. |
| [`struct_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_bodies.rs) | 5 | Yes | The grids of this file hold `Expr.struct.eval`, `Expr.struct.with_fields`, `polars.field` and the scope of a struct body to Polars. They check that the walk and Polars both allow or both refuse the step of each cell, and that they give the same dtype. |
| [`struct_clip.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_clip.rs) | 2 | Yes | The grid of this file asks about `clip` with a numeric literal and a `Struct` column. Each is the receiver once, with the other as its bound. Every other column stands beside them. |
| [`struct_fill_key.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_fill_key.rs) | 1 | Yes | The grid of this file asks about a column filled with a value, as a key of a group by. The key is a `Struct` filled with a numeric value, a string, a Boolean or a null, and every other column beside it. |
| [`struct_index.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_index.rs) | 2 | Yes | The grids of this file hold `Expr.struct.__getitem__` to Polars: a field of a `Struct` by its index. They check that the walk and Polars both allow or both refuse the step of each cell, and compare the names and dtypes that the walk gives with those that Polars resolves. |
| [`struct_lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_lists.rs) | 8 | Yes | The grids of this file hold to Polars what the walk says of a `List` and an `Array` of `Struct`: the calls after one and the calls given one, the class and the fields that the walk gives after each, and the casts of one. They check that the walk and Polars both allow or both refuse the step of each cell, and, where both allow it, that the dtype that the walk gives, in full with the names and the dtypes of the fields, is the one Polars resolves and gives with the rows. |
| [`struct_null.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_null.rs) | 3 | Yes | The grids of this file hold to Polars what the walk says of arithmetic between a `Struct` and a null. Polars plans the `Struct` for such a step and applies the operator field by field, each field beside a null of the field's dtype. Where that gives a field of another dtype, such as a `Duration` of `-` of two `Date`s, or a `Decimal` of precision 38, the rows are not what the schema says, which a refusal of Polars stands for here. Polars panics on an `Array` of `Null`. |
| [`taken.rs`](../../crates/dageist-polars/fuzz/tests/grids/taken.rs) | 4 | No | The grids of this file ask whether a window refuses a value that a method took of a scalar, as Polars refuses it. They ask this for every parameter of the catalogue that takes an expression. |
| [`timezone.rs`](../../crates/dageist-polars/fuzz/tests/grids/timezone.rs) | 6 | No | The grids of this file ask about the strings that name a time zone. The time-zone parser of the pinned Polars release is the oracle for their spelling, for refusals and for the bypass `POLARS_IGNORE_TIMEZONE_PARSE_ERROR`. |
| [`two_expressions.rs`](../../crates/dageist-polars/fuzz/tests/grids/two_expressions.rs) | 9 | Yes | The grids of this file hold to Polars five functions of two expressions. They check that the walk and Polars both allow or both refuse the step of each cell. |
| [`update.rs`](../../crates/dageist-polars/fuzz/tests/grids/update.rs) | 6 | Yes | The grids of this file hold to Polars the step `LazyFrame.update`. They check that the walk and Polars both allow or both refuse the step of each cell. |
| [`value_methods.rs`](../../crates/dageist-polars/fuzz/tests/grids/value_methods.rs) | 7 | Yes | The grids of this file hold to Polars ten string and numeric methods that give a value of their own. They check that the walk and Polars both allow or both refuse the step of each cell. |
| [`value_reads.rs`](../../crates/dageist-polars/fuzz/tests/grids/value_reads.rs) | 9 | Yes | The grids of this file hold five methods to Polars. These methods ask what the values are, read one of them, shorten them or cast them. The grids check that the walk and Polars both allow or both refuse the step of each cell. |
| [`window_keys.rs`](../../crates/dageist-polars/fuzz/tests/grids/window_keys.rs) | 1 | No | The grid of this file asks about the keys of a group by that are a window over a numeric literal. |
| [`windows.rs`](../../crates/dageist-polars/fuzz/tests/grids/windows.rs) | 16 | Yes | The grids of this file hold to Polars the steps `LazyFrame.rolling` and `LazyFrame.group_by_dynamic`, which group a table by windows over an index column, and the calls on their group by. They check that the walk and Polars both allow or both refuse the step of each cell, in each of Polars' engines. |
| [`writers.rs`](../../crates/dageist-polars/fuzz/tests/grids/writers.rs) | 2 | No | The grids of this file hold `LazyFrame.sink_parquet` to Polars, and hold the harness of the writers that the grids of the other writers share. dageist judges the path, the arguments of the writer and the table, and writes through the builder of the adapter into a file that the harness opened. The harness writes the same table to a path of its own, as Python's `sink_parquet` writes to a path, and reads each argument as Python's wrapper and binding read it, apart from the builder. The two agree where both refuse, or both write the same bytes and each file reads back as the table, its schema included. A file sink runs in one of Polars' engines, the streaming engine, so no grid has an axis of engines. |
| [`writers_csv.rs`](../../crates/dageist-polars/fuzz/tests/grids/writers_csv.rs) | 10 | No | The grids of this file hold `LazyFrame.sink_csv` to Polars, on the harness of `writers`. The harness writes the same table to a path of its own, as Python's `sink_csv` writes to a path, and reads each argument as Python's wrapper and binding read it, apart from the builder. The two agree where both refuse, or both write the same bytes and the file reads back as the table. A file sink runs in one of Polars' engines, the streaming engine, so no grid has an axis of engines. |
| [`writers_ipc.rs`](../../crates/dageist-polars/fuzz/tests/grids/writers_ipc.rs) | 2 | No | The grids of this file hold `LazyFrame.sink_ipc` to Polars, on the harness of `writers`. The harness writes the same table to a path of its own, as Python's `sink_ipc` writes to a path, and reads each argument as Python's wrapper and binding read it, apart from the builder. The two agree where both refuse, or both write the same bytes and the file reads back as the table, its schema included. A file sink runs in one of Polars' engines, the streaming engine, so no grid has an axis of engines. |
| [`writers_ndjson.rs`](../../crates/dageist-polars/fuzz/tests/grids/writers_ndjson.rs) | 3 | No | The grids of this file hold `LazyFrame.sink_ndjson` to Polars, on the harness of `writers`. The harness writes the same table to a path of its own, as Python's `sink_ndjson` writes to a path, and reads each argument as Python's wrapper and binding read it, apart from the builder. The two agree where both refuse, or both write the same bytes and the file reads back as the table. A file sink runs in one of Polars' engines, the streaming engine, so no grid has an axis of engines. |
| [`zfill_width.rs`](../../crates/dageist-polars/fuzz/tests/grids/zfill_width.rs) | 1 | Yes | The grid of this file asks about a string padded with zeros to a width. The widths are at and past the largest that Polars writes, and each is a literal or a value read from the table. The grid asks in every context, with zero rows and with three rows. |

## Grids

| Grid | File | Worker |
| --- | --- | --- |
| `array-body-bodies` | [`array_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/array_bodies.rs) | Yes |
| `array-body-columns` | [`array_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/array_bodies.rs) | Yes |
| `array-body-condition-heights` | [`array_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/array_bodies.rs) | No |
| `array-body-constants` | [`array_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/array_bodies.rs) | Yes |
| `array-body-contexts` | [`array_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/array_bodies.rs) | Yes |
| `array-body-counts` | [`array_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/array_bodies.rs) | Yes |
| `array-body-function-heights` | [`array_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/array_bodies.rs) | No |
| `array-body-functions` | [`array_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/array_bodies.rs) | Yes |
| `array-body-heights` | [`array_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/array_bodies.rs) | No |
| `array-body-join-where` | [`array_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/array_bodies.rs) | Yes |
| `array-body-methods` | [`array_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/array_bodies.rs) | Yes |
| `array-get-indices-in-the-width` | [`lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists.rs) | Yes |
| `array-get-indices-of-every-integer` | [`lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists.rs) | Yes |
| `asof-by` | [`join_asof.rs`](../../crates/dageist-polars/fuzz/tests/grids/join_asof.rs) | Yes |
| `asof-by-pairs` | [`join_asof.rs`](../../crates/dageist-polars/fuzz/tests/grids/join_asof.rs) | Yes |
| `asof-forms` | [`join_asof.rs`](../../crates/dageist-polars/fuzz/tests/grids/join_asof.rs) | Yes |
| `asof-key-pairs` | [`join_asof.rs`](../../crates/dageist-polars/fuzz/tests/grids/join_asof.rs) | Yes |
| `asof-keys` | [`join_asof.rs`](../../crates/dageist-polars/fuzz/tests/grids/join_asof.rs) | Yes |
| `asof-names` | [`join_asof.rs`](../../crates/dageist-polars/fuzz/tests/grids/join_asof.rs) | Yes |
| `asof-options` | [`join_asof.rs`](../../crates/dageist-polars/fuzz/tests/grids/join_asof.rs) | Yes |
| `asof-order` | [`join_asof.rs`](../../crates/dageist-polars/fuzz/tests/grids/join_asof.rs) | Yes |
| `asof-tolerance` | [`join_asof.rs`](../../crates/dageist-polars/fuzz/tests/grids/join_asof.rs) | Yes |
| `bin-contexts` | [`bin_methods.rs`](../../crates/dageist-polars/fuzz/tests/grids/bin_methods.rs) | Yes |
| `bin-counts` | [`bin_methods.rs`](../../crates/dageist-polars/fuzz/tests/grids/bin_methods.rs) | Yes |
| `bin-encodings` | [`bin_methods.rs`](../../crates/dageist-polars/fuzz/tests/grids/bin_methods.rs) | Yes |
| `bin-lengths` | [`bin_methods.rs`](../../crates/dageist-polars/fuzz/tests/grids/bin_methods.rs) | Yes |
| `bin-operands` | [`bin_methods.rs`](../../crates/dageist-polars/fuzz/tests/grids/bin_methods.rs) | Yes |
| `bin-patterns` | [`bin_methods.rs`](../../crates/dageist-polars/fuzz/tests/grids/bin_methods.rs) | Yes |
| `bin-receivers` | [`bin_methods.rs`](../../crates/dageist-polars/fuzz/tests/grids/bin_methods.rs) | Yes |
| `bin-reinterpret` | [`bin_methods.rs`](../../crates/dageist-polars/fuzz/tests/grids/bin_methods.rs) | Yes |
| `bin-units` | [`bin_methods.rs`](../../crates/dageist-polars/fuzz/tests/grids/bin_methods.rs) | Yes |
| `binning-breakpoints` | [`binning.rs`](../../crates/dageist-polars/fuzz/tests/grids/binning.rs) | Yes |
| `binning-breakpoints-of-numbers` | [`binning.rs`](../../crates/dageist-polars/fuzz/tests/grids/binning.rs) | Yes |
| `binning-contexts` | [`binning.rs`](../../crates/dageist-polars/fuzz/tests/grids/binning.rs) | Yes |
| `binning-counts` | [`binning.rs`](../../crates/dageist-polars/fuzz/tests/grids/binning.rs) | Yes |
| `binning-followed` | [`binning.rs`](../../crates/dageist-polars/fuzz/tests/grids/binning.rs) | Yes |
| `binning-fractions` | [`binning.rs`](../../crates/dageist-polars/fuzz/tests/grids/binning.rs) | Yes |
| `binning-labels` | [`binning.rs`](../../crates/dageist-polars/fuzz/tests/grids/binning.rs) | Yes |
| `binning-receivers` | [`binning.rs`](../../crates/dageist-polars/fuzz/tests/grids/binning.rs) | Yes |
| `business-days-contexts` | [`business_days.rs`](../../crates/dageist-polars/fuzz/tests/grids/business_days.rs) | Yes |
| `business-days-count-counts` | [`business_days.rs`](../../crates/dageist-polars/fuzz/tests/grids/business_days.rs) | Yes |
| `business-days-count-operands` | [`business_days.rs`](../../crates/dageist-polars/fuzz/tests/grids/business_days.rs) | Yes |
| `business-days-holidays` | [`business_days.rs`](../../crates/dageist-polars/fuzz/tests/grids/business_days.rs) | Yes |
| `business-days-holidays-beside-forms` | [`business_days.rs`](../../crates/dageist-polars/fuzz/tests/grids/business_days.rs) | Yes |
| `business-days-no-business-date` | [`business_days.rs`](../../crates/dageist-polars/fuzz/tests/grids/business_days.rs) | Yes |
| `business-days-number` | [`business_days.rs`](../../crates/dageist-polars/fuzz/tests/grids/business_days.rs) | Yes |
| `business-days-receivers` | [`business_days.rs`](../../crates/dageist-polars/fuzz/tests/grids/business_days.rs) | Yes |
| `business-days-receivers-with-a-roll` | [`business_days.rs`](../../crates/dageist-polars/fuzz/tests/grids/business_days.rs) | Yes |
| `business-days-week-masks` | [`business_days.rs`](../../crates/dageist-polars/fuzz/tests/grids/business_days.rs) | Yes |
| `by-and-bounds-boolean-parameters` | [`by_and_bounds.rs`](../../crates/dageist-polars/fuzz/tests/grids/by_and_bounds.rs) | Yes |
| `by-and-bounds-bound-of-a-bound` | [`by_and_bounds.rs`](../../crates/dageist-polars/fuzz/tests/grids/by_and_bounds.rs) | Yes |
| `by-and-bounds-contexts` | [`by_and_bounds.rs`](../../crates/dageist-polars/fuzz/tests/grids/by_and_bounds.rs) | Yes |
| `by-and-bounds-counts` | [`by_and_bounds.rs`](../../crates/dageist-polars/fuzz/tests/grids/by_and_bounds.rs) | Yes |
| `by-and-bounds-elements` | [`by_and_bounds.rs`](../../crates/dageist-polars/fuzz/tests/grids/by_and_bounds.rs) | Yes |
| `by-and-bounds-forms` | [`by_and_bounds.rs`](../../crates/dageist-polars/fuzz/tests/grids/by_and_bounds.rs) | Yes |
| `by-and-bounds-keys` | [`by_and_bounds.rs`](../../crates/dageist-polars/fuzz/tests/grids/by_and_bounds.rs) | Yes |
| `by-and-bounds-literals` | [`by_and_bounds.rs`](../../crates/dageist-polars/fuzz/tests/grids/by_and_bounds.rs) | Yes |
| `by-and-bounds-others` | [`by_and_bounds.rs`](../../crates/dageist-polars/fuzz/tests/grids/by_and_bounds.rs) | Yes |
| `by-and-bounds-pairs` | [`by_and_bounds.rs`](../../crates/dageist-polars/fuzz/tests/grids/by_and_bounds.rs) | Yes |
| `by-and-bounds-receivers` | [`by_and_bounds.rs`](../../crates/dageist-polars/fuzz/tests/grids/by_and_bounds.rs) | Yes |
| `casts-of-a-struct` | [`list_casts.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_casts.rs) | Yes |
| `casts-of-a-struct-where-it-stands` | [`list_casts.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_casts.rs) | Yes |
| `casts-of-other-classes-to-a-list` | [`list_casts.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_casts.rs) | Yes |
| `cat-arguments` | [`cat_methods.rs`](../../crates/dageist-polars/fuzz/tests/grids/cat_methods.rs) | Yes |
| `cat-contexts` | [`cat_methods.rs`](../../crates/dageist-polars/fuzz/tests/grids/cat_methods.rs) | Yes |
| `cat-physical-bounds` | [`cat_methods.rs`](../../crates/dageist-polars/fuzz/tests/grids/cat_methods.rs) | Yes |
| `cat-receivers` | [`cat_methods.rs`](../../crates/dageist-polars/fuzz/tests/grids/cat_methods.rs) | Yes |
| `cat-to` | [`cat_methods.rs`](../../crates/dageist-polars/fuzz/tests/grids/cat_methods.rs) | Yes |
| `categorical-bound` | [`categories.rs`](../../crates/dageist-polars/fuzz/tests/grids/categories.rs) | Yes |
| `categorical-carried` | [`categories.rs`](../../crates/dageist-polars/fuzz/tests/grids/categories.rs) | Yes |
| `categorical-casts` | [`categories.rs`](../../crates/dageist-polars/fuzz/tests/grids/categories.rs) | Yes |
| `categorical-conditions` | [`categories.rs`](../../crates/dageist-polars/fuzz/tests/grids/categories.rs) | Yes |
| `categorical-connected` | [`categories.rs`](../../crates/dageist-polars/fuzz/tests/grids/categories.rs) | Yes |
| `categorical-fields` | [`categories.rs`](../../crates/dageist-polars/fuzz/tests/grids/categories.rs) | Yes |
| `categorical-functions` | [`categories.rs`](../../crates/dageist-polars/fuzz/tests/grids/categories.rs) | Yes |
| `categorical-given` | [`categories.rs`](../../crates/dageist-polars/fuzz/tests/grids/categories.rs) | Yes |
| `categorical-literals` | [`categories.rs`](../../crates/dageist-polars/fuzz/tests/grids/categories.rs) | Yes |
| `categorical-method-results` | [`categories.rs`](../../crates/dageist-polars/fuzz/tests/grids/categories.rs) | Yes |
| `categorical-options` | [`categories.rs`](../../crates/dageist-polars/fuzz/tests/grids/categories.rs) | Yes |
| `categorical-pairs` | [`categories.rs`](../../crates/dageist-polars/fuzz/tests/grids/categories.rs) | Yes |
| `categorical-pivot` | [`categories.rs`](../../crates/dageist-polars/fuzz/tests/grids/categories.rs) | Yes |
| `categorical-replaced` | [`categories.rs`](../../crates/dageist-polars/fuzz/tests/grids/categories.rs) | Yes |
| `categorical-results` | [`categories.rs`](../../crates/dageist-polars/fuzz/tests/grids/categories.rs) | Yes |
| `categorical-rules` | [`categories.rs`](../../crates/dageist-polars/fuzz/tests/grids/categories.rs) | Yes |
| `categorical-three` | [`categories.rs`](../../crates/dageist-polars/fuzz/tests/grids/categories.rs) | Yes |
| `column-direct-cuts` | [`ranges.rs`](../../crates/dageist-polars/fuzz/tests/grids/ranges.rs) | No |
| `concat-casts-through-three` | [`concat.rs`](../../crates/dageist-polars/fuzz/tests/grids/concat.rs) | Yes |
| `concat-dtypes` | [`concat.rs`](../../crates/dageist-polars/fuzz/tests/grids/concat.rs) | Yes |
| `concat-lacking-a-column` | [`concat.rs`](../../crates/dageist-polars/fuzz/tests/grids/concat.rs) | Yes |
| `concat-nested-decimals` | [`concat.rs`](../../crates/dageist-polars/fuzz/tests/grids/concat.rs) | Yes |
| `concat-options` | [`concat.rs`](../../crates/dageist-polars/fuzz/tests/grids/concat.rs) | Yes |
| `concat-schemas` | [`concat.rs`](../../crates/dageist-polars/fuzz/tests/grids/concat.rs) | Yes |
| `concat-three-dtypes` | [`concat.rs`](../../crates/dageist-polars/fuzz/tests/grids/concat.rs) | Yes |
| `cumulative-eval-bodies` | [`cumulative_eval.rs`](../../crates/dageist-polars/fuzz/tests/grids/cumulative_eval.rs) | Yes |
| `cumulative-eval-columns` | [`cumulative_eval.rs`](../../crates/dageist-polars/fuzz/tests/grids/cumulative_eval.rs) | Yes |
| `cumulative-eval-contexts` | [`cumulative_eval.rs`](../../crates/dageist-polars/fuzz/tests/grids/cumulative_eval.rs) | Yes |
| `cumulative-eval-functions` | [`cumulative_eval.rs`](../../crates/dageist-polars/fuzz/tests/grids/cumulative_eval.rs) | Yes |
| `cumulative-eval-list-diff` | [`cumulative_eval.rs`](../../crates/dageist-polars/fuzz/tests/grids/cumulative_eval.rs) | Yes |
| `cumulative-eval-methods` | [`cumulative_eval.rs`](../../crates/dageist-polars/fuzz/tests/grids/cumulative_eval.rs) | Yes |
| `cumulative-eval-min-samples` | [`cumulative_eval.rs`](../../crates/dageist-polars/fuzz/tests/grids/cumulative_eval.rs) | Yes |
| `cumulative-eval-receivers` | [`cumulative_eval.rs`](../../crates/dageist-polars/fuzz/tests/grids/cumulative_eval.rs) | Yes |
| `date-diff-columns` | [`date_diff.rs`](../../crates/dageist-polars/fuzz/tests/grids/date_diff.rs) | Yes |
| `date-diff-contexts` | [`date_diff.rs`](../../crates/dageist-polars/fuzz/tests/grids/date_diff.rs) | Yes |
| `date-diff-forms` | [`date_diff.rs`](../../crates/dageist-polars/fuzz/tests/grids/date_diff.rs) | Yes |
| `date-diff-pairs` | [`date_diff.rs`](../../crates/dageist-polars/fuzz/tests/grids/date_diff.rs) | Yes |
| `datetime-constants` | [`datetime_constants.rs`](../../crates/dageist-polars/fuzz/tests/grids/datetime_constants.rs) | Yes |
| `datetime-edges` | [`datetime_constants.rs`](../../crates/dageist-polars/fuzz/tests/grids/datetime_constants.rs) | No |
| `durations-strings` | [`durations.rs`](../../crates/dageist-polars/fuzz/tests/grids/durations.rs) | No |
| `empty-table-aggregations` | [`empty_table.rs`](../../crates/dageist-polars/fuzz/tests/grids/empty_table.rs) | Yes |
| `empty-table-following-steps` | [`empty_table.rs`](../../crates/dageist-polars/fuzz/tests/grids/empty_table.rs) | Yes |
| `empty-table-roots` | [`empty_table.rs`](../../crates/dageist-polars/fuzz/tests/grids/empty_table.rs) | Yes |
| `ewm-by-contexts` | [`ewm.rs`](../../crates/dageist-polars/fuzz/tests/grids/ewm.rs) | Yes |
| `ewm-contexts` | [`ewm.rs`](../../crates/dageist-polars/fuzz/tests/grids/ewm.rs) | Yes |
| `ewm-decays` | [`ewm.rs`](../../crates/dageist-polars/fuzz/tests/grids/ewm.rs) | Yes |
| `ewm-half-lives` | [`ewm.rs`](../../crates/dageist-polars/fuzz/tests/grids/ewm.rs) | Yes |
| `ewm-keys` | [`ewm.rs`](../../crates/dageist-polars/fuzz/tests/grids/ewm.rs) | Yes |
| `ewm-settings` | [`ewm.rs`](../../crates/dageist-polars/fuzz/tests/grids/ewm.rs) | Yes |
| `explode-elements-beside` | [`explode_elements.rs`](../../crates/dageist-polars/fuzz/tests/grids/explode_elements.rs) | Yes |
| `explode-elements-boolean-parameters` | [`explode_elements.rs`](../../crates/dageist-polars/fuzz/tests/grids/explode_elements.rs) | Yes |
| `explode-elements-calls-after` | [`explode_elements.rs`](../../crates/dageist-polars/fuzz/tests/grids/explode_elements.rs) | Yes |
| `explode-elements-contexts` | [`explode_elements.rs`](../../crates/dageist-polars/fuzz/tests/grids/explode_elements.rs) | Yes |
| `explode-elements-receivers` | [`explode_elements.rs`](../../crates/dageist-polars/fuzz/tests/grids/explode_elements.rs) | Yes |
| `expression-rolling-arguments` | [`expression_rolling_schema.rs`](../../crates/dageist-polars/fuzz/tests/grids/expression_rolling_schema.rs) | Yes |
| `expression-rolling-beside-a-literal` | [`expression_rolling.rs`](../../crates/dageist-polars/fuzz/tests/grids/expression_rolling.rs) | Yes |
| `expression-rolling-conditions` | [`expression_rolling.rs`](../../crates/dageist-polars/fuzz/tests/grids/expression_rolling.rs) | Yes |
| `expression-rolling-contexts` | [`expression_rolling.rs`](../../crates/dageist-polars/fuzz/tests/grids/expression_rolling.rs) | Yes |
| `expression-rolling-dtypes` | [`expression_rolling.rs`](../../crates/dageist-polars/fuzz/tests/grids/expression_rolling.rs) | Yes |
| `expression-rolling-durations` | [`expression_rolling.rs`](../../crates/dageist-polars/fuzz/tests/grids/expression_rolling.rs) | Yes |
| `expression-rolling-further-contexts` | [`expression_rolling.rs`](../../crates/dageist-polars/fuzz/tests/grids/expression_rolling.rs) | Yes |
| `expression-rolling-index` | [`expression_rolling.rs`](../../crates/dageist-polars/fuzz/tests/grids/expression_rolling.rs) | Yes |
| `expression-rolling-inputs` | [`expression_rolling_schema.rs`](../../crates/dageist-polars/fuzz/tests/grids/expression_rolling_schema.rs) | Yes |
| `expression-rolling-literals` | [`expression_rolling.rs`](../../crates/dageist-polars/fuzz/tests/grids/expression_rolling.rs) | Yes |
| `expression-rolling-options` | [`expression_rolling.rs`](../../crates/dageist-polars/fuzz/tests/grids/expression_rolling.rs) | Yes |
| `expression-rolling-order` | [`expression_rolling.rs`](../../crates/dageist-polars/fuzz/tests/grids/expression_rolling.rs) | Yes |
| `expression-rolling-receivers` | [`expression_rolling.rs`](../../crates/dageist-polars/fuzz/tests/grids/expression_rolling.rs) | Yes |
| `expression-rolling-roots` | [`expression_rolling.rs`](../../crates/dageist-polars/fuzz/tests/grids/expression_rolling.rs) | Yes |
| `expression-rolling-scalar-options` | [`expression_rolling_schema.rs`](../../crates/dageist-polars/fuzz/tests/grids/expression_rolling_schema.rs) | Yes |
| `floor-division-by-a-null` | [`floor_division.rs`](../../crates/dageist-polars/fuzz/tests/grids/floor_division.rs) | Yes |
| `floor-division-by-each-dtype` | [`floor_division.rs`](../../crates/dageist-polars/fuzz/tests/grids/floor_division.rs) | Yes |
| `frame-aggregates` | [`frame_aggregates.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_aggregates.rs) | Yes |
| `frame-aggregates-after` | [`frame_aggregates.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_aggregates.rs) | Yes |
| `frame-aggregates-ddof` | [`frame_aggregates.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_aggregates.rs) | Yes |
| `frame-aggregates-dtypes` | [`frame_aggregates.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_aggregates.rs) | Yes |
| `frame-aggregates-no-columns` | [`frame_aggregates.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_aggregates.rs) | Yes |
| `frame-aggregates-shares` | [`frame_aggregates.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_aggregates.rs) | Yes |
| `frame-aggregates-shares-alone` | [`frame_aggregates.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_aggregates.rs) | Yes |
| `frame-aggregates-then` | [`frame_aggregates.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_aggregates.rs) | Yes |
| `frame-aggregates-whole` | [`frame_aggregates.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_aggregates.rs) | Yes |
| `frame-cast-all` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-cast-pairs` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-cast-repeated` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-cast-several` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-clear` | [`frame_fills.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_fills.rs) | Yes |
| `frame-explode` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-explode-empty` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-explode-every-column` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-explode-several` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-fill-null-strategies` | [`frame_fills.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_fills.rs) | Yes |
| `frame-fill-null-together` | [`frame_fills.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_fills.rs) | Yes |
| `frame-fill-null-values` | [`frame_fills.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_fills.rs) | Yes |
| `frame-fills-dtypes` | [`frame_fills.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_fills.rs) | Yes |
| `frame-fills-no-columns` | [`frame_fills.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_fills.rs) | Yes |
| `frame-fills-then` | [`frame_fills.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_fills.rs) | Yes |
| `frame-fills-whole` | [`frame_fills.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_fills.rs) | Yes |
| `frame-gather-class` | [`frame_rows.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_rows.rs) | Yes |
| `frame-gather-expression` | [`frame_rows.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_rows.rs) | Yes |
| `frame-gather-indices` | [`frame_rows.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_rows.rs) | Yes |
| `frame-interpolate` | [`interpolate.rs`](../../crates/dageist-polars/fuzz/tests/grids/interpolate.rs) | Yes |
| `frame-remove-constraint` | [`frame_rows.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_rows.rs) | Yes |
| `frame-remove-pair` | [`frame_rows.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_rows.rs) | Yes |
| `frame-remove-predicate` | [`frame_rows.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_rows.rs) | Yes |
| `frame-remove-several` | [`frame_rows.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_rows.rs) | Yes |
| `frame-reshape-no-columns` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-reshape-patterns` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-reshape-then-cast` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-reshape-then-cast-all` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-reshape-then-explode` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-reshape-then-unnest` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-reshape-then-unpivot` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-rows-every-class` | [`frame_rows.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_rows.rs) | Yes |
| `frame-rows-then` | [`frame_rows.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_rows.rs) | Yes |
| `frame-seq-item` | [`frame_rows.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_rows.rs) | Yes |
| `frame-seq-several` | [`frame_rows.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_rows.rs) | Yes |
| `frame-shift-counts` | [`frame_fills.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_fills.rs) | Yes |
| `frame-shift-fills` | [`frame_fills.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_fills.rs) | Yes |
| `frame-unique` | [`frame_fills.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_fills.rs) | Yes |
| `frame-unnest-all` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-unnest-classes` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-unnest-fields` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-unnest-names` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-unnest-written` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-unpivot-binary-beside-nested` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-unpivot-four` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-unpivot-names` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-unpivot-pairs` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-unpivot-parameterised` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-unpivot-roles` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-unpivot-three` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `frame-unpivot-three-parameterised` | [`frame_reshape.rs`](../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) | Yes |
| `gathering-boolean-parameters` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-boolean-parameters-on-one` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-condition-counts` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-contexts` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-counts` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-forms` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-len` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-len-contexts` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-list-engines-contexts` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-list-engines-counts` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-list-engines-forms` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-list-engines-nested` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-list-engines-pairs` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-list-engines-stored` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-list-engines-units` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-list-engines-widths` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-list-engines-zones` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-many` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-names` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-nested` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-no-expressions` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-ones` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-pairs` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-stored` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-template-classes` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-templates` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-threes` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-units` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-widths` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `gathering-zones` | [`gathering.rs`](../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) | Yes |
| `group-aggregates` | [`group.rs`](../../crates/dageist-polars/fuzz/tests/grids/group.rs) | Yes |
| `group-bare` | [`group.rs`](../../crates/dageist-polars/fuzz/tests/grids/group.rs) | Yes |
| `group-call-sequences` | [`group.rs`](../../crates/dageist-polars/fuzz/tests/grids/group.rs) | Yes |
| `group-empty-having` | [`group.rs`](../../crates/dageist-polars/fuzz/tests/grids/group.rs) | Yes |
| `group-keys` | [`group.rs`](../../crates/dageist-polars/fuzz/tests/grids/group.rs) | Yes |
| `group-keys-literals` | [`group_keys.rs`](../../crates/dageist-polars/fuzz/tests/grids/group_keys.rs) | Yes |
| `group-lists` | [`group.rs`](../../crates/dageist-polars/fuzz/tests/grids/group.rs) | Yes |
| `group-predicates` | [`group.rs`](../../crates/dageist-polars/fuzz/tests/grids/group.rs) | Yes |
| `group-shortcuts` | [`group.rs`](../../crates/dageist-polars/fuzz/tests/grids/group.rs) | Yes |
| `group-window` | [`group_window.rs`](../../crates/dageist-polars/fuzz/tests/grids/group_window.rs) | No |
| `group-window-having` | [`group_window.rs`](../../crates/dageist-polars/fuzz/tests/grids/group_window.rs) | No |
| `hist-bin-counts` | [`histograms.rs`](../../crates/dageist-polars/fuzz/tests/grids/histograms.rs) | Yes |
| `hist-bins` | [`histograms.rs`](../../crates/dageist-polars/fuzz/tests/grids/histograms.rs) | Yes |
| `hist-columns` | [`histograms.rs`](../../crates/dageist-polars/fuzz/tests/grids/histograms.rs) | Yes |
| `hist-contexts` | [`histograms.rs`](../../crates/dageist-polars/fuzz/tests/grids/histograms.rs) | Yes |
| `hist-counts` | [`histograms.rs`](../../crates/dageist-polars/fuzz/tests/grids/histograms.rs) | Yes |
| `hist-fields` | [`histograms.rs`](../../crates/dageist-polars/fuzz/tests/grids/histograms.rs) | Yes |
| `hist-forms` | [`histograms.rs`](../../crates/dageist-polars/fuzz/tests/grids/histograms.rs) | Yes |
| `horizontal-boolean-parameters` | [`horizontal.rs`](../../crates/dageist-polars/fuzz/tests/grids/horizontal.rs) | Yes |
| `horizontal-contexts` | [`horizontal.rs`](../../crates/dageist-polars/fuzz/tests/grids/horizontal.rs) | Yes |
| `horizontal-forms` | [`horizontal.rs`](../../crates/dageist-polars/fuzz/tests/grids/horizontal.rs) | Yes |
| `horizontal-many` | [`horizontal.rs`](../../crates/dageist-polars/fuzz/tests/grids/horizontal.rs) | Yes |
| `horizontal-names` | [`horizontal.rs`](../../crates/dageist-polars/fuzz/tests/grids/horizontal.rs) | Yes |
| `horizontal-no-expressions` | [`horizontal.rs`](../../crates/dageist-polars/fuzz/tests/grids/horizontal.rs) | Yes |
| `horizontal-ones` | [`horizontal.rs`](../../crates/dageist-polars/fuzz/tests/grids/horizontal.rs) | Yes |
| `horizontal-pairs` | [`horizontal.rs`](../../crates/dageist-polars/fuzz/tests/grids/horizontal.rs) | Yes |
| `horizontal-separators` | [`horizontal.rs`](../../crates/dageist-polars/fuzz/tests/grids/horizontal.rs) | Yes |
| `horizontal-threes` | [`horizontal.rs`](../../crates/dageist-polars/fuzz/tests/grids/horizontal.rs) | Yes |
| `horizontal-units` | [`horizontal.rs`](../../crates/dageist-polars/fuzz/tests/grids/horizontal.rs) | Yes |
| `horizontal-zones` | [`horizontal.rs`](../../crates/dageist-polars/fuzz/tests/grids/horizontal.rs) | Yes |
| `implode` | [`membership.rs`](../../crates/dageist-polars/fuzz/tests/grids/membership.rs) | Yes |
| `integers-without-dtype` | [`literals_without_dtype.rs`](../../crates/dageist-polars/fuzz/tests/grids/literals_without_dtype.rs) | Yes |
| `interpolate-by-dtypes` | [`interpolate_by.rs`](../../crates/dageist-polars/fuzz/tests/grids/interpolate_by.rs) | Yes |
| `interpolate-by-keys` | [`interpolate_by.rs`](../../crates/dageist-polars/fuzz/tests/grids/interpolate_by.rs) | Yes |
| `interpolate-in-contexts` | [`interpolate.rs`](../../crates/dageist-polars/fuzz/tests/grids/interpolate.rs) | Yes |
| `interpolate-of-nested-values` | [`interpolate.rs`](../../crates/dageist-polars/fuzz/tests/grids/interpolate.rs) | Yes |
| `interpolate-receivers` | [`interpolate.rs`](../../crates/dageist-polars/fuzz/tests/grids/interpolate.rs) | Yes |
| `interpolate-then-a-call` | [`interpolate.rs`](../../crates/dageist-polars/fuzz/tests/grids/interpolate.rs) | Yes |
| `is-in` | [`membership.rs`](../../crates/dageist-polars/fuzz/tests/grids/membership.rs) | Yes |
| `is-in-original-operands` | [`membership.rs`](../../crates/dageist-polars/fuzz/tests/grids/membership.rs) | Yes |
| `item-counts-in-contexts` | [`single_value.rs`](../../crates/dageist-polars/fuzz/tests/grids/single_value.rs) | Yes |
| `item-receivers` | [`single_value.rs`](../../crates/dageist-polars/fuzz/tests/grids/single_value.rs) | Yes |
| `join-keys-of-an-alias` | [`join_where.rs`](../../crates/dageist-polars/fuzz/tests/grids/join_where.rs) | Yes |
| `join-keys-plan` | [`join_keys.rs`](../../crates/dageist-polars/fuzz/tests/grids/join_keys.rs) | No |
| `join-where-calls` | [`join_where.rs`](../../crates/dageist-polars/fuzz/tests/grids/join_where.rs) | Yes |
| `join-where-dtypes` | [`join_where.rs`](../../crates/dageist-polars/fuzz/tests/grids/join_where.rs) | Yes |
| `join-where-elementwise` | [`join_where.rs`](../../crates/dageist-polars/fuzz/tests/grids/join_where.rs) | No |
| `join-where-how-dtypes` | [`join_where.rs`](../../crates/dageist-polars/fuzz/tests/grids/join_where.rs) | Yes |
| `join-where-names` | [`join_where.rs`](../../crates/dageist-polars/fuzz/tests/grids/join_where.rs) | Yes |
| `join-where-predicates` | [`join_where.rs`](../../crates/dageist-polars/fuzz/tests/grids/join_where.rs) | Yes |
| `join-where-run-of-calls` | [`join_where.rs`](../../crates/dageist-polars/fuzz/tests/grids/join_where.rs) | No |
| `json-decode-followed` | [`json_decode.rs`](../../crates/dageist-polars/fuzz/tests/grids/json_decode.rs) | Yes |
| `json-decode-followed-durations` | [`json_decode.rs`](../../crates/dageist-polars/fuzz/tests/grids/json_decode.rs) | Yes |
| `json-decode-receivers` | [`json_decode.rs`](../../crates/dageist-polars/fuzz/tests/grids/json_decode.rs) | Yes |
| `json-decode-receivers-in-contexts` | [`json_decode.rs`](../../crates/dageist-polars/fuzz/tests/grids/json_decode.rs) | Yes |
| `json-decode-strings` | [`json_decode.rs`](../../crates/dageist-polars/fuzz/tests/grids/json_decode.rs) | Yes |
| `json-encode-of-every-dtype` | [`json_encode.rs`](../../crates/dageist-polars/fuzz/tests/grids/json_encode.rs) | Yes |
| `json-encode-through-calls` | [`json_encode.rs`](../../crates/dageist-polars/fuzz/tests/grids/json_encode.rs) | Yes |
| `kept-literal-beside-a-column` | [`pairs_of_literals.rs`](../../crates/dageist-polars/fuzz/tests/grids/pairs_of_literals.rs) | Yes |
| `kept-literal-beside-another-dtype` | [`pairs_of_literals.rs`](../../crates/dageist-polars/fuzz/tests/grids/pairs_of_literals.rs) | Yes |
| `kept-literal-searched` | [`pairs_of_literals.rs`](../../crates/dageist-polars/fuzz/tests/grids/pairs_of_literals.rs) | Yes |
| `kernel-conditions` | [`kernels.rs`](../../crates/dageist-polars/fuzz/tests/grids/kernels.rs) | Yes |
| `kernel-methods` | [`kernels.rs`](../../crates/dageist-polars/fuzz/tests/grids/kernels.rs) | Yes |
| `kernel-window-keys` | [`kernels.rs`](../../crates/dageist-polars/fuzz/tests/grids/kernels.rs) | Yes |
| `keys-boolean-parameters-one` | [`keys_and_boolean_parameters.rs`](../../crates/dageist-polars/fuzz/tests/grids/keys_and_boolean_parameters.rs) | Yes |
| `keys-boolean-parameters-three` | [`keys_and_boolean_parameters.rs`](../../crates/dageist-polars/fuzz/tests/grids/keys_and_boolean_parameters.rs) | Yes |
| `keys-boolean-parameters-two` | [`keys_and_boolean_parameters.rs`](../../crates/dageist-polars/fuzz/tests/grids/keys_and_boolean_parameters.rs) | Yes |
| `keys-contexts` | [`keys_and_boolean_parameters.rs`](../../crates/dageist-polars/fuzz/tests/grids/keys_and_boolean_parameters.rs) | Yes |
| `keys-counts` | [`keys_and_boolean_parameters.rs`](../../crates/dageist-polars/fuzz/tests/grids/keys_and_boolean_parameters.rs) | Yes |
| `keys-dtypes` | [`keys_and_boolean_parameters.rs`](../../crates/dageist-polars/fuzz/tests/grids/keys_and_boolean_parameters.rs) | Yes |
| `keys-empty` | [`keys_and_boolean_parameters.rs`](../../crates/dageist-polars/fuzz/tests/grids/keys_and_boolean_parameters.rs) | Yes |
| `keys-forms` | [`keys_and_boolean_parameters.rs`](../../crates/dageist-polars/fuzz/tests/grids/keys_and_boolean_parameters.rs) | Yes |
| `keys-indices-dtype` | [`keys_and_boolean_parameters.rs`](../../crates/dageist-polars/fuzz/tests/grids/keys_and_boolean_parameters.rs) | Yes |
| `keys-one-key` | [`keys_and_boolean_parameters.rs`](../../crates/dageist-polars/fuzz/tests/grids/keys_and_boolean_parameters.rs) | Yes |
| `keys-pairs` | [`keys_and_boolean_parameters.rs`](../../crates/dageist-polars/fuzz/tests/grids/keys_and_boolean_parameters.rs) | Yes |
| `keys-receivers` | [`keys_and_boolean_parameters.rs`](../../crates/dageist-polars/fuzz/tests/grids/keys_and_boolean_parameters.rs) | Yes |
| `keys-reverse-one` | [`keys_and_boolean_parameters.rs`](../../crates/dageist-polars/fuzz/tests/grids/keys_and_boolean_parameters.rs) | Yes |
| `keys-reverse-three` | [`keys_and_boolean_parameters.rs`](../../crates/dageist-polars/fuzz/tests/grids/keys_and_boolean_parameters.rs) | Yes |
| `keys-reverse-two` | [`keys_and_boolean_parameters.rs`](../../crates/dageist-polars/fuzz/tests/grids/keys_and_boolean_parameters.rs) | Yes |
| `keys-schema` | [`keys_and_boolean_parameters.rs`](../../crates/dageist-polars/fuzz/tests/grids/keys_and_boolean_parameters.rs) | Yes |
| `keys-step-counts` | [`keys_and_boolean_parameters.rs`](../../crates/dageist-polars/fuzz/tests/grids/keys_and_boolean_parameters.rs) | Yes |
| `keys-tables` | [`keys_and_boolean_parameters.rs`](../../crates/dageist-polars/fuzz/tests/grids/keys_and_boolean_parameters.rs) | Yes |
| `keys-triples` | [`keys_and_boolean_parameters.rs`](../../crates/dageist-polars/fuzz/tests/grids/keys_and_boolean_parameters.rs) | Yes |
| `legacy-null-cast-and-struct-controls` | [`null_legacy.rs`](../../crates/dageist-polars/fuzz/tests/grids/null_legacy.rs) | Yes |
| `legacy-null-comparisons-with-dtypes` | [`null_legacy.rs`](../../crates/dageist-polars/fuzz/tests/grids/null_legacy.rs) | Yes |
| `legacy-null-count-comparisons` | [`null_legacy.rs`](../../crates/dageist-polars/fuzz/tests/grids/null_legacy.rs) | Yes |
| `legacy-null-float-comparisons` | [`null_legacy.rs`](../../crates/dageist-polars/fuzz/tests/grids/null_legacy.rs) | Yes |
| `legacy-null-integer-bounds` | [`null_legacy.rs`](../../crates/dageist-polars/fuzz/tests/grids/null_legacy.rs) | Yes |
| `legacy-null-join-controls` | [`null_legacy.rs`](../../crates/dageist-polars/fuzz/tests/grids/null_legacy.rs) | Yes |
| `legacy-null-nested-comparisons` | [`null_legacy.rs`](../../crates/dageist-polars/fuzz/tests/grids/null_legacy.rs) | Yes |
| `legacy-null-replacements` | [`null_legacy.rs`](../../crates/dageist-polars/fuzz/tests/grids/null_legacy.rs) | Yes |
| `lengths-contexts` | [`lengths.rs`](../../crates/dageist-polars/fuzz/tests/grids/lengths.rs) | Yes |
| `lengths-count` | [`lengths.rs`](../../crates/dageist-polars/fuzz/tests/grids/lengths.rs) | Yes |
| `lengths-counts` | [`lengths.rs`](../../crates/dageist-polars/fuzz/tests/grids/lengths.rs) | Yes |
| `lengths-forms` | [`lengths.rs`](../../crates/dageist-polars/fuzz/tests/grids/lengths.rs) | Yes |
| `lengths-names` | [`lengths.rs`](../../crates/dageist-polars/fuzz/tests/grids/lengths.rs) | Yes |
| `lengths-pairs` | [`lengths.rs`](../../crates/dageist-polars/fuzz/tests/grids/lengths.rs) | Yes |
| `lengths-receiver-counts` | [`lengths.rs`](../../crates/dageist-polars/fuzz/tests/grids/lengths.rs) | Yes |
| `lengths-receivers` | [`lengths.rs`](../../crates/dageist-polars/fuzz/tests/grids/lengths.rs) | Yes |
| `lengths-units` | [`lengths.rs`](../../crates/dageist-polars/fuzz/tests/grids/lengths.rs) | Yes |
| `lengths-values` | [`lengths.rs`](../../crates/dageist-polars/fuzz/tests/grids/lengths.rs) | Yes |
| `lengths-zones` | [`lengths.rs`](../../crates/dageist-polars/fuzz/tests/grids/lengths.rs) | Yes |
| `list-and-array-calculated-indices` | [`lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists.rs) | Yes |
| `list-and-array-integers` | [`lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists.rs) | Yes |
| `list-and-array-literals-in-select` | [`lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists.rs) | Yes |
| `list-and-array-literals-outside-select` | [`lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists.rs) | Yes |
| `list-and-array-methods-in-select` | [`lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists.rs) | Yes |
| `list-and-array-methods-outside-select` | [`lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists.rs) | Yes |
| `list-and-array-slices-by-every-integer` | [`lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists.rs) | Yes |
| `list-and-array-slices-by-expressions` | [`lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists.rs) | Yes |
| `list-and-array-slices-by-integers` | [`lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists.rs) | Yes |
| `list-and-array-slices-of-nested-values` | [`lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists.rs) | Yes |
| `list-and-array-struct-indices` | [`lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists.rs) | Yes |
| `list-and-array-values-in-select` | [`lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists.rs) | Yes |
| `list-and-array-values-outside-select` | [`lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists.rs) | Yes |
| `list-array-widths` | [`list_pairs.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_pairs.rs) | Yes |
| `list-body-bodies` | [`list_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_bodies.rs) | Yes |
| `list-body-columns` | [`list_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_bodies.rs) | Yes |
| `list-body-connected` | [`list_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_bodies.rs) | Yes |
| `list-body-constants` | [`list_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_bodies.rs) | Yes |
| `list-body-contexts` | [`list_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_bodies.rs) | Yes |
| `list-body-counts` | [`list_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_bodies.rs) | Yes |
| `list-body-functions` | [`list_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_bodies.rs) | Yes |
| `list-body-join-where` | [`list_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_bodies.rs) | Yes |
| `list-body-literal-receivers` | [`list_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_bodies.rs) | Yes |
| `list-body-made-arrays` | [`list_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_bodies.rs) | Yes |
| `list-body-methods` | [`list_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_bodies.rs) | Yes |
| `list-body-parts` | [`list_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_bodies.rs) | Yes |
| `list-body-plan-between` | [`list_body_plans.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_body_plans.rs) | No |
| `list-body-plan-literals` | [`list_body_plans.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_body_plans.rs) | No |
| `list-body-plan-methods` | [`list_body_plans.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_body_plans.rs) | No |
| `list-body-plan-receivers` | [`list_body_plans.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_body_plans.rs) | No |
| `list-body-plan-usual` | [`list_body_plans.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_body_plans.rs) | No |
| `list-body-plan-values` | [`list_body_plans.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_body_plans.rs) | No |
| `list-body-sort-keys` | [`list_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_bodies.rs) | Yes |
| `list-built` | [`list_pairs.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_pairs.rs) | Yes |
| `list-casts` | [`list_casts.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_casts.rs) | Yes |
| `list-casts-beside` | [`list_casts.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_casts.rs) | Yes |
| `list-concat-several` | [`list_pairs.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_pairs.rs) | Yes |
| `list-contexts` | [`list_pairs.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_pairs.rs) | Yes |
| `list-forms` | [`list_pairs.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_pairs.rs) | Yes |
| `list-gather-oob` | [`list_pairs.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_pairs.rs) | Yes |
| `list-item-in-contexts` | [`single_value.rs`](../../crates/dageist-polars/fuzz/tests/grids/single_value.rs) | Yes |
| `list-item-of-no-list` | [`single_value.rs`](../../crates/dageist-polars/fuzz/tests/grids/single_value.rs) | Yes |
| `list-item-sub-lists` | [`single_value.rs`](../../crates/dageist-polars/fuzz/tests/grids/single_value.rs) | Yes |
| `list-literal-contexts` | [`list_literals.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_literals.rs) | Yes |
| `list-literal-datetimes` | [`list_literals.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_literals.rs) | Yes |
| `list-literal-dtypes` | [`list_pairs.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_pairs.rs) | Yes |
| `list-literal-parameters` | [`list_literals.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_literals.rs) | Yes |
| `list-literal-sequences` | [`list_literals.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_literals.rs) | Yes |
| `list-literal-shift-fill` | [`list_literals.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_literals.rs) | Yes |
| `list-literal-values` | [`list_literals.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_literals.rs) | Yes |
| `list-literals` | [`list_pairs.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_pairs.rs) | Yes |
| `list-pairs` | [`list_pairs.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_pairs.rs) | Yes |
| `list-set-null-classes` | [`list_pairs.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_pairs.rs) | Yes |
| `list-set-nulls` | [`list_set_nulls.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_set_nulls.rs) | Yes |
| `list-set-struct-receivers` | [`list_pairs.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_pairs.rs) | Yes |
| `list-set-structs` | [`list_pairs.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_pairs.rs) | Yes |
| `list-units` | [`list_pairs.rs`](../../crates/dageist-polars/fuzz/tests/grids/list_pairs.rs) | Yes |
| `lists-of-a-literal-without-a-dtype` | [`lists_of_values.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists_of_values.rs) | Yes |
| `literal` | [`literal.rs`](../../crates/dageist-polars/fuzz/tests/grids/literal.rs) | Yes |
| `literal-at-the-rows` | [`literal.rs`](../../crates/dageist-polars/fuzz/tests/grids/literal.rs) | Yes |
| `literal-clip-one-bound` | [`literal.rs`](../../crates/dageist-polars/fuzz/tests/grids/literal.rs) | Yes |
| `literal-clip-one-bound-at-the-rows` | [`literal.rs`](../../crates/dageist-polars/fuzz/tests/grids/literal.rs) | Yes |
| `literal-comparisons` | [`literal.rs`](../../crates/dageist-polars/fuzz/tests/grids/literal.rs) | Yes |
| `literal-comparisons-at-the-rows` | [`literal.rs`](../../crates/dageist-polars/fuzz/tests/grids/literal.rs) | Yes |
| `literal-comparisons-equal-branches` | [`literal.rs`](../../crates/dageist-polars/fuzz/tests/grids/literal.rs) | Yes |
| `literal-comparisons-equal-branches-at-the-rows` | [`literal.rs`](../../crates/dageist-polars/fuzz/tests/grids/literal.rs) | Yes |
| `literal-counts` | [`literal.rs`](../../crates/dageist-polars/fuzz/tests/grids/literal.rs) | Yes |
| `literal-frame-slice` | [`literal.rs`](../../crates/dageist-polars/fuzz/tests/grids/literal.rs) | Yes |
| `literal-function-parameters` | [`literal.rs`](../../crates/dageist-polars/fuzz/tests/grids/literal.rs) | Yes |
| `literal-integers` | [`literal.rs`](../../crates/dageist-polars/fuzz/tests/grids/literal.rs) | Yes |
| `literal-receiver-of-a-nested-method` | [`literal.rs`](../../crates/dageist-polars/fuzz/tests/grids/literal.rs) | Yes |
| `literal-shift-one-argument` | [`literal.rs`](../../crates/dageist-polars/fuzz/tests/grids/literal.rs) | Yes |
| `literal-shift-one-argument-at-the-rows` | [`literal.rs`](../../crates/dageist-polars/fuzz/tests/grids/literal.rs) | Yes |
| `literal-slice-to-end-or-from-one` | [`literal.rs`](../../crates/dageist-polars/fuzz/tests/grids/literal.rs) | Yes |
| `literal-temporal-function-against-column` | [`literal.rs`](../../crates/dageist-polars/fuzz/tests/grids/literal.rs) | Yes |
| `literal-temporals` | [`literal.rs`](../../crates/dageist-polars/fuzz/tests/grids/literal.rs) | Yes |
| `literal-without-dtype-as-fill-value` | [`literal_dtype_claims.rs`](../../crates/dageist-polars/fuzz/tests/grids/literal_dtype_claims.rs) | Yes |
| `literal-without-dtype-beside-a-column` | [`literal_dtype_claims.rs`](../../crates/dageist-polars/fuzz/tests/grids/literal_dtype_claims.rs) | Yes |
| `literal-without-dtype-in-arithmetic-and-logic` | [`literal_dtype_claims.rs`](../../crates/dageist-polars/fuzz/tests/grids/literal_dtype_claims.rs) | Yes |
| `literals-in-a-condition` | [`pairs_of_literals.rs`](../../crates/dageist-polars/fuzz/tests/grids/pairs_of_literals.rs) | Yes |
| `literals-without-dtype-elsewhere` | [`literals_without_dtype.rs`](../../crates/dageist-polars/fuzz/tests/grids/literals_without_dtype.rs) | Yes |
| `literals-without-dtype-keys` | [`literals_without_dtype.rs`](../../crates/dageist-polars/fuzz/tests/grids/literals_without_dtype.rs) | Yes |
| `lookup-without-dtype` | [`lookup_without_dtype.rs`](../../crates/dageist-polars/fuzz/tests/grids/lookup_without_dtype.rs) | Yes |
| `made-field-dtypes` | [`made_field_dtypes.rs`](../../crates/dageist-polars/fuzz/tests/grids/made_field_dtypes.rs) | Yes |
| `many-built` | [`str_many.rs`](../../crates/dageist-polars/fuzz/tests/grids/str_many.rs) | Yes |
| `many-contexts` | [`str_many.rs`](../../crates/dageist-polars/fuzz/tests/grids/str_many.rs) | Yes |
| `many-expression-patterns` | [`str_many.rs`](../../crates/dageist-polars/fuzz/tests/grids/str_many.rs) | Yes |
| `many-expression-replacements` | [`str_many.rs`](../../crates/dageist-polars/fuzz/tests/grids/str_many.rs) | Yes |
| `many-list-literal-dtypes` | [`str_many.rs`](../../crates/dageist-polars/fuzz/tests/grids/str_many.rs) | Yes |
| `many-list-literals` | [`str_many.rs`](../../crates/dageist-polars/fuzz/tests/grids/str_many.rs) | Yes |
| `many-patterns` | [`str_many.rs`](../../crates/dageist-polars/fuzz/tests/grids/str_many.rs) | Yes |
| `many-receiver-boolean-parameters` | [`str_many.rs`](../../crates/dageist-polars/fuzz/tests/grids/str_many.rs) | Yes |
| `many-receivers` | [`str_many.rs`](../../crates/dageist-polars/fuzz/tests/grids/str_many.rs) | Yes |
| `many-replacement-built` | [`str_many.rs`](../../crates/dageist-polars/fuzz/tests/grids/str_many.rs) | Yes |
| `many-replacement-lengths` | [`str_many.rs`](../../crates/dageist-polars/fuzz/tests/grids/str_many.rs) | Yes |
| `many-replacement-lists` | [`str_many.rs`](../../crates/dageist-polars/fuzz/tests/grids/str_many.rs) | Yes |
| `many-replacements` | [`str_many.rs`](../../crates/dageist-polars/fuzz/tests/grids/str_many.rs) | Yes |
| `many-rows` | [`str_many.rs`](../../crates/dageist-polars/fuzz/tests/grids/str_many.rs) | Yes |
| `many-settings` | [`str_many.rs`](../../crates/dageist-polars/fuzz/tests/grids/str_many.rs) | Yes |
| `match-to-schema-casts` | [`match_to_schema.rs`](../../crates/dageist-polars/fuzz/tests/grids/match_to_schema.rs) | Yes |
| `match-to-schema-columns` | [`match_to_schema.rs`](../../crates/dageist-polars/fuzz/tests/grids/match_to_schema.rs) | Yes |
| `match-to-schema-inserted` | [`match_to_schema.rs`](../../crates/dageist-polars/fuzz/tests/grids/match_to_schema.rs) | Yes |
| `merge-sorted-dtypes` | [`merge_sorted.rs`](../../crates/dageist-polars/fuzz/tests/grids/merge_sorted.rs) | Yes |
| `merge-sorted-maintain-order` | [`merge_sorted.rs`](../../crates/dageist-polars/fuzz/tests/grids/merge_sorted.rs) | Yes |
| `merge-sorted-schemas` | [`merge_sorted.rs`](../../crates/dageist-polars/fuzz/tests/grids/merge_sorted.rs) | Yes |
| `missing-comparisons` | [`nulls.rs`](../../crates/dageist-polars/fuzz/tests/grids/nulls.rs) | Yes |
| `missing-comparisons-against-a-column` | [`nulls.rs`](../../crates/dageist-polars/fuzz/tests/grids/nulls.rs) | Yes |
| `missing-start` | [`literals_without_dtype.rs`](../../crates/dageist-polars/fuzz/tests/grids/literals_without_dtype.rs) | Yes |
| `mixed-array-widths` | [`lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists.rs) | Yes |
| `named-and-indexed-beside-other-items` | [`named_and_indexed.rs`](../../crates/dageist-polars/fuzz/tests/grids/named_and_indexed.rs) | Yes |
| `named-and-indexed-beside-other-items-of-no-column` | [`named_and_indexed.rs`](../../crates/dageist-polars/fuzz/tests/grids/named_and_indexed.rs) | Yes |
| `named-and-indexed-columns-of-every-class` | [`named_and_indexed.rs`](../../crates/dageist-polars/fuzz/tests/grids/named_and_indexed.rs) | Yes |
| `named-and-indexed-contexts` | [`named_and_indexed.rs`](../../crates/dageist-polars/fuzz/tests/grids/named_and_indexed.rs) | Yes |
| `named-and-indexed-contexts-of-no-column` | [`named_and_indexed.rs`](../../crates/dageist-polars/fuzz/tests/grids/named_and_indexed.rs) | Yes |
| `named-and-indexed-first-and-last-of-names` | [`named_and_indexed.rs`](../../crates/dageist-polars/fuzz/tests/grids/named_and_indexed.rs) | Yes |
| `named-and-indexed-nth-indices` | [`named_and_indexed.rs`](../../crates/dageist-polars/fuzz/tests/grids/named_and_indexed.rs) | Yes |
| `named-and-indexed-ones-and-zeros-counts` | [`named_and_indexed.rs`](../../crates/dageist-polars/fuzz/tests/grids/named_and_indexed.rs) | Yes |
| `named-and-indexed-ones-and-zeros-dtypes` | [`named_and_indexed.rs`](../../crates/dageist-polars/fuzz/tests/grids/named_and_indexed.rs) | Yes |
| `named-and-indexed-ones-and-zeros-followed` | [`named_and_indexed.rs`](../../crates/dageist-polars/fuzz/tests/grids/named_and_indexed.rs) | Yes |
| `named-and-indexed-pivot-aggregate` | [`named_and_indexed.rs`](../../crates/dageist-polars/fuzz/tests/grids/named_and_indexed.rs) | Yes |
| `named-and-indexed-row-index` | [`named_and_indexed.rs`](../../crates/dageist-polars/fuzz/tests/grids/named_and_indexed.rs) | Yes |
| `named-and-indexed-starts-on-every-table` | [`named_and_indexed.rs`](../../crates/dageist-polars/fuzz/tests/grids/named_and_indexed.rs) | Yes |
| `named-and-indexed-step-parameters` | [`named_and_indexed.rs`](../../crates/dageist-polars/fuzz/tests/grids/named_and_indexed.rs) | Yes |
| `named-and-indexed-units-after-a-call` | [`named_and_indexed.rs`](../../crates/dageist-polars/fuzz/tests/grids/named_and_indexed.rs) | Yes |
| `named-and-indexed-units-and-zones` | [`named_and_indexed.rs`](../../crates/dageist-polars/fuzz/tests/grids/named_and_indexed.rs) | Yes |
| `named-and-indexed-what-gives-none` | [`named_and_indexed.rs`](../../crates/dageist-polars/fuzz/tests/grids/named_and_indexed.rs) | Yes |
| `operators-of-a-dynamic-literal` | [`floor_division.rs`](../../crates/dageist-polars/fuzz/tests/grids/floor_division.rs) | Yes |
| `output-names-classes` | [`output_names.rs`](../../crates/dageist-polars/fuzz/tests/grids/output_names.rs) | Yes |
| `output-names-concat-methods` | [`output_names.rs`](../../crates/dageist-polars/fuzz/tests/grids/output_names.rs) | Yes |
| `output-names-contexts` | [`output_names.rs`](../../crates/dageist-polars/fuzz/tests/grids/output_names.rs) | Yes |
| `output-names-duplicates` | [`output_names.rs`](../../crates/dageist-polars/fuzz/tests/grids/output_names.rs) | Yes |
| `output-names-expressions` | [`output_names.rs`](../../crates/dageist-polars/fuzz/tests/grids/output_names.rs) | Yes |
| `output-names-fields` | [`output_names.rs`](../../crates/dageist-polars/fuzz/tests/grids/output_names.rs) | Yes |
| `output-names-join-keys` | [`output_names.rs`](../../crates/dageist-polars/fuzz/tests/grids/output_names.rs) | Yes |
| `output-names-join-pairs` | [`output_names.rs`](../../crates/dageist-polars/fuzz/tests/grids/output_names.rs) | Yes |
| `output-names-receivers` | [`output_names.rs`](../../crates/dageist-polars/fuzz/tests/grids/output_names.rs) | Yes |
| `output-names-replace` | [`output_names.rs`](../../crates/dageist-polars/fuzz/tests/grids/output_names.rs) | Yes |
| `output-names-strings` | [`output_names.rs`](../../crates/dageist-polars/fuzz/tests/grids/output_names.rs) | Yes |
| `pairs-of-literals` | [`pairs_of_literals.rs`](../../crates/dageist-polars/fuzz/tests/grids/pairs_of_literals.rs) | Yes |
| `pairs-of-literals-at-the-rows` | [`pairs_of_literals.rs`](../../crates/dageist-polars/fuzz/tests/grids/pairs_of_literals.rs) | Yes |
| `pairs-of-literals-beside-a-column` | [`pairs_of_literals.rs`](../../crates/dageist-polars/fuzz/tests/grids/pairs_of_literals.rs) | Yes |
| `range-bounds-datetime-range` | [`range_bounds.rs`](../../crates/dageist-polars/fuzz/tests/grids/range_bounds.rs) | Yes |
| `range-bounds-linear-space` | [`range_bounds.rs`](../../crates/dageist-polars/fuzz/tests/grids/range_bounds.rs) | Yes |
| `range-column-expression-cuts` | [`ranges.rs`](../../crates/dageist-polars/fuzz/tests/grids/ranges.rs) | No |
| `range-counts-literals` | [`range_counts.rs`](../../crates/dageist-polars/fuzz/tests/grids/range_counts.rs) | No |
| `range-direct-cuts` | [`ranges.rs`](../../crates/dageist-polars/fuzz/tests/grids/ranges.rs) | No |
| `range-foldable-chain-cuts` | [`ranges.rs`](../../crates/dageist-polars/fuzz/tests/grids/ranges.rs) | No |
| `range-intervals` | [`range_intervals.rs`](../../crates/dageist-polars/fuzz/tests/grids/range_intervals.rs) | No |
| `range-intrinsic-refusals` | [`ranges.rs`](../../crates/dageist-polars/fuzz/tests/grids/ranges.rs) | No |
| `range-literal-counts` | [`ranges.rs`](../../crates/dageist-polars/fuzz/tests/grids/ranges.rs) | No |
| `range-literal-expression-cuts` | [`ranges.rs`](../../crates/dageist-polars/fuzz/tests/grids/ranges.rs) | No |
| `range-ordinary-chain-cuts` | [`ranges.rs`](../../crates/dageist-polars/fuzz/tests/grids/ranges.rs) | No |
| `range-parameter-contexts` | [`ranges.rs`](../../crates/dageist-polars/fuzz/tests/grids/ranges.rs) | No |
| `reader-scan-csv` | [`readers_csv.rs`](../../crates/dageist-polars/fuzz/tests/grids/readers_csv.rs) | No |
| `reader-scan-csv-dtypes` | [`reader_dtypes.rs`](../../crates/dageist-polars/fuzz/tests/grids/reader_dtypes.rs) | No |
| `reader-scan-ipc` | [`readers_ipc.rs`](../../crates/dageist-polars/fuzz/tests/grids/readers_ipc.rs) | No |
| `reader-scan-lines` | [`readers_lines.rs`](../../crates/dageist-polars/fuzz/tests/grids/readers_lines.rs) | No |
| `reader-scan-ndjson` | [`readers_ndjson.rs`](../../crates/dageist-polars/fuzz/tests/grids/readers_ndjson.rs) | No |
| `reader-scan-ndjson-dtypes` | [`reader_dtypes_ndjson.rs`](../../crates/dageist-polars/fuzz/tests/grids/reader_dtypes_ndjson.rs) | No |
| `reader-scan-ndjson-inference` | [`readers_ndjson.rs`](../../crates/dageist-polars/fuzz/tests/grids/readers_ndjson.rs) | No |
| `reader-scan-parquet` | [`readers.rs`](../../crates/dageist-polars/fuzz/tests/grids/readers.rs) | No |
| `reinterpret-contexts` | [`reinterpret.rs`](../../crates/dageist-polars/fuzz/tests/grids/reinterpret.rs) | Yes |
| `reinterpret-forms` | [`reinterpret.rs`](../../crates/dageist-polars/fuzz/tests/grids/reinterpret.rs) | Yes |
| `reinterpret-literals-without-dtype` | [`reinterpret.rs`](../../crates/dageist-polars/fuzz/tests/grids/reinterpret.rs) | Yes |
| `repeat-by-contexts` | [`lists_of_values.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists_of_values.rs) | Yes |
| `repeat-by-count-edges` | [`lists_of_values.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists_of_values.rs) | Yes |
| `repeat-by-counts` | [`lists_of_values.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists_of_values.rs) | Yes |
| `repeat-by-followed` | [`lists_of_values.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists_of_values.rs) | Yes |
| `repeat-by-forms` | [`lists_of_values.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists_of_values.rs) | Yes |
| `repeat-by-nested` | [`lists_of_values.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists_of_values.rs) | Yes |
| `repeat-by-pairs` | [`lists_of_values.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists_of_values.rs) | Yes |
| `repeat-by-receiver-forms` | [`lists_of_values.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists_of_values.rs) | Yes |
| `repeat-by-units` | [`lists_of_values.rs`](../../crates/dageist-polars/fuzz/tests/grids/lists_of_values.rs) | Yes |
| `repeat-count` | [`repeat_count.rs`](../../crates/dageist-polars/fuzz/tests/grids/repeat_count.rs) | Yes |
| `replace-chained` | [`replace.rs`](../../crates/dageist-polars/fuzz/tests/grids/replace.rs) | Yes |
| `replace-columns` | [`replace.rs`](../../crates/dageist-polars/fuzz/tests/grids/replace.rs) | Yes |
| `replace-contexts` | [`replace.rs`](../../crates/dageist-polars/fuzz/tests/grids/replace.rs) | Yes |
| `replace-literals` | [`replace.rs`](../../crates/dageist-polars/fuzz/tests/grids/replace.rs) | Yes |
| `replace-shapes` | [`replace.rs`](../../crates/dageist-polars/fuzz/tests/grids/replace.rs) | Yes |
| `replace-strict-chained` | [`replace.rs`](../../crates/dageist-polars/fuzz/tests/grids/replace.rs) | Yes |
| `replace-strict-columns` | [`replace.rs`](../../crates/dageist-polars/fuzz/tests/grids/replace.rs) | Yes |
| `replace-strict-contexts` | [`replace.rs`](../../crates/dageist-polars/fuzz/tests/grids/replace.rs) | Yes |
| `replace-strict-literals` | [`replace.rs`](../../crates/dageist-polars/fuzz/tests/grids/replace.rs) | Yes |
| `replace-strict-return-dtypes` | [`replace.rs`](../../crates/dageist-polars/fuzz/tests/grids/replace.rs) | Yes |
| `replace-strict-shapes` | [`replace.rs`](../../crates/dageist-polars/fuzz/tests/grids/replace.rs) | Yes |
| `reshape-columns` | [`shapes.rs`](../../crates/dageist-polars/fuzz/tests/grids/shapes.rs) | Yes |
| `reshape-contexts` | [`shapes.rs`](../../crates/dageist-polars/fuzz/tests/grids/shapes.rs) | Yes |
| `reshape-counts` | [`shapes.rs`](../../crates/dageist-polars/fuzz/tests/grids/shapes.rs) | Yes |
| `reshape-followed` | [`shapes.rs`](../../crates/dageist-polars/fuzz/tests/grids/shapes.rs) | Yes |
| `reshape-forms` | [`shapes.rs`](../../crates/dageist-polars/fuzz/tests/grids/shapes.rs) | Yes |
| `reshape-nested` | [`shapes.rs`](../../crates/dageist-polars/fuzz/tests/grids/shapes.rs) | Yes |
| `reshape-of-a-literal-without-a-dtype` | [`shapes.rs`](../../crates/dageist-polars/fuzz/tests/grids/shapes.rs) | Yes |
| `rolling-by-contexts` | [`rolling.rs`](../../crates/dageist-polars/fuzz/tests/grids/rolling.rs) | Yes |
| `rolling-by-settings` | [`rolling.rs`](../../crates/dageist-polars/fuzz/tests/grids/rolling.rs) | Yes |
| `rolling-contexts` | [`rolling.rs`](../../crates/dageist-polars/fuzz/tests/grids/rolling.rs) | Yes |
| `rolling-keys` | [`rolling.rs`](../../crates/dageist-polars/fuzz/tests/grids/rolling.rs) | Yes |
| `rolling-settings` | [`rolling.rs`](../../crates/dageist-polars/fuzz/tests/grids/rolling.rs) | Yes |
| `rolling-windows` | [`rolling.rs`](../../crates/dageist-polars/fuzz/tests/grids/rolling.rs) | Yes |
| `round-every` | [`round_every.rs`](../../crates/dageist-polars/fuzz/tests/grids/round_every.rs) | Yes |
| `round-in-a-pivot-aggregate` | [`round_receivers.rs`](../../crates/dageist-polars/fuzz/tests/grids/round_receivers.rs) | Yes |
| `row-ranges-columns` | [`ranges_for_each_row.rs`](../../crates/dageist-polars/fuzz/tests/grids/ranges_for_each_row.rs) | Yes |
| `row-ranges-contexts` | [`ranges_for_each_row.rs`](../../crates/dageist-polars/fuzz/tests/grids/ranges_for_each_row.rs) | Yes |
| `row-ranges-datetime-options` | [`ranges_for_each_row.rs`](../../crates/dageist-polars/fuzz/tests/grids/ranges_for_each_row.rs) | Yes |
| `row-ranges-forms` | [`ranges_for_each_row.rs`](../../crates/dageist-polars/fuzz/tests/grids/ranges_for_each_row.rs) | Yes |
| `row-ranges-int` | [`ranges_for_each_row.rs`](../../crates/dageist-polars/fuzz/tests/grids/ranges_for_each_row.rs) | Yes |
| `row-ranges-intervals` | [`ranges_for_each_row.rs`](../../crates/dageist-polars/fuzz/tests/grids/ranges_for_each_row.rs) | Yes |
| `row-ranges-pairs` | [`ranges_for_each_row.rs`](../../crates/dageist-polars/fuzz/tests/grids/ranges_for_each_row.rs) | Yes |
| `row-ranges-sample-columns` | [`ranges_for_each_row.rs`](../../crates/dageist-polars/fuzz/tests/grids/ranges_for_each_row.rs) | Yes |
| `row-ranges-samples` | [`ranges_for_each_row.rs`](../../crates/dageist-polars/fuzz/tests/grids/ranges_for_each_row.rs) | Yes |
| `row-ranges-ticks` | [`ranges_for_each_row.rs`](../../crates/dageist-polars/fuzz/tests/grids/ranges_for_each_row.rs) | Yes |
| `row-ranges-time-forms` | [`ranges_for_each_row.rs`](../../crates/dageist-polars/fuzz/tests/grids/ranges_for_each_row.rs) | Yes |
| `samples-boolean-parameters` | [`samples.rs`](../../crates/dageist-polars/fuzz/tests/grids/samples.rs) | Yes |
| `samples-contexts` | [`samples.rs`](../../crates/dageist-polars/fuzz/tests/grids/samples.rs) | Yes |
| `samples-counts` | [`samples.rs`](../../crates/dageist-polars/fuzz/tests/grids/samples.rs) | Yes |
| `samples-forms` | [`samples.rs`](../../crates/dageist-polars/fuzz/tests/grids/samples.rs) | Yes |
| `samples-numeric-literals` | [`samples.rs`](../../crates/dageist-polars/fuzz/tests/grids/samples.rs) | Yes |
| `seeds-of-the-catalogue` | [`seeds.rs`](../../crates/dageist-polars/fuzz/tests/grids/seeds.rs) | Yes |
| `selections-as-unique-keys` | [`selections.rs`](../../crates/dageist-polars/fuzz/tests/grids/selections.rs) | Yes |
| `selections-contexts` | [`selections.rs`](../../crates/dageist-polars/fuzz/tests/grids/selections.rs) | Yes |
| `selections-excluded-from` | [`selections.rs`](../../crates/dageist-polars/fuzz/tests/grids/selections.rs) | Yes |
| `selections-in-groups` | [`selections.rs`](../../crates/dageist-polars/fuzz/tests/grids/selections.rs) | Yes |
| `selections-on-narrow-tables` | [`selections.rs`](../../crates/dageist-polars/fuzz/tests/grids/selections.rs) | Yes |
| `set-sorted-column` | [`set_sorted.rs`](../../crates/dageist-polars/fuzz/tests/grids/set_sorted.rs) | Yes |
| `set-sorted-columns` | [`set_sorted.rs`](../../crates/dageist-polars/fuzz/tests/grids/set_sorted.rs) | Yes |
| `set-sorted-then` | [`set_sorted.rs`](../../crates/dageist-polars/fuzz/tests/grids/set_sorted.rs) | No |
| `set-sorted-then-lacking` | [`set_sorted.rs`](../../crates/dageist-polars/fuzz/tests/grids/set_sorted.rs) | No |
| `shift-contexts` | [`shift_contexts.rs`](../../crates/dageist-polars/fuzz/tests/grids/shift_contexts.rs) | Yes |
| `shift-fill` | [`shift_fill.rs`](../../crates/dageist-polars/fuzz/tests/grids/shift_fill.rs) | Yes |
| `sorted-and-shuffled-calls-after` | [`sorted_and_shuffled.rs`](../../crates/dageist-polars/fuzz/tests/grids/sorted_and_shuffled.rs) | Yes |
| `sorted-and-shuffled-calls-after-data` | [`sorted_and_shuffled.rs`](../../crates/dageist-polars/fuzz/tests/grids/sorted_and_shuffled.rs) | Yes |
| `sorted-and-shuffled-contexts` | [`sorted_and_shuffled.rs`](../../crates/dageist-polars/fuzz/tests/grids/sorted_and_shuffled.rs) | Yes |
| `sorted-and-shuffled-receivers` | [`sorted_and_shuffled.rs`](../../crates/dageist-polars/fuzz/tests/grids/sorted_and_shuffled.rs) | Yes |
| `sorted-and-shuffled-rolling-keys` | [`sorted_and_shuffled.rs`](../../crates/dageist-polars/fuzz/tests/grids/sorted_and_shuffled.rs) | Yes |
| `string-conversion-bases` | [`string_conversions.rs`](../../crates/dageist-polars/fuzz/tests/grids/string_conversions.rs) | Yes |
| `string-conversion-contexts` | [`string_conversions.rs`](../../crates/dageist-polars/fuzz/tests/grids/string_conversions.rs) | Yes |
| `string-conversion-datetimes` | [`string_conversions.rs`](../../crates/dageist-polars/fuzz/tests/grids/string_conversions.rs) | Yes |
| `string-conversion-dtypes` | [`string_conversions.rs`](../../crates/dageist-polars/fuzz/tests/grids/string_conversions.rs) | Yes |
| `string-conversion-formats` | [`string_conversions.rs`](../../crates/dageist-polars/fuzz/tests/grids/string_conversions.rs) | Yes |
| `string-conversion-join-keys` | [`string_conversions.rs`](../../crates/dageist-polars/fuzz/tests/grids/string_conversions.rs) | Yes |
| `string-conversion-literal-bases-on-no-rows` | [`string_conversions.rs`](../../crates/dageist-polars/fuzz/tests/grids/string_conversions.rs) | Yes |
| `string-conversion-receivers` | [`string_conversions.rs`](../../crates/dageist-polars/fuzz/tests/grids/string_conversions.rs) | Yes |
| `string-conversion-settings` | [`string_conversions.rs`](../../crates/dageist-polars/fuzz/tests/grids/string_conversions.rs) | Yes |
| `struct-angle` | [`struct_angle.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_angle.rs) | No |
| `struct-body-contexts` | [`struct_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_bodies.rs) | Yes |
| `struct-body-functions` | [`struct_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_bodies.rs) | Yes |
| `struct-body-methods` | [`struct_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_bodies.rs) | Yes |
| `struct-body-receivers` | [`struct_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_bodies.rs) | Yes |
| `struct-body-scopes` | [`struct_bodies.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_bodies.rs) | Yes |
| `struct-clip` | [`struct_clip.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_clip.rs) | Yes |
| `struct-clip-column-bound` | [`struct_clip.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_clip.rs) | Yes |
| `struct-field-of-a-call` | [`struct_null.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_null.rs) | Yes |
| `struct-fill-key` | [`struct_fill_key.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_fill_key.rs) | Yes |
| `struct-index-at-the-ends` | [`struct_index.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_index.rs) | Yes |
| `struct-index-of-every-dtype` | [`struct_index.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_index.rs) | Yes |
| `struct-lists-arguments` | [`struct_lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_lists.rs) | Yes |
| `struct-lists-array-cuts` | [`struct_lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_lists.rs) | Yes |
| `struct-lists-casts` | [`struct_lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_lists.rs) | Yes |
| `struct-lists-elements` | [`struct_lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_lists.rs) | Yes |
| `struct-lists-frame-shift` | [`struct_lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_lists.rs) | Yes |
| `struct-lists-functions` | [`struct_lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_lists.rs) | Yes |
| `struct-lists-functions-of-three` | [`struct_lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_lists.rs) | Yes |
| `struct-lists-methods` | [`struct_lists.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_lists.rs) | Yes |
| `struct-null` | [`struct_null.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_null.rs) | Yes |
| `struct-null-of-a-call` | [`struct_null.rs`](../../crates/dageist-polars/fuzz/tests/grids/struct_null.rs) | Yes |
| `taken-scalar-parameters` | [`taken.rs`](../../crates/dageist-polars/fuzz/tests/grids/taken.rs) | No |
| `taken-shift-fill` | [`taken.rs`](../../crates/dageist-polars/fuzz/tests/grids/taken.rs) | No |
| `taken-strategies` | [`taken.rs`](../../crates/dageist-polars/fuzz/tests/grids/taken.rs) | No |
| `taken-window` | [`taken.rs`](../../crates/dageist-polars/fuzz/tests/grids/taken.rs) | No |
| `timezone-names-bypass` | [`timezone.rs`](../../crates/dageist-polars/fuzz/tests/grids/timezone.rs) | No |
| `timezone-names-validated` | [`timezone.rs`](../../crates/dageist-polars/fuzz/tests/grids/timezone.rs) | No |
| `timezone-offsets-bypass` | [`timezone.rs`](../../crates/dageist-polars/fuzz/tests/grids/timezone.rs) | No |
| `timezone-offsets-decorated-bypass` | [`timezone.rs`](../../crates/dageist-polars/fuzz/tests/grids/timezone.rs) | No |
| `timezone-offsets-decorated-validated` | [`timezone.rs`](../../crates/dageist-polars/fuzz/tests/grids/timezone.rs) | No |
| `timezone-offsets-validated` | [`timezone.rs`](../../crates/dageist-polars/fuzz/tests/grids/timezone.rs) | No |
| `two-expressions-contexts` | [`two_expressions.rs`](../../crates/dageist-polars/fuzz/tests/grids/two_expressions.rs) | Yes |
| `two-expressions-counts` | [`two_expressions.rs`](../../crates/dageist-polars/fuzz/tests/grids/two_expressions.rs) | Yes |
| `two-expressions-forms` | [`two_expressions.rs`](../../crates/dageist-polars/fuzz/tests/grids/two_expressions.rs) | Yes |
| `two-expressions-names` | [`two_expressions.rs`](../../crates/dageist-polars/fuzz/tests/grids/two_expressions.rs) | Yes |
| `two-expressions-pairs` | [`two_expressions.rs`](../../crates/dageist-polars/fuzz/tests/grids/two_expressions.rs) | Yes |
| `two-expressions-samples` | [`two_expressions.rs`](../../crates/dageist-polars/fuzz/tests/grids/two_expressions.rs) | Yes |
| `two-expressions-settings` | [`two_expressions.rs`](../../crates/dageist-polars/fuzz/tests/grids/two_expressions.rs) | Yes |
| `two-expressions-units` | [`two_expressions.rs`](../../crates/dageist-polars/fuzz/tests/grids/two_expressions.rs) | Yes |
| `two-expressions-zones` | [`two_expressions.rs`](../../crates/dageist-polars/fuzz/tests/grids/two_expressions.rs) | Yes |
| `union-options` | [`concat.rs`](../../crates/dageist-polars/fuzz/tests/grids/concat.rs) | Yes |
| `update-binary-beside-nested` | [`update.rs`](../../crates/dageist-polars/fuzz/tests/grids/update.rs) | Yes |
| `update-keys` | [`update.rs`](../../crates/dageist-polars/fuzz/tests/grids/update.rs) | Yes |
| `update-names` | [`update.rs`](../../crates/dageist-polars/fuzz/tests/grids/update.rs) | Yes |
| `update-options` | [`update.rs`](../../crates/dageist-polars/fuzz/tests/grids/update.rs) | Yes |
| `update-values` | [`update.rs`](../../crates/dageist-polars/fuzz/tests/grids/update.rs) | Yes |
| `update-values-rows` | [`update.rs`](../../crates/dageist-polars/fuzz/tests/grids/update.rs) | Yes |
| `value-method-bases` | [`value_methods.rs`](../../crates/dageist-polars/fuzz/tests/grids/value_methods.rs) | Yes |
| `value-method-contexts` | [`value_methods.rs`](../../crates/dageist-polars/fuzz/tests/grids/value_methods.rs) | Yes |
| `value-method-json-paths` | [`value_methods.rs`](../../crates/dageist-polars/fuzz/tests/grids/value_methods.rs) | Yes |
| `value-method-operands` | [`value_methods.rs`](../../crates/dageist-polars/fuzz/tests/grids/value_methods.rs) | Yes |
| `value-method-receivers` | [`value_methods.rs`](../../crates/dageist-polars/fuzz/tests/grids/value_methods.rs) | Yes |
| `value-method-settings` | [`value_methods.rs`](../../crates/dageist-polars/fuzz/tests/grids/value_methods.rs) | Yes |
| `value-method-words` | [`value_methods.rs`](../../crates/dageist-polars/fuzz/tests/grids/value_methods.rs) | Yes |
| `value-reads-boolean-parameters-of-get` | [`value_reads.rs`](../../crates/dageist-polars/fuzz/tests/grids/value_reads.rs) | Yes |
| `value-reads-boolean-parameters-of-is-sorted` | [`value_reads.rs`](../../crates/dageist-polars/fuzz/tests/grids/value_reads.rs) | Yes |
| `value-reads-calls-after` | [`value_reads.rs`](../../crates/dageist-polars/fuzz/tests/grids/value_reads.rs) | Yes |
| `value-reads-contexts` | [`value_reads.rs`](../../crates/dageist-polars/fuzz/tests/grids/value_reads.rs) | Yes |
| `value-reads-indexes` | [`value_reads.rs`](../../crates/dageist-polars/fuzz/tests/grids/value_reads.rs) | Yes |
| `value-reads-made-indexes` | [`value_reads.rs`](../../crates/dageist-polars/fuzz/tests/grids/value_reads.rs) | Yes |
| `value-reads-receivers` | [`value_reads.rs`](../../crates/dageist-polars/fuzz/tests/grids/value_reads.rs) | Yes |
| `value-reads-stored-elements` | [`value_reads.rs`](../../crates/dageist-polars/fuzz/tests/grids/value_reads.rs) | Yes |
| `value-reads-structs` | [`value_reads.rs`](../../crates/dageist-polars/fuzz/tests/grids/value_reads.rs) | Yes |
| `window-aggregates` | [`windows.rs`](../../crates/dageist-polars/fuzz/tests/grids/windows.rs) | Yes |
| `window-dynamic-boundary-names` | [`windows.rs`](../../crates/dageist-polars/fuzz/tests/grids/windows.rs) | Yes |
| `window-dynamic-durations` | [`windows.rs`](../../crates/dageist-polars/fuzz/tests/grids/windows.rs) | Yes |
| `window-dynamic-options` | [`windows.rs`](../../crates/dageist-polars/fuzz/tests/grids/windows.rs) | Yes |
| `window-dynamic-order` | [`windows.rs`](../../crates/dageist-polars/fuzz/tests/grids/windows.rs) | Yes |
| `window-dynamic-starts` | [`windows.rs`](../../crates/dageist-polars/fuzz/tests/grids/windows.rs) | Yes |
| `window-finishing` | [`windows.rs`](../../crates/dageist-polars/fuzz/tests/grids/windows.rs) | Yes |
| `window-grouping-keys` | [`windows.rs`](../../crates/dageist-polars/fuzz/tests/grids/windows.rs) | Yes |
| `window-grouping-root-keys` | [`windows.rs`](../../crates/dageist-polars/fuzz/tests/grids/windows.rs) | Yes |
| `window-having` | [`windows.rs`](../../crates/dageist-polars/fuzz/tests/grids/windows.rs) | Yes |
| `window-index-dtypes` | [`windows.rs`](../../crates/dageist-polars/fuzz/tests/grids/windows.rs) | Yes |
| `window-keys` | [`window_keys.rs`](../../crates/dageist-polars/fuzz/tests/grids/window_keys.rs) | No |
| `window-lists` | [`windows.rs`](../../crates/dageist-polars/fuzz/tests/grids/windows.rs) | Yes |
| `window-names` | [`windows.rs`](../../crates/dageist-polars/fuzz/tests/grids/windows.rs) | Yes |
| `window-rolling-durations` | [`windows.rs`](../../crates/dageist-polars/fuzz/tests/grids/windows.rs) | Yes |
| `window-rolling-options` | [`windows.rs`](../../crates/dageist-polars/fuzz/tests/grids/windows.rs) | Yes |
| `window-rolling-order` | [`windows.rs`](../../crates/dageist-polars/fuzz/tests/grids/windows.rs) | Yes |
| `writer-sink-csv-characters` | [`writers_csv.rs`](../../crates/dageist-polars/fuzz/tests/grids/writers_csv.rs) | No |
| `writer-sink-csv-decimal-comma` | [`writers_csv.rs`](../../crates/dageist-polars/fuzz/tests/grids/writers_csv.rs) | No |
| `writer-sink-csv-dtypes` | [`writers_csv.rs`](../../crates/dageist-polars/fuzz/tests/grids/writers_csv.rs) | No |
| `writer-sink-csv-floats` | [`writers_csv.rs`](../../crates/dageist-polars/fuzz/tests/grids/writers_csv.rs) | No |
| `writer-sink-csv-formats` | [`writers_csv.rs`](../../crates/dageist-polars/fuzz/tests/grids/writers_csv.rs) | No |
| `writer-sink-csv-line-ends` | [`writers_csv.rs`](../../crates/dageist-polars/fuzz/tests/grids/writers_csv.rs) | No |
| `writer-sink-csv-nulls` | [`writers_csv.rs`](../../crates/dageist-polars/fuzz/tests/grids/writers_csv.rs) | No |
| `writer-sink-csv-options` | [`writers_csv.rs`](../../crates/dageist-polars/fuzz/tests/grids/writers_csv.rs) | No |
| `writer-sink-csv-values` | [`writers_csv.rs`](../../crates/dageist-polars/fuzz/tests/grids/writers_csv.rs) | No |
| `writer-sink-csv-zoned-formats` | [`writers_csv.rs`](../../crates/dageist-polars/fuzz/tests/grids/writers_csv.rs) | No |
| `writer-sink-ipc-dtypes` | [`writers_ipc.rs`](../../crates/dageist-polars/fuzz/tests/grids/writers_ipc.rs) | No |
| `writer-sink-ipc-options` | [`writers_ipc.rs`](../../crates/dageist-polars/fuzz/tests/grids/writers_ipc.rs) | No |
| `writer-sink-ndjson-dtypes` | [`writers_ndjson.rs`](../../crates/dageist-polars/fuzz/tests/grids/writers_ndjson.rs) | No |
| `writer-sink-ndjson-options` | [`writers_ndjson.rs`](../../crates/dageist-polars/fuzz/tests/grids/writers_ndjson.rs) | No |
| `writer-sink-ndjson-values` | [`writers_ndjson.rs`](../../crates/dageist-polars/fuzz/tests/grids/writers_ndjson.rs) | No |
| `writer-sink-parquet-dtypes` | [`writers.rs`](../../crates/dageist-polars/fuzz/tests/grids/writers.rs) | No |
| `writer-sink-parquet-options` | [`writers.rs`](../../crates/dageist-polars/fuzz/tests/grids/writers.rs) | No |
| `zfill-width` | [`zfill_width.rs`](../../crates/dageist-polars/fuzz/tests/grids/zfill_width.rs) | Yes |

## Support files

These hold the root of the test target and the shared code of the grid files. The tables above leave out their grids, which test that code.

| File | Description |
| --- | --- |
| [`child.rs`](../../crates/dageist-polars/fuzz/tests/grids/child.rs) | This file asks each cell of a grid in a child process. A grid uses it for the calls that can end or hang the process that asks them. |
| [`main.rs`](../../crates/dageist-polars/fuzz/tests/grids/main.rs) | This test target holds the walk of the engine to Polars over grids. Each grid uses the framework of `dageist_fuzz::grid`. The axes and the judge of each grid come from `dageist-polars-fuzz`. |
| [`panic_support.rs`](../../crates/dageist-polars/fuzz/tests/grids/panic_support.rs) | This file holds the code that the grids of the calls that make Polars panic share. |
| [`shared_lines.rs`](../../crates/dageist-polars/fuzz/tests/grids/shared_lines.rs) | This file holds the `Known` lines that one cause makes in the grids of several files. |
