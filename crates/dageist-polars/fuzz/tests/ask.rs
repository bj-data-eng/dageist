//! The shared oracle's diagnostic when a Polars call panics.

dageist_polars::declare_polars_allocator!();

use dageist_editor::document::Document;
use dageist_engine_contract::TimeZonePolicy;
use dageist_polars_fuzz::ask::{self, Connected};
use dageist_polars_fuzz::doc::{
    self, call, column_call, document, expression_from, float_literal, integer_literal, many, step,
};
use polars::prelude::{DataFrame, Engine, IntoSeries, ListChunked, NamedFrom, Series};
use serde_json::{Value, json};

#[test]
#[should_panic(
    expected = "Polars panicked when it was asked of the step \"bad\" of LazyFrame.select: a thread broke"
)]
fn a_panic_of_polars_when_it_is_asked_of_a_step_fails_the_test_and_names_the_step() {
    let document = Document::read(
        &document(vec![step(
            "bad",
            "LazyFrame.select",
            json!({ "exprs": many(vec![doc::column("document_id")]) }),
        )]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    ask::guarded(&document.steps()[0], || panic!("a thread broke"));
}

/// The step that selects `a` followed by a call of the sample `entry` that draws with replacement
/// and is given `size` as the argument `parameter`.
fn replacing_step(entry: &str, parameter: &str, size: Value) -> dageist_editor::document::Step {
    let arguments = json!({ parameter: size, "with_replacement": doc::boolean(true) });
    let text = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression_from(column_call("a"), vec![call(entry, arguments)])]) }),
    )]);
    Document::read(&text, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .clone()
}

/// A table of three rows whose column `a` is what `entry` follows: integers, or lists of them.
fn table_for(entry: &str) -> DataFrame {
    let column = if entry == "Expr.list.sample" {
        ListChunked::from_iter([
            Some(Series::new("".into(), [1_i64, 2])),
            Some(Series::new("".into(), [3_i64])),
            None,
        ])
        .into_series()
        .with_name("a".into())
    } else {
        Series::new("a".into(), [1_i64, 2, 3])
    };
    DataFrame::new(3, vec![column.into()]).expect("a table")
}

/// Sizes past what the grids and the campaigns ask of a sample with replacement, on a table of
/// three rows: 1,001 values, which is past 16 times what the sample follows, and a fraction of 3.5,
/// which is past 3. They are no bound of the guard, which holds far less; they are small so that,
/// were the guard not wired, Polars would draw that many values and no more.
fn sizes_past_what_is_asked() -> [(&'static str, Value); 2] {
    [
        ("n", integer_literal(1_001)),
        ("fraction", float_literal(3.5)),
    ]
}

#[test]
fn a_sample_past_what_is_asked_is_no_plan_no_schema_and_no_rows() {
    for entry in ["Expr.sample", "Expr.list.sample"] {
        for (parameter, size) in sizes_past_what_is_asked() {
            let given = replacing_step(entry, parameter, size);
            let table = table_for(entry);
            let connected = Connected::tables(&|_| None);
            let resolved =
                ask::resolve_schema(&given, 0, &table, connected).expect("a schema resolution");
            let refused = resolved.schema.expect_err("a refusal");
            assert_eq!(refused.reason, doc::SAMPLE_NOT_ASKED, "{entry} {parameter}");
            assert!(refused.at_build, "{entry} {parameter}");
            assert!(resolved.traces.is_empty(), "{entry} {parameter}");
            let schema = ask::schema_of(&given, 0, &table, connected).expect("a schema");
            assert_eq!(
                schema.expect_err("a refusal").reason,
                doc::SAMPLE_NOT_ASKED,
                "{entry} {parameter}"
            );
            for engine in [Engine::Auto, Engine::InMemory, Engine::Streaming] {
                assert_eq!(
                    ask::collect_on(engine, &given, 0, &table, connected, 10)
                        .err()
                        .as_deref(),
                    Some(doc::SAMPLE_NOT_ASKED),
                    "{entry} {parameter}"
                );
            }
            assert_eq!(
                ask::collect(&given, 0, &table, connected, 10)
                    .err()
                    .as_deref(),
                Some(doc::SAMPLE_NOT_ASKED)
            );
            assert_eq!(
                ask::refusal_of(&given, 0, &table, connected).as_deref(),
                Some(doc::SAMPLE_NOT_ASKED)
            );
        }
    }
}

#[test]
fn a_sample_within_what_is_asked_is_asked_of_polars() {
    for entry in ["Expr.sample", "Expr.list.sample"] {
        let given = replacing_step(entry, "n", integer_literal(2));
        let table = table_for(entry);
        let connected = Connected::tables(&|_| None);
        let rows = ask::collect(&given, 0, &table, connected, 10).expect("rows");
        // The sample of the column is two values. `list.sample` gives one value per row, the sample
        // of its sub-list.
        let expected = if entry == "Expr.sample" { 2 } else { 3 };
        assert_eq!(rows.height(), expected, "{entry}");
    }
}
