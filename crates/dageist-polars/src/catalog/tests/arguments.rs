//! The arguments of an entry, as a saved step gives them, checked against the
//! parameters the entry's Python signature lists.

use std::error::Error;

use polars::prelude::{PolarsError, col};

use crate::catalog::{Argument, Arguments};
use dageist_catalog::{entries, entry};
use dageist_engine_contract::BuildError;
use dageist_engine_contract::EngineError;

use super::build::{boolean, choice, expression_arg, many, sample, step, string, table_arg};

fn given(id: &str, arguments: Vec<(&str, Argument)>) -> Result<Arguments, BuildError> {
    Arguments::for_entry(entry(id).expect("an entry"), arguments)
}

#[test]
fn a_backend_refusal_keeps_its_wording_and_native_cause() {
    let native = PolarsError::InvalidOperation("a catalogue refusal".into());
    let wording = native.to_string();
    let built = crate::catalog::backend_error(native);
    assert_eq!(built.to_string(), wording);
    let source = built.source().expect("an engine error");
    assert!(source.is::<EngineError>());
    let cause = source.source().expect("the native error");
    assert!(cause.is::<PolarsError>());
    assert_eq!(cause.to_string(), wording);
}

fn on_i() -> Argument {
    many(vec![expression_arg(col("i"))])
}

#[test]
fn arguments_that_fit_every_parameter_are_kept_for_building() {
    let arguments = given(
        "LazyFrame.join",
        vec![
            ("other", table_arg()),
            ("on", on_i()),
            ("how", choice("left")),
            ("suffix", string("_other")),
            ("coalesce", Argument::Boolean(None)),
            ("allow_parallel", boolean(false)),
        ],
    )
    .expect("arguments that fit");
    assert!(arguments.get("other").is_some());
    assert!(arguments.get("how").is_some());
    // A parameter left out takes its default.
    assert!(arguments.get("validate").is_none());

    let joined = step("LazyFrame.join", sample(), &arguments).expect("the step builds");
    assert_eq!(joined.collect().expect("rows").height(), 3);
}

#[test]
fn no_arguments_are_arguments_too() {
    for each in entries() {
        let arguments = Arguments::for_entry(each, []).expect("nothing to refuse");
        for parameter in each.parameters() {
            assert!(arguments.get(parameter.name()).is_none());
        }
    }
}

#[test]
fn arguments_that_fit_can_still_be_refused_by_building() {
    // The check is of kind and shape. A step that is missing what it needs, or whose list
    // does not match its keys, is for building to report, with Polars' own reasons.
    let arguments = given("LazyFrame.sort", vec![("descending", boolean(true))]).expect("fits");
    let error = step("LazyFrame.sort", sample(), &arguments)
        .err()
        .expect("no keys");
    assert!(
        matches!(&error, BuildError::Missing { parameter } if parameter.as_ref() == "by"),
        "{error}"
    );
}
