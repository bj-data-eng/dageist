# Catalogue

This page lists each Polars operation that the catalogue offers, with its parameters and words, and each item that the catalogue leaves out.

> Written by the test `the_catalogue_reference_is_what_the_catalogue_says` in [`catalogue_reference.rs`](../../crates/dageist-editor/tests/catalogue_reference.rs), from the catalogue of `dageist-catalog` and the words of [`en.toml`](../../crates/dageist-editor/src/catalog/en.toml). Do not edit this page. To refresh it, run:
>
> ```sh
> DAGEIST_REFRESH_CATALOGUE_REFERENCE=1 cargo test --offline --locked -p dageist-editor --test catalogue_reference
> ```

The page condenses the source. Each entry has one row, and a Python-style signature gives its parameters. The hints of the parameters are in [`en.toml`](../../crates/dageist-editor/src/catalog/en.toml). The comment before `LEFT_OUT` in [`left_out.rs`](../../crates/dageist-catalog/src/left_out.rs) explains the `NeverOffered` items and some `NotYetCatalogued` items in more detail.

## Families

A group of entries. The step editor can replace an entry with another member of the group, and the rest of the step stays the same.

This table lists the families in the order that the step editor offers them. A section for each family follows, in the same order.

| Family | Title in the step editor | Entries |
| --- | --- | --- |
| [`Steps`](#steps) | Steps · select, filter, with_columns, join | 56 |
| [`Rows`](#rows) | Rows · filter, gather, slice, shift, diff | 58 |
| [`Order`](#order) | Order · sort, reverse, rank | 12 |
| [`Cumulative`](#cumulative) | Cumulative | 6 |
| [`Rolling`](#rolling) | Rolling · rolling_mean, rolling_std, ewm_mean | 26 |
| [`Arithmetic`](#arithmetic) | Arithmetic | 12 |
| [`Maths`](#maths) | Maths · sqrt, cbrt, exp, log | 9 |
| [`Trigonometry`](#trigonometry) | Trigonometry · sin, cos, tan, arctan | 15 |
| [`Rounding`](#rounding) | Rounding · round, truncate, ceil, floor | 5 |
| [`Aggregate`](#aggregate) | Aggregation · sum, mean, min, max, count | 62 |
| [`Temporal`](#temporal) | dt · year, truncate, offset_by, strftime | 45 |
| [`Structs`](#structs) | struct · field, rename_fields, unnest | 10 |
| [`Strings`](#strings) | str · to_lowercase, strip_chars, pad_start, replace | 17 |
| [`Substrings`](#substrings) | str, bin · slice, split, join, len_chars, size | 20 |
| [`Search`](#search) | str, bin · find, count_matches, extract | 11 |
| [`Window`](#window) | Window | 2 |
| [`Grouped`](#grouped) | Group by · having, agg | 15 |
| [`Compare`](#compare) | Comparison · eq, is_between, is_in, contains | 28 |
| [`Checks`](#checks) | Checks · is_nan, is_infinite, is_duplicated, is_unique | 12 |
| [`Logic`](#logic) | Logic · and, or, not | 10 |
| [`Nulls`](#nulls) | Nulls · fill_null, drop_nulls, null_count | 11 |
| [`Conversion`](#conversion) | Conversion · cast, replace, str.strptime, to_physical | 30 |
| [`Names`](#names) | Names · alias, prefix, suffix | 10 |
| [`Functions`](#functions) | Functions · col, lit, int_range, sum_horizontal | 52 |
| [`Condition`](#condition) | Condition · when, then, otherwise | 7 |
| [`Readers`](#readers) | Readers · scan_csv, scan_ipc, scan_lines, scan_ndjson, scan_parquet | 5 |
| [`Writers`](#writers) | Writers · sink_csv, sink_ipc, sink_ndjson, sink_parquet | 4 |

In a signature, `list[T]` is an ordered list of `T`, and `T | list[T]` is one `T` or one for each item of another parameter. A parameter after `*` takes its argument by name. The section [Parameter kinds](#parameter-kinds) gives the other names of a signature. The column `Accepts` gives the dtype groups that a method takes for its receiver.

### Steps

Steps that change the table.

The step editor shows this family as "Steps · select, filter, with_columns, join".

| Entry | Title in the step editor | Signature | Hint |
| --- | --- | --- | --- |
| [`LazyFrame.bottom_k`](../../crates/dageist-catalog/src/entries.rs) | Bottom k rows | `bottom_k(k: int, *, by: list[expr], reverse: bool \| list[bool] = False)` | the k rows with the smallest values of by |
| [`LazyFrame.cast`](../../crates/dageist-catalog/src/entries.rs) | Cast columns | `cast(dtypes: column_dtypes, *, strict: bool = True)` | columns cast to the given dtypes |
| [`LazyFrame.clear`](../../crates/dageist-catalog/src/entries.rs) | Clear table | `clear(n: int = 0)` | empty copy of the frame with an identical schema, with n rows of nulls |
| [`LazyFrame.count`](../../crates/dageist-catalog/src/entries.rs) | Count non-null values | `count()` | number of non-null elements of each column |
| [`LazyFrame.drop`](../../crates/dageist-catalog/src/entries.rs) | Drop columns | `drop(*columns: column, strict: bool = True)` | frame without the given columns |
| [`LazyFrame.drop_nans`](../../crates/dageist-catalog/src/entries.rs) | Drop NaN rows | `drop_nans(subset: column = None)` | frame without the rows that contain a NaN |
| [`LazyFrame.drop_nulls`](../../crates/dageist-catalog/src/entries.rs) | Drop null rows | `drop_nulls(subset: column = None)` | frame without the rows that contain a null |
| [`LazyFrame.explode`](../../crates/dageist-catalog/src/entries.rs) | Explode columns | `explode(columns: column, *more_columns: column, empty_as_null: bool = False, keep_nulls: bool = True)` | a row for each element of the List or Array columns |
| [`LazyFrame.fill_nan`](../../crates/dageist-catalog/src/entries.rs) | Fill NaN | `fill_nan(value: literal)` | NaN values of every float column filled with value |
| [`LazyFrame.fill_null`](../../crates/dageist-catalog/src/entries.rs) | Fill nulls | `fill_null(value: expr = None, strategy: Literal['forward', 'backward', 'min', 'max', 'mean', 'zero', 'one'] = None, limit: int = None, *, matches_supertype: bool = True)` | null values filled with value or by strategy |
| [`LazyFrame.filter`](../../crates/dageist-catalog/src/entries.rs) | Filter table | `filter(*predicates: expr[Boolean], **constraints: expr)` | rows where the predicates are true |
| [`LazyFrame.first`](../../crates/dageist-catalog/src/entries.rs) | First row | `first()` | first row |
| [`LazyFrame.gather`](../../crates/dageist-catalog/src/entries.rs) | Gather rows | `gather(indices: expr[integer], *, null_on_oob: bool = False)` | rows at the given indices |
| [`LazyFrame.gather_every`](../../crates/dageist-catalog/src/entries.rs) | Every nth row | `gather_every(n: int, offset: int = 0)` | every n-th row from offset |
| [`LazyFrame.group_by`](../../crates/dageist-catalog/src/entries.rs) | Group table | `group_by(*by: expr, maintain_order: bool = False, **named_by: expr)` | group by operation on the columns of by |
| [`LazyFrame.group_by_dynamic`](../../crates/dageist-catalog/src/entries.rs) | Group by time windows | `group_by_dynamic(index_column: column, *, every: duration, period: duration = None, offset: duration = None, include_boundaries: bool = False, closed: Literal['both', 'left', 'right', 'none'] = 'left', label: Literal['left', 'right', 'datapoint'] = 'left', group_by: list[expr] = None, start_by: Literal['window', 'datapoint', 'monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday', 'sunday'] = 'window')` | windows of a set length at each every over a sorted index column, whose rows the following methods aggregate |
| [`LazyFrame.head`](../../crates/dageist-catalog/src/entries.rs) | First rows | `head(n: int = 5)` | first n rows |
| [`LazyFrame.interpolate`](../../crates/dageist-catalog/src/entries.rs) | Interpolate | `interpolate()` | nulls between two values filled by linear interpolation |
| [`LazyFrame.join`](../../crates/dageist-catalog/src/entries.rs) | Join table | `join(other: table, on: list[expr] = None, how: Literal['inner', 'left', 'right', 'full', 'semi', 'anti', 'cross'] = 'inner', *, left_on: list[expr] = None, right_on: list[expr] = None, suffix: str = '_right', validate: Literal['m:m', 'm:1', '1:m', '1:1'] = 'm:m', nulls_equal: bool = False, coalesce: bool = None, maintain_order: Literal['none', 'left', 'right', 'left_right', 'right_left'] = None, build_side: Literal['auto', 'prefer_left', 'prefer_right', 'force_left', 'force_right'] = 'auto', allow_parallel: bool = True, force_parallel: bool = False)` | frame joined with another LazyFrame by the join strategy how |
| [`LazyFrame.join_asof`](../../crates/dageist-catalog/src/entries.rs) | Join asof table | `join_asof(other: table, *, left_on: expr = None, right_on: expr = None, on: expr = None, by_left: list[column] = None, by_right: list[column] = None, by: list[column] = None, strategy: Literal['backward', 'forward', 'nearest'] = 'backward', suffix: str = '_right', tolerance: literal = None, allow_parallel: bool = True, force_parallel: bool = False, coalesce: bool = True, allow_exact_matches: bool = True, check_sortedness: bool = True)` | each row joined with the row of other whose sorted key is nearest, in the direction of strategy; keys that are not sorted can give wrong matches without an error |
| [`LazyFrame.join_where`](../../crates/dageist-catalog/src/entries.rs) | Join table where | `join_where(other: table, *predicates: expr[Boolean], how: Literal['inner', 'left', 'right', 'full'] = 'inner', suffix: str = '_right')` | frame joined with another LazyFrame on predicates, such as inequalities |
| [`LazyFrame.last`](../../crates/dageist-catalog/src/entries.rs) | Last row | `last()` | last row |
| [`LazyFrame.limit`](../../crates/dageist-catalog/src/entries.rs) | First rows | `limit(n: int = 5)` | first n rows, an alias for head |
| [`LazyFrame.match_to_schema`](../../crates/dageist-catalog/src/entries.rs) | Match schema | `match_to_schema(schema: dict[column, dtype], *, missing_columns: Literal['insert', 'raise'] = 'raise', missing_struct_fields: Literal['insert', 'raise'] = 'raise', extra_columns: Literal['ignore', 'raise'] = 'raise', extra_struct_fields: Literal['ignore', 'raise'] = 'raise', integer_cast: Literal['upcast', 'forbid'] = 'forbid', float_cast: Literal['upcast', 'forbid'] = 'forbid')` | columns matched to a given schema, in its order |
| [`LazyFrame.max`](../../crates/dageist-catalog/src/entries.rs) | Max of each column | `max()` | maximum value of each column |
| [`LazyFrame.mean`](../../crates/dageist-catalog/src/entries.rs) | Mean of each column | `mean()` | mean value of each column |
| [`LazyFrame.median`](../../crates/dageist-catalog/src/entries.rs) | Median of each column | `median()` | median value of each column |
| [`LazyFrame.merge_sorted`](../../crates/dageist-catalog/src/entries.rs) | Merge sorted table | `merge_sorted(other: table, key: list[column], *, maintain_order: bool = False)` | two tables sorted by key, merged by key; Polars marks the result as sorted without a check, so unsorted rows, nulls last or NaN in a float key can give rows out of order |
| [`LazyFrame.min`](../../crates/dageist-catalog/src/entries.rs) | Min of each column | `min()` | minimum value of each column |
| [`LazyFrame.null_count`](../../crates/dageist-catalog/src/entries.rs) | Count nulls | `null_count()` | number of null values in each column |
| [`LazyFrame.pivot`](../../crates/dageist-catalog/src/entries.rs) | Pivot table | `pivot(on: column, on_columns: table, *, index: column = None, values: column = None, aggregate_function: expr = None, maintain_order: bool = False, separator: str = '_', column_naming: Literal['auto', 'combine'] = 'auto')` | spreadsheet-style pivot table, with the values of on as new columns |
| [`LazyFrame.quantile`](../../crates/dageist-catalog/src/entries.rs) | Quantile of each column | `quantile(quantile: expr[numeric], interpolation: Literal['nearest', 'higher', 'lower', 'midpoint', 'linear', 'equiprobable'] = 'nearest')` | quantile of each column |
| [`LazyFrame.remove`](../../crates/dageist-catalog/src/entries.rs) | Remove rows | `remove(*predicates: expr[Boolean], **constraints: expr)` | frame without the rows where the predicates are true |
| [`LazyFrame.rename`](../../crates/dageist-catalog/src/entries.rs) | Rename | `rename(mapping: dict[column, str], *, strict: bool = True)` | columns renamed by mapping |
| [`LazyFrame.reverse`](../../crates/dageist-catalog/src/entries.rs) | Reverse rows | `reverse()` | rows in reverse order |
| [`LazyFrame.rolling`](../../crates/dageist-catalog/src/entries.rs) | Group by rolling windows | `rolling(index_column: column, *, period: duration, offset: duration = None, closed: Literal['both', 'left', 'right', 'none'] = 'right', group_by: list[expr] = None)` | one window for each row, over a sorted index column, whose rows the following methods aggregate |
| [`LazyFrame.select`](../../crates/dageist-catalog/src/entries.rs) | Select | `select(*exprs: expr, **named_exprs: expr)` | columns selected from the frame |
| [`LazyFrame.select_seq`](../../crates/dageist-catalog/src/entries.rs) | Select sequentially | `select_seq(*exprs: expr, **named_exprs: expr)` | columns selected from the frame, the expressions run sequentially |
| [`LazyFrame.set_sorted`](../../crates/dageist-catalog/src/entries.rs) | Mark columns sorted | `set_sorted(column: column, *more_columns: column, descending: bool \| list[bool] = False, nulls_last: bool \| list[bool] = False)` | columns marked as sorted; Polars does not check it |
| [`LazyFrame.shift`](../../crates/dageist-catalog/src/entries.rs) | Shift columns | `shift(n: expr[integer] = 1, *, fill_value: expr = None)` | every column shifted by n indices |
| [`LazyFrame.slice`](../../crates/dageist-catalog/src/entries.rs) | Slice rows | `slice(offset: int, length: int = None)` | slice of the rows from offset |
| [`LazyFrame.sort`](../../crates/dageist-catalog/src/entries.rs) | Sort table | `sort(by: list[expr], *more_by: expr, descending: bool \| list[bool] = False, nulls_last: bool \| list[bool] = False, maintain_order: bool = False, multithreaded: bool = True)` | rows sorted by the given columns |
| [`LazyFrame.std`](../../crates/dageist-catalog/src/entries.rs) | Standard deviation of each column | `std(ddof: int = 1)` | standard deviation of each column |
| [`LazyFrame.sum`](../../crates/dageist-catalog/src/entries.rs) | Sum of each column | `sum()` | sum of each column |
| [`LazyFrame.tail`](../../crates/dageist-catalog/src/entries.rs) | Last rows | `tail(n: int = 5)` | last n rows |
| [`LazyFrame.top_k`](../../crates/dageist-catalog/src/entries.rs) | Top k rows | `top_k(k: int, *, by: list[expr], reverse: bool \| list[bool] = False)` | the k rows with the largest values of by |
| [`LazyFrame.unique`](../../crates/dageist-catalog/src/entries.rs) | Unique rows | `unique(subset: list[expr] = None, *, keep: Literal['first', 'last', 'any', 'none'] = 'any', maintain_order: bool = False)` | frame without duplicate rows |
| [`LazyFrame.unnest`](../../crates/dageist-catalog/src/entries.rs) | Unnest structs | `unnest(columns: column = None, *more_columns: column, separator: str = None)` | a column for each field of the Struct columns |
| [`LazyFrame.unpivot`](../../crates/dageist-catalog/src/entries.rs) | Unpivot columns | `unpivot(on: column = None, *, index: column = None, variable_name: str = None, value_name: str = None)` | frame unpivoted from wide to long format |
| [`LazyFrame.update`](../../crates/dageist-catalog/src/entries.rs) | Update values | `update(other: table, on: list[column] = None, how: Literal['left', 'inner', 'full'] = 'left', *, left_on: list[column] = None, right_on: list[column] = None, include_nulls: bool = False, maintain_order: Literal['none', 'left', 'right', 'left_right', 'right_left'] = 'left')` | values of this frame replaced by those of other in the columns both hold, rows matched by key or by row index |
| [`LazyFrame.var`](../../crates/dageist-catalog/src/entries.rs) | Variance of each column | `var(ddof: int = 1)` | variance of each column |
| [`LazyFrame.with_columns`](../../crates/dageist-catalog/src/entries.rs) | Add column | `with_columns(*exprs: expr, **named_exprs: expr)` | columns added, replacing existing columns of the same name |
| [`LazyFrame.with_columns_seq`](../../crates/dageist-catalog/src/entries.rs) | Add column sequentially | `with_columns_seq(*exprs: expr, **named_exprs: expr)` | columns added, the expressions run sequentially |
| [`LazyFrame.with_row_index`](../../crates/dageist-catalog/src/entries.rs) | Add row index | `with_row_index(name: str = 'index', offset: int = 0)` | row index added as the first column |
| [`polars.concat`](../../crates/dageist-catalog/src/entries.rs) | Concatenate tables | `concat(items: list[table], *, how: Literal['vertical', 'vertical_relaxed', 'diagonal', 'diagonal_relaxed', 'horizontal', 'horizontal_extend', 'align', 'align_full', 'align_inner', 'align_left', 'align_right'] = 'vertical', rechunk: bool = False, parallel: bool = True, strict: bool = None)` | tables put together one below another or side by side, as how says |
| [`polars.union`](../../crates/dageist-catalog/src/entries.rs) | Union tables | `union(items: list[table], *, how: Literal['vertical', 'vertical_relaxed', 'diagonal', 'diagonal_relaxed', 'horizontal', 'horizontal_extend', 'align', 'align_full', 'align_inner', 'align_left', 'align_right'] = 'vertical', strict: bool = None)` | tables put together as concat puts them, with no order of the rows kept |

### Rows

Values from other rows, and comparisons with these values: `shift`, `first`, `last` and `diff`.

The step editor shows this family as "Rows · filter, gather, slice, shift, diff".

| Entry | Signature | Accepts | Hint |
| --- | --- | --- | --- |
| [`Expr.append`](../../crates/dageist-catalog/src/entries.rs) | `append(other: expr, *, upcast: bool = True)` | `any` | values followed by the values of other |
| [`Expr.arg_true`](../../crates/dageist-catalog/src/entries.rs) | `arg_true()` | `Boolean` | indices where the expression is true |
| [`Expr.arg_unique`](../../crates/dageist-catalog/src/entries.rs) | `arg_unique()` | `any` | index of the first occurrence of each unique value |
| [`Expr.arr.explode`](../../crates/dageist-catalog/src/entries.rs) | `arr.explode(*, empty_as_null: bool = False, keep_nulls: bool = True)` | `Array` | a row for each element of each sub-array |
| [`Expr.arr.first`](../../crates/dageist-catalog/src/entries.rs) | `arr.first()` | `Array` | first value of each sub-array |
| [`Expr.arr.get`](../../crates/dageist-catalog/src/entries.rs) | `arr.get(index: expr[integer], *, null_on_oob: bool = False)` | `Array` | value at an index of each sub-array |
| [`Expr.arr.head`](../../crates/dageist-catalog/src/entries.rs) | `arr.head(n: expr[integer] = 5, *, as_array: bool = False)` | `Array` | first n values of each sub-array |
| [`Expr.arr.last`](../../crates/dageist-catalog/src/entries.rs) | `arr.last()` | `Array` | last value of each sub-array |
| [`Expr.arr.shift`](../../crates/dageist-catalog/src/entries.rs) | `arr.shift(n: expr[integer] = 1)` | `Array` | values of each sub-array shifted by n indices |
| [`Expr.arr.slice`](../../crates/dageist-catalog/src/entries.rs) | `arr.slice(offset: expr[integer], length: expr[integer] = None, *, as_array: bool = False)` | `Array` | slice of each sub-array from offset |
| [`Expr.arr.tail`](../../crates/dageist-catalog/src/entries.rs) | `arr.tail(n: expr[integer] = 5, *, as_array: bool = False)` | `Array` | last n values of each sub-array |
| [`Expr.arr.unique`](../../crates/dageist-catalog/src/entries.rs) | `arr.unique(*, maintain_order: bool = False)` | `Array` | unique values of each sub-array |
| [`Expr.bin.get`](../../crates/dageist-catalog/src/entries.rs) | `bin.get(index: expr[integer], *, null_on_oob: bool = False)` | `Binary` | byte at an index of each binary value, as a UInt8 |
| [`Expr.bottom_k`](../../crates/dageist-catalog/src/entries.rs) | `bottom_k(k: expr[integer] = 5)` | `any` | the k smallest elements |
| [`Expr.bottom_k_by`](../../crates/dageist-catalog/src/entries.rs) | `bottom_k_by(by: list[expr], k: expr[integer] = 5, *, reverse: bool \| list[bool] = False)` | `any` | the elements at the k smallest values of by |
| [`Expr.diff`](../../crates/dageist-catalog/src/entries.rs) | `diff(n: expr[integer] = 1, null_behavior: Literal['ignore', 'drop'] = 'ignore')` | `numeric`, `temporal` | first discrete difference between values n slots apart |
| [`Expr.explode`](../../crates/dageist-catalog/src/entries.rs) | `explode(*, empty_as_null: bool = False, keep_nulls: bool = True)` | `any` | a row for each element of a List or Array |
| [`Expr.extend_constant`](../../crates/dageist-catalog/src/entries.rs) | `extend_constant(value: expr, n: expr[integer])` | `any` | values extended with n copies of value |
| [`Expr.filter`](../../crates/dageist-catalog/src/entries.rs) | `filter(*predicates: expr[Boolean], **constraints: expr)` | `any` | values where the predicates are true |
| [`Expr.first`](../../crates/dageist-catalog/src/entries.rs) | `first(*, ignore_nulls: bool = False)` | `any` | first value |
| [`Expr.gather`](../../crates/dageist-catalog/src/entries.rs) | `gather(indices: expr[integer], *, null_on_oob: bool = False)` | `any` | values at the given indices |
| [`Expr.gather_every`](../../crates/dageist-catalog/src/entries.rs) | `gather_every(n: int, offset: int = 0)` | `any` | every n-th value from offset |
| [`Expr.get`](../../crates/dageist-catalog/src/entries.rs) | `get(index: expr[integer], *, null_on_oob: bool = False)` | `any` | single value at an index |
| [`Expr.head`](../../crates/dageist-catalog/src/entries.rs) | `head(n: expr[integer] = 10)` | `any` | first n values |
| [`Expr.hist`](../../crates/dageist-catalog/src/entries.rs) | `hist(bins: expr[numeric] = None, *, bin_count: int = None, include_category: bool = False, include_breakpoint: bool = False)` | `numeric` | count of the values in each bin |
| [`Expr.item`](../../crates/dageist-catalog/src/entries.rs) | `item(*, allow_empty: bool = False)` | `any` | single value |
| [`Expr.last`](../../crates/dageist-catalog/src/entries.rs) | `last(*, ignore_nulls: bool = False)` | `any` | last value |
| [`Expr.limit`](../../crates/dageist-catalog/src/entries.rs) | `limit(n: expr[integer] = 10)` | `any` | first n values, an alias for head |
| [`Expr.list.diff`](../../crates/dageist-catalog/src/entries.rs) | `list.diff(n: int = 1, null_behavior: Literal['ignore', 'drop'] = 'ignore')` | `List` | first discrete difference within each sub-list |
| [`Expr.list.explode`](../../crates/dageist-catalog/src/entries.rs) | `list.explode(*, empty_as_null: bool = False, keep_nulls: bool = True)` | `List` | a row for each element of each sub-list |
| [`Expr.list.filter`](../../crates/dageist-catalog/src/entries.rs) | `list.filter(predicate: expr[Boolean])` | `List` | elements of each sub-list for which the predicate is true |
| [`Expr.list.first`](../../crates/dageist-catalog/src/entries.rs) | `list.first()` | `List` | first value of each sub-list |
| [`Expr.list.gather`](../../crates/dageist-catalog/src/entries.rs) | `list.gather(indices: expr, *, null_on_oob: bool = False)` | `List` | values at the given indices of each sub-list |
| [`Expr.list.gather_every`](../../crates/dageist-catalog/src/entries.rs) | `list.gather_every(n: expr[integer], offset: expr[integer] = 0)` | `List` | every n-th element of each sub-list from offset |
| [`Expr.list.get`](../../crates/dageist-catalog/src/entries.rs) | `list.get(index: expr[integer], *, null_on_oob: bool = False)` | `List` | value at an index of each sub-list |
| [`Expr.list.head`](../../crates/dageist-catalog/src/entries.rs) | `list.head(n: expr[integer] = 5)` | `List` | first n values of each sub-list |
| [`Expr.list.item`](../../crates/dageist-catalog/src/entries.rs) | `list.item(*, allow_empty: bool = False)` | `List` | single value of each sub-list |
| [`Expr.list.last`](../../crates/dageist-catalog/src/entries.rs) | `list.last()` | `List` | last value of each sub-list |
| [`Expr.list.sample`](../../crates/dageist-catalog/src/entries.rs) | `list.sample(n: expr[integer] = None, *, fraction: expr[numeric] = None, with_replacement: bool = False, shuffle: bool = None, seed: int = None)` | `List` | random sample of each sub-list |
| [`Expr.list.shift`](../../crates/dageist-catalog/src/entries.rs) | `list.shift(n: expr[integer] = 1)` | `List` | values of each sub-list shifted by n indices |
| [`Expr.list.slice`](../../crates/dageist-catalog/src/entries.rs) | `list.slice(offset: expr[integer], length: expr[integer] = None)` | `List` | slice of each sub-list from offset |
| [`Expr.list.tail`](../../crates/dageist-catalog/src/entries.rs) | `list.tail(n: expr[integer] = 5)` | `List` | last n values of each sub-list |
| [`Expr.list.unique`](../../crates/dageist-catalog/src/entries.rs) | `list.unique(*, maintain_order: bool = False)` | `List` | unique values of each sub-list |
| [`Expr.mode`](../../crates/dageist-catalog/src/entries.rs) | `mode(*, maintain_order: bool = False)` | `any` | most occurring value or values |
| [`Expr.pct_change`](../../crates/dageist-catalog/src/entries.rs) | `pct_change(n: expr[integer] = 1)` | `numeric`, `temporal`, `String`, `Boolean` | percentage change, as a fraction, from the most recent non-null element at least n periods before |
| [`Expr.repeat_by`](../../crates/dageist-catalog/src/entries.rs) | `repeat_by(by: expr[numeric])` | `any` | each value repeated in a List as many times as by says for its row |
| [`Expr.reshape`](../../crates/dageist-catalog/src/entries.rs) | `reshape(dimensions: list[int])` | `any` | values in another shape, as a column or as an Array column |
| [`Expr.rle`](../../crates/dageist-catalog/src/entries.rs) | `rle()` | `any` | run-length encoding: a Struct of the len and value of each run |
| [`Expr.rle_id`](../../crates/dageist-catalog/src/entries.rs) | `rle_id()` | `any` | distinct integer ID for each run of identical values, starting at 0 |
| [`Expr.sample`](../../crates/dageist-catalog/src/entries.rs) | `sample(n: expr[integer] = None, *, fraction: expr[numeric] = None, with_replacement: bool = False, shuffle: bool = None, seed: int = None)` | `any` | random sample of the values |
| [`Expr.shift`](../../crates/dageist-catalog/src/entries.rs) | `shift(n: expr[integer] = 1, *, fill_value: expr = None)` | `any` | values shifted by n indices |
| [`Expr.slice`](../../crates/dageist-catalog/src/entries.rs) | `slice(offset: expr[integer], length: expr[integer] = None)` | `any` | slice of the values from offset |
| [`Expr.tail`](../../crates/dageist-catalog/src/entries.rs) | `tail(n: expr[integer] = 10)` | `any` | last n values |
| [`Expr.top_k`](../../crates/dageist-catalog/src/entries.rs) | `top_k(k: expr[integer] = 5)` | `any` | the k largest elements |
| [`Expr.top_k_by`](../../crates/dageist-catalog/src/entries.rs) | `top_k_by(by: list[expr], k: expr[integer] = 5, *, reverse: bool \| list[bool] = False)` | `any` | the elements at the k largest values of by |
| [`Expr.unique`](../../crates/dageist-catalog/src/entries.rs) | `unique(*, maintain_order: bool = False)` | `any` | unique values |
| [`Expr.unique_counts`](../../crates/dageist-catalog/src/entries.rs) | `unique_counts()` | `any` | count of each unique value, in the order of appearance |
| [`Expr.value_counts`](../../crates/dageist-catalog/src/entries.rs) | `value_counts(*, sort: bool = False, parallel: bool = False, name: str = None, normalize: bool = False)` | `any` | Struct of each unique value and its count or proportion |

### Order

The values in a different order, and their indices in that order: `sort`, `sort_by`, `reverse`, `arg_sort` and `rank`.

The step editor shows this family as "Order · sort, reverse, rank".

| Entry | Signature | Accepts | Hint |
| --- | --- | --- | --- |
| [`Expr.arg_sort`](../../crates/dageist-catalog/src/entries.rs) | `arg_sort(*, descending: bool = False, nulls_last: bool = False)` | `any` | indices that would sort the column |
| [`Expr.arr.reverse`](../../crates/dageist-catalog/src/entries.rs) | `arr.reverse()` | `Array` | each sub-array in reverse order |
| [`Expr.arr.sort`](../../crates/dageist-catalog/src/entries.rs) | `arr.sort(*, descending: bool = False, nulls_last: bool = False)` | `Array` | each sub-array sorted |
| [`Expr.list.reverse`](../../crates/dageist-catalog/src/entries.rs) | `list.reverse()` | `List` | each sub-list in reverse order |
| [`Expr.list.sort`](../../crates/dageist-catalog/src/entries.rs) | `list.sort(*, descending: bool = False, nulls_last: bool = False)` | `List` | each sub-list sorted |
| [`Expr.rank`](../../crates/dageist-catalog/src/entries.rs) | `rank(method: Literal['average', 'min', 'max', 'dense', 'ordinal', 'random'] = 'average', *, descending: bool = False, seed: int = None)` | `any` | rank of each value, with ties assigned by method |
| [`Expr.reverse`](../../crates/dageist-catalog/src/entries.rs) | `reverse()` | `any` | values in reverse order |
| [`Expr.search_sorted`](../../crates/dageist-catalog/src/entries.rs) | `search_sorted(element: expr, side: Literal['any', 'left', 'right'] = 'any', *, descending: bool = False)` | `any` | index where element would be inserted to maintain order |
| [`Expr.set_sorted`](../../crates/dageist-catalog/src/entries.rs) | `set_sorted(*, descending: bool = False, nulls_last: bool = False)` | `any` | expression marked as sorted |
| [`Expr.shuffle`](../../crates/dageist-catalog/src/entries.rs) | `shuffle(seed: int = None)` | `any` | values shuffled |
| [`Expr.sort`](../../crates/dageist-catalog/src/entries.rs) | `sort(*, descending: bool = False, nulls_last: bool = False)` | `any` | values sorted |
| [`Expr.sort_by`](../../crates/dageist-catalog/src/entries.rs) | `sort_by(by: list[expr], *more_by: expr, descending: bool \| list[bool] = False, nulls_last: bool \| list[bool] = False, multithreaded: bool = True, maintain_order: bool = False)` | `any` | values sorted by the ordering of other columns |

### Cumulative

Cumulative values: `cum_sum`, `cum_count`, `cum_max`, `cum_min`, `cum_prod` and `cumulative_eval`.

The step editor shows this family as "Cumulative".

| Entry | Signature | Accepts | Hint |
| --- | --- | --- | --- |
| [`Expr.cum_count`](../../crates/dageist-catalog/src/entries.rs) | `cum_count(*, reverse: bool = False)` | `any` | cumulative count of the non-null values |
| [`Expr.cum_max`](../../crates/dageist-catalog/src/entries.rs) | `cum_max(*, reverse: bool = False)` | `numeric`, `temporal`, `String`, `Binary`, `Boolean` | cumulative maximum |
| [`Expr.cum_min`](../../crates/dageist-catalog/src/entries.rs) | `cum_min(*, reverse: bool = False)` | `numeric`, `temporal`, `String`, `Binary`, `Boolean` | cumulative minimum |
| [`Expr.cum_prod`](../../crates/dageist-catalog/src/entries.rs) | `cum_prod(*, reverse: bool = False)` | `numeric`, `Boolean` | cumulative product |
| [`Expr.cum_sum`](../../crates/dageist-catalog/src/entries.rs) | `cum_sum(*, reverse: bool = False)` | `numeric`, `Boolean`, `Duration` | cumulative sum |
| [`Expr.cumulative_eval`](../../crates/dageist-catalog/src/entries.rs) | `cumulative_eval(expr: expr, *, min_samples: int = 1)` | `any` | value of an expression over each growing prefix of the values |

### Rolling

A statistic of the values in a rolling window along a column. For a method such as `rolling_sum` or `rolling_median`, the window is the last `window_size` values. For a method such as `rolling_mean_by` or `rolling_rank_by`, the window is the values in a duration of a key column. The family also holds the exponentially weighted statistics of the values before each row: `ewm_mean` and `ewm_mean_by`.

The step editor shows this family as "Rolling · rolling_mean, rolling_std, ewm_mean".

| Entry | Signature | Accepts | Hint |
| --- | --- | --- | --- |
| [`Expr.ewm_mean`](../../crates/dageist-catalog/src/entries.rs) | `ewm_mean(*, com: float = None, span: float = None, half_life: float = None, alpha: float = None, adjust: bool = True, min_samples: int = 1, ignore_nulls: bool = False)` | `numeric`, `Boolean` | exponentially weighted moving average |
| [`Expr.ewm_mean_by`](../../crates/dageist-catalog/src/entries.rs) | `ewm_mean_by(by: expr[integer, Date, Datetime], *, half_life: duration)` | `numeric` | time-based exponentially weighted moving average |
| [`Expr.ewm_std`](../../crates/dageist-catalog/src/entries.rs) | `ewm_std(*, com: float = None, span: float = None, half_life: float = None, alpha: float = None, adjust: bool = True, bias: bool = False, min_samples: int = 1, ignore_nulls: bool = False)` | `numeric`, `Boolean` | exponentially weighted moving standard deviation |
| [`Expr.ewm_sum`](../../crates/dageist-catalog/src/entries.rs) | `ewm_sum(*, com: float = None, span: float = None, half_life: float = None, alpha: float = None, min_samples: int = 1, ignore_nulls: bool = False)` | `numeric`, `Boolean` | exponentially weighted moving sum |
| [`Expr.ewm_sum_by`](../../crates/dageist-catalog/src/entries.rs) | `ewm_sum_by(by: expr[integer, Date, Datetime], *, half_life: duration)` | `numeric` | time-based exponentially weighted moving sum |
| [`Expr.ewm_var`](../../crates/dageist-catalog/src/entries.rs) | `ewm_var(*, com: float = None, span: float = None, half_life: float = None, alpha: float = None, adjust: bool = True, bias: bool = False, min_samples: int = 1, ignore_nulls: bool = False)` | `numeric`, `Boolean` | exponentially weighted moving variance |
| [`Expr.rolling_kurtosis`](../../crates/dageist-catalog/src/entries.rs) | `rolling_kurtosis(window_size: int, *, fisher: bool = True, bias: bool = True, min_samples: int = None, center: bool = False)` | `numeric` | rolling kurtosis over a fixed-size window |
| [`Expr.rolling_max`](../../crates/dageist-catalog/src/entries.rs) | `rolling_max(window_size: int, weights: list[float] = None, *, min_samples: int = None, center: bool = False)` | `numeric`, `Boolean`, `temporal` | rolling maximum over a fixed-size window |
| [`Expr.rolling_max_by`](../../crates/dageist-catalog/src/entries.rs) | `rolling_max_by(by: expr[integer, Date, Datetime], window_size: duration, *, min_samples: int = 1, closed: Literal['both', 'left', 'right', 'none'] = 'right')` | `numeric`, `Boolean`, `temporal` | rolling maximum over a time-based window |
| [`Expr.rolling_mean`](../../crates/dageist-catalog/src/entries.rs) | `rolling_mean(window_size: int, weights: list[float] = None, *, min_samples: int = None, center: bool = False)` | `numeric`, `Boolean`, `temporal` | rolling mean over a fixed-size window |
| [`Expr.rolling_mean_by`](../../crates/dageist-catalog/src/entries.rs) | `rolling_mean_by(by: expr[integer, Date, Datetime], window_size: duration, *, min_samples: int = 1, closed: Literal['both', 'left', 'right', 'none'] = 'right')` | `numeric`, `Boolean`, `temporal` | rolling mean over a time-based window |
| [`Expr.rolling_median`](../../crates/dageist-catalog/src/entries.rs) | `rolling_median(window_size: int, weights: list[float] = None, *, min_samples: int = None, center: bool = False)` | `numeric`, `Boolean`, `temporal` | rolling median over a fixed-size window |
| [`Expr.rolling_median_by`](../../crates/dageist-catalog/src/entries.rs) | `rolling_median_by(by: expr[integer, Date, Datetime], window_size: duration, *, min_samples: int = 1, closed: Literal['both', 'left', 'right', 'none'] = 'right')` | `numeric`, `Boolean`, `temporal` | rolling median over a time-based window |
| [`Expr.rolling_min`](../../crates/dageist-catalog/src/entries.rs) | `rolling_min(window_size: int, weights: list[float] = None, *, min_samples: int = None, center: bool = False)` | `numeric`, `Boolean`, `temporal` | rolling minimum over a fixed-size window |
| [`Expr.rolling_min_by`](../../crates/dageist-catalog/src/entries.rs) | `rolling_min_by(by: expr[integer, Date, Datetime], window_size: duration, *, min_samples: int = 1, closed: Literal['both', 'left', 'right', 'none'] = 'right')` | `numeric`, `Boolean`, `temporal` | rolling minimum over a time-based window |
| [`Expr.rolling_quantile`](../../crates/dageist-catalog/src/entries.rs) | `rolling_quantile(quantile: float, interpolation: Literal['nearest', 'higher', 'lower', 'midpoint', 'linear', 'equiprobable'] = 'nearest', window_size: int = 2, weights: list[float] = None, *, min_samples: int = None, center: bool = False)` | `numeric`, `Boolean`, `temporal` | rolling quantile over a fixed-size window |
| [`Expr.rolling_quantile_by`](../../crates/dageist-catalog/src/entries.rs) | `rolling_quantile_by(by: expr[integer, Date, Datetime], window_size: duration, *, quantile: float, interpolation: Literal['nearest', 'higher', 'lower', 'midpoint', 'linear', 'equiprobable'] = 'nearest', min_samples: int = 1, closed: Literal['both', 'left', 'right', 'none'] = 'right')` | `numeric`, `Boolean`, `temporal` | rolling quantile over a time-based window |
| [`Expr.rolling_rank`](../../crates/dageist-catalog/src/entries.rs) | `rolling_rank(window_size: int, method: Literal['average', 'min', 'max', 'dense', 'random'] = 'average', *, seed: int = None, min_samples: int = None, center: bool = False)` | `numeric`, `Boolean`, `temporal` | rolling rank over a fixed-size window |
| [`Expr.rolling_rank_by`](../../crates/dageist-catalog/src/entries.rs) | `rolling_rank_by(by: expr[integer, Date, Datetime], window_size: duration, method: Literal['average', 'min', 'max', 'dense', 'random'] = 'average', *, seed: int = None, min_samples: int = 1, closed: Literal['both', 'left', 'right', 'none'] = 'right')` | `numeric`, `Boolean`, `temporal` | rolling rank over a time-based window |
| [`Expr.rolling_skew`](../../crates/dageist-catalog/src/entries.rs) | `rolling_skew(window_size: int, *, bias: bool = True, min_samples: int = None, center: bool = False)` | `numeric` | rolling skewness over a fixed-size window |
| [`Expr.rolling_std`](../../crates/dageist-catalog/src/entries.rs) | `rolling_std(window_size: int, weights: list[float] = None, *, min_samples: int = None, center: bool = False, ddof: int = 1)` | `numeric`, `Boolean` | rolling standard deviation over a fixed-size window |
| [`Expr.rolling_std_by`](../../crates/dageist-catalog/src/entries.rs) | `rolling_std_by(by: expr[integer, Date, Datetime], window_size: duration, *, min_samples: int = 1, closed: Literal['both', 'left', 'right', 'none'] = 'right', ddof: int = 1)` | `numeric`, `Boolean` | rolling standard deviation over a time-based window |
| [`Expr.rolling_sum`](../../crates/dageist-catalog/src/entries.rs) | `rolling_sum(window_size: int, weights: list[float] = None, *, min_samples: int = None, center: bool = False)` | `numeric`, `Boolean` | rolling sum over a fixed-size window |
| [`Expr.rolling_sum_by`](../../crates/dageist-catalog/src/entries.rs) | `rolling_sum_by(by: expr[integer, Date, Datetime], window_size: duration, *, min_samples: int = 0, closed: Literal['both', 'left', 'right', 'none'] = 'right')` | `numeric`, `Boolean` | rolling sum over a time-based window |
| [`Expr.rolling_var`](../../crates/dageist-catalog/src/entries.rs) | `rolling_var(window_size: int, weights: list[float] = None, *, min_samples: int = None, center: bool = False, ddof: int = 1)` | `numeric`, `Boolean` | rolling variance over a fixed-size window |
| [`Expr.rolling_var_by`](../../crates/dageist-catalog/src/entries.rs) | `rolling_var_by(by: expr[integer, Date, Datetime], window_size: duration, *, min_samples: int = 1, closed: Literal['both', 'left', 'right', 'none'] = 'right', ddof: int = 1)` | `numeric`, `Boolean` | rolling variance over a time-based window |

### Arithmetic

Arithmetic on values, such as `add`, `sub`, `mul`, `neg`, `abs`, `sign` and `clip`.

The step editor shows this family as "Arithmetic".

| Entry | Signature | Accepts | Hint |
| --- | --- | --- | --- |
| [`Expr.abs`](../../crates/dageist-catalog/src/entries.rs) | `abs()` | `numeric`, `Duration` | absolute value |
| [`Expr.add`](../../crates/dageist-catalog/src/entries.rs) | `add(other: expr)` | `numeric`, `String`, `Binary`, `Categorical`, `Boolean`, `Datetime`, `Date`, `Duration` | addition: expr + other |
| [`Expr.clip`](../../crates/dageist-catalog/src/entries.rs) | `clip(lower_bound: expr = None, upper_bound: expr = None)` | `numeric`, `temporal` | values outside the bounds set to the boundary value |
| [`Expr.floordiv`](../../crates/dageist-catalog/src/entries.rs) | `floordiv(other: expr)` | `numeric`, `Boolean` | integer division: expr // other |
| [`Expr.mod`](../../crates/dageist-catalog/src/entries.rs) | `mod(other: expr)` | `numeric`, `Boolean` | modulus: expr % other |
| [`Expr.mul`](../../crates/dageist-catalog/src/entries.rs) | `mul(other: expr)` | `numeric`, `Boolean`, `Duration` | multiplication: expr * other |
| [`Expr.neg`](../../crates/dageist-catalog/src/entries.rs) | `neg()` | `numeric`, `Duration` | unary minus: -expr |
| [`Expr.pow`](../../crates/dageist-catalog/src/entries.rs) | `pow(exponent: expr)` | `numeric` | exponentiation: expr ** exponent |
| [`Expr.sign`](../../crates/dageist-catalog/src/entries.rs) | `sign()` | `numeric` | sign function: -1 for x < 0, 1 for x > 0, x otherwise |
| [`Expr.sub`](../../crates/dageist-catalog/src/entries.rs) | `sub(other: expr)` | `numeric`, `temporal` | subtraction: expr - other |
| [`Expr.truediv`](../../crates/dageist-catalog/src/entries.rs) | `truediv(other: expr)` | `numeric`, `Boolean`, `Duration` | float division: expr / other |
| [`Expr.truncdiv`](../../crates/dageist-catalog/src/entries.rs) | `truncdiv(other: expr)` | `numeric`, `Boolean` | division with the quotient rounded toward zero |

### Maths

Roots, logarithms and the exponential, such as `sqrt`, `log` and `exp`. These methods give a float.

The step editor shows this family as "Maths · sqrt, cbrt, exp, log".

| Entry | Signature | Accepts | Hint |
| --- | --- | --- | --- |
| [`Expr.cbrt`](../../crates/dageist-catalog/src/entries.rs) | `cbrt()` | `numeric`, `Boolean` | cube root |
| [`Expr.erf`](../../crates/dageist-catalog/src/entries.rs) | `erf()` | `numeric`, `Boolean` | error function |
| [`Expr.erfc`](../../crates/dageist-catalog/src/entries.rs) | `erfc()` | `numeric`, `Boolean` | complementary error function |
| [`Expr.exp`](../../crates/dageist-catalog/src/entries.rs) | `exp()` | `numeric`, `Boolean` | exponential |
| [`Expr.log`](../../crates/dageist-catalog/src/entries.rs) | `log(base: expr = math.e)` | `numeric`, `Boolean` | logarithm to the given base |
| [`Expr.log10`](../../crates/dageist-catalog/src/entries.rs) | `log10()` | `numeric`, `Boolean` | base 10 logarithm |
| [`Expr.log1p`](../../crates/dageist-catalog/src/entries.rs) | `log1p()` | `numeric`, `Boolean` | natural logarithm of the value plus one |
| [`Expr.sqrt`](../../crates/dageist-catalog/src/entries.rs) | `sqrt()` | `numeric`, `Boolean` | square root |
| [`Expr.x_log_y`](../../crates/dageist-catalog/src/entries.rs) | `x_log_y(y: expr, base: float = math.e)` | `numeric`, `Boolean` | x * log(y) to the given base, where x is the expression |

### Trigonometry

Methods for angles, such as `sin`, `arccos`, `tanh` and `degrees`. These methods give a float.

The step editor shows this family as "Trigonometry · sin, cos, tan, arctan".

| Entry | Signature | Accepts | Hint |
| --- | --- | --- | --- |
| [`Expr.arccos`](../../crates/dageist-catalog/src/entries.rs) | `arccos()` | `numeric` | inverse cosine, an angle in radians |
| [`Expr.arccosh`](../../crates/dageist-catalog/src/entries.rs) | `arccosh()` | `numeric` | inverse hyperbolic cosine |
| [`Expr.arcsin`](../../crates/dageist-catalog/src/entries.rs) | `arcsin()` | `numeric` | inverse sine, an angle in radians |
| [`Expr.arcsinh`](../../crates/dageist-catalog/src/entries.rs) | `arcsinh()` | `numeric` | inverse hyperbolic sine |
| [`Expr.arctan`](../../crates/dageist-catalog/src/entries.rs) | `arctan()` | `numeric` | inverse tangent, an angle in radians |
| [`Expr.arctanh`](../../crates/dageist-catalog/src/entries.rs) | `arctanh()` | `numeric` | inverse hyperbolic tangent |
| [`Expr.cos`](../../crates/dageist-catalog/src/entries.rs) | `cos()` | `numeric` | cosine of an angle in radians |
| [`Expr.cosh`](../../crates/dageist-catalog/src/entries.rs) | `cosh()` | `numeric` | hyperbolic cosine |
| [`Expr.cot`](../../crates/dageist-catalog/src/entries.rs) | `cot()` | `numeric` | cotangent of an angle in radians |
| [`Expr.degrees`](../../crates/dageist-catalog/src/entries.rs) | `degrees()` | `numeric` | angle in degrees, from radians |
| [`Expr.radians`](../../crates/dageist-catalog/src/entries.rs) | `radians()` | `numeric` | angle in radians, from degrees |
| [`Expr.sin`](../../crates/dageist-catalog/src/entries.rs) | `sin()` | `numeric` | sine of an angle in radians |
| [`Expr.sinh`](../../crates/dageist-catalog/src/entries.rs) | `sinh()` | `numeric` | hyperbolic sine |
| [`Expr.tan`](../../crates/dageist-catalog/src/entries.rs) | `tan()` | `numeric` | tangent of an angle in radians |
| [`Expr.tanh`](../../crates/dageist-catalog/src/entries.rs) | `tanh()` | `numeric` | hyperbolic tangent |

### Rounding

Methods that round a numeric value: `round`, `ceil`, `floor`, `truncate` and `round_sig_figs`. Each method gives the dtype of its receiver.

The step editor shows this family as "Rounding · round, truncate, ceil, floor".

| Entry | Signature | Accepts | Hint |
| --- | --- | --- | --- |
| [`Expr.ceil`](../../crates/dageist-catalog/src/entries.rs) | `ceil()` | `numeric` | rounded up to the nearest integer value |
| [`Expr.floor`](../../crates/dageist-catalog/src/entries.rs) | `floor()` | `numeric` | rounded down to the nearest integer value |
| [`Expr.round`](../../crates/dageist-catalog/src/entries.rs) | `round(decimals: int = 0, mode: Literal['half_to_even', 'half_away_from_zero'] = 'half_to_even')` | `numeric` | rounded to a number of decimals |
| [`Expr.round_sig_figs`](../../crates/dageist-catalog/src/entries.rs) | `round_sig_figs(digits: int)` | `numeric` | rounded to a number of significant figures |
| [`Expr.truncate`](../../crates/dageist-catalog/src/entries.rs) | `truncate(decimals: int = 0)` | `numeric` | truncated toward zero to a number of decimals |

### Aggregate

Aggregations, which give one value per group, such as `sum`, `min`, `max`, `len`, `mean`, `median`, `std`, `quantile`, `arg_max`, `any` and `bitwise_and`.

The step editor shows this family as "Aggregation · sum, mean, min, max, count".

| Entry | Signature | Accepts | Hint |
| --- | --- | --- | --- |
| [`Expr.all`](../../crates/dageist-catalog/src/entries.rs) | `all(*, ignore_nulls: bool = True)` | `numeric`, `Boolean` | true if all values are true |
| [`Expr.any`](../../crates/dageist-catalog/src/entries.rs) | `any(*, ignore_nulls: bool = True)` | `numeric`, `Boolean` | true if any value is true |
| [`Expr.approx_n_unique`](../../crates/dageist-catalog/src/entries.rs) | `approx_n_unique()` | `numeric`, `temporal`, `String`, `Binary`, `Categorical`, `Boolean` | approximate count of unique values |
| [`Expr.approx_quantile`](../../crates/dageist-catalog/src/entries.rs) | `approx_quantile(quantile: expr[numeric], *, method: Literal['auto', 'kll', 'req_lo', 'req_hi', 'req_both'] = 'auto', error: float = 0.001, error_tightness: Literal['empirical', 'formal'] = 'empirical')` | `numeric`, `temporal`, `String`, `Binary`, `Categorical`, `Boolean` | approximate quantile value |
| [`Expr.arg_max`](../../crates/dageist-catalog/src/entries.rs) | `arg_max()` | `any` | index of a maximum value |
| [`Expr.arg_min`](../../crates/dageist-catalog/src/entries.rs) | `arg_min()` | `any` | index of a minimum value |
| [`Expr.arr.agg`](../../crates/dageist-catalog/src/entries.rs) | `arr.agg(expr: expr)` | `Array` | aggregation of the elements of each sub-array, one value where the expression gives a scalar |
| [`Expr.arr.all`](../../crates/dageist-catalog/src/entries.rs) | `arr.all(*, ignore_nulls: bool = True)` | `Array` | true if all values of each sub-array are true |
| [`Expr.arr.any`](../../crates/dageist-catalog/src/entries.rs) | `arr.any(*, ignore_nulls: bool = True)` | `Array` | true if any value of each sub-array is true |
| [`Expr.arr.arg_max`](../../crates/dageist-catalog/src/entries.rs) | `arr.arg_max()` | `Array` | index of a maximum value of each sub-array |
| [`Expr.arr.arg_min`](../../crates/dageist-catalog/src/entries.rs) | `arr.arg_min()` | `Array` | index of a minimum value of each sub-array |
| [`Expr.arr.dot`](../../crates/dageist-catalog/src/entries.rs) | `arr.dot(other: expr)` | `Array` | row-wise dot product of each sub-array with other |
| [`Expr.arr.len`](../../crates/dageist-catalog/src/entries.rs) | `arr.len()` | `Array` | number of elements in each sub-array |
| [`Expr.arr.max`](../../crates/dageist-catalog/src/entries.rs) | `arr.max()` | `Array` | maximum value of each sub-array |
| [`Expr.arr.mean`](../../crates/dageist-catalog/src/entries.rs) | `arr.mean()` | `Array` | mean value of each sub-array |
| [`Expr.arr.median`](../../crates/dageist-catalog/src/entries.rs) | `arr.median()` | `Array` | median value of each sub-array |
| [`Expr.arr.min`](../../crates/dageist-catalog/src/entries.rs) | `arr.min()` | `Array` | minimum value of each sub-array |
| [`Expr.arr.n_unique`](../../crates/dageist-catalog/src/entries.rs) | `arr.n_unique()` | `Array` | number of unique values of each sub-array |
| [`Expr.arr.std`](../../crates/dageist-catalog/src/entries.rs) | `arr.std(ddof: int = 1)` | `Array` | standard deviation of each sub-array |
| [`Expr.arr.sum`](../../crates/dageist-catalog/src/entries.rs) | `arr.sum()` | `Array` | sum of each sub-array |
| [`Expr.arr.var`](../../crates/dageist-catalog/src/entries.rs) | `arr.var(ddof: int = 1)` | `Array` | variance of each sub-array |
| [`Expr.bitwise_and`](../../crates/dageist-catalog/src/entries.rs) | `bitwise_and()` | `integer`, `Boolean` | aggregation of bitwise ANDs over the values |
| [`Expr.bitwise_or`](../../crates/dageist-catalog/src/entries.rs) | `bitwise_or()` | `integer`, `Boolean` | aggregation of bitwise ORs over the values |
| [`Expr.bitwise_xor`](../../crates/dageist-catalog/src/entries.rs) | `bitwise_xor()` | `integer`, `Boolean` | aggregation of bitwise XORs over the values |
| [`Expr.count`](../../crates/dageist-catalog/src/entries.rs) | `count()` | `any` | number of non-null elements |
| [`Expr.dot`](../../crates/dageist-catalog/src/entries.rs) | `dot(other: expr)` | `numeric`, `Boolean`, `Duration` | dot product with other |
| [`Expr.entropy`](../../crates/dageist-catalog/src/entries.rs) | `entropy(base: float = math.e, *, normalize: bool = True)` | `numeric`, `Boolean` | entropy: -sum(pk * log(pk)) |
| [`Expr.implode`](../../crates/dageist-catalog/src/entries.rs) | `implode(*, maintain_order: bool = True)` | `any` | values aggregated into a List |
| [`Expr.index_of`](../../crates/dageist-catalog/src/entries.rs) | `index_of(element: expr)` | `any` | index of the first occurrence of element, or null if not found |
| [`Expr.kurtosis`](../../crates/dageist-catalog/src/entries.rs) | `kurtosis(*, fisher: bool = True, bias: bool = True)` | `numeric`, `Boolean`, `temporal` | kurtosis, by Fisher's or Pearson's definition |
| [`Expr.len`](../../crates/dageist-catalog/src/entries.rs) | `len()` | `any` | number of elements in the column |
| [`Expr.list.agg`](../../crates/dageist-catalog/src/entries.rs) | `list.agg(expr: expr)` | `List` | aggregation of the elements of each sub-list, one value where the expression gives a scalar |
| [`Expr.list.all`](../../crates/dageist-catalog/src/entries.rs) | `list.all(*, ignore_nulls: bool = True)` | `List` | true if all values of each sub-list are true |
| [`Expr.list.any`](../../crates/dageist-catalog/src/entries.rs) | `list.any(*, ignore_nulls: bool = True)` | `List` | true if any value of each sub-list is true |
| [`Expr.list.arg_max`](../../crates/dageist-catalog/src/entries.rs) | `list.arg_max()` | `List` | index of a maximum value of each sub-list |
| [`Expr.list.arg_min`](../../crates/dageist-catalog/src/entries.rs) | `list.arg_min()` | `List` | index of a minimum value of each sub-list |
| [`Expr.list.len`](../../crates/dageist-catalog/src/entries.rs) | `list.len()` | `List` | number of elements in each sub-list |
| [`Expr.list.max`](../../crates/dageist-catalog/src/entries.rs) | `list.max()` | `List` | maximum value of each sub-list |
| [`Expr.list.mean`](../../crates/dageist-catalog/src/entries.rs) | `list.mean()` | `List` | mean value of each sub-list |
| [`Expr.list.median`](../../crates/dageist-catalog/src/entries.rs) | `list.median()` | `List` | median value of each sub-list |
| [`Expr.list.min`](../../crates/dageist-catalog/src/entries.rs) | `list.min()` | `List` | minimum value of each sub-list |
| [`Expr.list.n_unique`](../../crates/dageist-catalog/src/entries.rs) | `list.n_unique()` | `List` | number of unique values of each sub-list |
| [`Expr.list.std`](../../crates/dageist-catalog/src/entries.rs) | `list.std(ddof: int = 1)` | `List` | standard deviation of each sub-list |
| [`Expr.list.sum`](../../crates/dageist-catalog/src/entries.rs) | `list.sum()` | `List` | sum of each sub-list |
| [`Expr.list.var`](../../crates/dageist-catalog/src/entries.rs) | `list.var(ddof: int = 1)` | `List` | variance of each sub-list |
| [`Expr.lower_bound`](../../crates/dageist-catalog/src/entries.rs) | `lower_bound()` | `numeric`, `temporal`, `Categorical` | lowest value possible for the dtype |
| [`Expr.max`](../../crates/dageist-catalog/src/entries.rs) | `max()` | `numeric`, `temporal`, `String`, `Binary`, `Categorical`, `Boolean` | maximum value |
| [`Expr.max_by`](../../crates/dageist-catalog/src/entries.rs) | `max_by(by: expr)` | `any` | value at the maximum of by |
| [`Expr.mean`](../../crates/dageist-catalog/src/entries.rs) | `mean()` | `numeric`, `Boolean`, `temporal` | mean value |
| [`Expr.median`](../../crates/dageist-catalog/src/entries.rs) | `median()` | `numeric`, `Boolean`, `temporal` | median value |
| [`Expr.min`](../../crates/dageist-catalog/src/entries.rs) | `min()` | `numeric`, `temporal`, `String`, `Binary`, `Categorical`, `Boolean` | minimum value |
| [`Expr.min_by`](../../crates/dageist-catalog/src/entries.rs) | `min_by(by: expr)` | `any` | value at the minimum of by |
| [`Expr.n_unique`](../../crates/dageist-catalog/src/entries.rs) | `n_unique()` | `any` | number of unique values |
| [`Expr.nan_max`](../../crates/dageist-catalog/src/entries.rs) | `nan_max()` | `numeric`, `temporal`, `String`, `Binary`, `Categorical`, `Boolean` | maximum value, propagating NaN values |
| [`Expr.nan_min`](../../crates/dageist-catalog/src/entries.rs) | `nan_min()` | `numeric`, `temporal`, `String`, `Binary`, `Categorical`, `Boolean` | minimum value, propagating NaN values |
| [`Expr.product`](../../crates/dageist-catalog/src/entries.rs) | `product()` | `numeric`, `Boolean` | product of the values |
| [`Expr.quantile`](../../crates/dageist-catalog/src/entries.rs) | `quantile(quantile: expr[numeric], interpolation: Literal['nearest', 'higher', 'lower', 'midpoint', 'linear', 'equiprobable'] = 'nearest')` | `numeric`, `temporal` | quantile value |
| [`Expr.skew`](../../crates/dageist-catalog/src/entries.rs) | `skew(*, bias: bool = True)` | `numeric`, `Boolean`, `temporal` | sample skewness |
| [`Expr.std`](../../crates/dageist-catalog/src/entries.rs) | `std(ddof: int = 1)` | `numeric`, `Boolean` | standard deviation |
| [`Expr.sum`](../../crates/dageist-catalog/src/entries.rs) | `sum()` | `numeric`, `Boolean`, `Duration` | sum |
| [`Expr.upper_bound`](../../crates/dageist-catalog/src/entries.rs) | `upper_bound()` | `numeric`, `temporal`, `Categorical` | highest value possible for the dtype |
| [`Expr.var`](../../crates/dageist-catalog/src/entries.rs) | `var(ddof: int = 1)` | `numeric`, `Boolean` | variance |

### Temporal

The methods of the `dt` namespace, for dates and times.

The step editor shows this family as "dt · year, truncate, offset_by, strftime".

| Entry | Signature | Accepts | Hint |
| --- | --- | --- | --- |
| [`Expr.dt.add_business_days`](../../crates/dageist-catalog/src/entries.rs) | `dt.add_business_days(n: expr[integer], *, week_mask: list[bool] = (True, True, True, True, True, False, False), holidays: expr[List] = (), roll: Literal['raise', 'forward', 'backward'] = 'raise')` | `Datetime`, `Date` | Date or Datetime offset by n business days |
| [`Expr.dt.base_utc_offset`](../../crates/dageist-catalog/src/entries.rs) | `dt.base_utc_offset()` | `Datetime` | base offset from UTC of the time zone, as a Duration |
| [`Expr.dt.cast_time_unit`](../../crates/dageist-catalog/src/entries.rs) | `dt.cast_time_unit(time_unit: Literal['ns', 'us', 'ms'])` | `Datetime`, `Duration` | values cast to another time unit |
| [`Expr.dt.century`](../../crates/dageist-catalog/src/entries.rs) | `dt.century()` | `Datetime`, `Date` | century number |
| [`Expr.dt.combine`](../../crates/dageist-catalog/src/entries.rs) | `dt.combine(time: expr[Time], time_unit: Literal['ns', 'us', 'ms'] = 'us')` | `Datetime`, `Date` | naive Datetime from the Date or Datetime and a Time |
| [`Expr.dt.convert_time_zone`](../../crates/dageist-catalog/src/entries.rs) | `dt.convert_time_zone(time_zone: time_zone)` | `Datetime` | Datetime converted to the given time zone |
| [`Expr.dt.date`](../../crates/dageist-catalog/src/entries.rs) | `dt.date()` | `Datetime`, `Date` | Date part of the Date or Datetime |
| [`Expr.dt.day`](../../crates/dageist-catalog/src/entries.rs) | `dt.day()` | `Datetime`, `Date` | day of the month, 1 to 31 |
| [`Expr.dt.days_in_month`](../../crates/dageist-catalog/src/entries.rs) | `dt.days_in_month()` | `Datetime`, `Date` | number of days in the month, 28 to 31 |
| [`Expr.dt.dst_offset`](../../crates/dageist-catalog/src/entries.rs) | `dt.dst_offset()` | `Datetime` | additional offset in effect, typically due to daylight saving time, as a Duration |
| [`Expr.dt.epoch`](../../crates/dageist-catalog/src/entries.rs) | `dt.epoch(time_unit: Literal['ns', 'us', 'ms', 's', 'd'] = 'us')` | `numeric`, `Boolean`, `Datetime`, `Date` | time passed since the Unix epoch in time_unit |
| [`Expr.dt.hour`](../../crates/dageist-catalog/src/entries.rs) | `dt.hour()` | `Datetime`, `Time` | hour number, 0 to 23 |
| [`Expr.dt.is_business_day`](../../crates/dageist-catalog/src/entries.rs) | `dt.is_business_day(*, week_mask: list[bool] = (True, True, True, True, True, False, False), holidays: expr[List] = ())` | `Datetime`, `Date` | true where the day is a business day |
| [`Expr.dt.is_leap_year`](../../crates/dageist-catalog/src/entries.rs) | `dt.is_leap_year()` | `Datetime`, `Date` | true where the year is a leap year |
| [`Expr.dt.iso_year`](../../crates/dageist-catalog/src/entries.rs) | `dt.iso_year()` | `Datetime`, `Date` | ISO year number |
| [`Expr.dt.microsecond`](../../crates/dageist-catalog/src/entries.rs) | `dt.microsecond()` | `Datetime`, `Time` | microseconds |
| [`Expr.dt.millennium`](../../crates/dageist-catalog/src/entries.rs) | `dt.millennium()` | `Datetime`, `Date` | millennium number |
| [`Expr.dt.millisecond`](../../crates/dageist-catalog/src/entries.rs) | `dt.millisecond()` | `Datetime`, `Time` | milliseconds |
| [`Expr.dt.minute`](../../crates/dageist-catalog/src/entries.rs) | `dt.minute()` | `Datetime`, `Time` | minute number, 0 to 59 |
| [`Expr.dt.month`](../../crates/dageist-catalog/src/entries.rs) | `dt.month()` | `Datetime`, `Date` | month number, 1 to 12 |
| [`Expr.dt.month_end`](../../crates/dageist-catalog/src/entries.rs) | `dt.month_end()` | `Datetime`, `Date` | rolled forward to the last day of the month |
| [`Expr.dt.month_start`](../../crates/dageist-catalog/src/entries.rs) | `dt.month_start()` | `Datetime`, `Date` | rolled backward to the first day of the month |
| [`Expr.dt.nanosecond`](../../crates/dageist-catalog/src/entries.rs) | `dt.nanosecond()` | `Datetime`, `Time` | nanoseconds |
| [`Expr.dt.offset_by`](../../crates/dageist-catalog/src/entries.rs) | `dt.offset_by(by: expr[String])` | `Datetime`, `Date` | Date or Datetime offset by a relative time offset |
| [`Expr.dt.ordinal_day`](../../crates/dageist-catalog/src/entries.rs) | `dt.ordinal_day()` | `Datetime`, `Date` | day of the year, 1 to 366 |
| [`Expr.dt.quarter`](../../crates/dageist-catalog/src/entries.rs) | `dt.quarter()` | `Datetime`, `Date` | quarter, 1 to 4 |
| [`Expr.dt.replace`](../../crates/dageist-catalog/src/entries.rs) | `dt.replace(*, year: expr = None, month: expr = None, day: expr = None, hour: expr = None, minute: expr = None, second: expr = None, microsecond: expr = None, ambiguous: Literal['earliest', 'latest', 'raise', 'null'] = 'raise')` | `Datetime`, `Date` | Date or Datetime with some components replaced |
| [`Expr.dt.replace_time_zone`](../../crates/dageist-catalog/src/entries.rs) | `dt.replace_time_zone(time_zone: time_zone, *, ambiguous: Literal['earliest', 'latest', 'raise', 'null'] = 'raise', non_existent: Literal['raise', 'null'] = 'raise')` | `Datetime` | Datetime with its time zone replaced, the original time zone ignored |
| [`Expr.dt.round`](../../crates/dageist-catalog/src/entries.rs) | `dt.round(every: expr[String])` | `Datetime`, `Date` | Date or Datetime rounded to the nearest bucket boundary of every |
| [`Expr.dt.second`](../../crates/dageist-catalog/src/entries.rs) | `dt.second(*, fractional: bool = False)` | `Datetime`, `Time` | second number, 0 to 59, or a float below 60 with fractional |
| [`Expr.dt.strftime`](../../crates/dageist-catalog/src/entries.rs) | `dt.strftime(format: str)` | `temporal` | String formatted from the Date, Time or Datetime by format |
| [`Expr.dt.time`](../../crates/dageist-catalog/src/entries.rs) | `dt.time()` | `Datetime`, `Time` | Time part of the Datetime |
| [`Expr.dt.timestamp`](../../crates/dageist-catalog/src/entries.rs) | `dt.timestamp(time_unit: Literal['ns', 'us', 'ms'] = 'us')` | `numeric`, `Boolean`, `Datetime`, `Date` | timestamp in time_unit |
| [`Expr.dt.to_string`](../../crates/dageist-catalog/src/entries.rs) | `dt.to_string(format: str = None)` | `temporal` | String formatted from the Date, Time, Datetime or Duration by format |
| [`Expr.dt.total_days`](../../crates/dageist-catalog/src/entries.rs) | `dt.total_days(*, fractional: bool = False)` | `Duration` | total days of the Duration |
| [`Expr.dt.total_hours`](../../crates/dageist-catalog/src/entries.rs) | `dt.total_hours(*, fractional: bool = False)` | `Duration` | total hours of the Duration |
| [`Expr.dt.total_microseconds`](../../crates/dageist-catalog/src/entries.rs) | `dt.total_microseconds(*, fractional: bool = False)` | `Duration` | total microseconds of the Duration |
| [`Expr.dt.total_milliseconds`](../../crates/dageist-catalog/src/entries.rs) | `dt.total_milliseconds(*, fractional: bool = False)` | `Duration` | total milliseconds of the Duration |
| [`Expr.dt.total_minutes`](../../crates/dageist-catalog/src/entries.rs) | `dt.total_minutes(*, fractional: bool = False)` | `Duration` | total minutes of the Duration |
| [`Expr.dt.total_nanoseconds`](../../crates/dageist-catalog/src/entries.rs) | `dt.total_nanoseconds(*, fractional: bool = False)` | `Duration` | total nanoseconds of the Duration |
| [`Expr.dt.total_seconds`](../../crates/dageist-catalog/src/entries.rs) | `dt.total_seconds(*, fractional: bool = False)` | `Duration` | total seconds of the Duration |
| [`Expr.dt.truncate`](../../crates/dageist-catalog/src/entries.rs) | `dt.truncate(every: expr[String])` | `Datetime`, `Date` | Date or Datetime truncated to the start of its bucket |
| [`Expr.dt.week`](../../crates/dageist-catalog/src/entries.rs) | `dt.week()` | `Datetime`, `Date` | ISO week number, 1 to 53 |
| [`Expr.dt.weekday`](../../crates/dageist-catalog/src/entries.rs) | `dt.weekday()` | `Datetime`, `Date` | ISO weekday number, Monday 1 to Sunday 7 |
| [`Expr.dt.year`](../../crates/dageist-catalog/src/entries.rs) | `dt.year()` | `Datetime`, `Date` | year number |

### Structs

Methods that read, rename or unnest the fields of a `Struct`: `struct.field`, `rename_fields`, `drop`, `json_encode` and `unnest`.

The step editor shows this family as "struct · field, rename_fields, unnest".

| Entry | Signature | Accepts | Hint |
| --- | --- | --- | --- |
| [`Expr.name.prefix_fields`](../../crates/dageist-catalog/src/entries.rs) | `name.prefix_fields(prefix: str)` | `Struct` | each Struct field name with prefix added |
| [`Expr.name.suffix_fields`](../../crates/dageist-catalog/src/entries.rs) | `name.suffix_fields(suffix: str)` | `Struct` | each Struct field name with suffix added |
| [`Expr.struct.__getitem__`](../../crates/dageist-catalog/src/entries.rs) | `struct.__getitem__(item: int)` | `Struct` | Struct field at the index, retrieved as a new column |
| [`Expr.struct.drop`](../../crates/dageist-catalog/src/entries.rs) | `struct.drop(names: list[field], *, strict: bool = True)` | `Struct` | Struct without the given fields |
| [`Expr.struct.eval`](../../crates/dageist-catalog/src/entries.rs) | `struct.eval(*exprs: expr, **named_exprs: expr)` | `Struct` | fields selected by expressions on the fields of the Struct |
| [`Expr.struct.field`](../../crates/dageist-catalog/src/entries.rs) | `struct.field(name: field, *more_names: field)` | `Struct` | Struct field retrieved as a new column |
| [`Expr.struct.json_encode`](../../crates/dageist-catalog/src/entries.rs) | `struct.json_encode()` | `Struct` | String column of the Struct as JSON values |
| [`Expr.struct.rename_fields`](../../crates/dageist-catalog/src/entries.rs) | `struct.rename_fields(names: list[str])` | `Struct` | Struct with its fields renamed |
| [`Expr.struct.unnest`](../../crates/dageist-catalog/src/entries.rs) | `struct.unnest()` | `Struct` | a column for each field of the Struct |
| [`Expr.struct.with_fields`](../../crates/dageist-catalog/src/entries.rs) | `struct.with_fields(*exprs: expr, **named_exprs: expr)` | `Struct` | Struct with fields added or overwritten |

### Strings

The methods of the `str` namespace that give a string. They change the case, strip characters from the ends, pad, reverse or replace the matches of a pattern.

The step editor shows this family as "str · to_lowercase, strip_chars, pad_start, replace".

| Entry | Signature | Accepts | Hint |
| --- | --- | --- | --- |
| [`Expr.str.escape_regex`](../../crates/dageist-catalog/src/entries.rs) | `str.escape_regex()` | `String` | each string with all regular expression meta characters escaped |
| [`Expr.str.normalize`](../../crates/dageist-catalog/src/entries.rs) | `str.normalize(form: Literal['NFC', 'NFKC', 'NFD', 'NFKD'] = 'NFC')` | `String` | Unicode normal form of each string |
| [`Expr.str.pad_end`](../../crates/dageist-catalog/src/entries.rs) | `str.pad_end(length: expr, fill_char: str = ' ')` | `String` | each string padded at the end with fill_char to length |
| [`Expr.str.pad_start`](../../crates/dageist-catalog/src/entries.rs) | `str.pad_start(length: expr, fill_char: str = ' ')` | `String` | each string padded at the start with fill_char to length |
| [`Expr.str.replace`](../../crates/dageist-catalog/src/entries.rs) | `str.replace(pattern: pattern, value: expr, *, literal: bool = False, n: int = 1)` | `String` | first n matches of pattern replaced by value |
| [`Expr.str.replace_all`](../../crates/dageist-catalog/src/entries.rs) | `str.replace_all(pattern: pattern, value: expr, *, literal: bool = False)` | `String` | all matches of pattern replaced by value |
| [`Expr.str.replace_many`](../../crates/dageist-catalog/src/entries.rs) | `str.replace_many(patterns: expr[List], replace_with: expr[List] = NO_DEFAULT, *, ascii_case_insensitive: bool = False, leftmost: bool = False)` | `String` | matches of patterns replaced by the strings of replace_with |
| [`Expr.str.reverse`](../../crates/dageist-catalog/src/entries.rs) | `str.reverse()` | `String` | each string reversed |
| [`Expr.str.strip_chars`](../../crates/dageist-catalog/src/entries.rs) | `str.strip_chars(characters: expr = None)` | `String` | each string with leading and trailing characters removed |
| [`Expr.str.strip_chars_end`](../../crates/dageist-catalog/src/entries.rs) | `str.strip_chars_end(characters: expr = None)` | `String` | each string with trailing characters removed |
| [`Expr.str.strip_chars_start`](../../crates/dageist-catalog/src/entries.rs) | `str.strip_chars_start(characters: expr = None)` | `String` | each string with leading characters removed |
| [`Expr.str.strip_prefix`](../../crates/dageist-catalog/src/entries.rs) | `str.strip_prefix(prefix: expr)` | `String` | each string with prefix removed |
| [`Expr.str.strip_suffix`](../../crates/dageist-catalog/src/entries.rs) | `str.strip_suffix(suffix: expr)` | `String` | each string with suffix removed |
| [`Expr.str.to_lowercase`](../../crates/dageist-catalog/src/entries.rs) | `str.to_lowercase()` | `String` | each string in lowercase |
| [`Expr.str.to_titlecase`](../../crates/dageist-catalog/src/entries.rs) | `str.to_titlecase()` | `String` | each string in titlecase: the first letter of each word capitalized |
| [`Expr.str.to_uppercase`](../../crates/dageist-catalog/src/entries.rs) | `str.to_uppercase()` | `String` | each string in uppercase |
| [`Expr.str.zfill`](../../crates/dageist-catalog/src/entries.rs) | `str.zfill(length: expr)` | `String` | each string padded at the start with zeros to length |

### Substrings

Methods that split or measure strings and binary values: `str.slice`, `str.head`, `str.split`, `str.join`, `bin.slice`, `bin.size` and the lengths. They give a part of a value, a list of parts, one string or a count.

The step editor shows this family as "str, bin · slice, split, join, len_chars, size".

| Entry | Signature | Accepts | Hint |
| --- | --- | --- | --- |
| [`Expr.arr.join`](../../crates/dageist-catalog/src/entries.rs) | `arr.join(separator: expr[String], *, ignore_nulls: bool = True)` | `Array` | string items of each sub-array joined with separator |
| [`Expr.bin.head`](../../crates/dageist-catalog/src/entries.rs) | `bin.head(n: expr[integer] = 5)` | `Binary` | first n bytes of each binary value |
| [`Expr.bin.size`](../../crates/dageist-catalog/src/entries.rs) | `bin.size(unit: Literal['b', 'kb', 'mb', 'gb', 'tb'] = 'b')` | `Binary` | number of bytes of each binary value, in unit |
| [`Expr.bin.slice`](../../crates/dageist-catalog/src/entries.rs) | `bin.slice(offset: expr[integer], length: expr[integer] = None)` | `Binary` | part of each binary value from offset |
| [`Expr.bin.tail`](../../crates/dageist-catalog/src/entries.rs) | `bin.tail(n: expr[integer] = 5)` | `Binary` | last n bytes of each binary value |
| [`Expr.cat.len_bytes`](../../crates/dageist-catalog/src/entries.rs) | `cat.len_bytes()` | `Categorical` | length of the string of each category in bytes |
| [`Expr.cat.len_chars`](../../crates/dageist-catalog/src/entries.rs) | `cat.len_chars()` | `Categorical` | length of the string of each category in characters |
| [`Expr.cat.slice`](../../crates/dageist-catalog/src/entries.rs) | `cat.slice(offset: int, length: int = None)` | `Categorical` | substring of the string of each category from offset |
| [`Expr.list.concat`](../../crates/dageist-catalog/src/entries.rs) | `list.concat(other: list[expr])` | `any` | each sub-list concatenated with the sub-lists of other |
| [`Expr.list.join`](../../crates/dageist-catalog/src/entries.rs) | `list.join(separator: expr[String], *, ignore_nulls: bool = True)` | `List` | string items of each sub-list joined with separator |
| [`Expr.str.head`](../../crates/dageist-catalog/src/entries.rs) | `str.head(n: expr)` | `String` | first n characters of each string |
| [`Expr.str.join`](../../crates/dageist-catalog/src/entries.rs) | `str.join(delimiter: str = '', *, ignore_nulls: bool = True)` | `numeric`, `String`, `Binary`, `Categorical`, `Boolean`, `Datetime`, `Date`, `Time` | all strings of the column concatenated into one, with delimiter between |
| [`Expr.str.json_path_match`](../../crates/dageist-catalog/src/entries.rs) | `str.json_path_match(json_path: str)` | `String` | first match of json_path in each JSON string, cast to String |
| [`Expr.str.len_bytes`](../../crates/dageist-catalog/src/entries.rs) | `str.len_bytes()` | `String` | length of each string in bytes |
| [`Expr.str.len_chars`](../../crates/dageist-catalog/src/entries.rs) | `str.len_chars()` | `String` | length of each string in characters |
| [`Expr.str.slice`](../../crates/dageist-catalog/src/entries.rs) | `str.slice(offset: expr, length: expr = None)` | `String` | substring of each string from offset |
| [`Expr.str.split`](../../crates/dageist-catalog/src/entries.rs) | `str.split(by: expr, *, inclusive: bool = False, literal: bool = True, strict: bool = True)` | `String` | List of the substrings of each string, split at each match of by |
| [`Expr.str.split_exact`](../../crates/dageist-catalog/src/entries.rs) | `str.split_exact(by: expr, n: int, *, inclusive: bool = False)` | `String` | Struct of n + 1 fields from each string, split at the first n matches of by |
| [`Expr.str.splitn`](../../crates/dageist-catalog/src/entries.rs) | `str.splitn(by: expr, n: int)` | `String` | Struct of at most n substrings of each string, split at matches of by, the last holding the remainder |
| [`Expr.str.tail`](../../crates/dageist-catalog/src/entries.rs) | `str.tail(n: expr)` | `String` | last n characters of each string |

### Search

Methods that search a string or a binary value with a pattern, such as `str.find`, `str.count_matches`, `str.extract` and `bin.find`. Each method takes what it searches for. They give the index of a match, the count of the matches or the matched substring.

The step editor shows this family as "str, bin · find, count_matches, extract".

| Entry | Signature | Accepts | Hint |
| --- | --- | --- | --- |
| [`Expr.arr.count_matches`](../../crates/dageist-catalog/src/entries.rs) | `arr.count_matches(element: expr)` | `Array` | number of occurrences of element in each sub-array |
| [`Expr.bin.find`](../../crates/dageist-catalog/src/entries.rs) | `bin.find(literal: expr[Binary, String])` | `Binary` | byte offset of the first match of literal, null if it is not found |
| [`Expr.bin.find_many`](../../crates/dageist-catalog/src/entries.rs) | `bin.find_many(patterns: expr[List], *, ascii_case_insensitive: bool = False, overlapping: bool = False, leftmost: bool = False)` | `Binary` | List of the byte offsets at which each match of patterns starts |
| [`Expr.list.count_matches`](../../crates/dageist-catalog/src/entries.rs) | `list.count_matches(element: expr)` | `List` | number of occurrences of element in each sub-list |
| [`Expr.str.count_matches`](../../crates/dageist-catalog/src/entries.rs) | `str.count_matches(pattern: pattern, *, literal: bool = False)` | `String` | number of non-overlapping matches of pattern in each string |
| [`Expr.str.extract`](../../crates/dageist-catalog/src/entries.rs) | `str.extract(pattern: pattern, group_index: int = 1)` | `String` | capture group group_index of pattern in each string |
| [`Expr.str.extract_all`](../../crates/dageist-catalog/src/entries.rs) | `str.extract_all(pattern: pattern)` | `String` | List of every non-overlapping match of pattern in each string |
| [`Expr.str.extract_groups`](../../crates/dageist-catalog/src/entries.rs) | `str.extract_groups(pattern: pattern)` | `String` | Struct with a String field for each capture group of pattern |
| [`Expr.str.extract_many`](../../crates/dageist-catalog/src/entries.rs) | `str.extract_many(patterns: expr[List], *, ascii_case_insensitive: bool = False, overlapping: bool = False, leftmost: bool = False)` | `String` | List of the matches of patterns in each string |
| [`Expr.str.find`](../../crates/dageist-catalog/src/entries.rs) | `str.find(pattern: pattern, *, literal: bool = False, strict: bool = True)` | `String` | character offset of the first match of pattern, null if it is not found |
| [`Expr.str.find_many`](../../crates/dageist-catalog/src/entries.rs) | `str.find_many(patterns: expr[List], *, ascii_case_insensitive: bool = False, overlapping: bool = False, leftmost: bool = False)` | `String` | List of the character offsets at which each match of patterns starts |

### Window

Window functions within groups: `over`.

The step editor shows this family as "Window".

| Entry | Signature | Accepts | Hint |
| --- | --- | --- | --- |
| [`Expr.over`](../../crates/dageist-catalog/src/entries.rs) | `over(partition_by: list[expr] = None, *more_exprs: expr, order_by: list[expr] = None, descending: bool = False, nulls_last: bool = False, mapping_strategy: Literal['group_to_rows', 'join', 'explode'] = 'group_to_rows')` | `any` | expression computed over the given groups |
| [`Expr.rolling`](../../crates/dageist-catalog/src/entries.rs) | `rolling(index_column: column, *, period: duration, offset: duration = None, closed: Literal['both', 'left', 'right', 'none'] = 'right')` | `any` | expression computed over one window of the rows for each row, by an index column that must be sorted |

### Grouped

The calls after the call that groups. `having` filters the groups. `agg`, its shortcuts, `head` and `tail` finish the grouping.

The step editor shows this family as "Group by · having, agg".

| Entry | Signature | Hint |
| --- | --- | --- |
| [`LazyGroupBy.agg`](../../crates/dageist-catalog/src/entries.rs) | `agg(*aggs: expr, **named_aggs: expr)` | aggregations for each group; an expression that is not an aggregation gives a List for each group |
| [`LazyGroupBy.all`](../../crates/dageist-catalog/src/entries.rs) | `all()` | values of each group as a List |
| [`LazyGroupBy.first`](../../crates/dageist-catalog/src/entries.rs) | `first(*, ignore_nulls: bool = False)` | first value of each group |
| [`LazyGroupBy.having`](../../crates/dageist-catalog/src/entries.rs) | `having(*predicates: expr[Boolean])` | groups where the predicates are true |
| [`LazyGroupBy.head`](../../crates/dageist-catalog/src/entries.rs) | `head(n: int = 5)` | first n rows of each group |
| [`LazyGroupBy.last`](../../crates/dageist-catalog/src/entries.rs) | `last(*, ignore_nulls: bool = False)` | last value of each group |
| [`LazyGroupBy.len`](../../crates/dageist-catalog/src/entries.rs) | `len(name: str = None)` | number of rows in each group |
| [`LazyGroupBy.max`](../../crates/dageist-catalog/src/entries.rs) | `max()` | maximum value of each group |
| [`LazyGroupBy.mean`](../../crates/dageist-catalog/src/entries.rs) | `mean()` | mean value of each group |
| [`LazyGroupBy.median`](../../crates/dageist-catalog/src/entries.rs) | `median()` | median value of each group |
| [`LazyGroupBy.min`](../../crates/dageist-catalog/src/entries.rs) | `min()` | minimum value of each group |
| [`LazyGroupBy.n_unique`](../../crates/dageist-catalog/src/entries.rs) | `n_unique()` | number of unique values of each group |
| [`LazyGroupBy.quantile`](../../crates/dageist-catalog/src/entries.rs) | `quantile(quantile: float, interpolation: Literal['nearest', 'higher', 'lower', 'midpoint', 'linear', 'equiprobable'] = 'nearest')` | quantile of each group |
| [`LazyGroupBy.sum`](../../crates/dageist-catalog/src/entries.rs) | `sum()` | sum of each group |
| [`LazyGroupBy.tail`](../../crates/dageist-catalog/src/entries.rs) | `tail(n: int = 5)` | last n rows of each group |

### Compare

Comparisons and tests that give a Boolean, such as `eq`, `gt`, `eq_missing`, `is_between`, `is_close`, `is_null`, `str.starts_with` and `str.contains`.

The step editor shows this family as "Comparison · eq, is_between, is_in, contains".

| Entry | Signature | Accepts | Hint |
| --- | --- | --- | --- |
| [`Expr.arr.contains`](../../crates/dageist-catalog/src/entries.rs) | `arr.contains(item: expr, *, nulls_equal: bool = True)` | `Array` | true where the sub-array contains item |
| [`Expr.bin.contains`](../../crates/dageist-catalog/src/entries.rs) | `bin.contains(literal: expr[Binary, String])` | `Binary` | true where the binary value contains literal |
| [`Expr.bin.ends_with`](../../crates/dageist-catalog/src/entries.rs) | `bin.ends_with(suffix: expr[Binary, String])` | `Binary` | true where the binary value ends with suffix |
| [`Expr.bin.starts_with`](../../crates/dageist-catalog/src/entries.rs) | `bin.starts_with(prefix: expr[Binary, String])` | `Binary` | true where the binary value starts with prefix |
| [`Expr.cat.ends_with`](../../crates/dageist-catalog/src/entries.rs) | `cat.ends_with(suffix: str)` | `Categorical` | true where the string of the category ends with suffix |
| [`Expr.cat.starts_with`](../../crates/dageist-catalog/src/entries.rs) | `cat.starts_with(prefix: str)` | `Categorical` | true where the string of the category starts with prefix |
| [`Expr.eq`](../../crates/dageist-catalog/src/entries.rs) | `eq(other: expr)` | `any` | true where expr == other |
| [`Expr.eq_missing`](../../crates/dageist-catalog/src/entries.rs) | `eq_missing(other: expr)` | `any` | true where expr == other, with null equal to null |
| [`Expr.ge`](../../crates/dageist-catalog/src/entries.rs) | `ge(other: expr)` | `numeric`, `temporal`, `String`, `Binary`, `Categorical`, `Boolean` | true where expr >= other |
| [`Expr.gt`](../../crates/dageist-catalog/src/entries.rs) | `gt(other: expr)` | `numeric`, `temporal`, `String`, `Binary`, `Categorical`, `Boolean` | true where expr > other |
| [`Expr.is_between`](../../crates/dageist-catalog/src/entries.rs) | `is_between(lower_bound: expr, upper_bound: expr, closed: Literal['both', 'left', 'right', 'none'] = 'both')` | `numeric`, `temporal`, `String`, `Binary`, `Categorical`, `Boolean` | true where the value is between lower_bound and upper_bound |
| [`Expr.is_close`](../../crates/dageist-catalog/src/entries.rs) | `is_close(other: expr, *, abs_tol: float = 0.0, rel_tol: float = 1e-09, nans_equal: bool = False)` | `numeric`, `temporal`, `Boolean` | true where the value is close to other |
| [`Expr.is_in`](../../crates/dageist-catalog/src/entries.rs) | `is_in(other: expr, *, nulls_equal: bool = False)` | `any` | true where the value is in other |
| [`Expr.is_not_null`](../../crates/dageist-catalog/src/entries.rs) | `is_not_null()` | `any` | true where the value is not null |
| [`Expr.is_null`](../../crates/dageist-catalog/src/entries.rs) | `is_null()` | `any` | true where the value is null |
| [`Expr.le`](../../crates/dageist-catalog/src/entries.rs) | `le(other: expr)` | `numeric`, `temporal`, `String`, `Binary`, `Categorical`, `Boolean` | true where expr <= other |
| [`Expr.list.contains`](../../crates/dageist-catalog/src/entries.rs) | `list.contains(item: expr, *, nulls_equal: bool = True)` | `List` | true where the sub-list contains item |
| [`Expr.list.set_difference`](../../crates/dageist-catalog/src/entries.rs) | `list.set_difference(other: expr)` | `List` | set difference of the elements of each sub-list and other |
| [`Expr.list.set_intersection`](../../crates/dageist-catalog/src/entries.rs) | `list.set_intersection(other: expr)` | `List` | set intersection of the elements of each sub-list and other |
| [`Expr.list.set_symmetric_difference`](../../crates/dageist-catalog/src/entries.rs) | `list.set_symmetric_difference(other: expr)` | `List` | set symmetric difference of the elements of each sub-list and other |
| [`Expr.list.set_union`](../../crates/dageist-catalog/src/entries.rs) | `list.set_union(other: expr)` | `List` | set union of the elements of each sub-list and other |
| [`Expr.lt`](../../crates/dageist-catalog/src/entries.rs) | `lt(other: expr)` | `numeric`, `temporal`, `String`, `Binary`, `Categorical`, `Boolean` | true where expr < other |
| [`Expr.ne`](../../crates/dageist-catalog/src/entries.rs) | `ne(other: expr)` | `any` | true where expr != other |
| [`Expr.ne_missing`](../../crates/dageist-catalog/src/entries.rs) | `ne_missing(other: expr)` | `any` | true where expr != other, with null equal to null |
| [`Expr.str.contains`](../../crates/dageist-catalog/src/entries.rs) | `str.contains(pattern: pattern, *, literal: bool = False, strict: bool = True)` | `String` | true where the string contains a match of pattern |
| [`Expr.str.contains_any`](../../crates/dageist-catalog/src/entries.rs) | `str.contains_any(patterns: expr[List], *, ascii_case_insensitive: bool = False)` | `String` | true where the string contains any of patterns |
| [`Expr.str.ends_with`](../../crates/dageist-catalog/src/entries.rs) | `str.ends_with(suffix: expr)` | `String` | true where the string ends with suffix |
| [`Expr.str.starts_with`](../../crates/dageist-catalog/src/entries.rs) | `str.starts_with(prefix: expr)` | `String` | true where the string starts with prefix |

### Checks

Tests of what a value is, or of whether a value is repeated, such as `is_nan`, `is_infinite`, `is_unique` and `is_first_distinct`. These methods give a Boolean.

The step editor shows this family as "Checks · is_nan, is_infinite, is_duplicated, is_unique".

| Entry | Signature | Accepts | Hint |
| --- | --- | --- | --- |
| [`Expr.is_duplicated`](../../crates/dageist-catalog/src/entries.rs) | `is_duplicated()` | `any` | true where the value is duplicated |
| [`Expr.is_empty`](../../crates/dageist-catalog/src/entries.rs) | `is_empty(*, ignore_nulls: bool = False)` | `any` | true if the column is empty |
| [`Expr.is_finite`](../../crates/dageist-catalog/src/entries.rs) | `is_finite()` | `numeric` | true where the value is finite |
| [`Expr.is_first_distinct`](../../crates/dageist-catalog/src/entries.rs) | `is_first_distinct()` | `any` | true at the first occurrence of each distinct value |
| [`Expr.is_infinite`](../../crates/dageist-catalog/src/entries.rs) | `is_infinite()` | `numeric` | true where the value is infinite |
| [`Expr.is_last_distinct`](../../crates/dageist-catalog/src/entries.rs) | `is_last_distinct()` | `any` | true at the last occurrence of each distinct value |
| [`Expr.is_nan`](../../crates/dageist-catalog/src/entries.rs) | `is_nan()` | `numeric` | true where the value is NaN |
| [`Expr.is_not_nan`](../../crates/dageist-catalog/src/entries.rs) | `is_not_nan()` | `numeric` | true where the value is not NaN |
| [`Expr.is_sorted`](../../crates/dageist-catalog/src/entries.rs) | `is_sorted(*, descending: bool = False, nulls_last: bool = False)` | `any` | true if the column is sorted |
| [`Expr.is_unique`](../../crates/dageist-catalog/src/entries.rs) | `is_unique()` | `any` | true where the value is unique |
| [`Expr.peak_max`](../../crates/dageist-catalog/src/entries.rs) | `peak_max()` | `numeric`, `Boolean`, `temporal`, `Categorical` | true at the local maximum peaks |
| [`Expr.peak_min`](../../crates/dageist-catalog/src/entries.rs) | `peak_min()` | `numeric`, `Boolean`, `temporal`, `Categorical` | true at the local minimum peaks |

### Logic

Methods that combine or negate Booleans: `and`, `or`, `xor` and `not`. On integers, these methods are bitwise. The family also holds the counts of bits, such as `bitwise_count_ones`.

The step editor shows this family as "Logic · and, or, not".

| Entry | Signature | Accepts | Hint |
| --- | --- | --- | --- |
| [`Expr.and_`](../../crates/dageist-catalog/src/entries.rs) | `and_(*others: expr)` | `integer`, `Boolean` | logical AND of the Boolean expressions, bitwise on integers |
| [`Expr.bitwise_count_ones`](../../crates/dageist-catalog/src/entries.rs) | `bitwise_count_ones()` | `integer`, `Boolean` | number of set bits |
| [`Expr.bitwise_count_zeros`](../../crates/dageist-catalog/src/entries.rs) | `bitwise_count_zeros()` | `integer`, `Boolean` | number of unset bits |
| [`Expr.bitwise_leading_ones`](../../crates/dageist-catalog/src/entries.rs) | `bitwise_leading_ones()` | `integer`, `Boolean` | number of most-significant set bits before an unset bit |
| [`Expr.bitwise_leading_zeros`](../../crates/dageist-catalog/src/entries.rs) | `bitwise_leading_zeros()` | `integer`, `Boolean` | number of most-significant unset bits before a set bit |
| [`Expr.bitwise_trailing_ones`](../../crates/dageist-catalog/src/entries.rs) | `bitwise_trailing_ones()` | `integer`, `Boolean` | number of least-significant set bits before an unset bit |
| [`Expr.bitwise_trailing_zeros`](../../crates/dageist-catalog/src/entries.rs) | `bitwise_trailing_zeros()` | `integer`, `Boolean` | number of least-significant unset bits before a set bit |
| [`Expr.not_`](../../crates/dageist-catalog/src/entries.rs) | `not_()` | `integer`, `Boolean` | negation of the Boolean expression, bitwise on integers |
| [`Expr.or_`](../../crates/dageist-catalog/src/entries.rs) | `or_(*others: expr)` | `integer`, `Boolean` | logical OR of the Boolean expressions, bitwise on integers |
| [`Expr.xor`](../../crates/dageist-catalog/src/entries.rs) | `xor(other: expr)` | `integer`, `Boolean` | exclusive-or of the Boolean expressions, bitwise on integers |

### Nulls

Methods for nulls and NaNs, such as `fill_null`, `forward_fill`, `drop_nulls` and `null_count`.

The step editor shows this family as "Nulls · fill_null, drop_nulls, null_count".

| Entry | Signature | Accepts | Hint |
| --- | --- | --- | --- |
| [`Expr.backward_fill`](../../crates/dageist-catalog/src/entries.rs) | `backward_fill(limit: int = None)` | `any` | null values filled with the next non-null value |
| [`Expr.drop_nans`](../../crates/dageist-catalog/src/entries.rs) | `drop_nans()` | `any` | values with the NaN values dropped |
| [`Expr.drop_nulls`](../../crates/dageist-catalog/src/entries.rs) | `drop_nulls()` | `any` | values with the null values dropped |
| [`Expr.fill_nan`](../../crates/dageist-catalog/src/entries.rs) | `fill_nan(value: expr)` | `numeric` | NaN values filled with value |
| [`Expr.fill_null`](../../crates/dageist-catalog/src/entries.rs) | `fill_null(value: expr = None, strategy: Literal['forward', 'backward', 'min', 'max', 'mean', 'zero', 'one'] = None, limit: int = None)` | `any` | null values filled with value or by strategy |
| [`Expr.forward_fill`](../../crates/dageist-catalog/src/entries.rs) | `forward_fill(limit: int = None)` | `any` | null values filled with the last non-null value |
| [`Expr.has_nulls`](../../crates/dageist-catalog/src/entries.rs) | `has_nulls()` | `any` | true if the column contains a null |
| [`Expr.interpolate`](../../crates/dageist-catalog/src/entries.rs) | `interpolate(method: Literal['linear', 'nearest'] = 'linear')` | `any` | nulls between two values filled by interpolation |
| [`Expr.interpolate_by`](../../crates/dageist-catalog/src/entries.rs) | `interpolate_by(by: expr[numeric, Date, Datetime])` | `numeric` | nulls filled by linear interpolation in a key column |
| [`Expr.list.drop_nulls`](../../crates/dageist-catalog/src/entries.rs) | `list.drop_nulls()` | `List` | each sub-list with its null values dropped |
| [`Expr.null_count`](../../crates/dageist-catalog/src/entries.rs) | `null_count()` | `any` | number of null values |

### Conversion

Methods that change the dtype or the values, such as `cast`, `replace`, `str.strptime` and `to_physical`.

The step editor shows this family as "Conversion · cast, replace, str.strptime, to_physical".

| Entry | Signature | Accepts | Hint |
| --- | --- | --- | --- |
| [`Expr.arr.eval`](../../crates/dageist-catalog/src/entries.rs) | `arr.eval(expr: expr, *, as_list: bool = False)` | `Array` | expression evaluated on the elements of each sub-array |
| [`Expr.arr.to_list`](../../crates/dageist-catalog/src/entries.rs) | `arr.to_list()` | `Array` | List column with the same inner dtype as the Array |
| [`Expr.arr.to_struct`](../../crates/dageist-catalog/src/entries.rs) | `arr.to_struct(fields: list[str] = None)` | `Array` | Struct with a field for each element of the Array |
| [`Expr.bin.decode`](../../crates/dageist-catalog/src/entries.rs) | `bin.decode(encoding: Literal['hex', 'base64'], *, strict: bool = True)` | `Binary` | each binary value decoded from hex or base64 |
| [`Expr.bin.encode`](../../crates/dageist-catalog/src/entries.rs) | `bin.encode(encoding: Literal['hex', 'base64'])` | `Binary` | each binary value encoded as a hex or base64 string |
| [`Expr.bin.reinterpret`](../../crates/dageist-catalog/src/entries.rs) | `bin.reinterpret(*, dtype: dtype, endianness: Literal['little', 'big'] = 'little')` | `Binary` | the bytes of each binary value reinterpreted as a numeric or temporal dtype, null where the size differs |
| [`Expr.bin_intervals`](../../crates/dageist-catalog/src/entries.rs) | `bin_intervals(intervals: literal \| list[literal], *, labels: literal \| list[literal], include_intervals: bool = False, right_closed: bool = False)` | `numeric`, `temporal`, `String`, `Binary`, `Categorical`, `Boolean` | the bin of each value between breakpoints |
| [`Expr.bin_quantiles`](../../crates/dageist-catalog/src/entries.rs) | `bin_quantiles(quantiles: literal \| list[literal], *, labels: literal \| list[literal], include_intervals: bool = False, right_closed: bool = False)` | `numeric` | the bin of each value between quantiles of the column |
| [`Expr.bin_ranks`](../../crates/dageist-catalog/src/entries.rs) | `bin_ranks(ranks: literal \| list[literal], *, labels: literal \| list[literal], include_intervals: bool = False)` | `numeric`, `temporal`, `String`, `Binary`, `Categorical`, `Boolean` | the bin of each value by its position in sorted order |
| [`Expr.cast`](../../crates/dageist-catalog/src/entries.rs) | `cast(dtype: dtype, *, strict: bool = True, wrap_numerical: bool = False)` | `any` | values cast to another dtype |
| [`Expr.cat.physical`](../../crates/dageist-catalog/src/entries.rs) | `cat.physical()` | `Categorical` | the code of each value; the codes of a Categorical depend on the categorical columns that the process holds |
| [`Expr.cat.to`](../../crates/dageist-catalog/src/entries.rs) | `cat.to(dtype: dtype, *, strict: bool = True)` | `numeric`, `temporal`, `Boolean` | the Categorical or Enum value of each code; the codes of a Categorical depend on the categorical columns that the process holds |
| [`Expr.hash`](../../crates/dageist-catalog/src/entries.rs) | `hash(seed: int = 0)` | `any` | hash value of each element, a UInt64 |
| [`Expr.list.eval`](../../crates/dageist-catalog/src/entries.rs) | `list.eval(expr: expr, *, parallel: bool = False)` | `List` | expression evaluated on each sub-list |
| [`Expr.list.to_array`](../../crates/dageist-catalog/src/entries.rs) | `list.to_array(width: int)` | `List` | Array column of the given width, with the same inner dtype as the List |
| [`Expr.list.to_struct`](../../crates/dageist-catalog/src/entries.rs) | `list.to_struct(fields: list[str])` | `List` | Struct of the first values of each sub-list, named by fields |
| [`Expr.reinterpret`](../../crates/dageist-catalog/src/entries.rs) | `reinterpret(*, signed: bool = None, dtype: dtype = None)` | `numeric` | underlying bits reinterpreted as a signed or unsigned integer, float or decimal |
| [`Expr.replace`](../../crates/dageist-catalog/src/entries.rs) | `replace(old: expr, new: expr = NO_DEFAULT)` | `numeric`, `temporal`, `String`, `Binary`, `Categorical`, `Boolean`, `List`, `Array`, `Struct` | values replaced by others of the same dtype |
| [`Expr.replace_strict`](../../crates/dageist-catalog/src/entries.rs) | `replace_strict(old: expr, new: expr = NO_DEFAULT, *, default: expr = NO_DEFAULT, return_dtype: dtype = None)` | `numeric`, `temporal`, `String`, `Binary`, `Categorical`, `Boolean`, `List`, `Array`, `Struct` | all values replaced by different values |
| [`Expr.str.decode`](../../crates/dageist-catalog/src/entries.rs) | `str.decode(encoding: Literal['hex', 'base64'], *, strict: bool = True)` | `String` | each string decoded from hex or base64 to a binary value |
| [`Expr.str.encode`](../../crates/dageist-catalog/src/entries.rs) | `str.encode(encoding: Literal['hex', 'base64'])` | `String` | each string encoded as hex or base64 |
| [`Expr.str.from_code_point`](../../crates/dageist-catalog/src/entries.rs) | `str.from_code_point()` | `integer` | string of one character for each integer Unicode code point |
| [`Expr.str.json_decode`](../../crates/dageist-catalog/src/entries.rs) | `str.json_decode(dtype: dtype)` | `String` | value of each JSON string as dtype; each string must hold one JSON value |
| [`Expr.str.strptime`](../../crates/dageist-catalog/src/entries.rs) | `str.strptime(dtype: dtype, format: str = None, *, strict: bool = True, exact: bool = True, cache: bool = True, ambiguous: Literal['earliest', 'latest', 'raise', 'null'] = 'raise')` | `String` | String parsed into a Date, Datetime or Time by format |
| [`Expr.str.to_date`](../../crates/dageist-catalog/src/entries.rs) | `str.to_date(format: str = None, *, strict: bool = True, exact: bool = True, cache: bool = True)` | `String` | String parsed into a Date |
| [`Expr.str.to_datetime`](../../crates/dageist-catalog/src/entries.rs) | `str.to_datetime(format: str = None, *, time_unit: Literal['ns', 'us', 'ms'] = None, time_zone: time_zone = None, strict: bool = True, exact: bool = True, cache: bool = True, ambiguous: Literal['earliest', 'latest', 'raise', 'null'] = 'raise')` | `String` | String parsed into a Datetime |
| [`Expr.str.to_decimal`](../../crates/dageist-catalog/src/entries.rs) | `str.to_decimal(*, scale: int)` | `String` | String parsed into a Decimal |
| [`Expr.str.to_integer`](../../crates/dageist-catalog/src/entries.rs) | `str.to_integer(*, base: expr = 10, dtype: dtype = Int64, strict: bool = True)` | `String` | String parsed into an integer in base |
| [`Expr.str.to_time`](../../crates/dageist-catalog/src/entries.rs) | `str.to_time(format: str = None, *, strict: bool = True, cache: bool = True)` | `String` | String parsed into a Time |
| [`Expr.to_physical`](../../crates/dageist-catalog/src/entries.rs) | `to_physical()` | `any` | values cast to the physical representation of the logical dtype |

### Names

The name of the output of an expression: `alias`, and the methods of the `name` namespace. These methods keep the name, add to it, strip part of it, change its case or replace part of it.

The step editor shows this family as "Names · alias, prefix, suffix".

| Entry | Signature | Accepts | Hint |
| --- | --- | --- | --- |
| [`Expr.alias`](../../crates/dageist-catalog/src/entries.rs) | `alias(name: str)` | `any` | expression renamed |
| [`Expr.exclude`](../../crates/dageist-catalog/src/entries.rs) | `exclude(columns: column, *more_columns: column)` | `any` | the columns of a selection except the named ones |
| [`Expr.name.keep`](../../crates/dageist-catalog/src/entries.rs) | `name.keep()` | `any` | original root column name |
| [`Expr.name.prefix`](../../crates/dageist-catalog/src/entries.rs) | `name.prefix(prefix: str)` | `any` | root column name with prefix added |
| [`Expr.name.replace`](../../crates/dageist-catalog/src/entries.rs) | `name.replace(pattern: pattern, value: str, *, literal: bool = False)` | `any` | root column name with the matches of pattern replaced by value |
| [`Expr.name.strip_prefix`](../../crates/dageist-catalog/src/entries.rs) | `name.strip_prefix(prefix: str)` | `any` | root column name with prefix removed |
| [`Expr.name.strip_suffix`](../../crates/dageist-catalog/src/entries.rs) | `name.strip_suffix(suffix: str)` | `any` | root column name with suffix removed |
| [`Expr.name.suffix`](../../crates/dageist-catalog/src/entries.rs) | `name.suffix(suffix: str)` | `any` | root column name with suffix added |
| [`Expr.name.to_lowercase`](../../crates/dageist-catalog/src/entries.rs) | `name.to_lowercase()` | `any` | root column name in lowercase |
| [`Expr.name.to_uppercase`](../../crates/dageist-catalog/src/entries.rs) | `name.to_uppercase()` | `any` | root column name in uppercase |

### Functions

The roots of an expression, such as `col` and `lit`.

The step editor shows this family as "Functions · col, lit, int_range, sum_horizontal".

| Entry | Signature | Hint |
| --- | --- | --- |
| [`polars.all`](../../crates/dageist-catalog/src/entries.rs) | `all(*names: column, ignore_nulls: bool = True)` | all columns of the context, or `all` of the named columns |
| [`polars.all_horizontal`](../../crates/dageist-catalog/src/entries.rs) | `all_horizontal(*exprs: expr)` | logical AND horizontally across columns |
| [`polars.any_horizontal`](../../crates/dageist-catalog/src/entries.rs) | `any_horizontal(*exprs: expr)` | logical OR horizontally across columns |
| [`polars.arctan2`](../../crates/dageist-catalog/src/entries.rs) | `arctan2(y: expr, x: expr)` | angle in radians between the positive x-axis and the ray from the origin to (x, y) |
| [`polars.arg_sort_by`](../../crates/dageist-catalog/src/entries.rs) | `arg_sort_by(exprs: expr, *more_exprs: expr, descending: bool \| list[bool] = False, nulls_last: bool \| list[bool] = False, multithreaded: bool = True, maintain_order: bool = False)` | row indices that would sort the columns |
| [`polars.arg_where`](../../crates/dageist-catalog/src/entries.rs) | `arg_where(condition: expr[Boolean], *, eager: bool = False)` | indices where condition is true |
| [`polars.business_day_count`](../../crates/dageist-catalog/src/entries.rs) | `business_day_count(start: expr, end: expr, *, week_mask: list[bool] = (True, True, True, True, True, False, False), holidays: expr[List] = ())` | number of business days from start to end, not including end |
| [`polars.coalesce`](../../crates/dageist-catalog/src/entries.rs) | `coalesce(exprs: expr, *more_exprs: expr, eager: bool = False)` | first non-null value of the columns, left to right |
| [`polars.col`](../../crates/dageist-catalog/src/entries.rs) | `col(name: column, *more_names: column)` | expression representing the columns named |
| [`polars.concat_arr`](../../crates/dageist-catalog/src/entries.rs) | `concat_arr(exprs: expr, *more_exprs: expr)` | columns concatenated horizontally into one Array column |
| [`polars.concat_list`](../../crates/dageist-catalog/src/entries.rs) | `concat_list(exprs: expr, *more_exprs: expr)` | columns concatenated horizontally into one List column |
| [`polars.concat_str`](../../crates/dageist-catalog/src/entries.rs) | `concat_str(exprs: expr, *more_exprs: expr, separator: str = '', ignore_nulls: bool = False)` | columns concatenated horizontally into one String column |
| [`polars.corr`](../../crates/dageist-catalog/src/entries.rs) | `corr(a: expr, b: expr, *, method: Literal['pearson', 'spearman'] = 'pearson', propagate_nans: bool = False, eager: bool = False)` | Pearson or Spearman rank correlation of a and b |
| [`polars.cov`](../../crates/dageist-catalog/src/entries.rs) | `cov(a: expr, b: expr, *, ddof: int = 1, eager: bool = False)` | covariance of a and b |
| [`polars.cum_sum_horizontal`](../../crates/dageist-catalog/src/entries.rs) | `cum_sum_horizontal(*exprs: expr)` | cumulative sum horizontally across columns, as a Struct |
| [`polars.date`](../../crates/dageist-catalog/src/entries.rs) | `date(year: expr, month: expr, day: expr)` | Date from year, month and day |
| [`polars.date_diff`](../../crates/dageist-catalog/src/entries.rs) | `date_diff(start: expr, end: expr, unit: Literal['year', 'quarter', 'month', 'week', 'day', 'hour', 'minute', 'second', 'millisecond', 'microsecond', 'nanosecond'])` | number of unit boundaries crossed from start to end |
| [`polars.date_range`](../../crates/dageist-catalog/src/entries.rs) | `date_range(start: expr, end: expr, interval: duration = '1d', *, closed: Literal['both', 'left', 'right', 'none'] = 'both', eager: bool = False)` | range of Date values from start to end, in steps of interval |
| [`polars.date_ranges`](../../crates/dageist-catalog/src/entries.rs) | `date_ranges(start: expr, end: expr, interval: duration = '1d', *, closed: Literal['both', 'left', 'right', 'none'] = 'both', eager: bool = False)` | List per row of Date values from start to end in steps of interval |
| [`polars.datetime`](../../crates/dageist-catalog/src/entries.rs) | `datetime(year: expr, month: expr, day: expr, hour: expr = None, minute: expr = None, second: expr = None, microsecond: expr = None, *, time_unit: Literal['ns', 'us', 'ms'] = 'us', time_zone: time_zone = None, ambiguous: Literal['earliest', 'latest', 'raise', 'null'] = 'raise')` | Datetime from year, month, day and time components |
| [`polars.datetime_range`](../../crates/dageist-catalog/src/entries.rs) | `datetime_range(start: expr, end: expr, interval: duration = '1d', *, closed: Literal['both', 'left', 'right', 'none'] = 'both', time_unit: Literal['ns', 'us', 'ms'] = None, time_zone: time_zone = None, eager: bool = False)` | range of Datetime values from start to end, in steps of interval |
| [`polars.datetime_ranges`](../../crates/dageist-catalog/src/entries.rs) | `datetime_ranges(start: expr, end: expr, interval: duration = '1d', *, closed: Literal['both', 'left', 'right', 'none'] = 'both', time_unit: Literal['ns', 'us', 'ms'] = None, time_zone: time_zone = None, eager: bool = False)` | List per row of Datetime values from start to end in steps of interval |
| [`polars.duration`](../../crates/dageist-catalog/src/entries.rs) | `duration(*, weeks: expr = None, days: expr = None, hours: expr = None, minutes: expr = None, seconds: expr = None, milliseconds: expr = None, microseconds: expr = None, nanoseconds: expr = None, time_unit: Literal['ns', 'us', 'ms'] = None)` | Duration from weeks, days, hours and smaller components |
| [`polars.element`](../../crates/dageist-catalog/src/entries.rs) | `element()` | element being evaluated in an eval or filter expression |
| [`polars.exclude`](../../crates/dageist-catalog/src/entries.rs) | `exclude(columns: column, *more_columns: column)` | all columns of the context except the named ones |
| [`polars.field`](../../crates/dageist-catalog/src/entries.rs) | `field(name: list[field])` | field of the Struct in struct.eval or struct.with_fields |
| [`polars.first`](../../crates/dageist-catalog/src/entries.rs) | `first(*columns: column)` | first column of the context, or the first value of the given columns |
| [`polars.format`](../../crates/dageist-catalog/src/entries.rs) | `format(f_string: str, *args: expr)` | args formatted as a string by the placeholders of f_string |
| [`polars.from_epoch`](../../crates/dageist-catalog/src/entries.rs) | `from_epoch(column: expr, time_unit: Literal['ns', 'us', 'ms', 's', 'd'] = 's')` | Date or Datetime from a count since the Unix epoch |
| [`polars.int_range`](../../crates/dageist-catalog/src/entries.rs) | `int_range(start: expr = 0, end: expr = None, step: int = 1, *, dtype: dtype = Int64, eager: bool = False)` | range of integers from start to end, end exclusive |
| [`polars.int_ranges`](../../crates/dageist-catalog/src/entries.rs) | `int_ranges(start: expr = 0, end: expr = None, step: expr = 1, *, dtype: dtype = Int64, eager: bool = False)` | List per row of integers from start to end, end exclusive |
| [`polars.last`](../../crates/dageist-catalog/src/entries.rs) | `last(*columns: column)` | last column of the context, or the last value of the given columns |
| [`polars.len`](../../crates/dageist-catalog/src/entries.rs) | `len()` | number of rows in the context |
| [`polars.linear_space`](../../crates/dageist-catalog/src/entries.rs) | `linear_space(start: expr, end: expr, num_samples: expr, *, closed: Literal['both', 'left', 'right', 'none'] = 'both', eager: bool = False)` | num_samples evenly spaced points from start to end |
| [`polars.linear_spaces`](../../crates/dageist-catalog/src/entries.rs) | `linear_spaces(start: expr, end: expr, num_samples: expr, *, closed: Literal['both', 'left', 'right', 'none'] = 'both', as_array: bool = False, eager: bool = False)` | List per row of num_samples evenly spaced points from start to end |
| [`polars.list`](../../crates/dageist-catalog/src/entries.rs) | `list(exprs: expr, *more_exprs: expr)` | each value of several columns as one element of a List column, a sub-list included |
| [`polars.lit`](../../crates/dageist-catalog/src/entries.rs) | `lit(value: literal \| list[literal], dtype: dtype = None, *, allow_object: bool = False)` | expression representing a literal value |
| [`polars.max_horizontal`](../../crates/dageist-catalog/src/entries.rs) | `max_horizontal(*exprs: expr)` | maximum horizontally across columns |
| [`polars.mean_horizontal`](../../crates/dageist-catalog/src/entries.rs) | `mean_horizontal(*exprs: expr, ignore_nulls: bool = True)` | mean horizontally across columns |
| [`polars.min_horizontal`](../../crates/dageist-catalog/src/entries.rs) | `min_horizontal(*exprs: expr)` | minimum horizontally across columns |
| [`polars.nth`](../../crates/dageist-catalog/src/entries.rs) | `nth(*indices: int, strict: bool = True)` | nth columns of the context |
| [`polars.ones`](../../crates/dageist-catalog/src/entries.rs) | `ones(n: expr, dtype: dtype = Float64, *, eager: bool = False)` | column of length n filled with ones |
| [`polars.repeat`](../../crates/dageist-catalog/src/entries.rs) | `repeat(value: expr, n: expr, *, dtype: dtype = None, eager: bool = False)` | column of length n filled with value |
| [`polars.rolling_corr`](../../crates/dageist-catalog/src/entries.rs) | `rolling_corr(a: expr, b: expr, *, window_size: int, min_samples: int = None)` | rolling correlation of a and b over a fixed-size window |
| [`polars.rolling_cov`](../../crates/dageist-catalog/src/entries.rs) | `rolling_cov(a: expr, b: expr, *, window_size: int, min_samples: int = None, ddof: int = 1)` | rolling covariance of a and b over a fixed-size window |
| [`polars.row_index`](../../crates/dageist-catalog/src/entries.rs) | `row_index(name: str = 'index')` | sequence of integers with the length of the context |
| [`polars.struct`](../../crates/dageist-catalog/src/entries.rs) | `struct(*exprs: expr, schema: dict[column, dtype] = None, eager: bool = False, **named_exprs: expr)` | columns collected into a Struct column |
| [`polars.sum_horizontal`](../../crates/dageist-catalog/src/entries.rs) | `sum_horizontal(*exprs: expr, ignore_nulls: bool = True)` | sum horizontally across columns |
| [`polars.time`](../../crates/dageist-catalog/src/entries.rs) | `time(hour: expr = None, minute: expr = None, second: expr = None, microsecond: expr = None)` | Time from hour, minute, second and microsecond |
| [`polars.time_range`](../../crates/dageist-catalog/src/entries.rs) | `time_range(start: expr = None, end: expr = None, interval: duration = '1h', *, closed: Literal['both', 'left', 'right', 'none'] = 'both', eager: bool = False)` | range of Time values from start to end, in steps of interval |
| [`polars.time_ranges`](../../crates/dageist-catalog/src/entries.rs) | `time_ranges(start: expr = None, end: expr = None, interval: duration = '1h', *, closed: Literal['both', 'left', 'right', 'none'] = 'both', eager: bool = False)` | List per row of Time values from start to end in steps of interval |
| [`polars.zeros`](../../crates/dageist-catalog/src/entries.rs) | `zeros(n: expr, dtype: dtype = Float64, *, eager: bool = False)` | column of length n filled with zeros |

### Condition

The calls of a `when-then-otherwise` expression: `when`, `then` and `otherwise`.

The step editor shows this family as "Condition · when, then, otherwise".

| Entry | Signature | Hint |
| --- | --- | --- |
| [`ChainedThen.otherwise`](../../crates/dageist-catalog/src/entries.rs) | `otherwise(statement: expr)` | default value of the when-then-otherwise expression |
| [`ChainedThen.when`](../../crates/dageist-catalog/src/entries.rs) | `when(*predicates: expr[Boolean], **constraints: expr)` | another condition of the when-then-otherwise expression |
| [`ChainedWhen.then`](../../crates/dageist-catalog/src/entries.rs) | `then(statement: expr)` | value for the condition before it |
| [`Then.otherwise`](../../crates/dageist-catalog/src/entries.rs) | `otherwise(statement: expr)` | default value of the when-then-otherwise expression |
| [`Then.when`](../../crates/dageist-catalog/src/entries.rs) | `when(*predicates: expr[Boolean], **constraints: expr)` | another condition of the when-then-otherwise expression |
| [`When.then`](../../crates/dageist-catalog/src/entries.rs) | `then(statement: expr)` | value for the condition before it |
| [`polars.when`](../../crates/dageist-catalog/src/entries.rs) | `when(*predicates: expr[Boolean], **constraints: expr)` | start of a when-then-otherwise expression |

### Readers

The reader entries, whose calls give the table of the start of a query.

The step editor shows this family as "Readers · scan_csv, scan_ipc, scan_lines, scan_ndjson, scan_parquet".

| Entry | Signature | Hint |
| --- | --- | --- |
| [`polars.scan_csv`](../../crates/dageist-catalog/src/entries.rs) | `scan_csv(source: path, *, has_header: bool = True, separator: str = ',', comment_prefix: str = None, quote_char: str \| None = '"', skip_rows: int = 0, skip_lines: int = 0, schema: dict[column, dtype] = None, schema_overrides: dict[column, dtype] = None, null_values: list[str] = None, empty_string_is_null: bool = True, ignore_errors: bool = False, with_column_names: held[PythonObject] = None, infer_schema: bool = True, infer_schema_length: int \| None = N_INFER_DEFAULT, infer_schema_files: held[SeveralFiles] = _N_INFER_FILES_DEFAULT, n_rows: int = None, encoding: Literal['utf8', 'utf8-lossy'] = 'utf8', low_memory: held[RunChoice] = False, skip_rows_after_header: int = 0, row_index_name: str = None, row_index_offset: int = 0, try_parse_dates: bool = False, eol_char: str = '\n', new_columns: list[str] = None, truncate_ragged_lines: bool = None, raise_if_empty: bool = None, decimal_comma: bool = False, glob: held[SeveralFiles] = True, storage_options: held[Credential] = None, credential_provider: held[Credential] = 'auto', include_file_paths: held[MachinePath] = None, extra_columns: Literal['ignore', 'raise'] = None, missing_columns: Literal['insert', 'raise'] = None)` | lazy scan of a CSV file |
| [`polars.scan_ipc`](../../crates/dageist-catalog/src/entries.rs) | `scan_ipc(source: path, *, n_rows: int = None, row_index_name: str = None, row_index_offset: int = 0, glob: held[SeveralFiles] = True, storage_options: held[Credential] = None, credential_provider: held[Credential] = 'auto', hive_partitioning: held[NotYetOffered] = None, hive_schema: held[NotYetOffered] = None, try_parse_hive_dates: held[NotYetOffered] = True, include_file_paths: held[MachinePath] = None, _record_batch_statistics: held[Private] = False)` | lazy scan of an Arrow IPC (Feather v2) file |
| [`polars.scan_lines`](../../crates/dageist-catalog/src/entries.rs) | `scan_lines(source: path, *, name: str = 'line', n_rows: int = None, row_index_name: str = None, row_index_offset: int = 0, glob: held[SeveralFiles] = True, storage_options: held[Credential] = None, credential_provider: held[Credential] = 'auto', include_file_paths: held[MachinePath] = None)` | lazy scan of the lines of a file as a String column; a byte order mark stays in the first line |
| [`polars.scan_ndjson`](../../crates/dageist-catalog/src/entries.rs) | `scan_ndjson(source: path, *, schema: dict[column, dtype] = None, schema_overrides: dict[column, dtype] = None, infer_schema_length: int \| None = N_INFER_DEFAULT, batch_size: held[RunChoice] = 1024, n_rows: int = None, low_memory: held[RunChoice] = False, row_index_name: str = None, row_index_offset: int = 0, ignore_errors: bool = False, storage_options: held[Credential] = None, credential_provider: held[Credential] = 'auto', include_file_paths: held[MachinePath] = None)` | lazy scan of a file of newline delimited JSON objects |
| [`polars.scan_parquet`](../../crates/dageist-catalog/src/entries.rs) | `scan_parquet(source: path, *, n_rows: int = None, row_index_name: str = None, row_index_offset: int = 0, parallel: held[RunChoice] = 'auto', use_statistics: held[RunChoice] = True, hive_partitioning: held[NotYetOffered] = None, glob: held[SeveralFiles] = True, hidden_file_prefix: held[SeveralFiles] = None, schema: dict[column, dtype] = None, hive_schema: held[NotYetOffered] = None, try_parse_hive_dates: held[NotYetOffered] = True, low_memory: held[RunChoice] = False, cache: held[RunChoice] = True, storage_options: held[Credential] = None, credential_provider: held[Credential] = 'auto', include_file_paths: held[MachinePath] = None, missing_columns: Literal['insert', 'raise'] = 'raise', extra_columns: Literal['ignore', 'raise'] = 'raise', cast_options: held[PythonObject] = None, decryption: held[PythonObject] = None, _expand_paths: held[Private] = True, _column_mapping: held[Private] = None, _default_values: held[Private] = None, _deletion_files: held[Private] = None, _table_statistics: held[Private] = None, _table_statistics_tight: held[Private] = False, _hive_partitions: held[Private] = None, _row_count: held[Private] = None, _source_sizes: held[Private] = None, _resolve_heavy_sources: held[Private] = None)` | lazy scan of a Parquet file |

### Writers

The writer entries, whose calls write the table of the last step of a query to a file.

The step editor shows this family as "Writers · sink_csv, sink_ipc, sink_ndjson, sink_parquet".

| Entry | Signature | Hint |
| --- | --- | --- |
| [`LazyFrame.sink_csv`](../../crates/dageist-catalog/src/entries.rs) | `sink_csv(path: path, *, include_bom: bool = False, compression: Literal['uncompressed', 'gzip', 'zstd'] = 'uncompressed', compression_level: int = None, check_extension: bool = True, include_header: bool = True, separator: str = ',', line_terminator: str = '\n', quote_char: str = '"', batch_size: held[WriteChoice] = 1024, datetime_format: str = None, date_format: str = None, time_format: str = None, float_scientific: bool = None, float_precision: int = None, decimal_comma: bool = False, null_value: str = None, quote_style: Literal['necessary', 'always', 'non_numeric', 'never'] = None, maintain_order: bool = True, storage_options: held[WriteCredential] = None, credential_provider: held[WriteCredential] = 'auto', sync_on_close: held[WriteChoice] = None, mkdir: bool = False, lazy: held[WriteChoice] = False, engine: held[WriteChoice] = 'auto', optimizations: held[WriteChoice] = DEFAULT_QUERY_OPT_FLAGS)` | write the table of the query to a CSV file |
| [`LazyFrame.sink_ipc`](../../crates/dageist-catalog/src/entries.rs) | `sink_ipc(path: path, *, compression: Literal['uncompressed', 'lz4', 'zstd'] = 'uncompressed', compat_level: held[PythonObject] = None, record_batch_size: int = None, maintain_order: bool = True, storage_options: held[WriteCredential] = None, credential_provider: held[WriteCredential] = 'auto', sync_on_close: held[WriteChoice] = None, mkdir: bool = False, lazy: held[WriteChoice] = False, engine: held[WriteChoice] = 'auto', optimizations: held[WriteChoice] = DEFAULT_QUERY_OPT_FLAGS, _record_batch_statistics: held[Private] = False, sinked_paths_callback: held[PythonObject] = None)` | write the table of the query to an IPC file |
| [`LazyFrame.sink_ndjson`](../../crates/dageist-catalog/src/entries.rs) | `sink_ndjson(path: path, *, compression: Literal['uncompressed', 'gzip', 'zstd'] = 'uncompressed', compression_level: int = None, check_extension: bool = True, maintain_order: bool = True, storage_options: held[WriteCredential] = None, credential_provider: held[WriteCredential] = 'auto', sync_on_close: held[WriteChoice] = None, mkdir: bool = False, lazy: held[WriteChoice] = False, engine: held[WriteChoice] = 'auto', optimizations: held[WriteChoice] = DEFAULT_QUERY_OPT_FLAGS)` | write the table of the query to a file of JSON lines |
| [`LazyFrame.sink_parquet`](../../crates/dageist-catalog/src/entries.rs) | `sink_parquet(path: path, *, compression: Literal['lz4', 'uncompressed', 'snappy', 'gzip', 'brotli', 'zstd'] = 'zstd', compression_level: int = None, statistics: bool = True, row_group_size: int = None, data_page_size: int = None, maintain_order: bool = True, storage_options: held[WriteCredential] = None, credential_provider: held[WriteCredential] = 'auto', sync_on_close: held[WriteChoice] = None, metadata: dict[str, str] = None, arrow_schema: held[PythonObject] = None, encryption: held[PythonObject] = None, mkdir: bool = False, lazy: held[WriteChoice] = False, engine: held[WriteChoice] = 'auto', optimizations: held[WriteChoice] = DEFAULT_QUERY_OPT_FLAGS, sinked_paths_callback: held[PythonObject] = None)` | write the table of the query to a Parquet file |

## What an entry applies to

What an entry is applied to.

| Applies to | Entries | Description |
| --- | --- | --- |
| [`Condition`](../../crates/dageist-catalog/src/lib.rs) | 7 | A call of a `when-then-otherwise` expression: `when`, `then` or `otherwise`. The call begins, continues or ends the condition. Of these calls, `otherwise` alone gives an expression. |
| [`Expression`](../../crates/dageist-catalog/src/lib.rs) | 411 | A method of an expression, such as `shift`. The methods of the namespaces of an expression are included, such as `dt.offset_by`. |
| [`Frame`](../../crates/dageist-catalog/src/lib.rs) | 56 | A method of a `LazyFrame`, or a function of tables such as `polars.concat`, which begins a step on a table. It gives a `LazyFrame`, or a `LazyGroupBy` as `group_by`, `rolling` and `group_by_dynamic` do. A `Grouped` call finishes the `LazyGroupBy`. |
| [`Function`](../../crates/dageist-catalog/src/lib.rs) | 52 | A function that makes an expression from its arguments, such as `col`. |
| [`Grouped`](../../crates/dageist-catalog/src/lib.rs) | 15 | A method of the `LazyGroupBy` that a call that groups gives, such as `group_by`. `having` filters the groups. `agg`, its shortcuts, `head` and `tail` finish the `LazyGroupBy`. The call comes after the call that groups, which begins its step. |
| [`Reader`](../../crates/dageist-catalog/src/lib.rs) | 5 | A reader entry, such as `polars.scan_parquet`, which a reader calls. A reader gives the table of the start of a query. The entry is no step and stands in no expression. |
| [`Writer`](../../crates/dageist-catalog/src/lib.rs) | 4 | A writer entry, such as `LazyFrame.sink_parquet`, which a writer calls. A writer is the end of a query: it writes the table of the last step to a file. The entry is no step and stands in no expression. |

## Dtype groups

A dtype group: the Polars dtypes that an entry takes for an expression.

| Group | Name | Hint | Description |
| --- | --- | --- | --- |
| [`Any`](../../crates/dageist-catalog/src/lib.rs) | `any` | every dtype | Every dtype. |
| [`Array`](../../crates/dageist-catalog/src/lib.rs) | `Array` | fixed-width arrays of one inner dtype | `Array`, of any inner dtype and any width. |
| [`Binary`](../../crates/dageist-catalog/src/lib.rs) | `Binary` | binary values: strings of bytes | `Binary`. |
| [`Boolean`](../../crates/dageist-catalog/src/lib.rs) | `Boolean` | the values True and False | `Boolean`. |
| [`Categorical`](../../crates/dageist-catalog/src/lib.rs) | `Categorical` | strings of categories: Categorical and Enum | `Categorical` and `Enum`. |
| [`Date`](../../crates/dageist-catalog/src/lib.rs) | `Date` | days since the Unix epoch | `Date`. |
| [`Datetime`](../../crates/dageist-catalog/src/lib.rs) | `Datetime` | naive or time-zone-aware, with a time unit | `Datetime`. |
| [`Duration`](../../crates/dageist-catalog/src/lib.rs) | `Duration` | a time delta, with a time unit | `Duration`. |
| [`Integer`](../../crates/dageist-catalog/src/lib.rs) | `integer` | Int8 … Int128, UInt8 … UInt128 | The integer dtypes. |
| [`List`](../../crates/dageist-catalog/src/lib.rs) | `List` | variable-length lists of one inner dtype | `List`, of any inner dtype. |
| [`Numeric`](../../crates/dageist-catalog/src/lib.rs) | `numeric` | integers and floats | The integer and float dtypes. |
| [`String`](../../crates/dageist-catalog/src/lib.rs) | `String` | UTF-8 strings | `String`. |
| [`Struct`](../../crates/dageist-catalog/src/lib.rs) | `Struct` | named fields, each with its own dtype | `Struct`, of any fields. |
| [`Temporal`](../../crates/dageist-catalog/src/lib.rs) | `temporal` | Date, Datetime, Time and Duration | `Datetime`, `Date`, `Time` and `Duration`. |
| [`Time`](../../crates/dageist-catalog/src/lib.rs) | `Time` | nanoseconds since midnight | `Time`. |

## Parameter kinds

What a parameter holds. The set of kinds is closed. Each kind but `Held`, which is not drawn, has one drawing and one way to edit it. A parameter that fits no kind is a design question. It is not a reason for a new kind.

| Kind | In a signature | Description |
| --- | --- | --- |
| [`Boolean`](../../crates/dageist-catalog/src/lib.rs) | `bool` | A Boolean. If its default is `None`, the Boolean can also be unset, which leaves the choice to Polars. |
| [`Choice`](../../crates/dageist-catalog/src/lib.rs) | `Literal['word', …]` | One word of a closed set, as Polars writes it. |
| [`Column`](../../crates/dageist-catalog/src/lib.rs) | `column` | The names of input columns. |
| [`ColumnDtypes`](../../crates/dageist-catalog/src/lib.rs) | `column_dtypes` | The dtypes of columns: pairs of a column and a dtype, or one dtype for every column, as Python's `cast` takes its one parameter. Both forms belong to the one parameter. A `Pairs` kind does not hold the second form. A Boolean does not select between the forms. The argument is a dtype or pairs, and nothing else. |
| [`Dtype`](../../crates/dageist-catalog/src/lib.rs) | `dtype` | A Polars dtype. |
| [`Duration`](../../crates/dageist-catalog/src/lib.rs) | `duration` | A Polars duration string, such as `1mo` or `-2d`. |
| [`Expression`](../../crates/dageist-catalog/src/lib.rs) | `expr`, `expr[group, …]` | An expression: a column, a value or a connected input, and then methods. A numeric or string literal is a scalar expression. The dtype of the expression is in one of the listed dtype groups. |
| [`Field`](../../crates/dageist-catalog/src/lib.rs) | `field` | The name of a field of the `Struct` that the method follows. The engine knows the fields where the walk knows them. It refuses a name that is not a field of the `Struct` before it asks Polars. |
| [`Held`](../../crates/dageist-catalog/src/lib.rs) | `held[reason]` | A parameter of Python's signature that stays at its default: it is not offered, and each argument for it is refused with the reason. |
| [`Pairs`](../../crates/dageist-catalog/src/lib.rs) | `dict[key, value]` | Pairs of a key and a value. Each side has its own kind. |
| [`Path`](../../crates/dageist-catalog/src/lib.rs) | `path` | A file, folder or cloud location. |
| [`Pattern`](../../crates/dageist-catalog/src/lib.rs) | `pattern` | A regular expression, as Polars reads one: the syntax of Rust's `regex` crate, with the settings that Polars compiles it with. It is a string literal. A step document can hold a string that is not a valid pattern. When the step is built, the engine refuses the step at the parameter, with the reason. For a parameter with a Boolean option that makes the pattern a literal string, as `literal` does, see `Parameter::literal_parameter`. |
| [`Table`](../../crates/dageist-catalog/src/lib.rs) | `table` | A table from the graph. |
| [`TimeZone`](../../crates/dageist-catalog/src/lib.rs) | `time_zone` | A time zone, as Polars reads one: a name from the time zone database, such as `Europe/Berlin`, or a fixed offset. It is a string literal. A step document can hold a string that is not a valid time zone. When the step is built, the engine refuses the step at the parameter, with Polars' reason. A parameter for which `Parameter::takes_no_time_zone` is true can also hold Python's `None`, which is no time zone. |
| [`Value`](../../crates/dageist-catalog/src/lib.rs) | [the literal type](#literal-types) | A literal of the given type. It cannot be an expression. A parameter for which `Parameter::takes_none` is true can also hold Python's `None`, which differs from the parameter left out. |

## Literal types

The dtype of a `Kind::Value` parameter, which holds a literal and not an expression.

| Type | In a signature | Description |
| --- | --- | --- |
| [`Any`](../../crates/dageist-catalog/src/lib.rs) | `literal` | A literal of the dtype it is written in: an integer, a float, a string or a Boolean. The `value` of `LazyFrame.fill_nan` is an example. |
| [`AnyOrList`](../../crates/dageist-catalog/src/lib.rs) | `literal \| list[literal]` | A literal as for `ValueType::Any`, or a list literal of these literals, one level deep. The `value` of `lit` is an example: `lit` gives a list literal the dtype `List(T)`, as Python's `lit` does. |
| [`Date`](../../crates/dageist-catalog/src/lib.rs) | `date` | A `Date`. |
| [`Float`](../../crates/dageist-catalog/src/lib.rs) | `float` | A float. |
| [`Integer`](../../crates/dageist-catalog/src/lib.rs) | `int` | An integer. |
| [`String`](../../crates/dageist-catalog/src/lib.rs) | `str` | A string. |

## Held parameters

Why a parameter of Python's signature stays at its default.

| Reason | Parameters | Description |
| --- | --- | --- |
| [`NotYetOffered`](../../crates/dageist-catalog/src/lib.rs) | 6 | The catalogue does not offer it yet. |
| [`PythonObject`](../../crates/dageist-catalog/src/lib.rs) | 8 | It takes a Python object, which a step document cannot hold. |
| [`Credential`](../../crates/dageist-catalog/src/lib.rs) | 10 | It takes credentials for cloud storage, of a reader. |
| [`WriteCredential`](../../crates/dageist-catalog/src/lib.rs) | 8 | It takes credentials for cloud storage, of a writer. |
| [`RunChoice`](../../crates/dageist-catalog/src/lib.rs) | 7 | The run chooses it: it changes how a file is read and not what is read. |
| [`WriteChoice`](../../crates/dageist-catalog/src/lib.rs) | 17 | The run chooses it: it changes how a file is written and not what is written. |
| [`SeveralFiles`](../../crates/dageist-catalog/src/lib.rs) | 6 | It is for a scan of a folder, a pattern or several files. |
| [`MachinePath`](../../crates/dageist-catalog/src/lib.rs) | 5 | It puts an absolute path of the machine in a column. |
| [`Private`](../../crates/dageist-catalog/src/lib.rs) | 12 | Python keeps it private: its name begins with `_`. |

## Left-out items

Why an item of the inventory in `api/polars/python.txt` has no entry. Each item of the inventory has an entry or a row in this section.

| Reason | Items | Description |
| --- | --- | --- |
| [`Deprecated`](../../crates/dageist-catalog/src/left_out.rs) | 2 | Polars marks the item deprecated. |
| [`NeverOffered`](../../crates/dageist-catalog/src/left_out.rs) | 110 | The item is not an operation that a step can use. It always raises an error, is Python's syntax for an operation with its own entry, returns its input, sets state of the Python process, gives several tables, or runs, reads or shows a query or an expression. The host runs, reads and shows queries and expressions itself. The comment before `LEFT_OUT` gives the reason for each item. |
| [`NotYetCatalogued`](../../crates/dageist-catalog/src/left_out.rs) | 13 | A step can use the item, but the catalogue has no entry for it. The number of these items shows how far the catalogue is from complete. |
| [`PythonObject`](../../crates/dageist-catalog/src/left_out.rs) | 10 | The item needs an object that exists in Python alone, such as a pyarrow dataset or a Delta table. |
| [`TakesPythonFunction`](../../crates/dageist-catalog/src/left_out.rs) | 19 | A parameter takes a Python function. The item belongs to the custom expression language, and not to an entry. |

| Item | Reason |
| --- | --- |
| [`Expr.__abs__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__add__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__and__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__eq__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__floordiv__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__ge__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__gt__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__invert__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__le__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__lt__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__mod__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__mul__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__ne__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__neg__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__or__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__pos__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__pow__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__radd__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__rand__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__rfloordiv__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__rmod__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__rmul__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__ror__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__rpow__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__rsub__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__rtruediv__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__rxor__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__sub__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__truediv__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.__xor__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.cut`](../../crates/dageist-catalog/src/left_out.rs) | `Deprecated` |
| [`Expr.deserialize`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.ext.storage`](../../crates/dageist-catalog/src/left_out.rs) | `NotYetCatalogued` |
| [`Expr.ext.to`](../../crates/dageist-catalog/src/left_out.rs) | `NotYetCatalogued` |
| [`Expr.inspect`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.list.__getitem__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.list.to_map`](../../crates/dageist-catalog/src/left_out.rs) | `NotYetCatalogued` |
| [`Expr.map.contains_key`](../../crates/dageist-catalog/src/left_out.rs) | `NotYetCatalogued` |
| [`Expr.map.entries`](../../crates/dageist-catalog/src/left_out.rs) | `NotYetCatalogued` |
| [`Expr.map.get`](../../crates/dageist-catalog/src/left_out.rs) | `NotYetCatalogued` |
| [`Expr.map.keys`](../../crates/dageist-catalog/src/left_out.rs) | `NotYetCatalogued` |
| [`Expr.map.len`](../../crates/dageist-catalog/src/left_out.rs) | `NotYetCatalogued` |
| [`Expr.map.values`](../../crates/dageist-catalog/src/left_out.rs) | `NotYetCatalogued` |
| [`Expr.map_batches`](../../crates/dageist-catalog/src/left_out.rs) | `TakesPythonFunction` |
| [`Expr.map_elements`](../../crates/dageist-catalog/src/left_out.rs) | `TakesPythonFunction` |
| [`Expr.meta.__eq__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.meta.__ne__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.meta.as_expression`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.meta.as_selector`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.meta.eq`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.meta.has_multiple_outputs`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.meta.is_column`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.meta.is_column_selection`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.meta.is_known_length`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.meta.is_length_preserving`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.meta.is_literal`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.meta.is_regex_projection`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.meta.is_row_separable`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.meta.is_scalar`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.meta.ne`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.meta.output_name`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.meta.pop`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.meta.root_names`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.meta.serialize`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.meta.show_graph`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.meta.tree_format`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.meta.undo_aliases`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`Expr.name.map`](../../crates/dageist-catalog/src/left_out.rs) | `TakesPythonFunction` |
| [`Expr.name.map_fields`](../../crates/dageist-catalog/src/left_out.rs) | `TakesPythonFunction` |
| [`Expr.pipe`](../../crates/dageist-catalog/src/left_out.rs) | `TakesPythonFunction` |
| [`Expr.pipe_with_dtype`](../../crates/dageist-catalog/src/left_out.rs) | `TakesPythonFunction` |
| [`Expr.qcut`](../../crates/dageist-catalog/src/left_out.rs) | `Deprecated` |
| [`Expr.rolling_map`](../../crates/dageist-catalog/src/left_out.rs) | `TakesPythonFunction` |
| [`LazyFrame.__contains__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.__eq__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.__ge__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.__getitem__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.__gt__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.__le__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.__lt__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.__ne__`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.cache`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.clone`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.collect`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.collect_async`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.collect_batches`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.collect_schema`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.columns`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.describe`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.deserialize`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.dtypes`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.execute`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.explain`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.from_lazyframe_resolver`](../../crates/dageist-catalog/src/left_out.rs) | `PythonObject` |
| [`LazyFrame.inspect`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.lazy`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.map_batches`](../../crates/dageist-catalog/src/left_out.rs) | `TakesPythonFunction` |
| [`LazyFrame.pipe`](../../crates/dageist-catalog/src/left_out.rs) | `TakesPythonFunction` |
| [`LazyFrame.pipe_with_schema`](../../crates/dageist-catalog/src/left_out.rs) | `TakesPythonFunction` |
| [`LazyFrame.remote`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.schema`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.serialize`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.show`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.show_graph`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyFrame.sink_batches`](../../crates/dageist-catalog/src/left_out.rs) | `TakesPythonFunction` |
| [`LazyFrame.sink_delta`](../../crates/dageist-catalog/src/left_out.rs) | `PythonObject` |
| [`LazyFrame.sink_iceberg`](../../crates/dageist-catalog/src/left_out.rs) | `PythonObject` |
| [`LazyFrame.sql`](../../crates/dageist-catalog/src/left_out.rs) | `NotYetCatalogued` |
| [`LazyFrame.width`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`LazyGroupBy.map_groups`](../../crates/dageist-catalog/src/left_out.rs) | `TakesPythonFunction` |
| [`polars.align_frames`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.any`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.approx_n_unique`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.arange`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.collect_all`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.collect_all_async`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.count`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.cum_count`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.cum_fold`](../../crates/dageist-catalog/src/left_out.rs) | `TakesPythonFunction` |
| [`polars.cum_reduce`](../../crates/dageist-catalog/src/left_out.rs) | `TakesPythonFunction` |
| [`polars.cum_sum`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.dtype_of`](../../crates/dageist-catalog/src/left_out.rs) | `NotYetCatalogued` |
| [`polars.escape_regex`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.explain_all`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.fold`](../../crates/dageist-catalog/src/left_out.rs) | `TakesPythonFunction` |
| [`polars.head`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.implode`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.map_batches`](../../crates/dageist-catalog/src/left_out.rs) | `TakesPythonFunction` |
| [`polars.map_groups`](../../crates/dageist-catalog/src/left_out.rs) | `TakesPythonFunction` |
| [`polars.max`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.mean`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.median`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.merge_sorted`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.min`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.n_unique`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.pipe_with_dtype`](../../crates/dageist-catalog/src/left_out.rs) | `TakesPythonFunction` |
| [`polars.quantile`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.reduce`](../../crates/dageist-catalog/src/left_out.rs) | `TakesPythonFunction` |
| [`polars.scan_arrow_c_stream`](../../crates/dageist-catalog/src/left_out.rs) | `PythonObject` |
| [`polars.scan_database`](../../crates/dageist-catalog/src/left_out.rs) | `PythonObject` |
| [`polars.scan_delta`](../../crates/dageist-catalog/src/left_out.rs) | `PythonObject` |
| [`polars.scan_external_reader`](../../crates/dageist-catalog/src/left_out.rs) | `PythonObject` |
| [`polars.scan_iceberg`](../../crates/dageist-catalog/src/left_out.rs) | `PythonObject` |
| [`polars.scan_lance`](../../crates/dageist-catalog/src/left_out.rs) | `PythonObject` |
| [`polars.scan_pyarrow_dataset`](../../crates/dageist-catalog/src/left_out.rs) | `PythonObject` |
| [`polars.select`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.self_dtype`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.set_random_seed`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.sql_expr`](../../crates/dageist-catalog/src/left_out.rs) | `NotYetCatalogued` |
| [`polars.std`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.struct_with_fields`](../../crates/dageist-catalog/src/left_out.rs) | `NotYetCatalogued` |
| [`polars.sum`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.tail`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |
| [`polars.var`](../../crates/dageist-catalog/src/left_out.rs) | `NeverOffered` |

## Omitted forms

Each row is a form of a parameter that Polars deprecates. The entry is in the catalogue, and the engine refuses the form with the rule of the row.

| Entry | Parameter | Form | Rule | Polars issue | Bug |
| --- | --- | --- | --- | --- | --- |
| [`Expr.is_in`](../../crates/dageist-catalog/src/omitted.rs) | `other` | a collection nested as deeply as the value it follows, such as a column of its own dtype | `is-in-takes-a-list` | [`pola-rs/polars#22149`](https://github.com/pola-rs/polars/issues/22149) | `pl.lit(5).is_in(pl.lit(1))` panics in Polars 2.2.0. Polars makes a `Series` of the unsupported dtype `Unknown(Int(1))` |
| [`polars.concat`](../../crates/dageist-catalog/src/omitted.rs) | `strict` | `True` or `False` | `concat-takes-no-strict` | [`pola-rs/polars#27965`](https://github.com/pola-rs/polars/issues/27965) |  |
| [`polars.union`](../../crates/dageist-catalog/src/omitted.rs) | `strict` | `True` or `False` | `concat-takes-no-strict` | [`pola-rs/polars#27965`](https://github.com/pola-rs/polars/issues/27965) |  |
