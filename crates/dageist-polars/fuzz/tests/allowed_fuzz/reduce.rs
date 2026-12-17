//! Smaller cases that are valid cases, for the framework's reduction: a simpler dtype for `a` or
//! `b`, a call, a method or an option left out, an argument that is only its first call. Each is
//! built through the document's own constructors, so what they refuse is not offered, and nothing
//! is repaired.

use dageist_catalog::allowed::{Inner, Representative};
use dageist_editor::document::{Document, Step};
use dageist_editor::document::{checked_call, checked_expression};
use dageist_engine_contract::{Call, Expression, Value};
use dageist_polars_fuzz::entry_of;

use super::case::Case;
use super::structs::{Field, Fieldset, FieldDtype, Structs};

/// Whether `smaller` encodes shorter than `larger`, or the same length and
/// lexically below it, as the framework's search measures.
fn smaller(smaller: &Case, larger: &[u8]) -> bool {
    let bytes = smaller.encode();
    (bytes.len(), bytes.as_slice()) < (larger.len(), larger)
}

pub fn candidates(case: &Case) -> Vec<Case> {
    let encoded = case.encode();
    let mut found = Vec::new();
    // A column that is no longer a struct names no fields.
    for receiver in Representative::MEASURED {
        found.push(Case {
            receiver,
            structs: Structs {
                receiver: case
                    .structs
                    .receiver
                    .clone()
                    .filter(|_| receiver == Representative::Struct),
                ..case.structs.clone()
            },
            ..case.clone()
        });
    }
    for argument in Representative::MEASURED {
        found.push(Case {
            argument,
            structs: Structs {
                argument: case
                    .structs
                    .argument
                    .clone()
                    .filter(|_| argument == Representative::Struct),
                ..case.structs.clone()
            },
            ..case.clone()
        });
    }
    for fields in simpler_fields(case.structs.receiver.as_ref()) {
        found.push(Case {
            structs: Structs {
                receiver: fields,
                ..case.structs.clone()
            },
            ..case.clone()
        });
    }
    for fields in simpler_fields(case.structs.argument.as_ref()) {
        found.push(Case {
            structs: Structs {
                argument: fields,
                ..case.structs.clone()
            },
            ..case.clone()
        });
    }
    let step = &case.document.steps()[0];
    // The step with its call made smaller, with one of its methods made smaller, and with a method
    // left out where the grouping stays finished.
    let mut steps: Vec<Result<Step, _>> = Vec::new();
    for call in call_alternatives(step.call()) {
        steps.push(Step::with_methods(
            step.id().clone(),
            call,
            step.methods().to_vec(),
        ));
    }
    for at in 0..step.methods().len() {
        for changed in call_alternatives(&step.methods()[at]) {
            let mut methods = step.methods().to_vec();
            methods[at] = changed;
            steps.push(Step::with_methods(
                step.id().clone(),
                step.call().clone(),
                methods,
            ));
        }
        let mut methods = step.methods().to_vec();
        methods.remove(at);
        steps.push(Step::with_methods(
            step.id().clone(),
            step.call().clone(),
            methods,
        ));
    }
    for step in steps.into_iter().flatten() {
        if let Ok(document) = Document::new(vec![step]) {
            found.push(Case {
                document,
                ..case.clone()
            });
        }
    }
    found.retain(|candidate| smaller(candidate, &encoded));
    found
}

/// The fields of a struct column made simpler: the struct the tables measured, one field left out,
/// and one field of another dtype than an integer of the fewest bits.
fn simpler_fields(fields: Option<&Fieldset>) -> Vec<Option<Fieldset>> {
    let Some(fields) = fields else {
        return Vec::new();
    };
    let all: Vec<Field> = fields.iter().cloned().collect();
    let mut found = vec![None];
    for at in 0..all.len() {
        let mut without = all.clone();
        without.remove(at);
        found.extend(Fieldset::new(without).ok().map(Some));
        if all[at].dtype() != &FieldDtype::Scalar(Inner::Int8) {
            let mut simple = all.clone();
            simple[at] = Field::new(all[at].name(), FieldDtype::Scalar(Inner::Int8));
            found.extend(Fieldset::new(simple).ok().map(Some));
        }
    }
    found
}

/// The calls with one argument left out, or one argument made simpler.
fn call_alternatives(call: &Call) -> Vec<Call> {
    let entry = entry_of(call);
    let given: Vec<(&str, Value)> = call
        .arguments()
        .iter()
        .map(|given| (given.parameter(), given.value().clone()))
        .collect();
    let mut found = Vec::new();
    for at in 0..given.len() {
        // A parameter that must be given is not left out: a call without it
        // is a different mistake, not a smaller case of the same one.
        let required = entry
            .parameters()
            .iter()
            .any(|parameter| parameter.name() == given[at].0 && parameter.is_needed());
        if !required {
            let mut without = given.clone();
            without.remove(at);
            found.extend(checked_call(entry, without).ok());
        }
        for value in value_alternatives(&given[at].1) {
            let mut changed = given.clone();
            changed[at].1 = value;
            found.extend(checked_call(entry, changed).ok());
        }
    }
    found
}

fn value_alternatives(value: &Value) -> Vec<Value> {
    match value {
        Value::Expression(expression) => expression_alternatives(expression)
            .into_iter()
            .map(Value::Expression)
            .collect(),
        Value::List(items) => {
            let mut found = Vec::new();
            for at in 0..items.len() {
                if items.len() > 1 {
                    let mut without = items.clone();
                    without.remove(at);
                    found.push(Value::List(without));
                }
                for item in value_alternatives(&items[at]) {
                    let mut changed = items.clone();
                    changed[at] = item;
                    found.push(Value::List(changed));
                }
            }
            found
        }
        _ => Vec::new(),
    }
}

fn expression_alternatives(expression: &Expression) -> Vec<Expression> {
    let mut found = Vec::new();
    let root = expression.root();
    let methods = expression.methods();
    if !methods.is_empty() {
        found.extend(checked_expression(root.clone(), Vec::new()).ok());
    }
    for at in 0..methods.len() {
        let mut without = methods.to_vec();
        without.remove(at);
        found.extend(checked_expression(root.clone(), without).ok());
    }
    if let dageist_engine_contract::Root::Call(call) = root {
        for changed in call_alternatives(call) {
            found.extend(
                checked_expression(
                    dageist_engine_contract::Root::Call(changed),
                    methods.to_vec(),
                )
                .ok(),
            );
        }
    }
    for at in 0..methods.len() {
        for changed in call_alternatives(&methods[at]) {
            let mut with = methods.to_vec();
            with[at] = changed;
            found.extend(checked_expression(root.clone(), with).ok());
        }
    }
    found
}
