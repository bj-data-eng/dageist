# Counts Of Values

This reference tells where each fact about counts lives and which checks hold a
change to one. Each fact has one owner. Read the fact there.

## Where A Fact About Counts Lives

| Fact | Owner |
| --- | --- |
| The three result lengths, written `one`, `many` and `counted` in the tables | `ResultLength` in [table.rs](../../../../crates/dageist-catalog/src/allowed/table.rs) |
| The methods and functions that give a count, and what decides it | `Counting` and `Counting::of` in [counting.rs](../../../../crates/dageist-catalog/src/counting.rs) |
| What is known of a count: exactly so many, at most so many, or not known | `Count` in [count.rs](../../../../crates/dageist-catalog/src/allowed/count.rs) |
| The contexts that take a count, in Polars' words | [counts.txt](../../../../api/catalogue/counts.txt) and `count_refusal` in [eligibility.rs](../../../../crates/dageist-catalog/src/allowed/eligibility.rs) |
| How the walk works a count out, a taken value, the values that Polars broadcasts, and the connected list | the module comment of [counts.rs](../../../../crates/dageist-editor/src/document/walk/counts.rs) |
| The statement of each rule of counts, and the evidence for it | `rule_statement` in [rules.rs](../../../../crates/dageist-catalog/src/allowed/rules.rs): the statement and the comment of each arm |
| The check of the engine that holds each window key to one value for each row | `one_value_per_row` in [refusals.rs](../../../../crates/dageist-polars/src/catalog/refusals.rs) |
| The aggregations that give a scalar | `AGGREGATIONS` in [counts.rs](../../../../crates/dageist-editor/src/document/walk/counts.rs), held to the tables by [aggregates.rs](../../../../crates/dageist-editor/src/document/tests/aggregates.rs) |
| How a method that gives a count joins the catalogue, and what the tables write for it | [add-entries.md](add-entries.md) |
| How to refresh `counts.txt` | [refresh-the-tables.md](refresh-the-tables.md) |
| The methods that the catalogue leaves out, with the reason for each | [left_out.rs](../../../../crates/dageist-catalog/src/left_out.rs) |

These rules concern counts: `values-meet-in-count`, `window-input-is-not-counted`,
`parameter-takes-one-value`, `item-takes-one-value`, `pivot-aggregate-gives-one-value`,
`rolling-key-matches-the-values`, `key-matches-the-values` and
`key-is-elementwise`.

## Where The Facts About One Method Live

The comment at the head of each grid file says what the grid crosses and what
Polars does with the methods. Each `Known` line of the grid holds the reason
for a cell that differs. Read these before you judge a cell of the method.

| Methods | Grid file in [grids/](../../../../crates/dageist-polars/fuzz/tests/grids/main.rs) |
| --- | --- |
| The rolling methods | [rolling.rs](../../../../crates/dageist-polars/fuzz/tests/grids/rolling.rs) |
| The six exponentially weighted methods | [ewm.rs](../../../../crates/dageist-polars/fuzz/tests/grids/ewm.rs), with the decay in [decay.rs](../../../../crates/dageist-catalog/src/decay.rs) |
| `str.to_date`, `str.to_datetime`, `str.to_time`, `str.strptime`, `str.to_decimal` and `str.to_integer` | [string_conversions.rs](../../../../crates/dageist-polars/fuzz/tests/grids/string_conversions.rs) |
| `str.normalize`, `str.encode`, `str.from_code_point`, `str.json_path_match`, `log10`, `x_log_y`, `truncdiv`, `peak_max`, `peak_min` and `hash` | [value_methods.rs](../../../../crates/dageist-polars/fuzz/tests/grids/value_methods.rs) |
| The `seed` of each method that takes one | [seeds.rs](../../../../crates/dageist-polars/fuzz/tests/grids/seeds.rs) |
| `set_sorted`, `shuffle`, and the calls that read a claimed order | [sorted_and_shuffled.rs](../../../../crates/dageist-polars/fuzz/tests/grids/sorted_and_shuffled.rs) |
| `sample` and `list.sample` | [samples.rs](../../../../crates/dageist-polars/fuzz/tests/grids/samples.rs) |
| `reinterpret` | [reinterpret.rs](../../../../crates/dageist-polars/fuzz/tests/grids/reinterpret.rs) |
| `min_by`, `max_by`, `top_k_by`, `bottom_k_by`, `dot`, `index_of`, `is_empty`, `lower_bound` and `upper_bound` | [by_and_bounds.rs](../../../../crates/dageist-polars/fuzz/tests/grids/by_and_bounds.rs) |
| `is_sorted`, `get`, `rle`, `to_physical` and `arr.reverse` | [value_reads.rs](../../../../crates/dageist-polars/fuzz/tests/grids/value_reads.rs) |
| `explode`, `list.explode` and `arr.explode` | [explode_elements.rs](../../../../crates/dageist-polars/fuzz/tests/grids/explode_elements.rs) |
| `reshape` | [shapes.rs](../../../../crates/dageist-polars/fuzz/tests/grids/shapes.rs) |
| `hist` | [histograms.rs](../../../../crates/dageist-polars/fuzz/tests/grids/histograms.rs) |
| `is_in` and `implode` | [membership.rs](../../../../crates/dageist-polars/fuzz/tests/grids/membership.rs) and [join_keys.rs](../../../../crates/dageist-polars/fuzz/tests/grids/join_keys.rs) |
| `append`, `extend_constant` and `arg_true` | [lengths.rs](../../../../crates/dageist-polars/fuzz/tests/grids/lengths.rs) |
| `item` and `list.item` | [single_value.rs](../../../../crates/dageist-polars/fuzz/tests/grids/single_value.rs) |
| `interpolate_by` | [interpolate_by.rs](../../../../crates/dageist-polars/fuzz/tests/grids/interpolate_by.rs) |
| The ranges and `repeat` | [ranges.rs](../../../../crates/dageist-polars/fuzz/tests/grids/ranges.rs), [range_counts.rs](../../../../crates/dageist-polars/fuzz/tests/grids/range_counts.rs) and [repeat_count.rs](../../../../crates/dageist-polars/fuzz/tests/grids/repeat_count.rs) |

The aggregates of a column, such as `mean`, `quantile`, `arg_max` and the
bitwise methods, have no grid of their own. The tables hold their dtypes, the
entries hold their parameters and defaults, and the value tests of the builders
in `crates/dageist-polars/src/catalog/tests/` hold their values. For what such
a method gives of a value, read the docstring of the method in
`vendor/polars/py-polars`.

## Judge A Change To A Count

A change to `Counting`, to `counted_by`, to the marks of a taken value or to a
rule of counts affects these checks:

- The tests of the walk in
  [counted.rs](../../../../crates/dageist-editor/tests/document/counted.rs) and
  [walk.rs](../../../../crates/dageist-editor/tests/document/walk.rs). They
  hold the expected values, worked out by hand.
- The grid [taken.rs](../../../../crates/dageist-polars/fuzz/tests/grids/taken.rs).
  It asks Polars and the walk about a taken value in each parameter that takes
  an expression.
- The grids [group_window.rs](../../../../crates/dageist-polars/fuzz/tests/grids/group_window.rs)
  and [window_keys.rs](../../../../crates/dageist-polars/fuzz/tests/grids/window_keys.rs).
  They ask about a window in the aggregates of a group by.
- The grids of the methods in the table above whose count the change touches.

A new method that gives a count also changes `counts.txt`. Refresh the tables
as [refresh-the-tables.md](refresh-the-tables.md) says. The command inventory
in [AGENTS.md](../../../../AGENTS.md#command-inventory) lists the commands.

The grid [explode_elements.rs](../../../../crates/dageist-polars/fuzz/tests/grids/explode_elements.rs)
holds the cells where Polars' in-memory and streaming engines part on a count.
