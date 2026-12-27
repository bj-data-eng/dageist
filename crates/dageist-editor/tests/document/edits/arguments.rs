//! Setting, clearing and adding arguments, and putting items and entries into
//! the lists and pairs they are made of.

use dageist_catalog::{Entry, EntryKind};
use dageist_editor::allowed::Literal;
use dageist_editor::document::{
    Cause, Document, EditProblem, column_expression, literal_expression,
};
use dageist_engine_contract::{BuildError, Expression, Location, Segment, TimeZonePolicy, Value};
use serde_json::{Value as Json, json};

use super::{assert_steps, hole, inside, parameter, read, refused, step_at};
use crate::support::{
    call, col_then, column_argument, document, expression_from, integer_literal, many, named, step,
};

fn boolean(value: bool) -> Json {
    json!({ "boolean": value })
}

fn columns_of(names: &[&str]) -> Json {
    many(
        names
            .iter()
            .map(|name| json!({ "columns": [name] }))
            .collect(),
    )
}

/// A sort by the columns `a` and `b`, with `extra` arguments.
fn sort(extra: Json) -> Json {
    let mut arguments = json!({ "by": many(vec![column_argument("a"), column_argument("b")]) });
    for (name, value) in extra.as_object().expect("an object") {
        arguments[name] = value.clone();
    }
    step("order", "LazyFrame.sort", arguments)
}

fn join(how: &str) -> Json {
    step(
        "joined",
        "LazyFrame.join",
        json!({
            "other": { "table": "members" },
            "left_on": many(vec![column_argument("a")]),
            "right_on": many(vec![column_argument("a")]),
            "how": { "choice": how },
        }),
    )
}

fn drop_columns() -> Json {
    step(
        "dropped",
        "LazyFrame.drop",
        json!({ "columns": columns_of(&["a", "b"]) }),
    )
}

#[test]
fn a_choice_is_set_by_giving_its_parameter_a_word() {
    let document = read(vec![join("left")]);
    let edited = document
        .set_argument(
            &inside(0, "joined", vec![parameter("how")]),
            Value::Choice("inner".to_owned()),
        )
        .expect("set");
    assert_steps(&edited, vec![join("inner")]);
}

#[test]
fn a_table_is_set_by_its_name() {
    let document = read(vec![join("left")]);
    let edited = document
        .set_argument(
            &inside(0, "joined", vec![parameter("other")]),
            Value::Table("documents".to_owned()),
        )
        .expect("set");
    let mut expected = join("left");
    expected["call"]["arguments"]["other"] = json!({ "table": "documents" });
    assert_steps(&edited, vec![expected]);
}

#[test]
fn an_argument_that_was_not_given_is_added_where_the_entry_puts_its_parameter() {
    let document = dageist_editor::document::Document::read(
        r#"{"version":1,"steps":[{"id":"joined","call":{"entry":"LazyFrame.join","arguments":{
            "other":{"table":"members"},"how":{"choice":"left"}
        }}}]}"#,
        TimeZonePolicy::Validate,
    )
    .expect("a document with hand-ordered arguments");
    let edited = document
        .set_argument(
            &inside(0, "joined", vec![parameter("left_on")]),
            Value::List(vec![Value::Expression(column_expression("a").expect("a"))]),
        )
        .expect("set");
    // `left_on` comes after `how` in Python's signature, so it is written after it.
    let written = edited.write();
    let offsets = ["other", "how", "left_on"].map(|parameter| {
        written
            .find(&format!("\"{parameter}\""))
            .expect("a written parameter")
    });
    assert!(
        offsets[0] < offsets[1] && offsets[1] < offsets[2],
        "{written}"
    );
}

#[test]
fn clearing_an_argument_takes_it_away_so_that_its_parameter_holds_its_default() {
    let document = read(vec![join("left")]);
    let edited = document
        .clear_argument(&inside(0, "joined", vec![parameter("how")]))
        .expect("cleared");
    let mut expected = join("left");
    expected["call"]["arguments"]
        .as_object_mut()
        .expect("an object")
        .remove("how");
    assert_steps(&edited, vec![expected]);
}

#[test]
fn the_key_and_the_value_of_a_new_column_are_set_each_on_its_own() {
    let new_column = |name: &str, value: Json| {
        step(
            "added",
            "LazyFrame.with_columns",
            json!({ "named_exprs": named(vec![(name, value)]) }),
        )
    };
    let document = read(vec![new_column("total", column_argument("a"))]);
    let renamed = document
        .set_argument(
            &inside(0, "added", vec![parameter("named_exprs"), Segment::Key(0)]),
            Value::Columns(vec!["sum".to_owned()]),
        )
        .expect("renamed");
    assert_steps(&renamed, vec![new_column("sum", column_argument("a"))]);
    let held = renamed
        .set_argument(
            &inside(
                0,
                "added",
                vec![parameter("named_exprs"), Segment::Value(0)],
            ),
            Value::Expression(column_expression("b").expect("b")),
        )
        .expect("set");
    assert_steps(&held, vec![new_column("sum", column_argument("b"))]);
}

#[test]
fn an_item_of_a_list_of_columns_is_replaced() {
    let edited = read(vec![drop_columns()])
        .set_argument(
            &inside(0, "dropped", vec![parameter("columns"), Segment::Item(1)]),
            Value::Columns(vec!["c".to_owned()]),
        )
        .expect("set");
    assert_steps(
        &edited,
        vec![step(
            "dropped",
            "LazyFrame.drop",
            json!({ "columns": columns_of(&["a", "c"]) }),
        )],
    );
}

#[test]
fn a_column_is_added_to_a_list_of_columns_and_taken_away() {
    let document = read(vec![drop_columns()]);
    let list = inside(0, "dropped", vec![parameter("columns")]);
    let added = document
        .insert_item(&list, 1, Value::Columns(vec!["c".to_owned()]))
        .expect("added");
    let expected = |names: &[&str]| {
        vec![step(
            "dropped",
            "LazyFrame.drop",
            json!({ "columns": columns_of(names) }),
        )]
    };
    assert_steps(&added, expected(&["a", "c", "b"]));
    let at_end = added
        .insert_item(&list, 3, Value::Columns(vec!["d".to_owned()]))
        .expect("added at the end");
    assert_steps(&at_end, expected(&["a", "c", "b", "d"]));
    let removed = at_end
        .remove_item(&inside(
            0,
            "dropped",
            vec![parameter("columns"), Segment::Item(0)],
        ))
        .expect("removed");
    assert_steps(&removed, expected(&["c", "b", "d"]));
}

#[test]
fn a_key_added_to_a_sort_gets_the_default_for_each_per_key_option() {
    let document = read(vec![sort(
        json!({ "descending": many(vec![boolean(true), boolean(false)]) }),
    )]);
    let by = inside(0, "order", vec![parameter("by")]);
    let edited = document
        .insert_item(
            &by,
            1,
            Value::Expression(column_expression("c").expect("c")),
        )
        .expect("added");
    let written = super::json_of(&edited);
    let arguments = &written["steps"][0]["call"]["arguments"];
    assert_eq!(
        arguments["by"],
        many(vec![
            column_argument("a"),
            column_argument("c"),
            column_argument("b")
        ])
    );
    // Polars' default of `descending` is false.
    assert_eq!(
        arguments["descending"],
        many(vec![boolean(true), boolean(false), boolean(false)])
    );
}

#[test]
fn a_key_taken_from_a_sort_takes_its_per_key_option_with_it() {
    let document = read(vec![sort(
        json!({ "descending": many(vec![boolean(true), boolean(false)]) }),
    )]);
    let edited = document
        .remove_item(&inside(0, "order", vec![parameter("by"), Segment::Item(0)]))
        .expect("removed");
    assert_steps(
        &edited,
        vec![step(
            "order",
            "LazyFrame.sort",
            json!({ "by": many(vec![column_argument("b")]), "descending": many(vec![boolean(false)]) }),
        )],
    );
}

/// A sort by `a`, then `more_by` the columns `b`, with `extra` arguments.
fn sort_with_more_keys(extra: Json) -> Json {
    let mut arguments = json!({
        "by": many(vec![column_argument("a")]),
        "more_by": many(vec![column_argument("b")]),
    });
    for (name, value) in extra.as_object().expect("an object") {
        arguments[name] = value.clone();
    }
    step("order", "LazyFrame.sort", arguments)
}

#[test]
fn a_key_added_to_the_more_keys_of_a_sort_gets_the_default_after_the_keys_before_it() {
    // The keys are `a` then `b`, so `descending` holds a value for each.
    let document = read(vec![sort_with_more_keys(
        json!({ "descending": many(vec![boolean(true), boolean(false)]) }),
    )]);
    let edited = document
        .insert_item(
            &inside(0, "order", vec![parameter("more_by")]),
            1,
            Value::Expression(column_expression("c").expect("c")),
        )
        .expect("added");
    // `c` is the third key, so the new default goes after the two there are.
    let written = super::json_of(&edited);
    let arguments = &written["steps"][0]["call"]["arguments"];
    assert_eq!(
        arguments["more_by"],
        many(vec![column_argument("b"), column_argument("c")])
    );
    assert_eq!(
        arguments["descending"],
        many(vec![boolean(true), boolean(false), boolean(false)])
    );
}

#[test]
fn a_key_added_to_the_first_keys_of_a_sort_goes_before_the_more_keys_in_the_per_key_option() {
    let document = read(vec![sort_with_more_keys(
        json!({ "descending": many(vec![boolean(true), boolean(false)]) }),
    )]);
    let edited = document
        .insert_item(
            &inside(0, "order", vec![parameter("by")]),
            0,
            Value::Expression(column_expression("c").expect("c")),
        )
        .expect("added");
    let written = super::json_of(&edited);
    assert_eq!(
        written["steps"][0]["call"]["arguments"]["descending"],
        many(vec![boolean(false), boolean(true), boolean(false)])
    );
}

#[test]
fn a_key_taken_from_the_more_keys_of_a_sort_takes_its_value_of_the_per_key_option_with_it() {
    let document = read(vec![sort_with_more_keys(
        json!({ "descending": many(vec![boolean(true), boolean(false)]) }),
    )]);
    let edited = document
        .remove_item(&inside(
            0,
            "order",
            vec![parameter("more_by"), Segment::Item(0)],
        ))
        .expect("removed");
    // `b` was the second key, whose value is the second.
    assert_steps(
        &edited,
        vec![step(
            "order",
            "LazyFrame.sort",
            json!({
                "by": many(vec![column_argument("a")]),
                "more_by": many(vec![]),
                "descending": many(vec![boolean(true)]),
            }),
        )],
    );
}

#[test]
fn keys_added_by_giving_more_by_its_first_item_take_a_value_for_each_per_key_option() {
    // One key and one value; the option for more keys is added with one key still to be picked.
    let document = read(vec![step(
        "order",
        "LazyFrame.sort",
        json!({ "by": many(vec![column_argument("a")]), "descending": many(vec![boolean(true)]) }),
    )]);
    let edited = document
        .add_option(&step_at(0, "order"), "more_by")
        .expect("added");
    assert_steps(
        &edited,
        vec![step(
            "order",
            "LazyFrame.sort",
            json!({
                "by": many(vec![column_argument("a")]),
                "more_by": many(vec![hole()]),
                "descending": many(vec![boolean(true), boolean(false)]),
            }),
        )],
    );
}

#[test]
fn keys_taken_away_by_clearing_by_take_their_values_of_each_per_key_option() {
    let document = read(vec![sort(
        json!({ "descending": many(vec![boolean(true), boolean(false)]) }),
    )]);
    let edited = document
        .clear_argument(&inside(0, "order", vec![parameter("by")]))
        .expect("cleared");
    assert_steps(
        &edited,
        vec![step(
            "order",
            "LazyFrame.sort",
            json!({ "descending": many(vec![]) }),
        )],
    );
}

#[test]
fn keys_set_as_a_whole_list_leave_each_per_key_option_a_value_for_each() {
    let by = inside(0, "order", vec![parameter("by")]);
    let keys = |names: &[&str]| {
        Value::List(
            names
                .iter()
                .map(|name| Value::Expression(column_expression(*name).expect("a column")))
                .collect(),
        )
    };
    let document = read(vec![sort(
        json!({ "descending": many(vec![boolean(true), boolean(false)]) }),
    )]);
    // Three keys: the new one holds Polars' default.
    let longer = document
        .set_argument(&by, keys(&["a", "b", "c"]))
        .expect("set");
    let written = super::json_of(&longer);
    assert_eq!(
        written["steps"][0]["call"]["arguments"]["descending"],
        many(vec![boolean(true), boolean(false), boolean(false)])
    );
    // One key: the values of the others go.
    let shorter = longer.set_argument(&by, keys(&["a"])).expect("set");
    let written = super::json_of(&shorter);
    assert_eq!(
        written["steps"][0]["call"]["arguments"]["descending"],
        many(vec![boolean(true)])
    );
}

/// The values of `descending` of a sort by `by`, then `more_by` the field `b`, after `edit`.
fn descending_after(
    by: &[&str],
    descending: &[bool],
    edit: impl Fn(&dageist_editor::document::Document) -> dageist_editor::document::Document,
) -> Json {
    let columns = |names: &[&str]| many(names.iter().map(|name| column_argument(name)).collect());
    let document = read(vec![step(
        "order",
        "LazyFrame.sort",
        json!({
            "by": columns(by),
            "more_by": columns(&["b"]),
            "descending": many(descending.iter().map(|value| boolean(*value)).collect()),
        }),
    )]);
    let edited = edit(&document);
    super::json_of(&edited)["steps"][0]["call"]["arguments"]["descending"].clone()
}

fn keys_of(names: &[&str]) -> Value {
    Value::List(
        names
            .iter()
            .map(|name| Value::Expression(column_expression(*name).expect("a column")))
            .collect(),
    )
}

#[test]
fn keys_of_by_set_as_a_longer_list_leave_the_values_of_the_more_keys_where_they_are() {
    // Keys `a` then `b`, which `more_by` holds, with values false and true.
    let by = inside(0, "order", vec![parameter("by")]);
    let after = descending_after(&["a"], &[false, true], |document| {
        document
            .set_argument(&by, keys_of(&["a", "c"]))
            .expect("set")
    });
    // `c` is new and holds the default, and `b` keeps its true.
    assert_eq!(
        after,
        many(vec![boolean(false), boolean(false), boolean(true)])
    );
}

#[test]
fn keys_of_by_set_as_a_shorter_list_take_only_their_own_values_with_them() {
    let by = inside(0, "order", vec![parameter("by")]);
    let after = descending_after(&["a", "c"], &[false, false, true], |document| {
        document.set_argument(&by, keys_of(&["a"])).expect("set")
    });
    assert_eq!(after, many(vec![boolean(false), boolean(true)]));
    // Taking a key whose value was true leaves the more keys' values alone.
    let after = descending_after(&["a", "c"], &[false, true, false], |document| {
        document.set_argument(&by, keys_of(&["a"])).expect("set")
    });
    assert_eq!(after, many(vec![boolean(false), boolean(false)]));
}

#[test]
fn keys_of_by_that_are_cleared_take_only_their_own_values_with_them() {
    let by = inside(0, "order", vec![parameter("by")]);
    let after = descending_after(&["a"], &[false, true], |document| {
        document.clear_argument(&by).expect("cleared")
    });
    assert_eq!(after, many(vec![boolean(true)]));
}

#[test]
fn keys_of_more_by_set_as_a_longer_or_shorter_list_keep_the_values_of_by() {
    let more = inside(0, "order", vec![parameter("more_by")]);
    // `a` is the first key, `b` the second; `more_by` becomes `b` and `c`.
    let longer = descending_after(&["a"], &[true, false], |document| {
        document
            .set_argument(&more, keys_of(&["b", "c"]))
            .expect("set")
    });
    assert_eq!(
        longer,
        many(vec![boolean(true), boolean(false), boolean(false)])
    );
    let shorter = descending_after(&["a"], &[true, false], |document| {
        document.set_argument(&more, keys_of(&[])).expect("set")
    });
    assert_eq!(shorter, many(vec![boolean(true)]));
}

/// The arguments of a sort by `by`, then `more_by` the field `b`, with `extra` arguments.
fn arguments_after(
    by: &[&str],
    extra: Json,
    edit: impl Fn(&dageist_editor::document::Document) -> dageist_editor::document::Document,
) -> Json {
    let columns = |names: &[&str]| many(names.iter().map(|name| column_argument(name)).collect());
    let mut arguments = json!({ "by": columns(by), "more_by": columns(&["b"]) });
    for (name, value) in extra.as_object().expect("an object") {
        arguments[name] = value.clone();
    }
    let document = read(vec![step("order", "LazyFrame.sort", arguments)]);
    super::json_of(&edit(&document))["steps"][0]["call"]["arguments"].clone()
}

#[test]
fn every_per_key_option_that_is_a_list_follows_the_keys_when_they_are_replaced() {
    let by = inside(0, "order", vec![parameter("by")]);
    let lists = || {
        json!({
            "descending": many(vec![boolean(false), boolean(true)]),
            "nulls_last": many(vec![boolean(true), boolean(false)]),
        })
    };
    let longer = arguments_after(&["a"], lists(), |document| {
        document
            .set_argument(&by, keys_of(&["a", "c"]))
            .expect("set")
    });
    assert_eq!(
        longer["descending"],
        many(vec![boolean(false), boolean(false), boolean(true)])
    );
    assert_eq!(
        longer["nulls_last"],
        many(vec![boolean(true), boolean(false), boolean(false)])
    );
    let cleared = arguments_after(&["a"], lists(), |document| {
        document.clear_argument(&by).expect("cleared")
    });
    assert_eq!(cleared["descending"], many(vec![boolean(true)]));
    assert_eq!(cleared["nulls_last"], many(vec![boolean(false)]));
}

#[test]
fn clearing_more_by_takes_only_the_values_of_its_keys_with_it() {
    let more = inside(0, "order", vec![parameter("more_by")]);
    // The keys are `a`, `c`, then `b` of `more_by`.
    let after = arguments_after(
        &["a", "c"],
        json!({ "descending": many(vec![boolean(false), boolean(true), boolean(true)]) }),
        |document| document.clear_argument(&more).expect("cleared"),
    );
    assert_eq!(
        after["descending"],
        many(vec![boolean(false), boolean(true)])
    );
}

/// A step that selects `a` sorted by the columns `by`, and `descending`, in an expression.
fn sorted_by(by: &[&str], descending: &[bool]) -> Json {
    let columns = many(by.iter().map(|name| column_argument(name)).collect());
    step(
        "calc",
        "LazyFrame.select",
        json!({ "exprs": many(vec![col_then("a", vec![call(
            "Expr.sort_by",
            json!({
                "by": columns,
                "descending": many(descending.iter().map(|value| boolean(*value)).collect()),
            }),
        )])]) }),
    )
}

#[test]
fn the_per_key_values_of_a_method_in_an_expression_follow_its_keys_too() {
    let by = inside(
        0,
        "calc",
        vec![
            parameter("exprs"),
            Segment::Item(0),
            Segment::Method(0),
            parameter("by"),
        ],
    );
    let document = read(vec![sorted_by(&["b"], &[true])]);
    let added = document
        .insert_item(
            &by,
            1,
            Value::Expression(column_expression("c").expect("c")),
        )
        .expect("added");
    assert_steps(&added, vec![sorted_by(&["b", "c"], &[true, false])]);
    let replaced = document
        .set_argument(&by, keys_of(&["b", "c", "d"]))
        .expect("set");
    assert_steps(
        &replaced,
        vec![sorted_by(&["b", "c", "d"], &[true, false, false])],
    );
    let removed = added
        .remove_item(&inside(
            0,
            "calc",
            vec![
                parameter("exprs"),
                Segment::Item(0),
                Segment::Method(0),
                parameter("by"),
                Segment::Item(0),
            ],
        ))
        .expect("removed");
    assert_steps(&removed, vec![sorted_by(&["c"], &[false])]);
}

#[test]
fn a_list_of_values_of_the_wrong_length_is_taken_as_far_as_it_goes_and_its_stray_values_stay() {
    let by = inside(0, "order", vec![parameter("by")]);
    let more = inside(0, "order", vec![parameter("more_by")]);
    // Four values for two keys: the stretch of the new keys is taken from where the keys of `by`
    // begin, and the values after it, the stray ones included, stay.
    let stray = arguments_after(
        &["a"],
        json!({ "descending": many(vec![boolean(true), boolean(false), boolean(true), boolean(false)]) }),
        |document| {
            document
                .set_argument(&by, keys_of(&["a", "c"]))
                .expect("set")
        },
    );
    assert_eq!(
        stray["descending"],
        many(vec![
            boolean(true),
            boolean(false),
            boolean(false),
            boolean(true),
            boolean(false)
        ])
    );
    // One value for two keys: the keys of `more_by` begin out of bounds, so there is no value of
    // theirs to take away, and no value is made up.
    let short = arguments_after(
        &["a"],
        json!({ "descending": many(vec![boolean(true)]) }),
        |document| document.clear_argument(&more).expect("cleared"),
    );
    assert_eq!(short["descending"], many(vec![boolean(true)]));
    // One value for three keys: a key added to `more_by`, which begins two keys on, has no value
    // made up for it either, which would stand for a key of `by`.
    let added = arguments_after(
        &["a", "c"],
        json!({ "descending": many(vec![boolean(true)]) }),
        |document| {
            document
                .set_argument(&more, keys_of(&["b", "d"]))
                .expect("set")
        },
    );
    assert_eq!(added["descending"], many(vec![boolean(true)]));
}

#[test]
fn a_per_key_option_longer_than_the_keys_is_made_as_many_when_one_key_is_set() {
    // Two keys and four values.
    let edited = read(vec![sort(json!({ "descending": many(vec![
        boolean(true),
        boolean(false),
        boolean(true),
        boolean(false),
    ]) }))])
    .set_for_item(
        &step_at(0, "order"),
        "descending",
        0,
        Value::Boolean(Some(false)),
    )
    .expect("set");
    assert_steps(
        &edited,
        vec![sort(
            json!({ "descending": many(vec![boolean(false), boolean(false)]) }),
        )],
    );
}

#[test]
fn keys_set_as_a_whole_list_leave_a_scalar_for_every_key_as_it_is() {
    let document = read(vec![sort(json!({ "descending": boolean(true) }))]);
    let edited = document
        .set_argument(
            &inside(0, "order", vec![parameter("by")]),
            Value::List(vec![Value::Expression(column_expression("a").expect("a"))]),
        )
        .expect("set");
    let written = super::json_of(&edited);
    assert_eq!(
        written["steps"][0]["call"]["arguments"]["descending"],
        boolean(true)
    );
}

#[test]
fn a_per_key_option_is_set_for_one_key_and_the_other_keys_keep_the_default() {
    let edited = read(vec![sort(json!({}))])
        .set_for_item(
            &step_at(0, "order"),
            "descending",
            1,
            Value::Boolean(Some(true)),
        )
        .expect("set");
    assert_steps(
        &edited,
        vec![sort(
            json!({ "descending": many(vec![boolean(false), boolean(true)]) }),
        )],
    );
}

#[test]
fn a_per_key_option_that_was_a_scalar_for_every_key_keeps_it_for_the_others() {
    let edited = read(vec![sort(json!({ "descending": boolean(true) }))])
        .set_for_item(
            &step_at(0, "order"),
            "descending",
            0,
            Value::Boolean(Some(false)),
        )
        .expect("set");
    assert_steps(
        &edited,
        vec![sort(
            json!({ "descending": many(vec![boolean(false), boolean(true)]) }),
        )],
    );
}

#[test]
fn a_per_key_option_that_held_too_few_values_gives_the_default_to_the_keys_it_had_none_for() {
    // Two keys and one value: the second key holds Polars' default of `descending`, which is false.
    let edited = read(vec![sort(
        json!({ "descending": many(vec![boolean(true)]) }),
    )])
    .set_for_item(
        &step_at(0, "order"),
        "descending",
        0,
        Value::Boolean(Some(true)),
    )
    .expect("set");
    assert_steps(
        &edited,
        vec![sort(
            json!({ "descending": many(vec![boolean(true), boolean(false)]) }),
        )],
    );
}

/// A `set_sorted` of the columns of `column`, with `extra` arguments.
fn set_sorted(column: &[&str], extra: Json) -> Json {
    let mut arguments = json!({ "column": { "columns": column } });
    for (name, value) in extra.as_object().expect("an object") {
        arguments[name] = value.clone();
    }
    step("sorted", "LazyFrame.set_sorted", arguments)
}

fn names(names: &[&str]) -> Value {
    Value::Columns(names.iter().map(|name| (*name).to_owned()).collect())
}

#[test]
fn a_name_added_to_the_column_of_set_sorted_gets_the_default_of_each_per_column_option() {
    let column = inside(0, "sorted", vec![parameter("column")]);
    let edited = read(vec![set_sorted(
        &["a"],
        json!({ "descending": many(vec![boolean(true)]) }),
    )])
    .set_argument(&column, names(&["a", "b"]))
    .expect("set");
    assert_steps(
        &edited,
        vec![set_sorted(
            &["a", "b"],
            json!({ "descending": many(vec![boolean(true), boolean(false)]) }),
        )],
    );
}

#[test]
fn a_list_of_one_boolean_that_applies_to_every_column_of_set_sorted_stays_through_edits() {
    // Two columns and one Boolean, which `set_sorted` applies to both.
    let shared = || json!({ "descending": many(vec![boolean(true)]) });
    let column = inside(0, "sorted", vec![parameter("column")]);
    let edited = read(vec![set_sorted(&["a", "b"], shared())])
        .set_argument(&column, names(&["a", "b", "c"]))
        .expect("set");
    assert_steps(&edited, vec![set_sorted(&["a", "b", "c"], shared())]);

    let more = inside(0, "sorted", vec![parameter("more_columns")]);
    let with_more = |columns: &[&str]| {
        let mut extra = shared();
        extra["more_columns"] = columns_of(columns);
        set_sorted(&["a"], extra)
    };
    let inserted = read(vec![with_more(&["b"])])
        .insert_item(&more, 0, names(&["c"]))
        .expect("inserted");
    assert_steps(&inserted, vec![with_more(&["c", "b"])]);

    // Setting the Boolean of one column keeps it for the others.
    let set = read(vec![set_sorted(&["a", "b", "c"], shared())])
        .set_for_item(
            &step_at(0, "sorted"),
            "descending",
            1,
            Value::Boolean(Some(false)),
        )
        .expect("set");
    assert_steps(
        &set,
        vec![set_sorted(
            &["a", "b", "c"],
            json!({ "descending": many(vec![boolean(true), boolean(false), boolean(true)]) }),
        )],
    );
}

#[test]
fn a_boolean_option_is_added_with_the_word_that_is_not_its_default() {
    let edited = read(vec![sort(json!({}))])
        .add_option(&step_at(0, "order"), "descending")
        .expect("added");
    // Polars' default of `descending` is false, so the option is set to true.
    assert_steps(&edited, vec![sort(json!({ "descending": boolean(true) }))]);
}

#[test]
fn a_choice_option_is_added_with_the_first_word_that_is_not_its_default() {
    let edited = read(vec![step(
        "joined",
        "LazyFrame.join",
        json!({ "other": { "table": "members" } }),
    )])
    .add_option(&step_at(0, "joined"), "validate")
    .expect("added");
    let written = super::json_of(&edited);
    // The default of `validate` is `m:m`, the first word of its choice.
    assert_eq!(
        written["steps"][0]["call"]["arguments"]["validate"],
        json!({ "choice": "m:1" })
    );
}

#[test]
fn an_option_that_polars_refuses_every_other_word_of_cannot_be_added_and_says_why() {
    // Beside a cross join Polars refuses every way to validate that is not its default.
    let cross = step(
        "joined",
        "LazyFrame.join",
        json!({ "other": { "table": "members" }, "how": { "choice": "cross" } }),
    );
    let error = refused(read(vec![cross]).add_option(&step_at(0, "joined"), "validate"));
    let EditProblem::CannotAdd(refusal) = error.problem() else {
        panic!("{error:?}");
    };
    assert!(
        matches!(
            refusal.source(),
            dageist_engine_contract::RefusalSource::Polars(_)
        ),
        "{refusal:?}"
    );
    assert!(!refusal.reason().is_empty());
    assert_eq!(
        error.location(),
        &inside(0, "joined", vec![parameter("validate")])
    );
}

/// A step that selects one expression: the method or the function `id` with `arguments`.
fn selecting(id: &str, arguments: Json) -> Json {
    let called = call(id, arguments);
    let expression = if id.starts_with("polars.") {
        expression_from(called, Vec::new())
    } else {
        col_then("a", vec![called])
    };
    step(
        "selected",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression]) }),
    )
}

/// The `Location` of the call that [`selecting`] makes of `id`.
fn selected(id: &str) -> Location {
    let segment = if id.starts_with("polars.") {
        Segment::Root
    } else {
        Segment::Method(0)
    };
    inside(
        0,
        "selected",
        vec![parameter("exprs"), Segment::Item(0), segment],
    )
}

#[test]
fn a_week_mask_is_added_as_the_seven_days_that_polars_takes_without_one() {
    // `week_mask=(True, True, True, True, True, False, False)` in the signature of each function:
    // Monday to Friday are business days.
    let working_week = many(
        [true, true, true, true, true, false, false]
            .map(boolean)
            .to_vec(),
    );
    for id in [
        "Expr.dt.add_business_days",
        "Expr.dt.is_business_day",
        "polars.business_day_count",
    ] {
        let edited = read(vec![selecting(id, json!({}))])
            .add_option(&selected(id), "week_mask")
            .unwrap_or_else(|error| panic!("{id}: {error:?}"));
        assert_steps(
            &edited,
            vec![selecting(id, json!({ "week_mask": working_week }))],
        );
    }
}

/// A step that holds a call of `entry` with no argument, and the `Location` of the call. `None` for
/// a reader or a writer entry, which stands in no step.
fn bare(entry: &Entry) -> Option<(Json, Location)> {
    let id = entry.id().as_str();
    let grouped = |begins: &str, methods: Vec<Json>| {
        let mut step = step("grouped", begins, json!({}));
        step["methods"] = Json::Array(methods);
        step
    };
    let finishing = || call("LazyGroupBy.first", json!({}));
    let method = |at: usize| inside(0, "grouped", vec![Segment::Method(at)]);
    Some(match entry.kind() {
        EntryKind::Expression | EntryKind::Function => (selecting(id, json!({})), selected(id)),
        EntryKind::Condition | EntryKind::ConditionStep | EntryKind::ConditionEnd => {
            // A condition that holds the call.
            let condition: &[&str] = if id == "Then.otherwise" {
                &["When.then", "Then.otherwise"]
            } else {
                &[
                    "When.then",
                    "Then.when",
                    "ChainedWhen.then",
                    "ChainedThen.when",
                    "ChainedWhen.then",
                    "ChainedThen.otherwise",
                ]
            };
            let segment = if id == "polars.when" {
                Segment::Root
            } else {
                Segment::Method(
                    condition
                        .iter()
                        .position(|method| *method == id)
                        .unwrap_or_else(|| panic!("the condition has no {id}")),
                )
            };
            let methods = condition
                .iter()
                .map(|method| call(method, json!({})))
                .collect();
            let expression = expression_from(call("polars.when", json!({})), methods);
            (
                step(
                    "selected",
                    "LazyFrame.select",
                    json!({ "exprs": many(vec![expression]) }),
                ),
                inside(
                    0,
                    "selected",
                    vec![parameter("exprs"), Segment::Item(0), segment],
                ),
            )
        }
        EntryKind::Frame => (step("framed", id, json!({})), step_at(0, "framed")),
        EntryKind::Grouping => (grouped(id, vec![finishing()]), step_at(0, "grouped")),
        EntryKind::GroupedStep => (
            grouped("LazyFrame.group_by", vec![call(id, json!({})), finishing()]),
            method(0),
        ),
        EntryKind::GroupedEnd => (
            grouped("LazyFrame.group_by", vec![call(id, json!({}))]),
            method(0),
        ),
        EntryKind::Reader | EntryKind::Writer => return None,
    })
}

#[test]
fn an_option_of_any_entry_is_added_unless_it_needs_a_value_or_polars_refuses_its_words() {
    let mut added = 0;
    let mut faults = Vec::new();
    for entry in dageist_catalog::entries() {
        let Some((step, location)) = bare(entry) else {
            continue;
        };
        let written = Document::read(&document(vec![step]), TimeZonePolicy::Validate)
            .unwrap_or_else(|error| panic!("{}: {error:?}", entry.id().as_str()));
        for option in entry.parameters().iter().filter(|option| option.offered()) {
            match written.add_option(&location, option.name()) {
                Ok(_) => added += 1,
                Err(error)
                    if matches!(
                        error.problem(),
                        EditProblem::NeedsValue { .. } | EditProblem::CannotAdd(_)
                    ) => {}
                Err(error) => faults.push(format!(
                    "{} {}: {error:?}",
                    entry.id().as_str(),
                    option.name()
                )),
            }
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
    assert!(added > 0, "no option is added");
}

#[test]
fn an_option_that_is_already_given_is_left_as_it_is() {
    let document = read(vec![sort(json!({ "descending": boolean(false) }))]);
    let edited = document
        .add_option(&step_at(0, "order"), "descending")
        .expect("added");
    assert_eq!(edited, document);
}

#[test]
fn an_option_that_takes_an_expression_is_added_as_one_still_to_be_picked() {
    let edited = read(vec![step(
        "shifting",
        "LazyFrame.select",
        json!({ "exprs": many(vec![col_then("a", vec![call("Expr.shift", json!({}))])]) }),
    )])
    .add_option(
        &inside(
            0,
            "shifting",
            vec![parameter("exprs"), Segment::Item(0), Segment::Method(0)],
        ),
        "fill_value",
    )
    .expect("added");
    let written = super::json_of(&edited);
    assert_eq!(
        written["steps"][0]["call"]["arguments"]["exprs"]["list"][0]["expression"]["methods"][0]["arguments"]
            ["fill_value"],
        hole()
    );
}

#[test]
fn an_option_that_takes_a_literal_cannot_be_added_until_it_has_a_value() {
    let document = read(vec![step("indexed", "LazyFrame.with_row_index", json!({}))]);
    let error = refused(document.add_option(&step_at(0, "indexed"), "name"));
    assert!(matches!(
        error.problem(),
        EditProblem::NeedsValue { parameter: "name" }
    ));
    assert_eq!(
        error.location(),
        &inside(0, "indexed", vec![parameter("name")])
    );
    // It is given its value in the same way as any other argument.
    let edited = document
        .set_argument(
            &inside(0, "indexed", vec![parameter("name")]),
            Value::String("row".to_owned()),
        )
        .expect("set");
    assert_steps(
        &edited,
        vec![step(
            "indexed",
            "LazyFrame.with_row_index",
            json!({ "name": { "string": "row" } }),
        )],
    );
}

#[test]
fn an_option_the_entry_does_not_have_is_refused_by_name() {
    let error = refused(read(vec![sort(json!({}))]).add_option(&step_at(0, "order"), "colour"));
    let EditProblem::Refused(Cause::Arguments(BuildError::UnknownParameter { parameter })) =
        error.problem()
    else {
        panic!("{error:?}");
    };
    assert_eq!(parameter, "colour");
    assert_eq!(
        error.location(),
        &inside(0, "order", vec![parameter_named("colour")])
    );
}

fn parameter_named(name: &str) -> Segment {
    parameter(name)
}

#[test]
fn a_test_added_to_a_filter_is_an_equality_with_no_part_picked() {
    let filter = |tests: Vec<Json>| {
        step(
            "kept",
            "LazyFrame.filter",
            json!({ "predicates": many(tests) }),
        )
    };
    let existing = expression_from(
        crate::support::col_call("a"),
        vec![call("Expr.gt", json!({ "other": integer_literal(3) }))],
    );
    let document = read(vec![filter(vec![existing.clone()])]);
    let edited = document
        .insert_predicate(&inside(0, "kept", vec![parameter("predicates")]), 0)
        .expect("added");
    let started = expression_from(
        json!({ "hole": null }),
        vec![call("Expr.eq", json!({ "other": hole() }))],
    );
    assert_steps(&edited, vec![filter(vec![started, existing])]);
}

#[test]
fn an_entry_is_added_to_pairs_and_taken_away_by_its_key_or_its_value() {
    let rename = |entries: Vec<(&str, &str)>| {
        step(
            "renamed",
            "LazyFrame.rename",
            json!({ "mapping": { "pairs": entries
                .into_iter()
                .map(|(from, to)| json!([{ "columns": [from] }, { "string": to }]))
                .collect::<Vec<_>>() } }),
        )
    };
    let mapping = inside(0, "renamed", vec![parameter("mapping")]);
    let document = read(vec![rename(vec![("a", "x")])]);
    let added = document
        .insert_pair(
            &mapping,
            1,
            Value::Columns(vec!["b".to_owned()]),
            Value::String("y".to_owned()),
        )
        .expect("added");
    assert_steps(&added, vec![rename(vec![("a", "x"), ("b", "y")])]);
    let removed = added
        .remove_pair(&inside(
            0,
            "renamed",
            vec![parameter("mapping"), Segment::Value(0)],
        ))
        .expect("removed");
    assert_steps(&removed, vec![rename(vec![("b", "y")])]);
    let by_key = added
        .remove_pair(&inside(
            0,
            "renamed",
            vec![parameter("mapping"), Segment::Key(1)],
        ))
        .expect("removed");
    assert_steps(&by_key, vec![rename(vec![("a", "x")])]);
}

#[test]
fn a_column_is_moved_within_a_list_of_columns() {
    let document = read(vec![step(
        "dropped",
        "LazyFrame.drop",
        json!({ "columns": columns_of(&["a", "b", "c"]) }),
    )]);
    let item = |at| inside(0, "dropped", vec![parameter("columns"), Segment::Item(at)]);
    let expected = |names: &[&str]| {
        vec![step(
            "dropped",
            "LazyFrame.drop",
            json!({ "columns": columns_of(names) }),
        )]
    };
    let forward = document.move_item(&item(0), 2).expect("moved forward");
    assert_steps(&forward, expected(&["b", "c", "a"]));
    let back = document.move_item(&item(2), 0).expect("moved back");
    assert_steps(&back, expected(&["c", "a", "b"]));
    let same = document.move_item(&item(1), 1).expect("left where it is");
    assert_steps(&same, expected(&["a", "b", "c"]));
}

#[test]
fn a_key_moved_in_a_sort_takes_its_per_key_option_with_it() {
    let document = read(vec![sort(
        json!({ "descending": many(vec![boolean(true), boolean(false)]) }),
    )]);
    let edited = document
        .move_item(
            &inside(0, "order", vec![parameter("by"), Segment::Item(0)]),
            1,
        )
        .expect("moved");
    assert_steps(
        &edited,
        vec![step(
            "order",
            "LazyFrame.sort",
            json!({
                "by": many(vec![column_argument("b"), column_argument("a")]),
                "descending": many(vec![boolean(false), boolean(true)]),
            }),
        )],
    );
}

#[test]
fn a_key_moved_in_the_more_keys_of_a_sort_moves_its_value_of_the_per_key_option() {
    let document = read(vec![step(
        "order",
        "LazyFrame.sort",
        json!({
            "by": many(vec![column_argument("a")]),
            "more_by": many(vec![column_argument("b"), column_argument("c")]),
            "descending": many(vec![boolean(true), boolean(false), boolean(true)]),
        }),
    )]);
    let edited = document
        .move_item(
            &inside(0, "order", vec![parameter("more_by"), Segment::Item(0)]),
            1,
        )
        .expect("moved");
    // `b` was the second key and `c` the third, so only those two values change positions.
    assert_steps(
        &edited,
        vec![step(
            "order",
            "LazyFrame.sort",
            json!({
                "by": many(vec![column_argument("a")]),
                "more_by": many(vec![column_argument("c"), column_argument("b")]),
                "descending": many(vec![boolean(true), boolean(true), boolean(false)]),
            }),
        )],
    );
}

#[test]
fn an_item_is_not_moved_to_a_position_that_is_not_one_or_from_a_position_that_is_not_an_item() {
    let document = read(vec![drop_columns()]);
    let list = inside(0, "dropped", vec![parameter("columns")]);
    let first = list.clone().then(Segment::Item(0));
    let error = refused(document.move_item(&first, 2));
    // The position is the list's to refuse, so the error is at the list.
    assert_eq!(error.location(), &list);
    assert!(matches!(
        error.problem(),
        EditProblem::OutOfBounds {
            index: 2,
            length: 2
        }
    ));
    let past = list.clone().then(Segment::Item(5));
    assert!(matches!(
        refused(document.move_item(&past, 0)).problem(),
        EditProblem::Absent
    ));
    assert!(matches!(
        refused(document.move_item(&list, 0)).problem(),
        EditProblem::WrongLocation { .. }
    ));
}

#[test]
fn an_entry_is_moved_among_the_entries_of_pairs_by_its_key_or_its_value() {
    let rename = |entries: Vec<(&str, &str)>| {
        step(
            "renamed",
            "LazyFrame.rename",
            json!({ "mapping": { "pairs": entries
                .into_iter()
                .map(|(from, to)| json!([{ "columns": [from] }, { "string": to }]))
                .collect::<Vec<_>>() } }),
        )
    };
    let part = |segment| inside(0, "renamed", vec![parameter("mapping"), segment]);
    let document = read(vec![rename(vec![("a", "x"), ("b", "y"), ("c", "z")])]);
    let by_key = document
        .move_pair(&part(Segment::Key(0)), 2)
        .expect("moved");
    assert_steps(
        &by_key,
        vec![rename(vec![("b", "y"), ("c", "z"), ("a", "x")])],
    );
    let by_value = document
        .move_pair(&part(Segment::Value(2)), 0)
        .expect("moved");
    assert_steps(
        &by_value,
        vec![rename(vec![("c", "z"), ("a", "x"), ("b", "y")])],
    );
    let beyond = refused(document.move_pair(&part(Segment::Key(0)), 3));
    assert!(matches!(
        beyond.problem(),
        EditProblem::OutOfBounds {
            index: 3,
            length: 3
        }
    ));
    let none = refused(document.move_pair(&part(Segment::Key(4)), 0));
    assert!(matches!(none.problem(), EditProblem::Absent));
}

fn shifted(n: Json) -> Json {
    step(
        "shifting",
        "LazyFrame.select",
        json!({ "exprs": many(vec![col_then("a", vec![call("Expr.shift", json!({ "n": n }))])]) }),
    )
}

#[test]
fn the_argument_of_a_method_inside_an_expression_is_set_through_the_expression() {
    let document = read(vec![shifted(integer_literal(1))]);
    let n = inside(
        0,
        "shifting",
        vec![
            parameter("exprs"),
            Segment::Item(0),
            Segment::Method(0),
            parameter("n"),
        ],
    );
    let edited = document
        .set_argument(
            &n,
            Value::Expression(literal_expression(&Literal::Integer(2)).expect("a literal")),
        )
        .expect("set");
    assert_steps(&edited, vec![shifted(integer_literal(2))]);
    let input = document
        .set_argument(&n, Value::Expression(Expression::input("holidays")))
        .expect("set");
    assert_steps(
        &input,
        vec![shifted(expression_from(
            json!({ "input": "holidays" }),
            vec![],
        ))],
    );
    let cleared = edited.clear_argument(&n).expect("cleared");
    assert_steps(
        &cleared,
        vec![step(
            "shifting",
            "LazyFrame.select",
            json!({ "exprs": many(vec![col_then("a", vec![call("Expr.shift", json!({}))])]) }),
        )],
    );
}

#[test]
fn a_float_literal_is_an_expression_of_a_float() {
    let edited = read(vec![shifted(integer_literal(1))])
        .set_argument(
            &inside(
                0,
                "shifting",
                vec![
                    parameter("exprs"),
                    Segment::Item(0),
                    Segment::Method(0),
                    parameter("n"),
                ],
            ),
            Value::Expression(literal_expression(&Literal::Float(1.5)).expect("a literal")),
        )
        .expect("set");
    assert_steps(
        &edited,
        vec![shifted(expression_from(
            call("polars.lit", json!({ "value": { "float": 1.5 } })),
            vec![],
        ))],
    );
}

#[test]
fn an_argument_of_the_wrong_type_is_refused_at_the_item_it_was_put_in() {
    let error = refused(read(vec![drop_columns()]).set_argument(
        &inside(0, "dropped", vec![parameter("columns"), Segment::Item(0)]),
        Value::Integer(5),
    ));
    assert!(matches!(
        error.problem(),
        EditProblem::Refused(Cause::Arguments(BuildError::WrongKind {
            parameter,
            ..
        })) if parameter.as_ref() == "columns"
    ));
    assert_eq!(
        error.location(),
        &inside(0, "dropped", vec![parameter("columns"), Segment::Item(0)])
    );
}

#[test]
fn a_float_that_is_not_finite_is_refused_where_it_was_put() {
    let document = read(vec![step(
        "close",
        "LazyFrame.select",
        json!({ "exprs": many(vec![col_then("a", vec![call("Expr.is_close", json!({ "other": column_argument("b") }))])]) }),
    )]);
    let error = refused(document.set_argument(
        &inside(
            0,
            "close",
            vec![
                parameter("exprs"),
                Segment::Item(0),
                Segment::Method(0),
                parameter("abs_tol"),
            ],
        ),
        Value::Float(f64::NAN),
    ));
    assert!(matches!(
        error.problem(),
        EditProblem::Refused(Cause::NotFinite)
    ));
}

fn gather(indices: Json) -> Json {
    step(
        "gathered",
        "LazyFrame.gather",
        json!({ "indices": indices }),
    )
}

#[test]
fn an_integer_list_literal_is_held_as_the_list_by_a_parameter_that_takes_one() {
    let document = read(vec![gather(integer_literal(0))]);
    let list = |items: Vec<Literal>| {
        Value::Expression(literal_expression(&Literal::List(items)).expect("a list"))
    };
    let location = inside(0, "gathered", vec![parameter("indices")]);
    let edited = document
        .set_argument(
            &location,
            list(vec![Literal::Integer(1), Literal::Integer(3)]),
        )
        .expect("set");
    assert_steps(
        &edited,
        vec![gather(many(vec![
            json!({ "integer": 1 }),
            json!({ "integer": 3 }),
        ]))],
    );
    // A list that holds more than integers stays the literal, which the walk refuses there.
    let kept = document
        .set_argument(
            &location,
            list(vec![Literal::Integer(1), Literal::String("a".to_owned())]),
        )
        .expect("set");
    assert!(
        kept.write().contains("polars.lit"),
        "the literal stays: {}",
        kept.write()
    );
}

fn binned(bins: Json) -> Json {
    step(
        "binned",
        "LazyFrame.select",
        json!({ "exprs": many(vec![col_then("a", vec![call("Expr.hist", json!({ "bins": bins }))])]) }),
    )
}

#[test]
fn a_numeric_list_literal_is_held_as_the_list_by_the_edges_of_a_histogram() {
    let document = read(vec![binned(integer_literal(0))]);
    let list = |items: Vec<Literal>| {
        Value::Expression(literal_expression(&Literal::List(items)).expect("a list"))
    };
    let location = inside(
        0,
        "binned",
        vec![
            parameter("exprs"),
            Segment::Item(0),
            Segment::Method(0),
            parameter("bins"),
        ],
    );
    for (items, held) in [
        (
            vec![Literal::Integer(1), Literal::Integer(3)],
            vec![json!({ "integer": 1 }), json!({ "integer": 3 })],
        ),
        (
            vec![Literal::Float(1.5), Literal::Float(2.5)],
            vec![json!({ "float": 1.5 }), json!({ "float": 2.5 })],
        ),
        (
            vec![Literal::Float(2.5), Literal::Integer(9)],
            vec![json!({ "float": 2.5 }), json!({ "integer": 9 })],
        ),
        (Vec::new(), Vec::new()),
    ] {
        let edited = document.set_argument(&location, list(items)).expect("set");
        assert_steps(&edited, vec![binned(many(held))]);
    }
    // A list that holds more than numeric values stays the literal, which the walk refuses there.
    let kept = document
        .set_argument(
            &location,
            list(vec![Literal::Integer(1), Literal::String("a".to_owned())]),
        )
        .expect("set");
    assert!(
        kept.write().contains("polars.lit"),
        "the literal stays: {}",
        kept.write()
    );
}

#[test]
fn a_list_with_a_float_is_no_list_of_the_indices_of_a_gather() {
    let document = read(vec![gather(integer_literal(0))]);
    let location = inside(0, "gathered", vec![parameter("indices")]);
    let floats = literal_expression(&Literal::List(vec![Literal::Float(1.5)])).expect("a list");
    let kept = document
        .set_argument(&location, Value::Expression(floats))
        .expect("set");
    assert!(
        kept.write().contains("polars.lit"),
        "the literal stays: {}",
        kept.write()
    );
}
