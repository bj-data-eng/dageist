//! The grids that hold the engine's walk to Polars, each built from the axes of
//! `dageist-polars-fuzz` and judged by its judge, on the framework of `dageist_fuzz::grid`.

dageist_polars::declare_polars_allocator!();

use dageist_test_support::process as support;

mod business_days;
mod by_and_bounds;
mod child;
mod datetime_constants;
mod durations;
mod ewm;
mod floor_division;
mod frame_aggregates;
mod frame_fills;
mod frame_reshape;
mod frame_rows;
mod gathering;
mod group;
mod group_keys;
mod group_window;
mod horizontal;
mod join_keys;
mod kernels;
mod keys_and_flags;
mod lengths;
mod list_pairs;
mod list_set_nulls;
mod lists;
mod literal;
mod lookup_open;
mod membership;
mod null_legacy;
mod nulls;
mod open;
mod panic_support;
mod range_counts;
mod ranges;
mod repeat_count;
mod replace;
mod rolling;
mod round_every;
mod round_receivers;
mod shift_fill;
mod shift_places;
mod struct_angle;
mod struct_clip;
mod struct_fill_key;
mod taken;
mod text_conversions;
mod text_many;
mod timezone;
mod two_expressions;
mod typed_lists;
mod untyped;
mod value_methods;
mod window_keys;
mod zfill_width;
