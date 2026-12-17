//! Changing what an expression begins with, and putting methods into it, taking
//! them away, moving them and swapping them.

use crate::support::{
    call, col_call, col_then, column_argument, expression_from, fixture_engine, integer_literal,
    many, step, string_literal,
};
use dageist_catalog::allowed::{Context, Outer, Representative, ResultLength};
use dageist_editor::allowed::{After, InsertionPoint};
use dageist_editor::document::{Cause, EditProblem, checked_call, column_expression, column_root};
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{Expression, RequestContext, Root, Segment};
use serde_json::{Value as Json, json};

use super::{assert_steps, hole, inside, parameter, read, refused};

/// A step `calc` that selects the one expression `item`.
fn select(item: Json) -> Json {
    step(
        "calc",
        "LazyFrame.select",
        json!({ "exprs": many(vec![item]) }),
    )
}

/// The `Location` of the one expression of `calc`.
fn item() -> dageist_engine_contract::Location {
    inside(0, "calc", vec![parameter("exprs"), Segment::Item(0)])
}

/// The `Location` of the method `at` of the one expression of `calc`.
fn method(at: usize) -> dageist_engine_contract::Location {
    item().then(Segment::Method(at))
}

/// Where a method added after a column of integers in a select would stand.
fn after_integers() -> InsertionPoint {
    InsertionPoint::new(
        Context::step(Outer::Select),
        After::Value {
            dtype: Representative::Int64,
            result_length: ResultLength::FrameLength,
        },
    )
}

fn started_predicate() -> Json {
    expression_from(
        json!({ "hole": null }),
        vec![call("Expr.eq", json!({ "other": hole() }))],
    )
}

/// The first call and methods a condition is added as, when no part is picked.
fn started_condition() -> (Json, Vec<Json>) {
    (
        call(
            "polars.when",
            json!({ "predicates": many(vec![started_predicate()]) }),
        ),
        vec![
            call("When.then", json!({ "statement": hole() })),
            call("Then.otherwise", json!({ "statement": hole() })),
        ],
    )
}

#[test]
fn the_first_call_of_an_expression_is_changed_and_its_methods_stay() {
    let document = read(vec![select(col_then(
        "a",
        vec![call("Expr.abs", json!({}))],
    ))]);
    let edited = document
        .set_root(&item(), column_root("b").expect("b"))
        .expect("set");
    assert_steps(
        &edited,
        vec![select(col_then("b", vec![call("Expr.abs", json!({}))]))],
    );
    let input = document
        .set_root(&item(), Root::Input("holidays".to_owned()))
        .expect("set");
    assert_steps(
        &input,
        vec![select(expression_from(
            json!({ "input": "holidays" }),
            vec![call("Expr.abs", json!({}))],
        ))],
    );
    let picked_again = document.set_root(&item(), Root::Hole).expect("set");
    assert_steps(
        &picked_again,
        vec![select(expression_from(
            json!({ "hole": null }),
            vec![call("Expr.abs", json!({}))],
        ))],
    );
}

#[test]
fn starting_from_when_makes_the_condition_with_a_test_and_a_then_and_an_otherwise_to_pick() {
    let document = read(vec![select(hole())]);
    let edited = document
        .set_root_function(&item(), "polars.when")
        .expect("started");
    let (root, methods) = started_condition();
    assert_steps(&edited, vec![select(expression_from(root, methods))]);
}

#[test]
fn beginning_with_element_makes_a_first_call_with_no_arguments() {
    let document = read(vec![select(column_argument("a"))]);
    let edited = document
        .set_root_function(&item(), "polars.element")
        .expect("started");
    assert_steps(
        &edited,
        vec![select(expression_from(
            call("polars.element", json!({})),
            vec![],
        ))],
    );
}

#[test]
fn beginning_with_another_function_keeps_its_methods_and_drops_those_of_a_condition() {
    let (root, mut methods) = started_condition();
    methods.push(call("Expr.abs", json!({})));
    let document = read(vec![select(expression_from(root, methods))]);
    let edited = document
        .set_root_function(&item(), "polars.element")
        .expect("started");
    assert_steps(
        &edited,
        vec![select(expression_from(
            call("polars.element", json!({})),
            vec![call("Expr.abs", json!({}))],
        ))],
    );
}

#[test]
fn a_method_is_no_first_call_of_an_expression() {
    let error = refused(read(vec![select(hole())]).set_root_function(&item(), "Expr.abs"));
    assert!(matches!(
        error.problem(),
        EditProblem::Refused(Cause::WrongPosition {
            entry: "Expr.abs",
            ..
        })
    ));
    assert_eq!(error.location(), &item().then(Segment::Root));
}

#[test]
fn a_method_added_where_the_tables_allow_polars_default_is_given_it() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let questions = QuestionContext::new(fixture_engine(), &request);
    let document = read(vec![select(column_argument("a"))]);
    let edited = document
        .insert_method(&item(), 0, "Expr.shift", Some(&after_integers()), questions)
        .expect("added");
    // Polars shifts by one row unless it is asked otherwise.
    assert_steps(
        &edited,
        vec![select(col_then(
            "a",
            vec![call("Expr.shift", json!({ "n": integer_literal(1) }))],
        ))],
    );
}

#[test]
fn a_method_added_where_no_context_is_known_has_a_hole_for_its_argument() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let questions = QuestionContext::new(fixture_engine(), &request);
    let edited = read(vec![select(column_argument("a"))])
        .insert_method(&item(), 0, "Expr.shift", None, questions)
        .expect("added");
    assert_steps(
        &edited,
        vec![select(col_then(
            "a",
            vec![call("Expr.shift", json!({ "n": hole() }))],
        ))],
    );
}

#[test]
fn a_method_that_takes_no_argument_is_added_with_none() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let questions = QuestionContext::new(fixture_engine(), &request);
    let edited = read(vec![select(column_argument("a"))])
        .insert_method(&item(), 0, "Expr.abs", Some(&after_integers()), questions)
        .expect("added");
    assert_steps(
        &edited,
        vec![select(col_then("a", vec![call("Expr.abs", json!({}))]))],
    );
}

#[test]
fn a_method_whose_argument_may_be_left_to_polars_is_added_without_it() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let questions = QuestionContext::new(fixture_engine(), &request);
    let edited = read(vec![select(column_argument("a"))])
        .insert_method(&item(), 0, "Expr.str.strip_chars", None, questions)
        .expect("added");
    // Left out, it trims whitespace.
    assert_steps(
        &edited,
        vec![select(col_then(
            "a",
            vec![call("Expr.str.strip_chars", json!({}))],
        ))],
    );
}

#[test]
fn what_a_method_must_be_given_besides_its_argument_is_added_as_a_hole_or_is_left_out() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let questions = QuestionContext::new(fixture_engine(), &request);
    let edited = read(vec![select(column_argument("a"))])
        .insert_method(&item(), 0, "Expr.str.replace", None, questions)
        .expect("added");
    // The pattern is a literal, so there is no expression yet; what replaces a match is an
    // expression.
    assert_steps(
        &edited,
        vec![select(col_then(
            "a",
            vec![call("Expr.str.replace", json!({ "value": hole() }))],
        ))],
    );
}

#[test]
fn a_method_is_put_in_the_middle_of_an_expression() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let questions = QuestionContext::new(fixture_engine(), &request);
    let document = read(vec![select(col_then(
        "a",
        vec![call("Expr.abs", json!({})), call("Expr.is_null", json!({}))],
    ))]);
    let edited = document
        .insert_method(&item(), 1, "Expr.shift", None, questions)
        .expect("added");
    assert_steps(
        &edited,
        vec![select(col_then(
            "a",
            vec![
                call("Expr.abs", json!({})),
                call("Expr.shift", json!({ "n": hole() })),
                call("Expr.is_null", json!({})),
            ],
        ))],
    );
}

#[test]
fn swapping_a_comparison_keeps_what_it_compares_with() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let questions = QuestionContext::new(fixture_engine(), &request);
    let compare = |entry: &str, other: Json| {
        step(
            "calc",
            "LazyFrame.filter",
            json!({ "predicates": many(vec![col_then("a", vec![call(entry, json!({ "other": other }))])]) }),
        )
    };
    let location = inside(
        0,
        "calc",
        vec![
            parameter("predicates"),
            Segment::Item(0),
            Segment::Method(0),
        ],
    );
    let document = read(vec![compare("Expr.gt", integer_literal(3))]);
    let edited = document
        .swap_method(&location, "Expr.le", None, questions)
        .expect("swapped");
    assert_steps(&edited, vec![compare("Expr.le", integer_literal(3))]);
    // A comparison with no value picked to compare with is added again.
    let unpicked = read(vec![compare("Expr.gt", hole())])
        .swap_method(&location, "Expr.lt", None, questions)
        .expect("swapped");
    assert_steps(&unpicked, vec![compare("Expr.lt", hole())]);
}

#[test]
fn swapping_a_method_keeps_the_options_the_new_method_has_too() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let questions = QuestionContext::new(fixture_engine(), &request);
    let replacing = |entry: &str, extra: Json| {
        let mut arguments = json!({
            "pattern": { "pattern": "x" },
            "value": string_literal("y"),
            "literal": { "boolean": true },
        });
        for (name, value) in extra.as_object().expect("an object") {
            arguments[name] = value.clone();
        }
        select(col_then("a", vec![call(entry, arguments)]))
    };
    let document = read(vec![replacing(
        "Expr.str.replace",
        json!({ "n": { "integer": 2 } }),
    )]);
    let edited = document
        .swap_method(&method(0), "Expr.str.replace_all", None, questions)
        .expect("swapped");
    // `n` is not a parameter of `replace_all`, so it goes; the others stay.
    assert_steps(&edited, vec![replacing("Expr.str.replace_all", json!({}))]);
}

#[test]
fn a_method_is_taken_away_and_moved() {
    let document = read(vec![select(col_then(
        "a",
        vec![
            call("Expr.abs", json!({})),
            call("Expr.is_null", json!({})),
            call("Expr.shift", json!({ "n": integer_literal(2) })),
        ],
    ))]);
    let removed = document.remove_method(&method(1)).expect("removed");
    assert_steps(
        &removed,
        vec![select(col_then(
            "a",
            vec![
                call("Expr.abs", json!({})),
                call("Expr.shift", json!({ "n": integer_literal(2) })),
            ],
        ))],
    );
    let moved = document.move_method(&method(2), 0).expect("moved");
    assert_steps(
        &moved,
        vec![select(col_then(
            "a",
            vec![
                call("Expr.shift", json!({ "n": integer_literal(2) })),
                call("Expr.abs", json!({})),
                call("Expr.is_null", json!({})),
            ],
        ))],
    );
}

#[test]
fn a_method_of_a_condition_that_would_be_out_of_order_is_refused_where_it_would_be() {
    let (root, methods) = started_condition();
    let document = read(vec![select(expression_from(root, methods))]);
    let error = refused(document.remove_method(&method(0)));
    assert!(matches!(
        error.problem(),
        EditProblem::Refused(Cause::OutOfOrder {
            entry: "Then.otherwise",
            ..
        })
    ));
    assert_eq!(error.location(), &method(0));
}

#[test]
fn a_method_cannot_come_before_the_then_of_a_condition_it_follows() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let questions = QuestionContext::new(fixture_engine(), &request);
    let (root, methods) = started_condition();
    let document = read(vec![select(expression_from(root, methods))]);
    let error = refused(document.insert_method(&item(), 0, "Expr.abs", None, questions));
    assert!(matches!(
        error.problem(),
        EditProblem::Refused(Cause::OutOfOrder {
            entry: "Expr.abs",
            ..
        })
    ));
}

#[test]
fn a_hole_that_is_set_to_a_function_call_that_cannot_begin_an_expression_is_refused() {
    let document = read(vec![select(hole())]);
    let call_of_abs =
        checked_call(dageist_catalog::entry("Expr.abs").expect("abs"), []).expect("a call");
    let error = refused(document.set_root(&item(), Root::Call(call_of_abs)));
    assert!(matches!(
        error.problem(),
        EditProblem::Refused(Cause::WrongPosition {
            entry: "Expr.abs",
            ..
        })
    ));
    assert_eq!(error.location(), &item().then(Segment::Root));
}

#[test]
fn the_column_a_test_reads_is_the_first_call_of_its_expression() {
    let document = read(vec![step(
        "calc",
        "LazyFrame.filter",
        json!({ "predicates": many(vec![started_predicate()]) }),
    )]);
    let edited = document
        .set_root(
            &inside(0, "calc", vec![parameter("predicates"), Segment::Item(0)]),
            column_root("a").expect("a"),
        )
        .expect("set");
    assert_steps(
        &edited,
        vec![step(
            "calc",
            "LazyFrame.filter",
            json!({ "predicates": many(vec![expression_from(
                col_call("a"),
                vec![call("Expr.eq", json!({ "other": hole() }))],
            )]) }),
        )],
    );
}

#[test]
fn swapping_a_method_carries_the_argument_into_the_shape_the_new_method_holds() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let questions = QuestionContext::new(fixture_engine(), &request);
    let shifted = read(vec![select(col_then(
        "a",
        vec![call("Expr.shift", json!({ "n": integer_literal(2) }))],
    ))]);
    // `over` takes a list of expressions, so the one expression becomes a list of one.
    let over = shifted
        .swap_method(&method(0), "Expr.over", None, questions)
        .expect("swapped");
    assert_steps(
        &over,
        vec![select(col_then(
            "a",
            vec![call(
                "Expr.over",
                json!({ "partition_by": many(vec![integer_literal(2)]) }),
            )],
        ))],
    );
    // And the first of a list becomes the one expression of a method that takes one.
    let back = over
        .swap_method(&method(0), "Expr.shift", None, questions)
        .expect("swapped");
    assert_steps(
        &back,
        vec![select(col_then(
            "a",
            vec![call("Expr.shift", json!({ "n": integer_literal(2) }))],
        ))],
    );
}

#[test]
fn the_first_call_that_reads_a_column_is_the_first_call_of_the_expression_that_reads_it() {
    let root = column_root("a").expect("a");
    assert_eq!(column_expression("a").expect("a").root(), &root);
    // Both take the name as a string, owned or borrowed, as `Expression::input` does.
    assert_eq!(
        column_expression(String::from("a")).expect("a"),
        column_expression("a").expect("a")
    );
    assert_eq!(Expression::input(String::from("t")), Expression::input("t"));
}

#[test]
fn swapping_a_method_in_the_context_the_tables_say_gives_the_new_method_polars_default() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let questions = QuestionContext::new(fixture_engine(), &request);
    let document = read(vec![select(col_then(
        "a",
        vec![call("Expr.abs", json!({}))],
    ))]);
    // No argument is carried from a method that takes no argument, so the new one is set as one
    // added there does: `shift` shifts by one row unless it is asked otherwise.
    let edited = document
        .swap_method(&method(0), "Expr.shift", Some(&after_integers()), questions)
        .expect("swapped");
    assert_steps(
        &edited,
        vec![select(col_then(
            "a",
            vec![call("Expr.shift", json!({ "n": integer_literal(1) }))],
        ))],
    );
    // Where no context is known of the position, the argument is a hole.
    let unknown = document
        .swap_method(&method(0), "Expr.shift", None, questions)
        .expect("swapped");
    assert_steps(
        &unknown,
        vec![select(col_then(
            "a",
            vec![call("Expr.shift", json!({ "n": hole() }))],
        ))],
    );
}

/// The `Location` of the first call of the one expression of `calc`.
fn root() -> dageist_engine_contract::Location {
    item().then(Segment::Root)
}

#[test]
fn wrapping_an_expression_makes_it_the_first_value_and_the_methods_after_it_follow() {
    let document = read(vec![select(col_then(
        "a",
        vec![
            call("Expr.abs", json!({})),
            call("Expr.is_null", json!({})),
            call("Expr.not_", json!({})),
        ],
    ))]);
    let edited = document
        .wrap_expression(&method(1), "polars.coalesce")
        .expect("wrapped");
    // The expression up to and including `is_null` is the first value; `not_` stays after the
    // function.
    assert_steps(
        &edited,
        vec![select(expression_from(
            call(
                "polars.coalesce",
                json!({ "exprs": col_then(
                    "a",
                    vec![call("Expr.abs", json!({})), call("Expr.is_null", json!({}))],
                ) }),
            ),
            vec![call("Expr.not_", json!({}))],
        ))],
    );
}

#[test]
fn wrapping_the_first_call_makes_the_first_call_alone_the_first_value() {
    let document = read(vec![select(col_then(
        "a",
        vec![call("Expr.abs", json!({}))],
    ))]);
    let edited = document
        .wrap_expression(&root(), "polars.coalesce")
        .expect("wrapped");
    assert_steps(
        &edited,
        vec![select(expression_from(
            call("polars.coalesce", json!({ "exprs": column_argument("a") })),
            vec![call("Expr.abs", json!({}))],
        ))],
    );
}

#[test]
fn wrapping_an_expression_in_a_function_that_takes_only_a_list_makes_it_the_one_item_of_the_list() {
    let document = read(vec![select(col_then(
        "a",
        vec![call("Expr.is_null", json!({}))],
    ))]);
    let edited = document
        .wrap_expression(&method(0), "polars.all_horizontal")
        .expect("wrapped");
    assert_steps(
        &edited,
        vec![select(expression_from(
            call(
                "polars.all_horizontal",
                json!({ "exprs": many(vec![col_then(
                    "a",
                    vec![call("Expr.is_null", json!({}))],
                )]) }),
            ),
            vec![],
        ))],
    );
}

#[test]
fn wrapping_an_expression_in_a_function_of_named_parts_puts_it_in_the_first_and_leaves_holes() {
    let document = read(vec![select(col_then(
        "a",
        vec![call("Expr.abs", json!({}))],
    ))]);
    let date = document
        .wrap_expression(&method(0), "polars.date")
        .expect("date");
    assert_steps(
        &date,
        vec![select(expression_from(
            call(
                "polars.date",
                json!({
                    "year": col_then("a", vec![call("Expr.abs", json!({}))]),
                    "month": hole(),
                    "day": hole(),
                }),
            ),
            vec![],
        ))],
    );
    // The part that takes the expression is the first the function takes, and the options it has
    // stay as Polars has them, not given.
    let epoch = document
        .wrap_expression(&method(0), "polars.from_epoch")
        .expect("from_epoch");
    assert_steps(
        &epoch,
        vec![select(expression_from(
            call(
                "polars.from_epoch",
                json!({ "column": col_then("a", vec![call("Expr.abs", json!({}))]) }),
            ),
            vec![],
        ))],
    );
}

#[test]
fn wrapping_an_expression_in_when_makes_it_the_test_and_leaves_then_and_otherwise_to_pick() {
    let document = read(vec![select(col_then(
        "a",
        vec![
            call("Expr.is_null", json!({})),
            call("Expr.not_", json!({})),
        ],
    ))]);
    let edited = document
        .wrap_expression(&method(0), "polars.when")
        .expect("when");
    assert_steps(
        &edited,
        vec![select(expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![col_then(
                    "a",
                    vec![call("Expr.is_null", json!({}))],
                )]) }),
            ),
            vec![
                call("When.then", json!({ "statement": hole() })),
                call("Then.otherwise", json!({ "statement": hole() })),
                call("Expr.not_", json!({})),
            ],
        ))],
    );
}

#[test]
fn an_expression_inside_a_part_is_wrapped_and_the_wrapped_expression_wraps_again() {
    let inner = col_then("a", vec![call("Expr.abs", json!({}))]);
    let document = read(vec![select(expression_from(
        call("polars.coalesce", json!({ "exprs": inner })),
        vec![],
    ))]);
    // The first value of the `coalesce`, which is an expression of its own.
    let first = item().then(Segment::Root).then(parameter("exprs"));
    let edited = document
        .wrap_expression(&first.clone().then(Segment::Method(0)), "polars.from_epoch")
        .expect("wrapped inside the part");
    let epoch = expression_from(
        call(
            "polars.from_epoch",
            json!({ "column": col_then("a", vec![call("Expr.abs", json!({}))]) }),
        ),
        vec![],
    );
    assert_steps(
        &edited,
        vec![select(expression_from(
            call("polars.coalesce", json!({ "exprs": epoch.clone() })),
            vec![],
        ))],
    );
    // Wrapping the whole expression of the step again puts the `coalesce` inside another.
    let again = edited
        .wrap_expression(&root(), "polars.concat_str")
        .expect("wrapped again");
    assert_steps(
        &again,
        vec![select(expression_from(
            call(
                "polars.concat_str",
                json!({ "exprs": expression_from(
                    call("polars.coalesce", json!({ "exprs": epoch })),
                    vec![],
                ) }),
            ),
            vec![],
        ))],
    );
}

#[test]
fn a_function_that_takes_no_expression_cannot_wrap_an_expression() {
    let document = read(vec![select(col_then(
        "a",
        vec![call("Expr.abs", json!({}))],
    ))]);
    let error = refused(document.wrap_expression(&method(0), "polars.col"));
    assert!(matches!(
        error.problem(),
        EditProblem::TakesNoExpression {
            entry: "polars.col"
        }
    ));
    assert_eq!(error.location(), &method(0));
}

#[test]
fn a_method_is_no_function_to_wrap_an_expression_in() {
    let document = read(vec![select(column_argument("a"))]);
    let error = refused(document.wrap_expression(&root(), "Expr.abs"));
    assert!(matches!(
        error.problem(),
        EditProblem::Refused(Cause::WrongPosition {
            entry: "Expr.abs",
            ..
        })
    ));
    assert_eq!(error.location(), &root());
    let unknown = refused(document.wrap_expression(&root(), "polars.nothing"));
    assert!(matches!(unknown.problem(), EditProblem::UnknownEntry(_)));
}

#[test]
fn only_a_method_or_a_first_call_is_wrapped_and_a_method_that_is_not_there_is_no_part() {
    let document = read(vec![select(col_then(
        "a",
        vec![call("Expr.abs", json!({}))],
    ))]);
    let error = refused(document.wrap_expression(&item(), "polars.coalesce"));
    assert!(matches!(error.problem(), EditProblem::WrongLocation { .. }));
    let past = refused(document.wrap_expression(&method(3), "polars.coalesce"));
    assert!(matches!(past.problem(), EditProblem::Nothing));
    assert_eq!(past.location(), &method(3));
}

#[test]
fn a_condition_without_its_otherwise_is_no_expression_to_wrap() {
    let (root_call, methods) = started_condition();
    let document = read(vec![select(expression_from(root_call, methods))]);
    // The `then` alone leaves the condition without its `otherwise`.
    let error = refused(document.wrap_expression(&method(0), "polars.coalesce"));
    assert!(matches!(error.problem(), EditProblem::Refused(_)));
    // The whole condition is an expression, and wraps.
    let whole = document
        .wrap_expression(&method(1), "polars.coalesce")
        .expect("wrapped");
    assert!(whole.write().contains("polars.coalesce"));
}
