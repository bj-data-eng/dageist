//! The fakes, builders and corpus that the tests of several dageist packages share. It has no
//! Polars: a test of the application side uses it without the engine, and a test that runs the
//! engine uses it beside the engine.
//!
//! No package includes another package's test file. What more than one package's tests need is
//! here, and a package takes it as a dev-dependency:
//!
//! - [`corpus`] is the timing corpus, the one copy of the step document, the tables and the
//!   workspace that the adapter's, the harness's, the editor's and the host's tests read.
//! - [`document_json`] builds the JSON of a step document, so a test says what a step does and not
//!   how it is spelled.
//! - [`questions`] answers the editor's questions from a script, and records the range questions it
//!   is asked.
//! - [`engine`] is an engine that holds frames of a schema alone, for tests of the step editor.
//! - [`authored`] makes a document as the step editor makes it, by its edits.
//! - [`process`] runs a test body in a process of its own.
//! - [`doc_comments`] reads the doc comments of an enum and of its variants from its source, for a
//!   test that writes a reference page from them.
//!
//! No production crate depends on this package.

#![forbid(unsafe_code)]

pub mod authored;
pub mod corpus;
pub mod doc_comments;
pub mod document_json;
pub mod engine;
pub mod process;
pub mod questions;
