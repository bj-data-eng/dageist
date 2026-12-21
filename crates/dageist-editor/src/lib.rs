//! The step document, its editor and its validation walk.
//!
//! The editor finds the positions where a step can change, and the fits and the offers that the
//! catalogue allows there. The editor also owns the words that a person reads. The catalogue owns
//! the rules of eligibility, and the builders of the adapter read its entry identifiers and
//! argument schemas.

pub mod allowed;
pub mod catalog;
pub mod document;
