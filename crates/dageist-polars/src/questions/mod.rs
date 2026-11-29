//! The in-process answers to the engine contract's pure questions.

mod duration;
mod interface;
mod literal;
mod pattern;
mod range;

pub use duration::check_duration;
pub use interface::InProcessEngine;
pub use literal::{literal_dtype, read_date, typed_literal};
pub use pattern::{check_pattern, pattern_groups};
pub use range::range_count;
