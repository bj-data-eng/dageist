//! What the walk and a run say of the methods of the `dt` namespace that take a duration string,
//! on the document-timing sample, whose `timestamp` column holds seven `Datetime` values of March
//! 2026: the expected cells are worked out by hand from them, and the reasons are Polars' own.

use crate::support::{
    RequestContext, call, col_then, document, engine_context, expression_from, named, step,
    string_literal, working_rows,
};
use dageist_catalog::allowed::Representative;
use dageist_editor::document::{Document, Outcome, Report};
use dageist_engine_contract::{RefusalSource, RunCause, Segment, StepId, StepRows, TimeZonePolicy};
use serde_json::{Value, json};

use crate::documents::{documents, inputs};

/// The one-step document that selects `expression` as the column `out`.
fn selecting(expression: Value) -> String {
    document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "named_exprs": named(vec![("out", expression)]) }),
    )])
}

fn report_of(text: &str) -> Report {
    Document::read(text, TimeZonePolicy::Validate)
        .expect("a document")
        .run_on(
            &inputs(),
            &working_rows(&documents()),
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("the documents have a schema")
}

/// The `Datetime` values with one method of the `dt` namespace after them.
fn datetimes_then(id: &str, arguments: Value) -> Value {
    col_then("timestamp", vec![call(id, arguments)])
}

fn cells(written: &str) -> Vec<Option<String>> {
    Document::read(written, TimeZonePolicy::Validate)
        .expect("a document")
        .preview(
            &inputs(),
            &working_rows(&documents()),
            &StepId::new("s").expect("an id"),
            100,
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("the rows")
        .rows()
        .iter()
        .map(|row| row[0].clone())
        .collect()
}

#[test]
fn datetimes_are_truncated_to_the_start_of_their_day_and_rounded_to_the_nearest_hour() {
    let day = selecting(datetimes_then(
        "Expr.dt.truncate",
        json!({ "every": string_literal("1d") }),
    ));
    let report = report_of(&day);
    assert!(
        matches!(report.steps()[0].outcome(), Outcome::Valid { .. }),
        "{:?}",
        report.steps()[0].outcome()
    );
    assert!(matches!(report.steps()[0].rows(), StepRows::Counted(_)));
    let days = [
        "2026-03-02",
        "2026-03-05",
        "2026-03-06",
        "2026-03-02",
        "2026-03-04",
        "2026-03-09",
        "2026-03-03",
    ];
    let expected: Vec<Option<String>> = days
        .iter()
        .map(|day| Some(format!("{day} 00:00:00")))
        .collect();
    assert_eq!(cells(&day), expected);

    let hour = selecting(datetimes_then(
        "Expr.dt.round",
        json!({ "every": string_literal("1h") }),
    ));
    // 13:30 rounds up, 07:50 up, 10:00 stays, 09:15 down, 17:20 down, 11:05 down, 16:40 up.
    let hours = [
        "2026-03-02 14:00:00",
        "2026-03-05 08:00:00",
        "2026-03-06 10:00:00",
        "2026-03-02 09:00:00",
        "2026-03-04 17:00:00",
        "2026-03-09 11:00:00",
        "2026-03-03 17:00:00",
    ];
    let expected: Vec<Option<String>> = hours.iter().map(|hour| Some((*hour).to_owned())).collect();
    assert_eq!(cells(&hour), expected);
}

#[test]
fn a_duration_literal_that_is_no_duration_is_refused_at_its_method_with_polars_words() {
    for (id, parameter) in [
        ("Expr.dt.truncate", "every"),
        ("Expr.dt.round", "every"),
        ("Expr.dt.offset_by", "by"),
    ] {
        let written = selecting(datetimes_then(
            id,
            json!({ parameter: string_literal("1x") }),
        ));
        let report = report_of(&written);
        let step = &report.steps()[0];
        let Outcome::Refused(refusal) = step.outcome() else {
            panic!("{id}: {:?}", step.outcome());
        };
        // The step is not built: it is refused where the walk found the refusal, at the method of
        // the duration, which is the step's expression and its method, with the walk's words.
        assert_eq!(
            refusal.location().path(),
            [
                Segment::Parameter("named_exprs".to_owned()),
                Segment::Value(0),
                Segment::Method(0),
            ],
            "{id}"
        );
        let walked = step.walk().refusal().expect("the walk refuses it");
        assert_eq!(refusal.location(), walked.location(), "{id}");
        assert!(
            matches!(refusal.cause(), RunCause::NotAllowed(said) if said == walked.refusal()),
            "{refusal}"
        );
        let words = refusal.cause().to_string();
        assert!(
            words.contains("unit: 'x' not supported; available units are"),
            "{id}: {words}"
        );
        assert!(
            matches!(walked.refusal().source(), RefusalSource::Rule(rule)
                if rule.name() == "duration-is-valid"),
            "{id}: {:?}",
            walked.refusal().source()
        );
    }
}

#[test]
fn a_duration_that_is_a_column_is_polars_to_refuse_at_execution() {
    // The owners are strings and no duration, which Polars parses at execution and refuses.
    let written = selecting(datetimes_then(
        "Expr.dt.truncate",
        json!({ "every": crate::support::column_argument("owner") }),
    ));
    let report = report_of(&written);
    let step = &report.steps()[0];
    assert_eq!(step.walk().refusal(), None);
    assert!(
        matches!(step.rows(), StepRows::Failed(_)),
        "{:?}",
        step.rows()
    );
}

#[test]
fn a_truncated_datetime_is_a_datetime_and_the_walk_says_so() {
    let written = selecting(datetimes_then(
        "Expr.dt.truncate",
        json!({ "every": string_literal("1mo") }),
    ));
    let report = report_of(&written);
    // The expression of the step is the column and `dt.truncate`, and the duration is one of its
    // own.
    let walked = report.steps()[0]
        .walk()
        .expressions()
        .iter()
        .find(|walked| walked.calls().len() == 2)
        .expect("the step's expression");
    let walked_call = walked.calls().last().expect("the call stands");
    let result = walked_call
        .verdict()
        .and_then(|verdict| verdict.allowance())
        .and_then(|allowance| allowance.result())
        .expect("the walk says what it gives");
    assert_eq!(result.class(), Some(Representative::Datetime));
}

/// A call whose argument `time_zone` is the zone `zone`, or no zone for `None`.
fn in_zone(id: &str, zone: Option<&str>) -> Value {
    call(id, json!({ "time_zone": { "time_zone": zone } }))
}

/// A call whose arguments are `time_zone` and the words `ambiguous` and `non_existent`.
fn localized(zone: &str, ambiguous: &str, non_existent: &str) -> Value {
    call(
        "Expr.dt.replace_time_zone",
        json!({
            "time_zone": { "time_zone": zone },
            "ambiguous": { "choice": ambiguous },
            "non_existent": { "choice": non_existent },
        }),
    )
}

/// The `Datetime` `microseconds` after the Unix epoch, with `then` after it.
fn datetime_then(microseconds: i64, then: Vec<Value>) -> Value {
    expression_from(
        call(
            "polars.lit",
            json!({
                "value": { "integer": microseconds },
                "dtype": { "dtype": "Datetime(time_unit='us', time_zone=None)" },
            }),
        ),
        then,
    )
}

fn hour() -> Value {
    call("Expr.dt.hour", json!({}))
}

#[test]
fn the_wall_time_of_a_datetime_is_kept_by_a_replaced_time_zone_its_instant_by_a_converted_one() {
    // 13:30 on the 2nd of March 2026 is 18:30 in UTC where it was read in New York, which keeps
    // to the standard time, five hours behind UTC, until the second Sunday of March, the 8th, and
    // four behind after it.
    let written = selecting(datetimes_then_all(vec![
        in_zone("Expr.dt.replace_time_zone", Some("America/New_York")),
        in_zone("Expr.dt.convert_time_zone", Some("UTC")),
        hour(),
    ]));
    let report = report_of(&written);
    assert!(
        matches!(report.steps()[0].outcome(), Outcome::Valid { .. }),
        "{:?}",
        report.steps()[0].outcome()
    );
    let expected: Vec<Option<String>> = [18, 12, 15, 14, 22, 15, 21]
        .iter()
        .map(|hour| Some(hour.to_string()))
        .collect();
    assert_eq!(cells(&written), expected);
    // The clock is what it was, in the zone it was given.
    let written = selecting(datetimes_then_all(vec![
        in_zone("Expr.dt.replace_time_zone", Some("America/New_York")),
        hour(),
    ]));
    let expected: Vec<Option<String>> = [13, 7, 10, 9, 17, 11, 16]
        .iter()
        .map(|hour| Some(hour.to_string()))
        .collect();
    assert_eq!(cells(&written), expected);
}

fn datetimes_then_all(then: Vec<Value>) -> Value {
    col_then("timestamp", then)
}

#[test]
fn the_offsets_of_a_time_zone_are_a_duration_that_is_one_hour_more_in_the_summer() {
    // New York is five hours behind UTC all year, and an hour ahead of that from the 8th of March.
    let total = |id: &str| {
        selecting(datetimes_then_all(vec![
            in_zone("Expr.dt.replace_time_zone", Some("America/New_York")),
            call(id, json!({})),
            call("Expr.dt.total_hours", json!({})),
        ]))
    };
    let base: Vec<Option<String>> = vec![Some("-5".to_owned()); 7];
    assert_eq!(cells(&total("Expr.dt.base_utc_offset")), base);
    let summer: Vec<Option<String>> = [0, 0, 0, 0, 0, 1, 0]
        .iter()
        .map(|hours| Some(hours.to_string()))
        .collect();
    assert_eq!(cells(&total("Expr.dt.dst_offset")), summer);
}

#[test]
fn an_ambiguous_or_non_existent_datetime_is_resolved_as_the_words_say() {
    // 01:30 on the 3rd of November 2024 happens twice in New York, at 05:30 and at 06:30 UTC.
    let twice = 1_730_597_400_000_000;
    let in_utc = |ambiguous: &str| {
        selecting(datetime_then(
            twice,
            vec![
                localized("America/New_York", ambiguous, "raise"),
                in_zone("Expr.dt.convert_time_zone", Some("UTC")),
                hour(),
            ],
        ))
    };
    assert_eq!(cells(&in_utc("earliest")), [Some("5".to_owned())]);
    assert_eq!(cells(&in_utc("latest")), [Some("6".to_owned())]);
    assert_eq!(cells(&in_utc("null")), [None]);
    let report = report_of(&in_utc("raise"));
    assert!(
        matches!(report.steps()[0].rows(), StepRows::Failed(_)),
        "{:?}",
        report.steps()[0].rows()
    );
    // 02:30 on the 10th of March 2024 never happens in New York, which skips from 02:00 to 03:00.
    let never = 1_710_037_800_000_000;
    let skipped = |non_existent: &str| {
        selecting(datetime_then(
            never,
            vec![localized("America/New_York", "raise", non_existent), hour()],
        ))
    };
    assert_eq!(cells(&skipped("null")), [None]);
    let report = report_of(&skipped("raise"));
    assert!(
        matches!(report.steps()[0].rows(), StepRows::Failed(_)),
        "{:?}",
        report.steps()[0].rows()
    );
}

#[test]
fn an_unknown_time_zone_is_refused_at_its_method_with_polars_words() {
    for id in ["Expr.dt.replace_time_zone", "Expr.dt.convert_time_zone"] {
        let written = selecting(datetimes_then_all(vec![in_zone(id, Some("Not/AZone"))]));
        let report = report_of(&written);
        let step = &report.steps()[0];
        let Outcome::Refused(refusal) = step.outcome() else {
            panic!("{id}: {:?}", step.outcome());
        };
        // The step is not built: it is refused where the walk found the refusal, at the method.
        let walked = step.walk().refusal().expect("the walk refuses it");
        assert_eq!(refusal.location(), walked.location(), "{id}");
        assert_eq!(
            refusal.location().path().last(),
            Some(&Segment::Method(0)),
            "{id}"
        );
        assert!(
            matches!(refusal.cause(), RunCause::NotAllowed(said) if said == walked.refusal()),
            "{refusal}"
        );
        let words = refusal.cause().to_string();
        assert!(
            words.contains("unable to parse time zone: 'Not/AZone'"),
            "{id}: {words}"
        );
        assert!(
            matches!(walked.refusal().source(), RefusalSource::Rule(rule)
                if rule.name() == "time-zone-is-valid"),
            "{id}: {:?}",
            walked.refusal().source()
        );
    }
}

#[test]
fn no_time_zone_takes_the_zone_off_and_only_replace_takes_it() {
    let written = selecting(datetimes_then_all(vec![
        in_zone("Expr.dt.replace_time_zone", Some("UTC")),
        in_zone("Expr.dt.replace_time_zone", None),
    ]));
    let report = report_of(&written);
    assert!(
        matches!(report.steps()[0].outcome(), Outcome::Valid { .. }),
        "{:?}",
        report.steps()[0].outcome()
    );
    // The walk says each gives a `Datetime`, time-zone-aware and naive.
    let walked = report.steps()[0]
        .walk()
        .expressions()
        .iter()
        .find(|walked| walked.calls().len() == 3)
        .expect("the step's expression");
    let classes: Vec<Option<Representative>> = walked
        .calls()
        .iter()
        .skip(1)
        .map(|walked_call| {
            walked_call
                .verdict()
                .and_then(|verdict| verdict.allowance())
                .and_then(|allowance| allowance.result())
                .and_then(|result| result.class())
        })
        .collect();
    assert_eq!(
        classes,
        [
            Some(Representative::DatetimeZoned),
            Some(Representative::Datetime)
        ]
    );
    // A conversion to no zone is no conversion: Python's `convert_time_zone` takes a zone.
    let written = selecting(datetimes_then_all(vec![in_zone(
        "Expr.dt.convert_time_zone",
        None,
    )]));
    let report = report_of(&written);
    assert!(
        matches!(report.steps()[0].outcome(), Outcome::Refused(_)),
        "{:?}",
        report.steps()[0].outcome()
    );
}

#[test]
fn an_empty_zone_converts_to_utc_and_replaces_by_no_zone_as_polars_reads_it() {
    // Polars reads the empty string as no time zone, and `convert_time_zone` gives a naive
    // `Datetime` the time zone UTC, so a `Datetime` converted to it has a time zone whose offsets
    // Polars reads.
    let written = selecting(datetimes_then_all(vec![
        in_zone("Expr.dt.replace_time_zone", Some("UTC")),
        in_zone("Expr.dt.convert_time_zone", Some("")),
        call("Expr.dt.base_utc_offset", json!({})),
        call("Expr.dt.total_hours", json!({})),
    ]));
    let report = report_of(&written);
    assert_eq!(report.steps()[0].walk().refusal(), None);
    assert!(
        matches!(report.steps()[0].outcome(), Outcome::Valid { .. }),
        "{:?}",
        report.steps()[0].outcome()
    );
    assert_eq!(cells(&written), vec![Some("0".to_owned()); 7]);
    // Replacing the time zone by the empty string takes it off, as it does by `None`.
    let written = selecting(datetimes_then_all(vec![
        in_zone("Expr.dt.replace_time_zone", Some("UTC")),
        in_zone("Expr.dt.replace_time_zone", Some("")),
        call("Expr.dt.base_utc_offset", json!({})),
    ]));
    let report = report_of(&written);
    assert!(
        report.steps()[0].walk().refusal().is_some(),
        "a datetime with no zone has no offsets"
    );
}

/// What the walk says the last call of the step's expression gives, by its name.
fn last_result_name(report: &Report) -> String {
    let walked = report.steps()[0]
        .walk()
        .expressions()
        .iter()
        .find(|walked| walked.calls().len() > 1)
        .expect("the step's expression");
    walked
        .calls()
        .last()
        .and_then(|walked_call| walked_call.verdict())
        .and_then(|verdict| verdict.allowance())
        .and_then(|allowance| allowance.result())
        .map(|result| result.to_string())
        .expect("the walk says what it gives")
}

fn in_unit(unit: &str) -> Value {
    call(
        "Expr.dt.cast_time_unit",
        json!({ "time_unit": { "choice": unit } }),
    )
}

#[test]
fn the_time_unit_of_a_datetime_is_the_one_the_walk_says_it_gives_and_asks_polars_with() {
    // A `Datetime` in nanoseconds is rounded to a duration of one nanosecond, which Polars cannot
    // round to where the `Datetime` is in microseconds.
    let in_ns = selecting(datetimes_then_all(vec![
        in_unit("ns"),
        call("Expr.dt.round", json!({ "every": string_literal("1ns") })),
    ]));
    let report = report_of(&in_ns);
    assert_eq!(report.steps()[0].walk().refusal(), None);
    assert!(
        matches!(report.steps()[0].outcome(), Outcome::Valid { .. }),
        "{:?}",
        report.steps()[0].outcome()
    );
    assert_eq!(last_result_name(&report), "Datetime(ns)");
    // What keeps the time unit says it: a time zone and a truncation of a `Datetime`.
    let zoned = selecting(datetimes_then_all(vec![
        in_unit("ns"),
        in_zone("Expr.dt.replace_time_zone", Some("UTC")),
    ]));
    assert_eq!(last_result_name(&report_of(&zoned)), "Datetime(ns, UTC)");
    let cut = selecting(datetimes_then_all(vec![
        in_unit("ms"),
        call("Expr.dt.truncate", json!({ "every": string_literal("1d") })),
    ]));
    assert_eq!(last_result_name(&report_of(&cut)), "Datetime(ms)");
    // The same duration on a `Datetime` in microseconds is one Polars cannot use.
    let in_us = selecting(datetimes_then_all(vec![call(
        "Expr.dt.round",
        json!({ "every": string_literal("1ns") }),
    )]));
    let report = report_of(&in_us);
    let walked = report.steps()[0]
        .walk()
        .refusal()
        .expect("the walk refuses it");
    assert!(
        matches!(walked.refusal().source(), RefusalSource::Rule(rule)
            if rule.name() == "duration-is-valid"),
        "{:?}",
        walked.refusal().source()
    );
}
