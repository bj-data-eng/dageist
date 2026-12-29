//! The offers commands through Tauri's IPC layer, and the snapshots of what
//! they return. Every expected value is worked out by hand from what Polars
//! does with the combination and what the tables of allowed combinations say
//! of it, not read from a run.

use std::fmt::Write as _;
use std::time::Instant;

use dageist_catalog::allowed::{Context, Nested, Outer, Representative, ResultLength};
use dageist_editor::allowed::{After, ConditionState};
use dageist_engine_contract::RequestContext;
use dageist_engine_contract::polars::QuestionContext;
use serde_json::{Value, json};
use tauri::ipc::{CallbackFn, InvokeBody, InvokeResponseBody};
use tauri::test::{INVOKE_KEY, MockRuntime, mock_builder, mock_context, noop_assets};
use tauri::webview::InvokeRequest;
use tauri::{WebviewWindow, WebviewWindowBuilder};

use super::{
    AfterRequest, ArgumentRequest, CandidateRequest, ChosenOptionRequest, ContextPositionRequest,
    InsertionPointRequest, LiteralTargetRequest, ValueTypeRequest, fits_view, offers_view,
    options_view, read_view, step_entries_view, wraps_view,
};
use crate::failure::ErrorView;
use crate::graph::workspace::Workspace;
use crate::report::{ConditionStateView, ResultLengthView};

fn window() -> WebviewWindow<MockRuntime> {
    let app = mock_builder()
        .manage(Workspace::of(
            dageist::Session::new(1),
            crate::test_support::fixture_engine().clone(),
        ))
        .invoke_handler(tauri::generate_handler![
            super::offers_at,
            super::wraps_at,
            super::candidate_fits,
            super::read_literal,
            super::option_offers,
            super::step_entries,
        ])
        .build(mock_context(noop_assets()))
        .expect("the mock application builds");
    WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::default())
        .build()
        .expect("the mock window builds")
}

/// Calls `command` as the view's IPC does, and gives the JSON it answers with
/// or the JSON it rejects with.
fn invoke(command: &str, arguments: Value) -> Result<Value, Value> {
    let request = InvokeRequest {
        cmd: command.into(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: crate::test_support::invoke_origin(),
        body: InvokeBody::Json(arguments),
        headers: tauri::http::HeaderMap::default(),
        invoke_key: INVOKE_KEY.to_owned(),
    };
    match tauri::test::get_ipc_response(&window(), request)? {
        InvokeResponseBody::Json(body) => Ok(serde_json::from_str(&body).expect("JSON")),
        other => panic!("expected JSON, got {other:?}"),
    }
}

fn json_of(view: &impl serde::Serialize) -> Value {
    serde_json::to_value(view).expect("a view serializes")
}

fn outer(name: Outer) -> Vec<ContextPositionRequest> {
    vec![ContextPositionRequest::Outer { name }]
}

/// The request for `after` at `context_positions`, where a scalar is one at schema resolution.
fn at(context_positions: &[ContextPositionRequest], after: AfterRequest) -> InsertionPointRequest {
    InsertionPointRequest {
        context_positions: context_positions.to_vec(),
        after,
        scalar_at_schema_resolution: matches!(
            after,
            AfterRequest::Value {
                result_length: ResultLengthView::Scalar,
                ..
            }
        ),
    }
}

fn value(dtype: Representative, result_length: ResultLengthView) -> AfterRequest {
    AfterRequest::Value {
        dtype,
        result_length,
    }
}

/// The entry `id` of the offers `answer`.
fn offered<'a>(answer: &'a Value, id: &str) -> &'a Value {
    answer["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .find(|entry| entry["entry"] == id)
        .unwrap_or_else(|| panic!("no offer for {id}"))
}

/// The ids of the entries of `answer` that may stand.
fn allowed(answer: &Value) -> Vec<&str> {
    answer["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .filter(|entry| entry["verdict"]["kind"] == "allowed")
        .map(|entry| entry["entry"].as_str().expect("an id"))
        .collect()
}

#[test]
fn what_follows_a_datetime_is_what_polars_allows_of_it_with_the_reason_for_the_rest() {
    let answer = invoke(
        "offers_at",
        json!({
            "contextPositions": [{ "kind": "outer", "name": "select" }],
            "after": { "kind": "value", "dtype": "Datetime(us)", "resultLength": "frameLength" },
            "scalarAtSchemaResolution": false
        }),
    )
    .expect("offers");
    assert_eq!(
        answer["insertionPoint"],
        json!({
            "context": { "outer": "select", "nested": null },
            "after": { "kind": "value", "dtype": "Datetime(us)", "resultLength": "frameLength" },
            "scalarAtSchemaResolution": false
        })
    );
    // The date of a timestamp is a date; its time, a time; the first of them one timestamp.
    let result = |id: &str| {
        (
            offered(&answer, id)["verdict"]["result"].clone(),
            offered(&answer, id)["verdict"]["resultLength"].clone(),
        )
    };
    assert_eq!(
        result("Expr.dt.date"),
        (json!("Date"), json!("frameLength"))
    );
    assert_eq!(
        result("Expr.dt.time"),
        (json!("Time"), json!("frameLength"))
    );
    assert_eq!(
        result("Expr.first"),
        (json!("Datetime(us)"), json!("scalar"))
    );
    assert_eq!(result("Expr.len"), (json!("UInt32"), json!("scalar")));
    // A running sum of timestamps and a length in days of what is no duration are refused by
    // Polars, which says so when it runs rows, and the sum of timestamps when it resolves the
    // schema.
    for id in ["Expr.cum_sum", "Expr.sum", "Expr.dt.total_days"] {
        let verdict = &offered(&answer, id)["verdict"];
        assert_eq!(verdict["kind"], "refused", "{id}");
        assert_eq!(
            verdict["refusal"]["source"],
            json!({
                "by": "polars",
                "stage": if id == "Expr.sum" { "schemaResolution" } else { "execution" }
            }),
            "{id}"
        );
        assert!(
            verdict["refusal"]["reason"]
                .as_str()
                .expect("a reason")
                .contains("datetime"),
            "{id}: {verdict}"
        );
    }
    // A root function is refused after a value by the shape of an expression, and steps are not
    // offered.
    assert_eq!(
        offered(&answer, "polars.col")["verdict"]["refusal"]["source"],
        json!({ "by": "structure" })
    );
    assert!(
        answer["entries"]
            .as_array()
            .expect("entries")
            .iter()
            .all(|entry| !entry["entry"]
                .as_str()
                .expect("an id")
                .starts_with("LazyFrame."))
    );
    // Every entry that is no step is offered or refused, once.
    let not_steps = dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies().stands_in_an_expression())
        .count();
    assert_eq!(
        answer["entries"].as_array().expect("entries").len(),
        not_steps
    );
}

#[test]
fn a_function_is_offered_to_hold_an_expression_as_polars_takes_a_value_of_what_it_has() {
    let asked = |dtype: &str| {
        invoke(
            "wraps_at",
            json!({
                "contextPositions": [{ "kind": "outer", "name": "select" }],
                "after": { "kind": "value", "dtype": dtype, "resultLength": "frameLength" },
                "scalarAtSchemaResolution": false
            }),
        )
        .expect("wraps")
    };
    let datetimes = asked("Datetime(us)");
    assert_eq!(
        datetimes["insertionPoint"],
        json!({
            "context": { "outer": "select", "nested": null },
            "after": { "kind": "value", "dtype": "Datetime(us)", "resultLength": "frameLength" },
            "scalarAtSchemaResolution": false
        })
    );
    // The first of several values may be a timestamp, and the expression goes on as one.
    assert_eq!(
        offered(&datetimes, "polars.coalesce")["verdict"]["result"],
        json!("Datetime(us)")
    );
    // Polars cannot make a `Datetime` of a count since the Unix epoch from a timestamp, and says
    // so.
    let epoch = &offered(&datetimes, "polars.from_epoch")["verdict"];
    assert_eq!(epoch["kind"], "refused");
    assert_eq!(
        epoch["refusal"]["source"],
        json!({ "by": "polars", "stage": "schemaResolution" })
    );
    // An integer is a count since the Unix epoch, which is a timestamp.
    let counts = asked("Int64");
    assert_eq!(
        offered(&counts, "polars.from_epoch")["verdict"]["result"],
        json!("Datetime(us)")
    );
    // A column is picked by its name, so it holds no expression; every other entry is a function,
    // and the methods and steps are not asked of.
    let column = &offered(&counts, "polars.col")["verdict"]["refusal"];
    assert_eq!(column["source"], json!({ "by": "structure" }));
    assert_eq!(
        column["reason"],
        "`polars.col` takes no expression to pass the expression to"
    );
    for entry in counts["entries"].as_array().expect("entries") {
        let id = entry["entry"].as_str().expect("an id");
        let found = dageist_catalog::entry(id).expect("a catalogue entry");
        assert!(
            dageist_catalog::call::CallPosition::Root.accepts(found),
            "{id}"
        );
    }
}

#[test]
fn no_function_holds_an_expression_where_there_is_no_value_yet() {
    for after in [
        json!({ "kind": "root" }),
        json!({ "kind": "condition", "state": "then" }),
    ] {
        let answer = invoke(
            "wraps_at",
            json!({ "contextPositions": [{ "kind": "outer", "name": "select" }], "after": after, "scalarAtSchemaResolution": false }),
        )
        .expect("wraps");
        assert!(allowed(&answer).is_empty(), "{after}");
        assert_eq!(
            offered(&answer, "polars.coalesce")["verdict"]["refusal"]["reason"],
            "no expression to pass to a function: write an expression first"
        );
    }
}

#[test]
fn an_offer_of_rolling_reads_from_the_request_whether_the_receiver_is_a_scalar() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let questions = QuestionContext::new(crate::test_support::fixture_engine().as_ref(), &request);
    let offered = |scalar_at_schema_resolution: bool| {
        // The result length stays one value per row, which the flag does not follow.
        let insertion_point = InsertionPointRequest {
            scalar_at_schema_resolution,
            ..at(
                &outer(Outer::Select),
                value(Representative::Int64, ResultLengthView::FrameLength),
            )
        };
        let answer = json_of(&offers_view(&insertion_point, questions).expect("offers"));
        answer["entries"]
            .as_array()
            .expect("entries")
            .iter()
            .find(|entry| entry["entry"] == "Expr.rolling")
            .expect("an offer of rolling")["verdict"]["result"]
            .clone()
    };
    assert_eq!(offered(true), json!("Int64"));
    assert_eq!(offered(false), json!("List(Int64)"));
}

#[test]
fn a_method_that_takes_an_integer_by_default_is_offered_with_it() {
    let answer = invoke(
        "offers_at",
        json!({
            "contextPositions": [{ "kind": "outer", "name": "select" }],
            "after": { "kind": "value", "dtype": "Datetime(us)", "resultLength": "frameLength" },
            "scalarAtSchemaResolution": false
        }),
    )
    .expect("offers");
    // `shift(n=1)`: one row.
    assert_eq!(
        offered(&answer, "Expr.shift")["argument"],
        json!({ "parameter": "n", "literal": { "kind": "integer", "value": 1, "shown": "1" } })
    );
    // `date` takes no argument, and a refused method is given none.
    assert_eq!(offered(&answer, "Expr.dt.date")["argument"], Value::Null);
    assert_eq!(offered(&answer, "Expr.sum")["argument"], Value::Null);
}

#[test]
fn a_method_whose_first_parameter_defaults_to_none_is_offered_starting_without_it() {
    let answer = invoke(
        "offers_at",
        json!({
            "contextPositions": [{ "kind": "outer", "name": "select" }],
            "after": { "kind": "value", "dtype": "String", "resultLength": "frameLength" },
            "scalarAtSchemaResolution": false
        }),
    )
    .expect("offers");
    // `strip_chars(characters=None)` and its two sides start with no argument for the first
    // parameter, which holds what Polars gives it when it is not given.
    for (id, parameter) in [
        ("Expr.str.strip_chars", "characters"),
        ("Expr.str.strip_chars_start", "characters"),
        ("Expr.str.strip_chars_end", "characters"),
    ] {
        assert_eq!(offered(&answer, id)["leftOut"], json!(parameter), "{id}");
        assert_eq!(offered(&answer, id)["argument"], Value::Null, "{id}");
    }
    // A parameter that must be given, one that starts with a default, and the keys of a window, the
    // first of which is still to be given, are not left out.
    for id in [
        "Expr.over",
        "Expr.str.head",
        "Expr.str.starts_with",
        "Expr.str.to_uppercase",
    ] {
        assert_eq!(offered(&answer, id)["leftOut"], Value::Null, "{id}");
    }
    let shifted = invoke(
        "offers_at",
        json!({
            "contextPositions": [{ "kind": "outer", "name": "select" }],
            "after": { "kind": "value", "dtype": "Datetime(us)", "resultLength": "frameLength" },
            "scalarAtSchemaResolution": false
        }),
    )
    .expect("offers");
    assert_eq!(offered(&shifted, "Expr.shift")["leftOut"], Value::Null);
    // A refused method starts without anything to leave out.
    assert_eq!(
        offered(&shifted, "Expr.str.strip_chars")["leftOut"],
        Value::Null
    );
}

#[test]
fn a_method_that_is_added_starts_with_a_slot_for_each_parameter_it_must_be_given_besides_its_argument()
 {
    let answer = invoke(
        "offers_at",
        json!({
            "contextPositions": [{ "kind": "outer", "name": "select" }],
            "after": { "kind": "value", "dtype": "String", "resultLength": "frameLength" },
            "scalarAtSchemaResolution": false
        }),
    )
    .expect("offers");
    // Python requires these and gives them no default, so a step always gives them: a pattern, and
    // what replaces its matches, which is not the first parameter; and the dtype a cast gives.
    for (id, slots) in [
        ("Expr.str.contains", json!(["pattern"])),
        ("Expr.str.replace", json!(["pattern", "value"])),
        ("Expr.str.replace_all", json!(["pattern", "value"])),
        ("Expr.str.extract", json!(["pattern"])),
        ("Expr.cast", json!(["dtype"])),
        // The first parameter that is an expression is the argument, drawn where the method is.
        ("Expr.str.head", json!([])),
        ("Expr.str.starts_with", json!([])),
        // What has a default, or that Python leaves to `None`, is an option to add.
        ("Expr.str.strip_chars", json!([])),
        ("Expr.str.to_uppercase", json!([])),
        ("Expr.str.pad_start", json!([])),
    ] {
        assert_eq!(offered(&answer, id)["unsetParameters"], slots, "{id}");
    }
}

#[test]
fn the_roots_that_an_expression_may_have_depend_on_its_context() {
    let at = |outer_name: &str| {
        invoke(
            "offers_at",
            json!({
                "contextPositions": [{ "kind": "outer", "name": outer_name }],
                "after": { "kind": "root" },
                "scalarAtSchemaResolution": false
            }),
        )
        .expect("offers")
    };
    // `element` is allowed only in a pivot's aggregate, by a rule; there Polars refuses a column.
    let select = at("select");
    assert_eq!(
        offered(&select, "polars.element")["verdict"]["refusal"]["source"],
        json!({ "by": "rule", "rule": "element-only-in-pivot-aggregate" })
    );
    // A function that makes a `Date`, a `Datetime`, a `Duration`, a range or a repeat is also a
    // root function here.
    assert_eq!(
        allowed(&select),
        [
            "polars.all",
            "polars.all_horizontal",
            "polars.any_horizontal",
            "polars.arctan2",
            "polars.arg_sort_by",
            "polars.arg_where",
            "polars.business_day_count",
            "polars.coalesce",
            "polars.col",
            "polars.concat_arr",
            "polars.concat_list",
            "polars.concat_str",
            "polars.corr",
            "polars.cov",
            "polars.cum_sum_horizontal",
            "polars.date",
            "polars.date_diff",
            "polars.date_range",
            "polars.date_ranges",
            "polars.datetime",
            "polars.datetime_range",
            "polars.datetime_ranges",
            "polars.duration",
            "polars.exclude",
            "polars.first",
            "polars.format",
            "polars.from_epoch",
            "polars.int_range",
            "polars.int_ranges",
            "polars.last",
            "polars.len",
            "polars.linear_space",
            "polars.linear_spaces",
            "polars.list",
            "polars.lit",
            "polars.max_horizontal",
            "polars.mean_horizontal",
            "polars.min_horizontal",
            "polars.nth",
            "polars.ones",
            "polars.repeat",
            "polars.rolling_corr",
            "polars.rolling_cov",
            "polars.row_index",
            "polars.struct",
            "polars.sum_horizontal",
            "polars.time",
            "polars.time_range",
            "polars.time_ranges",
            "polars.when",
            "polars.zeros"
        ]
    );
    let pivot = at("pivot_aggregate");
    assert_eq!(
        allowed(&pivot),
        [
            "polars.all_horizontal",
            "polars.any_horizontal",
            "polars.arctan2",
            "polars.arg_where",
            "polars.business_day_count",
            "polars.coalesce",
            "polars.concat_arr",
            "polars.concat_list",
            "polars.concat_str",
            "polars.corr",
            "polars.cov",
            "polars.cum_sum_horizontal",
            "polars.date",
            "polars.date_diff",
            "polars.date_range",
            "polars.date_ranges",
            "polars.datetime",
            "polars.datetime_range",
            "polars.datetime_ranges",
            "polars.duration",
            "polars.element",
            "polars.first",
            "polars.format",
            "polars.from_epoch",
            "polars.int_range",
            "polars.int_ranges",
            "polars.len",
            "polars.linear_space",
            "polars.linear_spaces",
            "polars.list",
            "polars.lit",
            "polars.max_horizontal",
            "polars.mean_horizontal",
            "polars.min_horizontal",
            "polars.nth",
            "polars.ones",
            "polars.repeat",
            "polars.rolling_corr",
            "polars.rolling_cov",
            "polars.row_index",
            "polars.struct",
            "polars.sum_horizontal",
            "polars.time",
            "polars.time_range",
            "polars.time_ranges",
            "polars.when",
            "polars.zeros"
        ]
    );
    assert_eq!(
        offered(&pivot, "polars.col")["verdict"]["refusal"]["source"],
        json!({ "by": "polars", "stage": "schemaResolution" })
    );
    // A pivot's aggregate gives one value per group, which a rule says of what a condition
    // gives there: it may stand, and may not end.
    assert_eq!(
        offered(&pivot, "polars.when")["verdict"]["ending"]["refusal"]["source"],
        json!({ "by": "rule", "rule": "pivot-aggregate-gives-one-value" })
    );
}

#[test]
fn a_condition_that_is_not_finished_is_continued_by_the_methods_that_follow_it() {
    let answer = invoke(
        "offers_at",
        json!({
            "contextPositions": [{ "kind": "outer", "name": "select" }],
            "after": { "kind": "condition", "state": "then" },
            "scalarAtSchemaResolution": false
        }),
    )
    .expect("offers");
    // After `then`: `otherwise` ends it, a further `when` goes on.
    assert_eq!(allowed(&answer), ["Then.otherwise", "Then.when"]);
}

#[test]
fn an_expression_is_found_by_a_context_position_of_a_step_first() {
    let refused = invoke(
        "offers_at",
        json!({ "contextPositions": [], "after": { "kind": "root" }, "scalarAtSchemaResolution": false }),
    )
    .expect_err("no position");
    assert_eq!(refused["kind"], "unknownName");
    let nested_first = invoke(
        "offers_at",
        json!({
            "contextPositions": [{ "kind": "nested", "name": "over.partition_by" }],
            "after": { "kind": "root" },
            "scalarAtSchemaResolution": false
        }),
    )
    .expect_err("a nested position cannot be first");
    assert_eq!(nested_first["kind"], "unknownName");
    // A location inside a window's key is judged by the position of the step and the innermost one.
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let questions = QuestionContext::new(crate::test_support::fixture_engine().as_ref(), &request);
    let inside = offers_view(
        &at(
            &[
                ContextPositionRequest::Outer {
                    name: Outer::Select,
                },
                ContextPositionRequest::Nested {
                    name: Nested::PartitionBy,
                },
                ContextPositionRequest::Nested {
                    name: Nested::ConditionValue,
                },
            ],
            AfterRequest::Root,
        ),
        questions,
    )
    .expect("offers");
    assert_eq!(
        json_of(&inside)["insertionPoint"]["context"],
        json!({ "outer": "select", "nested": "condition.value" })
    );
}

#[test]
fn an_expired_date_read_returns_the_engine_command_error() {
    let request = RequestContext::new(Instant::now());
    let questions = QuestionContext::new(crate::test_support::fixture_engine().as_ref(), &request);
    let error = read_view(
        "2026-03-10",
        LiteralTargetRequest::Value {
            value_type: ValueTypeRequest::Date,
        },
        None,
        None,
        questions,
    )
    .expect_err("the deadline has arrived");
    let expected = ErrorView::from(request.check().expect_err("the deadline has arrived"));
    assert_eq!(json_of(&error), json_of(&expected));
}

#[test]
fn a_context_position_or_dtype_that_the_engine_does_not_name_is_refused_as_an_argument() {
    for arguments in [
        json!({ "contextPositions": [{ "kind": "outer", "name": "selects" }], "after": { "kind": "root" }, "scalarAtSchemaResolution": false }),
        json!({
            "contextPositions": [{ "kind": "outer", "name": "select" }],
            "after": { "kind": "value", "dtype": "Object", "resultLength": "frameLength" },
            "scalarAtSchemaResolution": false
        }),
        json!({ "contextPositions": [{ "kind": "outer", "name": "select" }], "after": { "kind": "end" }, "scalarAtSchemaResolution": false }),
    ] {
        assert!(
            invoke("offers_at", arguments.clone()).is_err(),
            "{arguments}"
        );
    }
}

/// The fit of each candidate of `answer`, by the dtype it was judged as and
/// whether it is allowed there, and whether it may end the expression there.
fn judged(answer: &Value) -> Vec<(String, String, String)> {
    answer["fits"]
        .as_array()
        .expect("fits")
        .iter()
        .map(|fit| {
            assert_eq!(fit["kind"], "judged", "{fit}");
            let verdict = &fit["verdict"];
            (
                fit["dtype"].as_str().expect("a dtype").to_owned(),
                verdict["kind"].as_str().expect("a kind").to_owned(),
                verdict["ending"]["kind"].as_str().unwrap_or("-").to_owned(),
            )
        })
        .collect()
}

#[test]
fn a_column_and_an_input_are_the_root_of_a_predicate_by_their_dtype() {
    let answer = invoke(
        "candidate_fits",
        json!({
            "rootContextPositions": [{ "kind": "outer", "name": "filter" }],
            "argument": null,
            "candidates": [
                { "kind": "column", "dtype": "Boolean" },
                { "kind": "column", "dtype": "Int64" },
                { "kind": "input", "dtype": "Boolean", "list": false },
                { "kind": "input", "dtype": "Date", "list": true },
            ]
        }),
    )
    .expect("fits");
    let triple = |dtype: &str, kind: &str, ending: &str| {
        (dtype.to_owned(), kind.to_owned(), ending.to_owned())
    };
    // Each may stand, to be continued; one may end a predicate only if it is a Boolean.
    assert_eq!(
        judged(&answer),
        [
            triple("Boolean", "allowed", "allowed"),
            triple("Int64", "allowed", "refused"),
            triple("Boolean", "allowed", "allowed"),
            triple("Date", "allowed", "refused"),
        ]
    );
    assert_eq!(
        answer["fits"][1]["verdict"]["ending"]["refusal"]["source"],
        json!({ "by": "rule", "rule": "filter-predicate-is-boolean" })
    );
    // A connected value is a scalar, and a list is a count of values of its own.
    assert_eq!(answer["fits"][2]["verdict"]["resultLength"], "scalar");
    assert_eq!(answer["fits"][3]["verdict"]["resultLength"], "counted");
}

#[test]
fn a_struct_column_is_a_candidate_whatever_dtypes_its_fields_have() {
    // The host writes a column's dtype with the names of the dtypes it does not classify, and
    // the view asks about a column by what the host wrote.
    let answer = invoke(
        "candidate_fits",
        json!({
            "rootContextPositions": [{ "kind": "outer", "name": "select" }],
            "argument": null,
            "candidates": [
                { "kind": "column", "dtype": "Struct(a: Categorical)" },
                { "kind": "column", "dtype": "Struct(a: Binary, b: Int64)" },
                { "kind": "column", "dtype": "Struct(a: ?)" },
                { "kind": "input", "dtype": "Struct(a: Object)", "list": false },
                { "kind": "column", "dtype": "List(Binary)" },
                { "kind": "column", "dtype": "Object" },
            ]
        }),
    )
    .expect("fits");
    let kinds: Vec<&str> = answer["fits"]
        .as_array()
        .expect("fits")
        .iter()
        .map(|fit| fit["kind"].as_str().expect("a kind"))
        .collect();
    assert_eq!(
        kinds,
        ["judged", "judged", "judged", "judged", "judged", "unjudged"]
    );
}

#[test]
fn an_argument_is_judged_by_what_the_method_takes() {
    let answer = invoke(
        "candidate_fits",
        json!({
            "rootContextPositions": null,
            "argument": {
                "entry": "Expr.dt.offset_by",
                "parameter": "by",
                "insertionPoint": {
                    "contextPositions": [{ "kind": "outer", "name": "select" }],
                    "after": { "kind": "value", "dtype": "Datetime(us)", "resultLength": "frameLength" },
                    "scalarAtSchemaResolution": false
                }
            },
            "candidates": [
                { "kind": "column", "dtype": "String" },
                { "kind": "column", "dtype": "Int64" },
                { "kind": "column", "dtype": "Object" },
            ]
        }),
    )
    .expect("fits");
    // `offset_by` takes a duration string: a numeric column is no duration, and Polars says so at
    // execution.
    let fits = answer["fits"].as_array().expect("fits");
    let kinds: Vec<&str> = fits
        .iter()
        .map(|fit| fit["verdict"]["kind"].as_str().unwrap_or("-"))
        .collect();
    assert_eq!(kinds, ["allowed", "refused", "-"]);
    assert_eq!(
        fits[1]["verdict"]["refusal"]["source"],
        json!({ "by": "polars", "stage": "execution" })
    );
    // A dtype the tables cover no class of is not judged, and says so.
    assert_eq!(
        fits[2],
        json!({ "kind": "unjudged", "reason": "the tables cover no class of the dtype Object" })
    );
}

#[test]
fn a_literal_is_no_candidate_of_a_slot_for_the_engine_reads_what_is_entered() {
    // A numeric or string literal is asked of `read_literal`, which parses it and judges what it
    // parses, so `candidate_fits` takes only what a list holds: columns and connected inputs.
    for literal in [
        json!({ "kind": "integer", "value": 1 }),
        json!({ "kind": "float", "value": 1.5 }),
        json!({ "kind": "string", "value": "1d" }),
    ] {
        let refused = invoke(
            "candidate_fits",
            json!({
                "rootContextPositions": [{ "kind": "outer", "name": "select" }],
                "argument": null,
                "candidates": [{ "kind": "literal", "literal": literal }]
            }),
        );
        assert!(refused.is_err(), "{literal}");
    }
}

#[test]
fn a_request_that_names_no_slot_and_a_name_the_catalogue_lacks_are_refused() {
    let none = invoke(
        "candidate_fits",
        json!({ "rootContextPositions": null, "argument": null, "candidates": [] }),
    )
    .expect_err("no slot");
    assert_eq!(none["kind"], "unknownName");
    let insertion_point = json!({
        "contextPositions": [{ "kind": "outer", "name": "select" }],
        "after": { "kind": "value", "dtype": "Int64", "resultLength": "frameLength" },
        "scalarAtSchemaResolution": false
    });
    for (entry, parameter) in [("Expr.nothing", "n"), ("Expr.shift", "m")] {
        let refused = invoke(
            "candidate_fits",
            json!({
                "rootContextPositions": null,
                "argument": { "entry": entry, "parameter": parameter, "insertionPoint": insertion_point },
                "candidates": []
            }),
        )
        .expect_err("an unknown name");
        assert_eq!(refused["kind"], "unknownName", "{entry} {parameter}");
    }
}

/// The kinds of the readings of `answer`, in order.
fn reading_kinds(answer: &Value) -> Vec<&str> {
    answer["readings"]
        .as_array()
        .expect("readings")
        .iter()
        .map(|reading| reading["kind"].as_str().expect("a kind"))
        .collect()
}

#[test]
fn an_entered_numeric_string_parses_as_a_numeric_literal_and_as_a_string_with_polars_dtypes() {
    let read = |entered: &str| {
        invoke(
            "read_literal",
            json!({ "text": entered, "target": { "kind": "expression" }, "rootContextPositions": null, "argument": null }),
        )
        .expect("readings")
    };
    // An integer is the narrowest integer dtype it fits, a literal with a decimal point a float,
    // and the string the typed string itself; nothing is judged where no slot is given.
    assert_eq!(
        read("12"),
        json!({ "readings": [
            { "kind": "read", "literal": { "kind": "integer", "value": 12, "shown": "12" }, "dtype": "Int32", "fit": null },
            { "kind": "read", "literal": { "kind": "string", "value": "12", "shown": "12" }, "dtype": "String", "fit": null },
        ] })
    );
    let float_reading = read("1.0");
    assert_eq!(
        float_reading["readings"][0]["literal"],
        json!({ "kind": "float", "value": 1.0, "shown": "1.0" })
    );
    assert_eq!(float_reading["readings"][0]["dtype"], "Float64");
    // What is neither an integer nor a float is a string alone, and an empty string has no reading.
    assert_eq!(
        read("abc"),
        json!({ "readings": [
            { "kind": "read", "literal": { "kind": "string", "value": "abc", "shown": "abc" }, "dtype": "String", "fit": null },
        ] })
    );
    assert_eq!(read(""), json!({ "readings": [] }));
}

#[test]
fn an_entered_numeric_string_is_shown_as_python_writes_it() {
    let shown = |target: Value, entered: &str| {
        let answer = invoke(
            "read_literal",
            json!({ "text": entered, "target": target, "rootContextPositions": null, "argument": null }),
        )
        .expect("readings");
        answer["readings"][0]["literal"]["shown"]
            .as_str()
            .unwrap_or_else(|| panic!("{entered} is shown"))
            .to_owned()
    };
    let expression = || json!({ "kind": "expression" });
    // Python's `repr` of the numeric literal: a whole float keeps its fraction, and an exponent is
    // written, with a sign and two digits at least, only below 1e-4 and from 1e16 on.
    for (entered, words) in [
        ("1.0", "1.0"),
        ("-3", "-3"),
        ("2.50", "2.5"),
        ("1e3", "1000.0"),
        ("1e15", "1000000000000000.0"),
        ("1e16", "1e+16"),
        ("1e20", "1e+20"),
        ("0.0001", "0.0001"),
        ("0.00001", "1e-05"),
        ("-0.0", "-0.0"),
        // Past the largest integer a JSON number carries exactly, the nearest float.
        ("9007199254740993", "9007199254740992.0"),
    ] {
        assert_eq!(shown(expression(), entered), words, "{entered}");
    }
    // A slot that takes a float parses an integer as one.
    let float_slot = json!({ "kind": "value", "type": "float" });
    assert_eq!(shown(float_slot.clone(), "7"), "7.0");
    assert_eq!(shown(float_slot, "0.5"), "0.5");
}

#[test]
fn an_entered_string_is_shown_as_it_is_without_quotation_marks() {
    let answer = invoke(
        "read_literal",
        json!({ "text": " a \"b\" ", "target": { "kind": "value", "type": "string" }, "rootContextPositions": null, "argument": null }),
    )
    .expect("readings");
    assert_eq!(
        answer["readings"][0]["literal"],
        json!({ "kind": "string", "value": " a \"b\" ", "shown": " a \"b\" " })
    );
}

#[test]
fn an_entered_string_is_judged_by_what_the_method_takes_where_a_slot_is_given() {
    let answer = invoke(
        "read_literal",
        json!({
            "text": "1.5",
            "target": { "kind": "expression" },
            "rootContextPositions": null,
            "argument": {
                "entry": "Expr.dt.offset_by",
                "parameter": "by",
                "insertionPoint": {
                    "contextPositions": [{ "kind": "outer", "name": "select" }],
                    "after": { "kind": "value", "dtype": "Datetime(us)", "resultLength": "frameLength" },
                    "scalarAtSchemaResolution": false
                }
            }
        }),
    )
    .expect("readings");
    // `offset_by` takes a duration string: Polars refuses the numeric literal at execution, and the
    // string is allowed.
    assert_eq!(reading_kinds(&answer), ["read", "read"]);
    let numeric_fit = &answer["readings"][0]["fit"];
    assert_eq!(numeric_fit["kind"], "judged");
    assert_eq!(numeric_fit["dtype"], "Float64");
    assert_eq!(numeric_fit["verdict"]["kind"], "refused");
    assert_eq!(
        numeric_fit["verdict"]["refusal"]["source"],
        json!({ "by": "polars", "stage": "execution" })
    );
    let string_fit = &answer["readings"][1]["fit"];
    assert_eq!(string_fit["dtype"], "String");
    assert_eq!(string_fit["verdict"]["kind"], "allowed");
}

#[test]
fn an_entered_string_parses_as_the_literal_target_takes_it() {
    let read = |target: Value, entered: &str| {
        invoke(
            "read_literal",
            json!({ "text": entered, "target": target, "rootContextPositions": null, "argument": null }),
        )
        .expect("readings")
    };
    let value = |value_type: &str| json!({ "kind": "value", "type": value_type });
    // An integer slot parses an integer, and says why a float is not one.
    assert_eq!(
        read(value("integer"), "7")["readings"][0]["literal"],
        json!({ "kind": "integer", "value": 7, "shown": "7" })
    );
    assert_eq!(
        read(value("integer"), "7.5")["readings"],
        json!([{ "kind": "unread", "reason": "not an integer" }])
    );
    // A float slot parses an integer as a float.
    assert_eq!(
        read(value("float"), "7")["readings"][0],
        json!({ "kind": "read", "literal": { "kind": "float", "value": 7.0, "shown": "7.0" }, "dtype": "Float64", "fit": null })
    );
    // A string slot parses a string, though it is an integer; a path has no dtype.
    assert_eq!(
        read(value("string"), "7")["readings"],
        json!([{ "kind": "read", "literal": { "kind": "string", "value": "7", "shown": "7" }, "dtype": "String", "fit": null }])
    );
    assert_eq!(
        read(json!({ "kind": "path" }), "data/documents.parquet")["readings"],
        json!([{ "kind": "read", "literal": { "kind": "string", "value": "data/documents.parquet", "shown": "data/documents.parquet" }, "dtype": null, "fit": null }])
    );
    // A pattern is carried as typed with no dtype, a half-typed one included: the step says, with
    // Polars' reason, where it is no regular expression.
    assert_eq!(
        read(json!({ "kind": "pattern" }), "(Comp")["readings"],
        json!([{ "kind": "read", "literal": { "kind": "string", "value": "(Comp", "shown": "(Comp" }, "dtype": null, "fit": null }])
    );
    // A date is parsed as Polars parses one and carried as the day, a duration as Polars parses a
    // duration string and carried as typed.
    assert_eq!(
        read(value("date"), "10-03-2026")["readings"],
        json!([{ "kind": "read", "literal": { "kind": "string", "value": "2026-03-10", "shown": "2026-03-10" }, "dtype": "Date", "fit": null }])
    );
    assert_eq!(
        read(json!({ "kind": "duration" }), "2d12h")["readings"],
        json!([{ "kind": "read", "literal": { "kind": "string", "value": "2d12h", "shown": "2d12h" }, "dtype": null, "fit": null }])
    );
    // What Polars does not read is unread, with Polars' own words.
    for (target, entered) in [
        (value("date"), "yesterday"),
        (json!({ "kind": "duration" }), "1x"),
    ] {
        let answer = read(target, entered);
        assert_eq!(reading_kinds(&answer), ["unread"], "{entered}");
        assert!(
            !answer["readings"][0]["reason"]
                .as_str()
                .expect("a reason")
                .is_empty(),
            "{entered}"
        );
    }
}

#[test]
fn an_entered_string_that_asks_about_a_name_the_catalogue_lacks_is_refused_with_its_kind() {
    let insertion_point = json!({
        "contextPositions": [{ "kind": "outer", "name": "select" }],
        "after": { "kind": "value", "dtype": "Int64", "resultLength": "frameLength" },
        "scalarAtSchemaResolution": false
    });
    for (entry, parameter) in [("Expr.nothing", "n"), ("Expr.shift", "m")] {
        let refused = invoke(
            "read_literal",
            json!({
                "text": "1",
                "target": { "kind": "expression" },
                "rootContextPositions": null,
                "argument": { "entry": entry, "parameter": parameter, "insertionPoint": insertion_point }
            }),
        )
        .expect_err("an unknown name");
        assert_eq!(refused["kind"], "unknownName", "{entry} {parameter}");
    }
    let refused = invoke(
        "read_literal",
        json!({
            "text": "1",
            "target": { "kind": "expression" },
            "rootContextPositions": [],
            "argument": null
        }),
    )
    .expect_err("no position");
    assert_eq!(refused["kind"], "unknownName");
    // A kind that takes no typed string, and a type that is no type, are not arguments at all.
    for target in [
        json!({ "kind": "boolean" }),
        json!({ "kind": "value", "type": "boolean" }),
        json!({ "kind": "value" }),
    ] {
        assert!(
            invoke(
                "read_literal",
                json!({ "text": "1", "target": target, "rootContextPositions": null, "argument": null }),
            )
            .is_err(),
            "{target}"
        );
    }
}

#[test]
fn the_options_of_a_cross_join_refuse_every_validation_with_polars_reason() {
    let answer = invoke(
        "option_offers",
        json!({
            "entry": "LazyFrame.join",
            "chosen": [{ "parameter": "how", "word": "cross" }]
        }),
    )
    .expect("options");
    let options = answer["options"].as_array().expect("options");
    let option = |name: &str| {
        options
            .iter()
            .find(|option| option["parameter"] == name)
            .unwrap_or_else(|| panic!("no option {name}"))
    };
    // `validate` is a choice of four words, whose default is `m:m`: many matches on both sides.
    let validate = option("validate");
    assert_eq!(validate["default"], "m:m");
    let words: Vec<&str> = validate["words"]
        .as_array()
        .expect("words")
        .iter()
        .map(|word| word["word"].as_str().expect("a word"))
        .collect();
    assert_eq!(words, ["m:m", "m:1", "1:m", "1:1"]);
    for word in validate["words"].as_array().expect("words") {
        assert_eq!(
            word["refusal"]["source"],
            json!({ "by": "polars", "stage": "schemaResolution" }),
            "{word}"
        );
    }
    // The option chosen is judged against the others: `how` itself offers its words.
    assert!(option("how")["words"][0]["refusal"].is_null());
    assert_eq!(option("how")["default"], "inner");
    // A Boolean option is `true` or `false`, and `unset` is the default of one that Polars decides.
    assert_eq!(option("nulls_equal")["default"], "false");
    assert_eq!(option("coalesce")["default"], "unset");
    let boolean_settings: Vec<&str> = option("coalesce")["words"]
        .as_array()
        .expect("words")
        .iter()
        .map(|word| word["word"].as_str().expect("a word"))
        .collect();
    assert_eq!(boolean_settings, ["true", "false"]);
}

#[test]
fn an_option_says_which_word_it_starts_with_when_it_is_added() {
    let answer = invoke(
        "option_offers",
        json!({
            "entry": "LazyFrame.join",
            "chosen": [{ "parameter": "how", "word": "cross" }]
        }),
    )
    .expect("options");
    let starter = |name: &str| {
        answer["options"]
            .as_array()
            .expect("options")
            .iter()
            .find(|option| option["parameter"] == name)
            .unwrap_or_else(|| panic!("no option {name}"))["starter"]
            .clone()
    };
    // Polars refuses every validation but its default beside a cross join, so there is none.
    assert!(starter("validate").is_null());
    // `how` is judged against the other options and not its own word: its default is `inner`,
    // and `left` is the next word Polars lists.
    assert_eq!(starter("how"), "left");
    // An option that cannot be added says why, with the refusal of its first other word, which
    // Polars gives for `m:1` beside a cross join; one that can has no reason it cannot.
    let stuck = |name: &str| {
        answer["options"]
            .as_array()
            .expect("options")
            .iter()
            .find(|option| option["parameter"] == name)
            .unwrap_or_else(|| panic!("no option {name}"))["stuck"]
            .clone()
    };
    assert_eq!(
        stuck("validate")["source"],
        json!({ "by": "polars", "stage": "schemaResolution" })
    );
    assert!(stuck("how").is_null());
}

/// The `names` as the strings a request holds.
fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn every_step_of_the_list_that_can_be_added_is_named() {
    let answer = invoke(
        "step_entries",
        json!({ "columns": ["document_id", "owner"], "tables": ["step_names", "step_sla"] }),
    )
    .expect("the starts");
    // Worked out by hand from the steps the catalogue lists for a table: each that starts a
    // step, ordered by identifier. What a new step holds is the engine's to say as an edit.
    let entries: Vec<&str> = [
        "bottom_k",
        "cast",
        "clear",
        "count",
        "drop",
        "drop_nans",
        "drop_nulls",
        "explode",
        "fill_nan",
        "fill_null",
        "filter",
        "first",
        "gather",
        "gather_every",
        "group_by",
        "group_by_dynamic",
        "head",
        "interpolate",
        "join",
        "join_asof",
        "join_where",
        "last",
        "limit",
        "match_to_schema",
        "max",
        "mean",
        "median",
        "merge_sorted",
        "min",
        "null_count",
        "pivot",
        "quantile",
        "remove",
        "rename",
        "reverse",
        "rolling",
        "select",
        "select_seq",
        "set_sorted",
        "shift",
        "slice",
        "sort",
        "std",
        "sum",
        "tail",
        "top_k",
        "unique",
        "unnest",
        "unpivot",
        "update",
        "var",
        "with_columns",
        "with_columns_seq",
        "with_row_index",
    ]
    .into_iter()
    .collect();
    // The functions of tables come after the methods of `LazyFrame`.
    let named: Vec<String> = entries
        .iter()
        .map(|name| format!("LazyFrame.{name}"))
        .chain(["polars.concat".to_owned(), "polars.union".to_owned()])
        .collect();
    assert_eq!(
        answer,
        json!({ "entries": named.iter().map(|entry| json!({ "entry": entry })).collect::<Vec<_>>() })
    );
}

#[test]
fn a_join_and_a_pivot_with_no_connected_table_can_still_be_added() {
    let view = json_of(&step_entries_view(&names(&["a"]), &[]));
    let entries = view["entries"].as_array().expect("entries");
    for entry in ["LazyFrame.join", "LazyFrame.pivot"] {
        assert!(entries.iter().any(|root| root["entry"] == entry), "{entry}");
    }
}

#[test]
fn an_entry_that_has_no_options_has_none_and_an_unknown_one_is_refused() {
    let none = invoke(
        "option_offers",
        json!({ "entry": "Expr.is_null", "chosen": [] }),
    )
    .expect("options");
    assert_eq!(none, json!({ "options": [] }));
    for arguments in [
        json!({ "entry": "Expr.nothing", "chosen": [] }),
        json!({ "entry": "Expr.over", "chosen": [{ "parameter": "nothing", "word": "true" }] }),
    ] {
        let refused = invoke("option_offers", arguments).expect_err("an unknown name");
        assert_eq!(refused["kind"], "unknownName");
    }
}

/// The contexts an expression can stand in, each as the positions that hold it.
fn contexts() -> Vec<(Context, Vec<ContextPositionRequest>)> {
    Context::all()
        .into_iter()
        .map(|context| {
            let mut positions = vec![ContextPositionRequest::Outer {
                name: context.outer(),
            }];
            positions.extend(
                context
                    .nested()
                    .map(|name| ContextPositionRequest::Nested { name }),
            );
            (context, positions)
        })
        .collect()
}

/// What an expression may have where a call would follow it, of every kind:
/// no value yet, a value of each class of dtype and each result length, and a condition at
/// each state it comes to.
fn afters() -> Vec<After> {
    let mut afters = vec![After::Root];
    for dtype in Representative::ALL {
        for result_length in ResultLength::ALL {
            afters.push(After::Value {
                dtype,
                result_length,
            });
        }
    }
    afters.extend(ConditionState::ALL.map(After::Condition));
    afters
}

fn after_request(after: After) -> AfterRequest {
    match after {
        After::Root => AfterRequest::Root,
        After::Value {
            dtype,
            result_length,
        } => AfterRequest::Value {
            dtype,
            result_length: match result_length {
                ResultLength::Scalar => ResultLengthView::Scalar,
                ResultLength::FrameLength => ResultLengthView::FrameLength,
                ResultLength::Counted => ResultLengthView::Counted,
            },
        },
        After::Condition(state) => AfterRequest::Condition {
            state: match state {
                ConditionState::When => ConditionStateView::When,
                ConditionState::Then => ConditionStateView::Then,
                ConditionState::ChainedWhen => ConditionStateView::ChainedWhen,
                ConditionState::ChainedThen => ConditionStateView::ChainedThen,
            },
        },
    }
}

/// Every call the engine allows in every context after every value, as the offers
/// command answers them: for each context and each of what an expression may
/// have, words of 32 bits that hold one bit for each entry, in the order of `entries`, set when
/// that entry is allowed there. A word is no more than an integer the view reads exactly, and an
/// entry's bit is the bit `entry % 32` of the word `entry / 32`.
fn grid() -> Value {
    // One request asks every cell of the grid, which takes longer than a command's budget.
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    let questions = QuestionContext::new(crate::test_support::fixture_engine().as_ref(), &request);
    let mut entries: Vec<String> = Vec::new();
    let mut masks: Vec<Vec<Vec<u32>>> = Vec::new();
    let afters = afters();
    for (_, context_positions) in contexts() {
        let mut row = Vec::new();
        for after in &afters {
            let answer = json_of(
                &offers_view(&at(&context_positions, after_request(*after)), questions)
                    .expect("offers"),
            );
            let ids: Vec<&str> = answer["entries"]
                .as_array()
                .expect("entries")
                .iter()
                .map(|entry| entry["entry"].as_str().expect("an id"))
                .collect();
            if entries.is_empty() {
                entries = ids.iter().map(|id| (*id).to_owned()).collect();
            }
            assert_eq!(entries, ids, "the entries keep their order");
            let mask = answer["entries"]
                .as_array()
                .expect("entries")
                .iter()
                .enumerate()
                .filter(|(_, entry)| entry["verdict"]["kind"] == "allowed")
                .fold(vec![0_u32; ids.len().div_ceil(32)], |mut mask, (at, _)| {
                    mask[at / 32] |= 1 << (at % 32);
                    mask
                });
            row.push(mask);
        }
        masks.push(row);
    }
    json!({
        "entries": entries,
        "contexts": contexts().iter().map(|(context, _)| json_of(&crate::report::context_view(*context))).collect::<Vec<_>>(),
        "afters": afters.iter().map(|after| json_of(&crate::report::after_view(*after))).collect::<Vec<_>>(),
        "allowed": masks,
    })
}

#[test]
fn the_grid_holds_a_cell_for_every_context_and_value_and_a_bit_for_every_entry_that_is_allowed() {
    let grid = grid();
    let contexts = grid["contexts"].as_array().expect("contexts").len();
    let afters = grid["afters"].as_array().expect("afters").len();
    // Nine positions of a step, each alone and with each of four positions inside an expression;
    // no value yet, seventy-six classes of dtypes in three result lengths, and four condition
    // states.
    assert_eq!((contexts, afters), (45, 233));
    let rows = grid["allowed"].as_array().expect("rows");
    assert_eq!(rows.len(), contexts);
    assert!(
        rows.iter()
            .all(|row| row.as_array().expect("a row").len() == afters)
    );
    // A select's root is `col`, `lit`, `when` or a function that makes a `Datetime` or combines
    // expressions, and nothing else.
    let entries = grid["entries"].as_array().expect("entries");
    let at = |id: &str| {
        entries
            .iter()
            .position(|entry| entry == id)
            .expect("an entry")
    };
    let roots = [
        at("polars.all"),
        at("polars.all_horizontal"),
        at("polars.any_horizontal"),
        at("polars.arctan2"),
        at("polars.arg_sort_by"),
        at("polars.arg_where"),
        at("polars.business_day_count"),
        at("polars.coalesce"),
        at("polars.col"),
        at("polars.concat_arr"),
        at("polars.concat_list"),
        at("polars.concat_str"),
        at("polars.corr"),
        at("polars.cov"),
        at("polars.cum_sum_horizontal"),
        at("polars.date"),
        at("polars.date_diff"),
        at("polars.date_range"),
        at("polars.date_ranges"),
        at("polars.datetime"),
        at("polars.datetime_range"),
        at("polars.datetime_ranges"),
        at("polars.duration"),
        at("polars.exclude"),
        at("polars.first"),
        at("polars.format"),
        at("polars.from_epoch"),
        at("polars.int_range"),
        at("polars.int_ranges"),
        at("polars.last"),
        at("polars.len"),
        at("polars.linear_space"),
        at("polars.linear_spaces"),
        at("polars.list"),
        at("polars.lit"),
        at("polars.max_horizontal"),
        at("polars.mean_horizontal"),
        at("polars.min_horizontal"),
        at("polars.nth"),
        at("polars.ones"),
        at("polars.repeat"),
        at("polars.rolling_corr"),
        at("polars.rolling_cov"),
        at("polars.row_index"),
        at("polars.struct"),
        at("polars.sum_horizontal"),
        at("polars.time"),
        at("polars.time_range"),
        at("polars.time_ranges"),
        at("polars.when"),
        at("polars.zeros"),
    ];
    let select_start = rows[0][0].as_array().expect("words of a mask");
    assert_eq!(select_start.len(), entries.len().div_ceil(32));
    for (word, held) in select_start.iter().enumerate() {
        let expected = roots
            .iter()
            .filter(|bit| **bit / 32 == word)
            .fold(0_u64, |mask, bit| mask | (1 << (bit % 32)));
        assert_eq!(held.as_u64().expect("a word"), expected, "word {word}");
    }
    let mut report = String::new();
    write!(report, "{entries:?}").expect("a string takes text");
    assert!(report.contains("polars.element"));
}

#[test]
fn the_snapshots_are_what_the_commands_return() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let questions = QuestionContext::new(crate::test_support::fixture_engine().as_ref(), &request);
    let select = outer(Outer::Select);
    let snapshots = [
        (
            "offers-root.json",
            json_of(&offers_view(&at(&select, AfterRequest::Root), questions).expect("offers")),
        ),
        (
            "offers-value.json",
            json_of(
                &offers_view(
                    &at(
                        &select,
                        value(Representative::Datetime, ResultLengthView::FrameLength),
                    ),
                    questions,
                )
                .expect("offers"),
            ),
        ),
        (
            "offers-condition.json",
            json_of(
                &offers_view(
                    &at(
                        &select,
                        AfterRequest::Condition {
                            state: ConditionStateView::Then,
                        },
                    ),
                    questions,
                )
                .expect("offers"),
            ),
        ),
        (
            "wraps-value.json",
            json_of(
                &wraps_view(
                    &at(
                        &select,
                        value(Representative::Int64, ResultLengthView::FrameLength),
                    ),
                    questions,
                )
                .expect("wraps"),
            ),
        ),
        (
            "wraps-root.json",
            json_of(&wraps_view(&at(&select, AfterRequest::Root), questions).expect("wraps")),
        ),
        (
            "fits-root.json",
            json_of(
                &fits_view(
                    Some(&outer(Outer::Filter)),
                    None,
                    &[
                        CandidateRequest::Column {
                            dtype: "Boolean".to_owned(),
                        },
                        CandidateRequest::Column {
                            dtype: "Int64".to_owned(),
                        },
                        CandidateRequest::Input {
                            dtype: "Boolean".to_owned(),
                            list: false,
                        },
                        CandidateRequest::Input {
                            dtype: "Date".to_owned(),
                            list: true,
                        },
                        CandidateRequest::Column {
                            dtype: "Object".to_owned(),
                        },
                    ],
                    questions,
                )
                .expect("fits"),
            ),
        ),
        (
            "fits-argument.json",
            json_of(
                &fits_view(
                    None,
                    Some(&ArgumentRequest {
                        entry: "Expr.dt.offset_by".to_owned(),
                        parameter: "by".to_owned(),
                        insertion_point: at(
                            &select,
                            value(Representative::Datetime, ResultLengthView::FrameLength),
                        ),
                    }),
                    &[
                        CandidateRequest::Column {
                            dtype: "String".to_owned(),
                        },
                        CandidateRequest::Column {
                            dtype: "Int64".to_owned(),
                        },
                        CandidateRequest::Input {
                            dtype: "String".to_owned(),
                            list: false,
                        },
                    ],
                    questions,
                )
                .expect("fits"),
            ),
        ),
        (
            "literal-expression.json",
            json_of(
                &read_view(
                    "1.5",
                    LiteralTargetRequest::Expression,
                    None,
                    Some(&ArgumentRequest {
                        entry: "Expr.dt.offset_by".to_owned(),
                        parameter: "by".to_owned(),
                        insertion_point: at(
                            &select,
                            value(Representative::Datetime, ResultLengthView::FrameLength),
                        ),
                    }),
                    questions,
                )
                .expect("readings"),
            ),
        ),
        (
            "literal-root-and-argument.json",
            json_of(
                &read_view(
                    "1.5",
                    LiteralTargetRequest::Expression,
                    Some(&outer(Outer::Filter)),
                    Some(&ArgumentRequest {
                        entry: "Expr.shift".to_owned(),
                        parameter: "n".to_owned(),
                        insertion_point: at(
                            &select,
                            value(Representative::Int64, ResultLengthView::FrameLength),
                        ),
                    }),
                    questions,
                )
                .expect("readings"),
            ),
        ),
        (
            // `True`, which a slot that takes an integer, a float or a string reads as a Boolean
            // and as a string.
            "literal-boolean.json",
            json_of(
                &read_view(
                    "True",
                    LiteralTargetRequest::Expression,
                    None,
                    None,
                    questions,
                )
                .expect("readings"),
            ),
        ),
        (
            // A list, read where it is what `is_in` looks up, with what the tables say of it
            // there.
            "literal-list.json",
            json_of(
                &read_view(
                    "[1, 2]",
                    LiteralTargetRequest::Expression,
                    None,
                    Some(&ArgumentRequest {
                        entry: "Expr.is_in".to_owned(),
                        parameter: "other".to_owned(),
                        insertion_point: at(
                            &select,
                            value(Representative::Int64, ResultLengthView::FrameLength),
                        ),
                    }),
                    questions,
                )
                .expect("readings"),
            ),
        ),
        (
            // A list whose items Python reads as no one dtype, refused with its words.
            "literal-list-unread.json",
            json_of(
                &read_view(
                    "[1, \"a\"]",
                    LiteralTargetRequest::Value {
                        value_type: ValueTypeRequest::AnyOrList,
                    },
                    None,
                    None,
                    questions,
                )
                .expect("readings"),
            ),
        ),
        (
            "literal-integer.json",
            json_of(
                &read_view(
                    "12",
                    LiteralTargetRequest::Value {
                        value_type: ValueTypeRequest::Integer,
                    },
                    None,
                    None,
                    questions,
                )
                .expect("readings"),
            ),
        ),
        (
            "literal-date.json",
            json_of(
                &read_view(
                    "10-03-2026",
                    LiteralTargetRequest::Value {
                        value_type: ValueTypeRequest::Date,
                    },
                    None,
                    None,
                    questions,
                )
                .expect("readings"),
            ),
        ),
        (
            "literal-unread.json",
            json_of(
                &read_view("1x", LiteralTargetRequest::Duration, None, None, questions)
                    .expect("readings"),
            ),
        ),
        (
            // The numeric and string literals of the editor's starting steps, typed as a literal
            // is.
            "literal-sample-values.json",
            json_of(
                &[
                    "1",
                    "0",
                    "Company A",
                    "within",
                    "late",
                    "holiday",
                    "over",
                    "ok",
                ]
                .into_iter()
                .map(|entered| {
                    (
                        entered.to_owned(),
                        json_of(
                            &read_view(
                                entered,
                                LiteralTargetRequest::Expression,
                                None,
                                None,
                                questions,
                            )
                            .expect("readings"),
                        ),
                    )
                })
                .collect::<serde_json::Map<String, Value>>(),
            ),
        ),
        (
            "options.json",
            json_of(
                &options_view(
                    "LazyFrame.join",
                    &[ChosenOptionRequest {
                        parameter: "how".to_owned(),
                        word: "cross".to_owned(),
                    }],
                )
                .expect("options"),
            ),
        ),
        (
            "step-entries.json",
            // The columns and the tables the sample node is connected to.
            json_of(&step_entries_view(
                &names(&["document_id", "timestamp", "step_to", "owner", "row_days"]),
                &names(&["step_names", "step_sla"]),
            )),
        ),
        ("offers-grid.json", grid()),
    ];
    for (file, returned) in &snapshots {
        crate::snapshot::check(&crate::snapshot::OFFERS, file, returned);
    }
}
