//! One expression written in the text form: on one line, as the document it stands in writes it.
//!
//! The expected strings are written by hand from the form the crate documents, and the timing
//! corpus's expressions are held to what [`write`] gives of the whole document.

use dageist_editor::document::Document;
use dageist_engine_contract::{Call, Expression, Location, Segment, Start, TimeZonePolicy, Value};
use dageist_text::{write, write_expression};

use dageist_test_support::corpus::timing_steps;

/// Every expression `value` holds, itself and those inside its calls, each with its `Location`.
fn expressions_in<'a>(
    value: &'a Value,
    location: &Location,
    found: &mut Vec<(&'a Expression, Location)>,
) {
    let under = |segment| location.clone().then(segment);
    match value {
        Value::Expression(expression) => {
            found.push((expression, location.clone()));
            if let Start::Call(call) = expression.start() {
                expressions_of_call(call, &under(Segment::Start), found);
            }
            for (index, method) in expression.methods().iter().enumerate() {
                expressions_of_call(method, &under(Segment::Method(index)), found);
            }
        }
        Value::Many(items) => {
            for (index, item) in items.iter().enumerate() {
                expressions_in(item, &under(Segment::Item(index)), found);
            }
        }
        Value::Pairs(pairs) => {
            for (index, (key, held)) in pairs.iter().enumerate() {
                expressions_in(key, &under(Segment::Key(index)), found);
                expressions_in(held, &under(Segment::Value(index)), found);
            }
        }
        _ => {}
    }
}

fn expressions_of_call<'a>(
    call: &'a Call,
    location: &Location,
    found: &mut Vec<(&'a Expression, Location)>,
) {
    for given in call.arguments() {
        let at = location
            .clone()
            .then(Segment::Parameter(given.parameter().to_owned()));
        expressions_in(given.value(), &at, found);
    }
}

/// The string without the layout [`write`] gives it: no white space, and no comma before a closing
/// bracket, which an item written to a line of its own is given.
fn unlaid(text: &str) -> String {
    let mut bare: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    for close in [")", "]", "}"] {
        bare = bare.replace(&format!(",{close}"), close);
    }
    bare
}

#[test]
fn each_expression_of_the_timing_corpus_is_written_as_its_document_writes_it() {
    let document =
        Document::read(timing_steps(), TimeZonePolicy::Validate).expect("the corpus's steps");
    let whole = unlaid(&write(&document).expect("the corpus is written"));
    let mut found = Vec::new();
    for (index, step) in document.steps().iter().enumerate() {
        let location = Location::of_step(index, Some(step.id().clone()));
        expressions_of_call(step.call(), &location, &mut found);
        for (at, method) in step.methods().iter().enumerate() {
            expressions_of_call(
                method,
                &location.clone().then(Segment::Method(at)),
                &mut found,
            );
        }
    }
    assert!(found.len() > 20, "{} expressions", found.len());
    let mut longer = 0;
    for (expression, location) in found {
        let line = write_expression(expression, &location).expect("written");
        assert!(!line.contains('\n'), "{line}");
        assert!(whole.contains(&unlaid(&line)), "{location}: {line}");
        // The document breaks such an expression across lines, and it is still one line here.
        if line.chars().count() > dageist_syntax::WIDTH {
            longer += 1;
        }
    }
    assert!(
        longer > 0,
        "no expression of the corpus is longer than a line"
    );
}

#[test]
fn a_column_is_written_as_pl_col_of_its_name() {
    let document = Document::read(timing_steps(), TimeZonePolicy::Validate).expect("the steps");
    let sort = &document.steps()[0];
    let Some(Value::Many(by)) = sort.call().arguments().first().map(|given| given.value()) else {
        panic!("the corpus sorts by a list");
    };
    let Value::Expression(first) = &by[0] else {
        panic!("the corpus sorts by expressions");
    };
    let location = Location::of_step(0, Some(sort.id().clone()));
    assert_eq!(
        write_expression(first, &location).expect("written"),
        "pl.col(\"document_id\")"
    );
}
