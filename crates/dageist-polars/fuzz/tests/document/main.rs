//! Native editor document integration and independent Polars comparisons.

dageist_polars::declare_polars_allocator!();

mod binary;
mod concat;
mod counted;
mod counts;
mod dates;
mod defaults;
mod documents;
mod dtypes;
mod edits;
mod frames;
mod groupings;
mod holes;
mod inputs;
mod join_where;
mod json_encode;
mod lists;
mod literals_without_dtype;
mod membership;
mod not_run;
mod nulls;
mod order;
mod patterns;
mod pivot_groups;
mod preview;
mod ranges;
mod refusals;
mod run;
mod start;
mod statistics;
mod strings;
mod structs;
mod summary;
mod support;
mod temporals;
mod walk;
