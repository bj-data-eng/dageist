//! This test target holds the walk of the engine to Polars over grids. Each grid uses the framework
//! of `dageist_fuzz::grid`. The axes and the judge of each grid come from `dageist-polars-fuzz`.
//!
//! A grid is the product of named axes, and Polars judges every cell of it.
//!
//! Each file holds one family of calls. Its module doc says what its grids cross and what their
//! axes leave out. The generated page [grids](../../../../../docs/reference/grids.md) lists each
//! file, each grid and the grids that the engine worker also judges. The modules `child` and
//! `panic_support` hold code that the grids of the calls that end or panic Polars share.
//!
//! The [grids reference](../../../../../.agents/skills/dageist-fuzz/references/grids.md) of the
//! `dageist-fuzz` skill says why a grid finds what a campaign misses. It also gives the commands,
//! the settings of a run and the way to write a grid.

dageist_polars::declare_polars_allocator!();

use dageist_test_support::process as support;

mod array_bodies;
mod bin_methods;
mod binning;
mod business_days;
mod by_and_bounds;
mod cat_methods;
mod categories;
mod child;
mod concat;
mod cumulative_eval;
mod date_diff;
mod datetime_constants;
mod durations;
mod empty_table;
mod ewm;
mod explode_elements;
mod expression_rolling;
mod expression_rolling_schema;
mod floor_division;
mod frame_aggregates;
mod frame_fills;
mod frame_reshape;
mod frame_rows;
mod gathering;
mod group;
mod group_keys;
mod group_window;
mod histograms;
mod horizontal;
mod interpolate;
mod interpolate_by;
mod join_asof;
mod join_keys;
mod join_where;
mod json_decode;
mod json_encode;
mod kernels;
mod keys_and_boolean_parameters;
mod lengths;
mod list_bodies;
mod list_body_plans;
mod list_casts;
mod list_literals;
mod list_pairs;
mod list_set_nulls;
mod lists;
mod lists_of_values;
mod literal;
mod literal_dtype_claims;
mod literals_without_dtype;
mod lookup_without_dtype;
mod made_field_dtypes;
mod match_to_schema;
mod membership;
mod merge_sorted;
mod named_and_indexed;
mod null_legacy;
mod nulls;
mod output_names;
mod pairs_of_literals;
mod panic_support;
mod range_bounds;
mod range_counts;
mod range_intervals;
mod ranges;
mod ranges_for_each_row;
mod reader_dtypes;
mod reader_dtypes_ndjson;
mod readers;
mod readers_csv;
mod readers_ipc;
mod readers_lines;
mod readers_ndjson;
mod reinterpret;
mod repeat_count;
mod replace;
mod rolling;
mod round_every;
mod round_receivers;
mod samples;
mod seeds;
mod selections;
mod set_sorted;
mod shapes;
mod shared_lines;
mod shift_contexts;
mod shift_fill;
mod single_value;
mod sorted_and_shuffled;
mod str_many;
mod string_conversions;
mod struct_angle;
mod struct_bodies;
mod struct_clip;
mod struct_fill_key;
mod struct_index;
mod struct_lists;
mod struct_null;
mod taken;
mod timezone;
mod two_expressions;
mod update;
mod value_methods;
mod value_reads;
mod window_keys;
mod windows;
mod writers;
mod writers_csv;
mod writers_ipc;
mod writers_ndjson;
mod zfill_width;
