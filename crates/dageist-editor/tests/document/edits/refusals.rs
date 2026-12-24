//! What an edit refuses, and where it says so.

use crate::support::{fixture_engine, many, step};
use dageist_editor::allowed::Literal;
use dageist_editor::catalog::StepFrame;
use dageist_editor::document::{
    Cause, Document, EditProblem, Thing, ValueKind, Wanted, checked_call, checked_expression,
    column_expression, column_root, literal_expression,
};
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{Expression, RequestContext, Segment, TimeZonePolicy, Value};
use serde_json::json;

use super::{inside, parameter, read, refused, select, step_at};

fn document() -> Document {
    read(vec![
        select("first", &["a", "b"]),
        step(
            "second",
            "LazyFrame.drop",
            json!({ "columns": many(vec![json!({ "columns": ["a"] })]) }),
        ),
        step(
            "third",
            "LazyFrame.join",
            json!({ "other": { "table": "t" }, "how": { "choice": "left" } }),
        ),
    ])
}

/// Asserts that `result` is refused for `problem` at `location`.
fn assert_refused(
    result: Result<Document, dageist_editor::document::EditError>,
    location: &dageist_engine_contract::Location,
    problem: impl Fn(&EditProblem) -> bool,
) {
    let error = refused(result);
    assert!(problem(error.problem()), "{error}: {:?}", error.problem());
    assert_eq!(error.location(), location, "{error}");
}

#[test]
fn a_step_that_the_document_does_not_have_is_refused() {
    let document = document();
    let absent = inside(7, "first", vec![parameter("columns")]);
    assert_refused(
        document.remove_step(&step_at(7, "first")),
        &step_at(7, "first"),
        |problem| matches!(problem, EditProblem::NoStep { steps: 3 }),
    );
    assert_refused(
        document.set_argument(&absent, Value::Integer(1)),
        &absent,
        |problem| matches!(problem, EditProblem::NoStep { steps: 3 }),
    );
}

#[test]
fn a_location_made_for_another_document_is_refused_and_names_the_step_that_is_there() {
    let document = document();
    // The step at that number is `second`, so the `Location` is out of date.
    assert_refused(
        document.remove_step(&step_at(1, "first")),
        &step_at(1, "first"),
        |problem| matches!(problem, EditProblem::StepChanged { found } if found.as_str() == "second"),
    );
}

#[test]
fn a_location_with_no_part_at_its_end_is_refused_at_the_segment_that_has_none() {
    let document = document();
    let past = inside(1, "second", vec![parameter("columns"), Segment::Item(4)]);
    assert_refused(
        document.set_argument(&past, Value::Columns(vec!["x".to_owned()])),
        &past,
        |problem| matches!(problem, EditProblem::Absent),
    );
    assert_refused(document.remove_item(&past), &past, |problem| {
        matches!(problem, EditProblem::Absent)
    });
    let not_given = inside(2, "third", vec![parameter("validate")]);
    assert_refused(document.clear_argument(&not_given), &not_given, |problem| {
        matches!(problem, EditProblem::Absent)
    });
    // The way stops at the first segment that has no part there.
    let deeper = inside(2, "third", vec![parameter("validate"), Segment::Item(0)]);
    assert_refused(
        document.set_argument(&deeper, Value::Integer(1)),
        &not_given,
        |problem| matches!(problem, EditProblem::Absent),
    );
}

#[test]
fn a_segment_that_what_is_there_does_not_have_is_refused_and_says_what_is_there() {
    let document = document();
    let item_of_a_choice = inside(2, "third", vec![parameter("how"), Segment::Item(0)]);
    assert_refused(
        document.set_argument(&item_of_a_choice, Value::Integer(1)),
        &item_of_a_choice,
        |problem| {
            matches!(
                problem,
                EditProblem::DoesNotFit {
                    found: Thing::Value(ValueKind::Choice)
                }
            )
        },
    );
    let method_of_a_choice = inside(
        2,
        "third",
        vec![parameter("how"), Segment::Method(0), parameter("n")],
    );
    assert_refused(
        document.clear_argument(&method_of_a_choice),
        &inside(2, "third", vec![parameter("how"), Segment::Method(0)]),
        |problem| {
            matches!(
                problem,
                EditProblem::DoesNotFit {
                    found: Thing::Value(ValueKind::Choice)
                }
            )
        },
    );
}

#[test]
fn a_location_that_names_another_type_of_part_than_the_edit_needs_is_refused() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let questions = QuestionContext::new(fixture_engine(), &request);
    let document = document();
    // An argument cannot be set at the root of an expression, which is no argument.
    let root = inside(
        0,
        "first",
        vec![parameter("exprs"), Segment::Item(0), Segment::Root],
    );
    assert_refused(
        document.set_argument(&root, Value::Integer(1)),
        &root,
        |problem| matches!(problem, EditProblem::WrongLocation { .. }),
    );
    // A step is no argument, and no method.
    assert_refused(
        document.clear_argument(&step_at(0, "first")),
        &step_at(0, "first"),
        |problem| matches!(problem, EditProblem::WrongLocation { .. }),
    );
    assert_refused(
        document.remove_method(&step_at(0, "first")),
        &step_at(0, "first"),
        |problem| matches!(problem, EditProblem::WrongLocation { .. }),
    );
    // A choice holds no expression to put a method in.
    let how = inside(2, "third", vec![parameter("how")]);
    assert_refused(
        document.insert_method(&how, 0, "Expr.abs", None, questions),
        &how,
        |problem| {
            matches!(
                problem,
                EditProblem::WrongLocation {
                    found: Thing::Value(ValueKind::Choice),
                    ..
                }
            )
        },
    );
    // An item of an argument that is no list.
    assert_refused(
        document.insert_item(&how, 0, Value::Integer(1)),
        &how,
        |problem| {
            matches!(
                problem,
                EditProblem::WrongLocation {
                    needs: Wanted::List,
                    ..
                }
            )
        },
    );
}

#[test]
fn a_position_out_of_bounds_is_refused_for_the_list_it_was_asked_in() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let questions = QuestionContext::new(fixture_engine(), &request);
    let document = document();
    let columns = inside(1, "second", vec![parameter("columns")]);
    assert_refused(
        document.insert_item(&columns, 5, Value::Columns(vec!["x".to_owned()])),
        &columns,
        |problem| {
            matches!(
                problem,
                EditProblem::OutOfBounds {
                    index: 5,
                    length: 1
                }
            )
        },
    );
    assert_refused(
        document.move_step(&step_at(0, "first"), 3),
        &step_at(0, "first"),
        |problem| {
            matches!(
                problem,
                EditProblem::OutOfBounds {
                    index: 3,
                    length: 3
                }
            )
        },
    );
    let expression = inside(0, "first", vec![parameter("exprs"), Segment::Item(0)]);
    assert_refused(
        document.insert_method(&expression, 2, "Expr.abs", None, questions),
        &expression,
        |problem| {
            matches!(
                problem,
                EditProblem::OutOfBounds {
                    index: 2,
                    length: 0
                }
            )
        },
    );
    let frame = StepFrame {
        schema: None,
        columns: &[],
        tables: &[],
    };
    assert_refused(
        document.add_step(4, "LazyFrame.head", &frame),
        &dageist_engine_contract::Location::default(),
        |problem| {
            matches!(
                problem,
                EditProblem::OutOfBounds {
                    index: 4,
                    length: 3
                }
            )
        },
    );
}

#[test]
fn an_entry_the_catalogue_lacks_is_refused_where_the_edit_names_it() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let questions = QuestionContext::new(fixture_engine(), &request);
    let document = document();
    let expression = inside(0, "first", vec![parameter("exprs"), Segment::Item(0)]);
    assert_refused(
        document.insert_method(&expression, 0, "Expr.levitate", None, questions),
        &expression,
        |problem| matches!(problem, EditProblem::UnknownEntry(id) if id == "Expr.levitate"),
    );
    assert_refused(
        document.swap_method(
            &expression.clone().then(Segment::Method(0)),
            "Expr.levitate",
            None,
            questions,
        ),
        &expression.then(Segment::Method(0)),
        |problem| matches!(problem, EditProblem::UnknownEntry(_)),
    );
    let frame = StepFrame {
        schema: None,
        columns: &[],
        tables: &[],
    };
    assert_refused(
        document.swap_step(&step_at(0, "first"), "LazyFrame.levitate", &frame),
        &step_at(0, "first"),
        |problem| matches!(problem, EditProblem::UnknownEntry(_)),
    );
}

#[test]
fn an_argument_the_entry_does_not_take_is_refused_by_the_model_at_its_parameter() {
    let document = document();
    let colour = inside(1, "second", vec![parameter("colour")]);
    assert_refused(
        document.set_argument(&colour, Value::Integer(1)),
        &colour,
        |problem| {
            matches!(
                problem,
                EditProblem::Refused(Cause::Arguments(
                    dageist_engine_contract::BuildError::UnknownParameter { .. }
                ))
            )
        },
    );
}

#[test]
fn a_step_nested_deeper_than_a_document_may_be_written_is_refused_at_the_step() {
    let document = document();
    // Each shift holds the expression before it as its argument, which opens more arrays and
    // objects.
    let mut deep = column_expression("a").expect("a");
    for _ in 0..70 {
        let shift = checked_call(
            dageist_catalog::entry("Expr.shift").expect("shift"),
            [("n", Value::Expression(deep.clone()))],
        )
        .expect("a call");
        deep =
            checked_expression(column_root("a").expect("a"), vec![shift]).expect("an expression");
    }
    let item = inside(0, "first", vec![parameter("exprs"), Segment::Item(0)]);
    assert_refused(
        document.set_argument(&item, Value::Expression(deep)),
        &step_at(0, "first"),
        |problem| matches!(problem, EditProblem::Refused(Cause::TooDeep)),
    );
}

#[test]
fn a_float_that_is_not_finite_cannot_make_a_literal() {
    let refusal = literal_expression(&Literal::Float(f64::INFINITY)).expect_err("refused");
    assert!(matches!(refusal.cause(), Cause::NotFinite));
}

#[test]
fn what_an_expression_is_made_of_one_word_reads_back_as_itself() {
    // The one-word expressions an edit puts into a document, each in a call that holds one.
    let words: Vec<Expression> = vec![
        Expression::hole(),
        Expression::input("holidays"),
        column_expression("a").expect("a"),
        literal_expression(&Literal::Integer(3)).expect("3"),
        literal_expression(&Literal::String("x".to_owned())).expect("x"),
        literal_expression(&Literal::Float(2.5)).expect("2.5"),
    ];
    for word in words {
        let edited = read(vec![select("one", &["a"])])
            .set_argument(
                &inside(0, "one", vec![parameter("exprs"), Segment::Item(0)]),
                Value::Expression(word.clone()),
            )
            .expect("set");
        let again = Document::read(&edited.write(), TimeZonePolicy::Validate).expect("reads");
        assert_eq!(again, edited);
        assert_eq!(
            again.steps()[0].call().argument("exprs"),
            Some(&Value::List(vec![Value::Expression(word)]))
        );
    }
}

fn sort_by_two_keys() -> Document {
    read(vec![step(
        "order",
        "LazyFrame.sort",
        json!({ "by": many(vec![crate::support::column_argument("a"), crate::support::column_argument("b")]) }),
    )])
}

#[test]
fn a_per_key_value_is_refused_for_a_parameter_that_holds_none_for_each_key() {
    let document = sort_by_two_keys();
    // `maintain_order` is one Boolean for the whole sort.
    assert_refused(
        document.set_for_item(
            &step_at(0, "order"),
            "maintain_order",
            0,
            Value::Boolean(Some(true)),
        ),
        &inside(0, "order", vec![parameter("maintain_order")]),
        |problem| matches!(problem, EditProblem::NotPerItem),
    );
}

#[test]
fn a_per_key_value_is_refused_for_a_key_the_sort_does_not_have() {
    let document = sort_by_two_keys();
    assert_refused(
        document.set_for_item(
            &step_at(0, "order"),
            "descending",
            5,
            Value::Boolean(Some(true)),
        ),
        &inside(0, "order", vec![parameter("descending")]),
        |problem| {
            matches!(
                problem,
                EditProblem::OutOfBounds {
                    index: 5,
                    length: 2
                }
            )
        },
    );
}

#[test]
fn a_per_key_value_is_refused_for_a_parameter_the_entry_does_not_have() {
    let document = sort_by_two_keys();
    assert_refused(
        document.set_for_item(
            &step_at(0, "order"),
            "colour",
            0,
            Value::Boolean(Some(true)),
        ),
        &inside(0, "order", vec![parameter("colour")]),
        |problem| {
            matches!(
                problem,
                EditProblem::Refused(Cause::Arguments(
                    dageist_engine_contract::BuildError::UnknownParameter { .. }
                ))
            )
        },
    );
}

#[test]
fn a_method_is_not_moved_beyond_the_last_and_an_entry_is_not_put_out_of_bounds() {
    let document = read(vec![
        step(
            "calc",
            "LazyFrame.select",
            json!({ "exprs": many(vec![crate::support::col_then(
                "a",
                vec![
                    crate::support::call("Expr.abs", json!({})),
                    crate::support::call("Expr.is_null", json!({})),
                ],
            )]) }),
        ),
        step(
            "renamed",
            "LazyFrame.rename",
            json!({ "mapping": { "pairs": [[{ "columns": ["a"] }, { "string": "x" }]] } }),
        ),
    ]);
    let expression = inside(0, "calc", vec![parameter("exprs"), Segment::Item(0)]);
    assert_refused(
        document.move_method(&expression.clone().then(Segment::Method(0)), 2),
        &expression,
        |problem| {
            matches!(
                problem,
                EditProblem::OutOfBounds {
                    index: 2,
                    length: 2
                }
            )
        },
    );
    let mapping = inside(1, "renamed", vec![parameter("mapping")]);
    assert_refused(
        document.insert_pair(
            &mapping,
            2,
            Value::Columns(vec!["b".to_owned()]),
            Value::String("y".to_owned()),
        ),
        &mapping,
        |problem| {
            matches!(
                problem,
                EditProblem::OutOfBounds {
                    index: 2,
                    length: 1
                }
            )
        },
    );
}

#[test]
fn a_refusal_of_a_location_with_the_largest_index_can_be_shown() {
    let document = document();
    // Each segment that counts from one when it is shown, at the largest index there is.
    let list = Thing::Value(ValueKind::List);
    let ways = [
        (Segment::Item(usize::MAX), EditProblem::Absent),
        (
            Segment::Key(usize::MAX),
            EditProblem::DoesNotFit { found: list },
        ),
        (
            Segment::Value(usize::MAX),
            EditProblem::DoesNotFit { found: list },
        ),
        (
            Segment::Method(usize::MAX),
            EditProblem::WrongLocation {
                needs: Wanted::Argument,
                found: Thing::Method,
            },
        ),
    ];
    for (way, expected) in ways {
        let location = inside(1, "second", vec![parameter("columns"), way]);
        let error = refused(document.set_argument(&location, Value::Integer(1)));
        assert_eq!(
            std::mem::discriminant(error.problem()),
            std::mem::discriminant(&expected),
            "{error}"
        );
        assert!(!error.to_string().is_empty(), "{error:?}");
    }
    let item = inside(
        1,
        "second",
        vec![parameter("columns"), Segment::Item(usize::MAX)],
    );
    let error = refused(document.remove_item(&item));
    assert!(matches!(error.problem(), EditProblem::Absent));
    assert!(error.to_string().contains("item"), "{error}");
    // A step number that no document has, with no identifier to show it by.
    let error = refused(
        document.remove_step(&dageist_engine_contract::Location::of_step(
            usize::MAX,
            None,
        )),
    );
    assert!(matches!(error.problem(), EditProblem::NoStep { steps: 3 }));
    assert!(error.to_string().contains("step number"), "{error}");
}

#[test]
fn a_location_with_no_identifier_is_checked_against_the_step_number_alone() {
    // The documentation says so: such a `Location` names whichever step is at its number.
    let document = document();
    let edited = document
        .remove_step(&dageist_engine_contract::Location::of_step(1, None))
        .expect("removed");
    let ids: Vec<&str> = edited
        .steps()
        .iter()
        .map(|step| step.id().as_str())
        .collect();
    assert_eq!(ids, ["first", "third"]);
}

#[test]
fn a_location_made_for_a_step_that_was_taken_away_names_a_new_step_that_has_its_identifier() {
    // The documentation says so: a name is free again once its step is gone, so the identifier
    // check passes for a `Location` made for the step before, and a host keeps a revision of the
    // document to tell the two documents apart.
    let columns = vec!["a".to_owned()];
    let frame = StepFrame {
        schema: None,
        columns: &columns,
        tables: &[],
    };
    let sorted = read(vec![step(
        "sort",
        "LazyFrame.sort",
        json!({ "by": many(vec![crate::support::column_argument("a")]), "descending": { "boolean": true } }),
    )]);
    let old_location = inside(0, "sort", vec![parameter("descending")]);
    let again = sorted
        .remove_step(&step_at(0, "sort"))
        .and_then(|empty| empty.add_step(0, "LazyFrame.sort", &frame))
        .expect("a sort again");
    // The new step has the identifier the old one had.
    assert_eq!(again.steps()[0].id().as_str(), "sort");
    assert_ne!(again.steps()[0], sorted.steps()[0]);
    // The `Location` for the old step is not refused: it clears an argument the new step does not
    // have.
    let error = refused(again.clear_argument(&old_location));
    assert!(matches!(error.problem(), EditProblem::Absent));
    // ... and it edits the new step where the way leads somewhere in it.
    let edited = again
        .set_argument(&old_location, Value::Boolean(Some(false)))
        .expect("set");
    assert_eq!(edited.steps()[0].id().as_str(), "sort");
    assert_eq!(
        edited.steps()[0].call().argument("descending"),
        Some(&Value::Boolean(Some(false)))
    );
}
