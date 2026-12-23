//! What the walk decides of `join_asof`: the parameters its keys are given in, its `tolerance`,
//! its `strategy` and its `by` columns, each beside the dtypes of the keys and the columns. The
//! grids of the engine-fuzz package hold the same rules to Polars cell by cell.

use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::polars::{DurationError, DurationUse, TemporalDtype};
use dageist_engine_contract::{
    Dtype, Field, Inputs, RefusalSource, Schema, TimeUnit, TimeZonePolicy,
};
use serde_json::{Value, json};

use crate::support::{
    FixtureEngine, RequestContext, call, col_then, column_argument, document, expression_from,
    schema, step,
};

fn opaque(name: &str) -> Dtype {
    Dtype::Unclassified {
        name: name.to_owned(),
        display: name.to_lowercase(),
    }
}

fn table() -> Schema {
    schema([
        ("i", Dtype::Int64),
        ("f", Dtype::Float64),
        ("d", Dtype::Date),
        ("t", Dtype::Datetime(TimeUnit::Microseconds, None)),
        ("s", Dtype::String),
        ("b", Dtype::Boolean),
        ("c", opaque("Categorical")),
        ("e", opaque("Enum")),
        ("x", opaque("Binary")),
        ("m0", Dtype::Decimal(38, 0)),
        ("m2", Dtype::Decimal(38, 2)),
        ("n", Dtype::Null),
        ("l", Dtype::List(Box::new(Dtype::Int64))),
        (
            "ls",
            Dtype::List(Box::new(Dtype::Struct(vec![Field::new("z", Dtype::Int64)]))),
        ),
        ("st", Dtype::Struct(vec![Field::new("z", Dtype::Int64)])),
    ])
}

/// The column `name`, as a key.
fn key(name: &str) -> Value {
    column_argument(name)
}

fn names(names: &[&str]) -> Value {
    json!({ "list": names.iter().map(|name| json!({ "columns": [name] })).collect::<Vec<_>>() })
}

/// What `reply` of a duration question the fixture gives, which a test chooses.
fn accepted(_: &str, using: DurationUse, _: &TemporalDtype) -> Result<(), DurationError> {
    assert_eq!(using, DurationUse::Tolerance);
    Ok(())
}

fn refused(_: &str, using: DurationUse, _: &TemporalDtype) -> Result<(), DurationError> {
    assert_eq!(using, DurationUse::Tolerance);
    Err(DurationError::new("cannot use month offset".to_owned()))
}

fn walked_by(
    engine: &FixtureEngine,
    mine: &Schema,
    theirs: Schema,
    arguments: Value,
) -> Result<Walk, dageist_engine_contract::EngineError> {
    walked_beside(engine, mine, Some(theirs), arguments)
}

/// The walk of a `join_asof` of `mine` with the table `theirs`, or with one that is not
/// connected.
fn walked_beside(
    engine: &FixtureEngine,
    mine: &Schema,
    theirs: Option<Schema>,
    mut arguments: Value,
) -> Result<Walk, dageist_engine_contract::EngineError> {
    arguments["other"] = json!({ "table": "other" });
    let text = document(vec![step("s", "LazyFrame.join_asof", arguments)]);
    let document = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
    let mut inputs = Inputs::new();
    if let Some(theirs) = theirs {
        inputs
            .add_frame("other", "Other", &engine.frame(theirs))
            .expect("a first input");
    }
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine.context(&request);
    document.steps()[0].walk(
        0,
        mine,
        &inputs.facts(context.engine, context.request),
        context.questions(),
    )
}

/// The walk of a `join_asof` of [`table`] with itself.
fn walked(arguments: Value) -> Walk {
    walked_by(
        &FixtureEngine::with_duration(accepted),
        &table(),
        table(),
        arguments,
    )
    .expect("the fixture answers")
}

/// The rule of the refusal and the parameter it is at, where the walk refuses.
fn rule_of(walk: &Walk) -> Option<(String, String)> {
    walk.refusal().map(|found| {
        let name = match found.refusal().source() {
            RefusalSource::Rule(rule) => rule.name().to_owned(),
            other => format!("{other:?}"),
        };
        (name, found.location().to_string())
    })
}

fn at(rule: &str, parameter: &str) -> Option<(String, String)> {
    Some((rule.to_owned(), format!("step \"s\", {parameter}")))
}

/// `arguments` beside `on` the key `name`.
fn on(name: &str, mut arguments: Value) -> Value {
    arguments["on"] = key(name);
    arguments
}

#[test]
fn an_asof_join_takes_its_key_and_by_columns_in_one_form_and_on_both_sides() {
    let paired = |parameter| at("asof-keys-are-paired", parameter);
    let rule = |arguments| rule_of(&walked(arguments));
    assert_eq!(rule(on("i", json!({}))), None);
    assert_eq!(
        rule(json!({ "left_on": key("i"), "right_on": key("f") })),
        None
    );
    assert_eq!(
        rule(on("i", json!({ "left_on": key("i") }))),
        paired("left_on")
    );
    assert_eq!(
        rule(on("i", json!({ "right_on": key("i") }))),
        paired("right_on")
    );
    assert_eq!(rule(json!({ "left_on": key("i") })), paired("left_on"));
    assert_eq!(rule(json!({ "right_on": key("i") })), paired("right_on"));
    assert_eq!(
        rule(json!({})),
        Some(("asof-keys-are-paired".to_owned(), "step \"s\"".to_owned()))
    );
    assert_eq!(
        rule(on(
            "i",
            json!({ "by": names(&["s"]), "by_left": names(&["s"]) })
        )),
        paired("by_left")
    );
    assert_eq!(
        rule(on(
            "i",
            json!({ "by": names(&["s"]), "by_right": names(&["s"]) })
        )),
        paired("by_right")
    );
    assert_eq!(
        rule(on("i", json!({ "by_left": names(&["s"]) }))),
        paired("by_left")
    );
    assert_eq!(
        rule(on("i", json!({ "by_right": names(&["s"]) }))),
        paired("by_right")
    );
    assert_eq!(
        rule(on(
            "i",
            json!({ "by_left": names(&["s", "b"]), "by_right": names(&["s"]) })
        )),
        paired("by_right")
    );
}

#[test]
fn an_asof_join_takes_an_ordered_key_and_nearest_a_key_with_a_distance() {
    for name in ["n", "l", "ls", "st"] {
        assert_eq!(
            rule_of(&walked(on(name, json!({})))),
            at("asof-key-is-ordered", "on"),
            "{name}"
        );
    }
    for name in ["i", "f", "d", "t", "s", "b", "c", "e", "x", "m2"] {
        assert_eq!(rule_of(&walked(on(name, json!({})))), None, "{name}");
    }
    let nearest = |name| {
        rule_of(&walked(on(
            name,
            json!({ "strategy": { "choice": "nearest" } }),
        )))
    };
    for name in ["s", "b", "c", "x"] {
        assert_eq!(
            nearest(name),
            at("asof-nearest-needs-a-distance", "on"),
            "{name}"
        );
    }
    for name in ["i", "f", "d", "t", "e", "m2"] {
        assert_eq!(nearest(name), None, "{name}");
    }
    // The key of each table is read apart, where `on` names both.
    let walk = walked_by(
        &FixtureEngine::with_duration(accepted),
        &table(),
        schema([("i", Dtype::String)]),
        on("i", json!({ "strategy": { "choice": "nearest" } })),
    )
    .expect("the fixture answers");
    assert_eq!(rule_of(&walk), at("asof-nearest-needs-a-distance", "on"));
    let walk = walked_by(
        &FixtureEngine::with_duration(accepted),
        &table(),
        schema([("k", Dtype::Null)]),
        json!({ "left_on": key("i"), "right_on": key("k") }),
    )
    .expect("the fixture answers");
    assert_eq!(rule_of(&walk), at("asof-key-is-ordered", "right_on"));
}

#[test]
fn an_asof_join_takes_a_tolerance_that_is_a_distance_its_key_bounds() {
    let rule =
        |name, tolerance: Value| rule_of(&walked(on(name, json!({ "tolerance": tolerance }))));
    let distance = at("asof-tolerance-is-a-distance", "tolerance");
    for tolerance in [
        json!({ "integer": -1 }),
        json!({ "float": -0.5 }),
        json!({ "boolean": true }),
    ] {
        assert_eq!(rule("i", tolerance.clone()), distance, "{tolerance}");
    }
    assert_eq!(rule("i", json!({ "integer": 0 })), None);
    assert_eq!(rule("i", json!({ "boolean": null })), None);
    // A float of 2^128 or more is read by no key that is no float.
    let past = json!({ "float": 340_282_366_920_938_463_463_374_607_431_768_211_456.0_f64 });
    assert_eq!(
        rule("i", past.clone()),
        at("asof-tolerance-is-a-distance", "on")
    );
    assert_eq!(rule("f", past), None);
    let fits = at("asof-tolerance-fits-the-key", "on");
    for name in ["s", "b", "c", "x"] {
        assert_eq!(rule(name, json!({ "integer": 1 })), fits, "{name}");
    }
    for name in ["i", "f", "d", "t", "e", "m0"] {
        assert_eq!(rule(name, json!({ "integer": 1 })), None, "{name}");
    }
    assert_eq!(
        rule("m2", json!({ "integer": 1 })),
        at("asof-tolerance-is-not-scaled", "on")
    );
    for name in ["i", "f", "e", "s"] {
        assert_eq!(rule(name, json!({ "string": "1d" })), fits, "{name}");
    }
    for name in ["d", "t"] {
        assert_eq!(rule(name, json!({ "string": "1d" })), None, "{name}");
    }
}

/// The dtype of a key that is no column alone is read from the class of the expression, and what
/// the walk cannot tell of it is refused where Polars panics or matches other rows for some dtype.
#[test]
fn an_asof_join_refuses_a_key_of_an_unknown_dtype_where_some_dtype_panics() {
    let unknown = column_argument("zz");
    let walk = |arguments: Value| {
        let mut arguments = arguments;
        arguments["on"] = unknown.clone();
        walked(arguments)
    };
    let plain = walk(json!({}));
    assert_eq!(plain.refusal(), None);
    assert!(plain.not_known().is_some());
    assert_eq!(
        rule_of(&walk(json!({ "tolerance": { "string": "1d" } }))),
        at("asof-tolerance-fits-the-key", "on")
    );
    assert_eq!(
        rule_of(&walk(json!({
            "strategy": { "choice": "nearest" },
            "by": names(&["s"]),
        }))),
        at("asof-nearest-needs-a-distance", "on")
    );
    assert_eq!(
        rule_of(&walk(json!({ "strategy": { "choice": "nearest" } }))),
        None
    );
}

/// A key that is still to be picked is judged once it is, so that the step of a key not yet chosen
/// is refused nothing of it.
#[test]
fn an_asof_join_judges_no_key_that_is_still_to_be_picked() {
    let walk = walked(on_hole(json!({
        "tolerance": { "string": "1d" },
        "strategy": { "choice": "nearest" },
        "by": names(&["s"]),
    })));
    assert_eq!(walk.refusal(), None);
}

/// `arguments` beside `on` a key that is still to be picked.
fn on_hole(mut arguments: Value) -> Value {
    arguments["on"] = json!({ "expression": { "root": { "hole": null }, "methods": [] } });
    arguments
}

/// The duration question is asked of a duration string, of the use a `tolerance` is, and each of
/// its answers is the walk's: an allowed string, a refused one, in the words the engine gives, and
/// an engine that fails.
#[test]
fn an_asof_join_asks_the_engine_of_a_duration_tolerance() {
    let month = json!({ "tolerance": { "string": "1mo" } });
    assert_eq!(rule_of(&walked(on("d", month.clone()))), None);
    let walk = walked_by(
        &FixtureEngine::with_duration(refused),
        &table(),
        table(),
        on("d", month.clone()),
    )
    .expect("the fixture answers");
    assert_eq!(rule_of(&walk), at("duration-is-valid", "tolerance"));
    let reason = walk
        .refusal()
        .expect("refused")
        .refusal()
        .reason()
        .to_owned();
    assert!(reason.ends_with("cannot use month offset"), "{reason}");
    let failed = walked_by(
        &FixtureEngine::with_failing_duration(),
        &table(),
        table(),
        on("d", month),
    );
    assert!(failed.expect_err("the engine failed").is_cancelled());
}

#[test]
fn an_asof_join_matches_by_columns_of_one_dtype_that_are_given_and_grouped_once() {
    let rule = |arguments: Value| rule_of(&walked(on("i", arguments)));
    assert_eq!(rule(json!({ "by": names(&["s"]) })), None);
    assert_eq!(rule(json!({ "by": names(&["s", "l"]) })), None);
    assert_eq!(
        rule(json!({ "by": names(&[]) })),
        at("asof-by-is-not-empty", "by")
    );
    assert_eq!(
        rule(json!({ "by_left": names(&[]), "by_right": names(&[]) })),
        at("asof-by-is-not-empty", "by_left")
    );
    for name in ["l", "ls", "st"] {
        assert_eq!(
            rule(json!({ "by": names(&[name]) })),
            at("asof-by-column-is-not-nested-alone", "by"),
            "{name}"
        );
        // A pair written twice is one column.
        assert_eq!(
            rule(json!({ "by": names(&[name, name]) })),
            at("asof-by-column-is-not-nested-alone", "by"),
            "{name} twice"
        );
    }
    assert_eq!(
        rule(json!({ "by_left": names(&["s", "s"]), "by_right": names(&["s", "s"]) })),
        None
    );
    assert_eq!(
        rule(json!({ "by_left": names(&["s", "s"]), "by_right": names(&["s", "c"]) })),
        at("asof-by-names-are-paired-once", "by_left")
    );
    assert_eq!(
        rule(json!({ "by_left": names(&["s", "c"]), "by_right": names(&["s", "s"]) })),
        at("asof-by-names-are-paired-once", "by_left")
    );
    let walk = walked(on(
        "i",
        json!({ "by_left": names(&["i"]), "by_right": names(&["d"]) }),
    ));
    assert_eq!(
        rule_of(&walk),
        at("asof-by-columns-share-a-dtype", "by_left")
    );
    assert_eq!(walk.refusal().expect("refused").column(), Some("i"));
    // Two dtypes of one stored dtype, which Polars matches by their numbers.
    let other = schema([
        ("i", Dtype::Int64),
        ("w", Dtype::Datetime(TimeUnit::Microseconds, None)),
    ]);
    let walk = walked_by(
        &FixtureEngine::with_duration(accepted),
        &schema([("i", Dtype::Int64), ("w", Dtype::Int64)]),
        other,
        on("i", json!({ "by": names(&["w"]) })),
    )
    .expect("the fixture answers");
    assert_eq!(rule_of(&walk), at("asof-by-columns-share-a-dtype", "by"));
    // A key that its table lacks is Polars' to refuse.
    assert_eq!(rule(json!({ "by": names(&["zz"]) })), None);
}

/// A key is judged in the contexts of the keys of `join`, where an alias is no key.
#[test]
fn an_asof_join_key_stands_as_a_join_key_does() {
    let aliased = col_then(
        "i",
        vec![call("Expr.alias", json!({ "name": { "string": "a" } }))],
    );
    let walk = walked(json!({ "on": aliased }));
    assert_eq!(rule_of(&walk), at("alias-is-no-join-key", "on, method 1"));
}

/// Where the other table is not connected its schema is not known, and so neither is the dtype of
/// the key read from it: the step cannot be told, where a rule would refuse the key for a dtype
/// the walk has not seen.
#[test]
fn an_asof_join_cannot_tell_a_right_key_of_a_table_whose_schema_is_not_known() {
    let by_on = |given: Value| on("i", given);
    let by_right_on = |mut given: Value| {
        given["left_on"] = key("i");
        given["right_on"] = key("i");
        given
    };
    let tolerance = json!({ "tolerance": { "integer": 1 } });
    let nearest = json!({ "strategy": { "choice": "nearest" }, "by": names(&["s"]) });
    for (parameter, arguments) in [
        ("on", by_on(tolerance.clone())),
        ("on", by_on(nearest.clone())),
        ("right_on", by_right_on(tolerance)),
        ("right_on", by_right_on(nearest)),
    ] {
        let walk = walked_beside(
            &FixtureEngine::with_duration(accepted),
            &table(),
            None,
            arguments,
        )
        .expect("the fixture answers");
        assert_eq!(walk.refusal(), None, "{parameter}");
        let said = walk.not_known().expect("the step cannot be told");
        assert!(
            said.contains("the schema of the other table is not known"),
            "{parameter}: {said}"
        );
    }
}

/// A right key whose dtype the walk knows without the other table, as that of a `String` literal,
/// is judged by it where the other table is not connected: the `tolerance` refuses it beside each
/// table.
#[test]
fn an_asof_join_judges_a_right_key_of_a_known_dtype_without_the_other_table() {
    let literal = expression_from(
        call("polars.lit", json!({ "value": { "string": "a" } })),
        vec![],
    );
    let walk = walked_beside(
        &FixtureEngine::with_duration(accepted),
        &table(),
        None,
        json!({ "left_on": key("i"), "right_on": literal, "tolerance": { "integer": 1 } }),
    )
    .expect("the fixture answers");
    assert_eq!(
        rule_of(&walk),
        at("asof-tolerance-fits-the-key", "right_on")
    );
}
