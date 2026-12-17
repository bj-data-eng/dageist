//! Making groups of a condition's tests, taking them apart and changing what a group is, and
//! adding the further cases of a `when` and taking them away.

use crate::support::{call, col_call, col_then, expression_from, integer_literal, many, step};
use dageist_editor::document::EditProblem;
use dageist_engine_contract::Segment;
use serde_json::{Value as Json, json};

use super::{assert_steps, hole, inside, parameter, read, refused};

const ANY: &str = "polars.any_horizontal";
const ALL: &str = "polars.all_horizontal";

/// A filter `kept` of `tests`.
fn filter(tests: Vec<Json>) -> Json {
    step(
        "kept",
        "LazyFrame.filter",
        json!({ "predicates": many(tests) }),
    )
}

/// The `Location` of the filter's list of tests.
fn predicates() -> dageist_engine_contract::Location {
    inside(0, "kept", vec![parameter("predicates")])
}

/// The `Location` of the `at`th test of the filter.
fn predicate_at(at: usize) -> dageist_engine_contract::Location {
    inside(0, "kept", vec![parameter("predicates"), Segment::Item(at)])
}

/// The `Location` of the conditions of the group that is the `at`th test of the filter.
fn conditions_at(at: usize) -> dageist_engine_contract::Location {
    predicate_at(at)
        .then(Segment::Root)
        .then(parameter("exprs"))
}

/// A test of the field `name` that compares it with `number`.
fn greater(name: &str, number: i64) -> Json {
    expression_from(
        col_call(name),
        vec![call("Expr.gt", json!({ "other": integer_literal(number) }))],
    )
}

/// A test with no part picked, as a new one is added.
fn started() -> Json {
    expression_from(
        json!({ "hole": null }),
        vec![call("Expr.eq", json!({ "other": hole() }))],
    )
}

/// A group of `function` that holds `tests`, and no method after it.
fn group(function: &str, tests: Vec<Json>) -> Json {
    expression_from(call(function, json!({ "exprs": many(tests) })), vec![])
}

#[test]
fn a_group_is_put_into_a_list_of_tests_with_one_test_to_pick() {
    let document = read(vec![filter(vec![greater("a", 1), greater("b", 2)])]);
    let edited = document.insert_group(&predicates(), 1, ANY).expect("added");
    assert_steps(
        &edited,
        vec![filter(vec![
            greater("a", 1),
            group(ANY, vec![started()]),
            greater("b", 2),
        ])],
    );
    let all = document.insert_group(&predicates(), 2, ALL).expect("added");
    assert_steps(
        &all,
        vec![filter(vec![
            greater("a", 1),
            greater("b", 2),
            group(ALL, vec![started()]),
        ])],
    );
}

#[test]
fn a_group_is_put_into_a_group_to_make_a_nested_one_and_a_test_into_the_nested_group() {
    let document = read(vec![filter(vec![group(ANY, vec![greater("a", 1)])])]);
    let nested = document
        .insert_group(&conditions_at(0), 1, ALL)
        .expect("nested");
    assert_steps(
        &nested,
        vec![filter(vec![group(
            ANY,
            vec![greater("a", 1), group(ALL, vec![started()])],
        )])],
    );
    let deeper = nested
        .insert_predicate(
            &conditions_at(0)
                .then(Segment::Item(1))
                .then(Segment::Root)
                .then(parameter("exprs")),
            1,
        )
        .expect("a test in the nested group");
    assert_steps(
        &deeper,
        vec![filter(vec![group(
            ANY,
            vec![greater("a", 1), group(ALL, vec![started(), started()])],
        )])],
    );
}

#[test]
fn a_group_is_put_into_the_predicates_of_a_when() {
    let when = expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![greater("a", 1)]) }),
        ),
        vec![
            call("When.then", json!({ "statement": integer_literal(1) })),
            call("Then.otherwise", json!({ "statement": integer_literal(0) })),
        ],
    );
    let select = |item: Json| {
        step(
            "calc",
            "LazyFrame.select",
            json!({ "exprs": many(vec![item]) }),
        )
    };
    let document = read(vec![select(when)]);
    let list = inside(
        0,
        "calc",
        vec![
            parameter("exprs"),
            Segment::Item(0),
            Segment::Root,
            parameter("predicates"),
        ],
    );
    let edited = document.group_items(&list, ANY).expect("grouped");
    let expected = expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![group(ANY, vec![greater("a", 1)])]) }),
        ),
        vec![
            call("When.then", json!({ "statement": integer_literal(1) })),
            call("Then.otherwise", json!({ "statement": integer_literal(0) })),
        ],
    );
    assert_steps(&edited, vec![select(expected)]);
}

#[test]
fn the_tests_of_a_list_are_made_the_tests_of_one_group_and_taken_out_of_it_again() {
    let tests = vec![greater("a", 1), greater("b", 2), greater("c", 3)];
    let document = read(vec![filter(tests.clone())]);
    let grouped = document.group_items(&predicates(), ANY).expect("grouped");
    assert_steps(&grouped, vec![filter(vec![group(ANY, tests.clone())])]);
    let apart = grouped.ungroup_item(&predicate_at(0)).expect("apart");
    assert_steps(&apart, vec![filter(tests)]);
}

#[test]
fn a_group_taken_apart_leaves_the_tests_around_it_where_they_are() {
    let document = read(vec![filter(vec![
        greater("a", 1),
        group(ALL, vec![greater("b", 2), greater("c", 3)]),
        greater("d", 4),
    ])]);
    let apart = document.ungroup_item(&predicate_at(1)).expect("apart");
    assert_steps(
        &apart,
        vec![filter(vec![
            greater("a", 1),
            greater("b", 2),
            greater("c", 3),
            greater("d", 4),
        ])],
    );
}

#[test]
fn a_group_is_made_a_group_of_the_other_function_with_the_tests_it_held() {
    let tests = vec![greater("a", 1), greater("b", 2)];
    let document = read(vec![filter(vec![group(ANY, tests.clone())])]);
    let all = document.swap_group(&predicate_at(0), ALL).expect("swapped");
    assert_steps(&all, vec![filter(vec![group(ALL, tests.clone())])]);
    let back = all.swap_group(&predicate_at(0), ANY).expect("swapped");
    assert_steps(&back, vec![filter(vec![group(ANY, tests)])]);
}

#[test]
fn a_function_that_makes_no_group_is_refused_for_every_edit_that_makes_one() {
    let document = read(vec![filter(vec![group(ANY, vec![greater("a", 1)])])]);
    let wrong = |error: dageist_editor::document::EditError| {
        assert!(matches!(
            error.problem(),
            EditProblem::NotAGroup {
                entry: Some("polars.max_horizontal")
            }
        ));
    };
    wrong(refused(document.insert_group(
        &predicates(),
        0,
        "polars.max_horizontal",
    )));
    wrong(refused(
        document.group_items(&predicates(), "polars.max_horizontal"),
    ));
    wrong(refused(
        document.swap_group(&predicate_at(0), "polars.max_horizontal"),
    ));
    let unknown = refused(document.insert_group(&predicates(), 0, "polars.nothing"));
    assert!(matches!(unknown.problem(), EditProblem::UnknownEntry(_)));
}

#[test]
fn what_is_no_group_cannot_be_taken_apart_or_made_another_group() {
    let document = read(vec![filter(vec![
        greater("a", 1),
        expression_from(json!({ "hole": null }), vec![]),
        expression_from(
            call(ANY, json!({ "exprs": many(vec![greater("b", 2)]) })),
            vec![call("Expr.not_", json!({}))],
        ),
    ])]);
    let comparison = refused(document.ungroup_item(&predicate_at(0)));
    assert!(matches!(
        comparison.problem(),
        EditProblem::NotAGroup {
            entry: Some("polars.col")
        }
    ));
    assert_eq!(comparison.location(), &predicate_at(0));
    let hole = refused(document.ungroup_item(&predicate_at(1)));
    assert!(matches!(
        hole.problem(),
        EditProblem::NotAGroup { entry: None }
    ));
    let negated = refused(document.swap_group(&predicate_at(2), ALL));
    assert!(matches!(
        negated.problem(),
        EditProblem::NotAGroup { entry: Some(ANY) }
    ));
    let past = refused(document.ungroup_item(&predicate_at(5)));
    assert!(matches!(past.problem(), EditProblem::Absent));
}

#[test]
fn only_a_list_with_a_test_is_grouped_and_only_an_item_is_taken_apart() {
    let empty = read(vec![filter(vec![])]);
    let nothing = refused(empty.group_items(&predicates(), ANY));
    assert!(matches!(nothing.problem(), EditProblem::Absent));
    let document = read(vec![filter(vec![greater("a", 1)])]);
    let item = refused(document.group_items(&predicate_at(0), ANY));
    assert!(matches!(item.problem(), EditProblem::WrongLocation { .. }));
    let list = refused(document.ungroup_item(&predicates()));
    assert!(matches!(list.problem(), EditProblem::WrongLocation { .. }));
}

/// A condition of the tests `tests`: its first case and the method of each further one, then the
/// `otherwise`, and a method after it.
fn condition(methods: Vec<Json>) -> Json {
    expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![greater("a", 1)]) }),
        ),
        methods,
    )
}

fn then(entry: &str, value: i64) -> Json {
    call(entry, json!({ "statement": integer_literal(value) }))
}

fn when(entry: &str, name: &str, number: i64) -> Json {
    call(
        entry,
        json!({ "predicates": many(vec![greater(name, number)]) }),
    )
}

fn select(item: Json) -> Json {
    step(
        "calc",
        "LazyFrame.select",
        json!({ "exprs": many(vec![item]) }),
    )
}

fn expression() -> dageist_engine_contract::Location {
    inside(0, "calc", vec![parameter("exprs"), Segment::Item(0)])
}

#[test]
fn a_further_case_goes_before_the_otherwise_and_renames_the_methods_for_their_context() {
    let document = read(vec![select(condition(vec![
        then("When.then", 1),
        then("Then.otherwise", 0),
        call("Expr.abs", json!({})),
    ]))]);
    let one = document.insert_case(&expression(), 0).expect("one more");
    let case = call("Then.when", json!({ "predicates": many(vec![started()]) }));
    assert_steps(
        &one,
        vec![select(condition(vec![
            then("When.then", 1),
            case.clone(),
            call("ChainedWhen.then", json!({ "statement": hole() })),
            then("ChainedThen.otherwise", 0),
            call("Expr.abs", json!({})),
        ]))],
    );
    // A case added after that one follows it with a `ChainedThen.when`.
    let two = one.insert_case(&expression(), 1).expect("two more");
    assert_steps(
        &two,
        vec![select(condition(vec![
            then("When.then", 1),
            case,
            call("ChainedWhen.then", json!({ "statement": hole() })),
            call(
                "ChainedThen.when",
                json!({ "predicates": many(vec![started()]) }),
            ),
            call("ChainedWhen.then", json!({ "statement": hole() })),
            then("ChainedThen.otherwise", 0),
            call("Expr.abs", json!({})),
        ]))],
    );
}

#[test]
fn a_case_put_before_the_further_ones_makes_the_one_that_was_first_follow_it() {
    let document = read(vec![select(condition(vec![
        then("When.then", 1),
        when("Then.when", "b", 2),
        then("ChainedWhen.then", 2),
        then("ChainedThen.otherwise", 0),
    ]))]);
    let edited = document.insert_case(&expression(), 0).expect("added");
    assert_steps(
        &edited,
        vec![select(condition(vec![
            then("When.then", 1),
            call("Then.when", json!({ "predicates": many(vec![started()]) })),
            call("ChainedWhen.then", json!({ "statement": hole() })),
            when("ChainedThen.when", "b", 2),
            then("ChainedWhen.then", 2),
            then("ChainedThen.otherwise", 0),
        ]))],
    );
}

#[test]
fn a_further_case_taken_away_takes_its_test_and_its_value_and_names_the_rest_again() {
    let document = read(vec![select(condition(vec![
        then("When.then", 1),
        when("Then.when", "b", 2),
        then("ChainedWhen.then", 2),
        when("ChainedThen.when", "c", 3),
        then("ChainedWhen.then", 3),
        then("ChainedThen.otherwise", 0),
    ]))]);
    let first = document.remove_case(&expression(), 0).expect("removed");
    assert_steps(
        &first,
        vec![select(condition(vec![
            then("When.then", 1),
            when("Then.when", "c", 3),
            then("ChainedWhen.then", 3),
            then("ChainedThen.otherwise", 0),
        ]))],
    );
    let last = document.remove_case(&expression(), 1).expect("removed");
    let none = last.remove_case(&expression(), 0).expect("removed");
    assert_steps(
        &none,
        vec![select(condition(vec![
            then("When.then", 1),
            then("Then.otherwise", 0),
        ]))],
    );
}

#[test]
fn a_case_that_is_not_there_and_an_expression_that_is_no_condition_are_refused() {
    let document = read(vec![select(condition(vec![
        then("When.then", 1),
        then("Then.otherwise", 0),
    ]))]);
    let none = refused(document.remove_case(&expression(), 0));
    assert!(matches!(
        none.problem(),
        EditProblem::OutOfBounds {
            index: 0,
            length: 0
        }
    ));
    let past = refused(document.insert_case(&expression(), 1));
    assert!(matches!(
        past.problem(),
        EditProblem::OutOfBounds {
            index: 1,
            length: 0
        }
    ));
    let plain = read(vec![select(col_then("a", vec![]))]);
    let error = refused(plain.insert_case(&expression(), 0));
    assert!(matches!(
        error.problem(),
        EditProblem::NotACondition {
            entry: Some("polars.col")
        }
    ));
    let hole_root = read(vec![select(hole())]);
    let error = refused(hole_root.remove_case(&expression(), 0));
    assert!(matches!(
        error.problem(),
        EditProblem::NotACondition { entry: None }
    ));
}
