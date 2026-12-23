//! The in-process answers to the engine contract's pure questions.

mod duration;
mod interface;
mod json_path;
mod literal;
mod pattern;
mod range;

pub use duration::check_duration;
pub use interface::InProcessEngine;
pub use json_path::check_json_path;
pub use literal::{cast_literal, literal_dtype, parse_date};
pub use pattern::{check_pattern, matching_names, pattern_groups};
pub use range::range_count;
