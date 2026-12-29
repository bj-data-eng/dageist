//! What the walk and a run say of the methods of the `str` namespace, on the document-timing
//! sample, whose `owner` column holds `Company A` and `Company B`, and against what Polars does:
//! the expected cells are worked out by hand from the seven rows.

use dageist_catalog::allowed::Representative;
use dageist_editor::allowed::After;
use dageist_editor::document::{Document, Outcome};
use dageist_engine_contract::{
    RefusalSource, RunCause, Segment, Stage, StepId, StepRows, TimeZonePolicy,
};
use polars::prelude::{Categories, DataType, Engine, IntoLazy, col, df};
use serde_json::{Value, json};

use crate::documents::{documents, inputs};
use crate::support::{
    RequestContext, call, col_then, column_argument, document, engine_context, expression_from,
    integer_literal, many, named, native_rows, step, string_literal, working_rows,
};

/// The one-step document that selects `expression` as the column `out`.
fn selecting(expression: Value) -> String {
    document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "named_exprs": named(vec![("out", expression)]) }),
    )])
}

fn report_of(text: &str) -> dageist_editor::document::Report {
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

#[test]
fn an_expression_of_str_methods_runs_and_previews_what_is_left_of_each_owner() {
    // `Company A` and `Company B` in capitals, with every character of `COMPANY ` taken off both
    // ends: `A` goes entirely, and `B` stays, so the lengths are 0 and 1.
    let kept = col_then(
        "owner",
        vec![
            call("Expr.str.to_uppercase", json!({})),
            call(
                "Expr.str.strip_chars",
                json!({ "characters": string_literal("COMPANY ") }),
            ),
            call("Expr.str.len_chars", json!({})),
        ],
    );
    let written = selecting(kept);
    let report = report_of(&written);
    let step = &report.steps()[0];
    assert!(
        matches!(step.outcome(), Outcome::Valid { .. }),
        "{:?}",
        step.outcome()
    );
    // The dtype where each method stands is the one Polars documents: the owner's string before the
    // first two, the string they give before the count, and a count after it.
    let expression = step
        .walk()
        .expressions()
        .iter()
        .find(|expression| {
            expression.location().path()
                == [
                    Segment::Parameter("named_exprs".to_owned()),
                    Segment::Value(0),
                ]
        })
        .expect("the walk holds the expression");
    let after: Vec<Option<Representative>> = expression
        .insertion_points()
        .iter()
        .map(|location| match location.as_ref()?.after() {
            After::Value { dtype, .. } => Some(dtype),
            _ => None,
        })
        .collect();
    assert_eq!(
        after,
        [
            Some(Representative::String),
            Some(Representative::String),
            Some(Representative::String),
            Some(Representative::UInt32)
        ]
    );
    let preview = Document::read(&written, TimeZonePolicy::Validate)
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
        .expect("the rows");
    assert_eq!(
        preview
            .columns()
            .iter()
            .map(|column| (column.name(), column.dtype()))
            .collect::<Vec<_>>(),
        [("out", "UInt32")]
    );
    let cells: Vec<Option<&str>> = preview.rows().iter().map(|row| row[0].as_deref()).collect();
    assert_eq!(
        cells,
        [
            Some("0"),
            Some("0"),
            Some("1"),
            Some("0"),
            Some("0"),
            Some("1"),
            Some("1")
        ]
    );
}

#[test]
fn a_str_method_after_integers_is_refused_at_its_method_as_polars_refuses_it() {
    let upper = col_then("row_days", vec![call("Expr.str.to_uppercase", json!({}))]);
    let report = report_of(&selecting(upper));
    let step = &report.steps()[0];
    let refusal = step.walk().refusal().expect("the walk refuses it");
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Polars(Stage::Execution)
    );
    assert!(
        refusal.refusal().reason().contains("expected `String`"),
        "{}",
        refusal.refusal().reason()
    );
    // Polars refuses the rows of the same step, as the walk says it does, which it is asked apart
    // from the step engine: the step is refused and its rows are not collected.
    assert!(matches!(step.outcome(), Outcome::Refused(_)));
    assert!(matches!(step.rows(), StepRows::NotCounted));
    let mut polars = documents()
        .lazy()
        .select([col("row_days").str().to_uppercase().alias("out")]);
    assert!(polars.collect_schema().is_ok());
    assert!(polars.limit(100).collect_with_engine(Engine::Auto).is_err());
}

#[test]
fn a_split_by_a_pattern_runs_and_one_by_a_literal_string_is_not_a_pattern() {
    let split = |by: &str, literal: Option<bool>| {
        let mut arguments = json!({ "by": string_literal(by) });
        if let Some(literal) = literal {
            arguments["literal"] = json!({ "boolean": literal });
        }
        col_then("owner", vec![call("Expr.str.split", arguments)])
    };
    let first_cell = |by: &str, literal: Option<bool>| -> String {
        let written = selecting(split(by, literal));
        let report = report_of(&written);
        assert!(
            matches!(report.steps()[0].outcome(), Outcome::Valid { .. }),
            "{:?}",
            report.steps()[0].outcome()
        );
        assert_eq!(walk_refusal(&report), None);
        let preview = Document::read(&written, TimeZonePolicy::Validate)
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
            .expect("the rows");
        preview.rows()[0][0].clone().expect("a value")
    };
    // The first owner is `Company A`: a space or `\s` splits it at the space, a dot as a literal
    // string finds no dot in it, and as the pattern `y.` it splits at the `y` and the character
    // after it.
    assert_eq!(first_cell(" ", Some(true)), r#"["Company", "A"]"#);
    assert_eq!(first_cell(" ", None), r#"["Company", "A"]"#);
    assert_eq!(first_cell(r"\s", Some(false)), r#"["Company", "A"]"#);
    assert_eq!(first_cell(".", Some(true)), r#"["Company A"]"#);
    assert_eq!(first_cell("y.", Some(false)), r#"["Compan", "A"]"#);
}

/// The first refusal the tables or a rule gave the first step, if any.
fn walk_refusal(
    report: &dageist_editor::document::Report,
) -> Option<&dageist_editor::document::WalkRefusal> {
    report.steps()[0].walk().refusal()
}

#[test]
fn strings_joined_into_a_scalar_are_an_aggregation_beside_a_column_in_a_select() {
    // The two owners joined by a dash, beside the owner of each row: a scalar and one value per
    // row.
    let joined = col_then(
        "owner",
        vec![call(
            "Expr.str.join",
            json!({ "delimiter": { "string": "-" } }),
        )],
    );
    let kept = column_argument("owner");
    let written = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "named_exprs": named(vec![("joined", joined), ("owner", kept)]) }),
    )]);
    let report = report_of(&written);
    assert!(
        matches!(report.steps()[0].outcome(), Outcome::Valid { .. }),
        "{:?}",
        report.steps()[0].outcome()
    );
    // Polars broadcasts the scalar, as the preview of the rows shows.
    let preview = Document::read(&written, TimeZonePolicy::Validate)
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
        .expect("the rows");
    assert_eq!(preview.rows().len(), 7);
    let first = preview.rows()[0][0].as_deref().expect("a value");
    assert_eq!(
        first,
        "Company A-Company A-Company B-Company A-Company A-Company B-Company B"
    );
    assert!(
        preview
            .rows()
            .iter()
            .all(|row| row[0].as_deref() == Some(first))
    );
}

#[test]
fn a_test_for_a_prefix_is_a_condition_a_filter_may_hold() {
    let starts = col_then(
        "owner",
        vec![call(
            "Expr.str.starts_with",
            json!({ "prefix": string_literal("Company A") }),
        )],
    );
    let written = document(vec![step(
        "keep",
        "LazyFrame.filter",
        json!({ "predicates": crate::support::many(vec![starts]) }),
    )]);
    let preview = Document::read(&written, TimeZonePolicy::Validate)
        .expect("a document")
        .preview(
            &inputs(),
            &working_rows(&documents()),
            &StepId::new("keep").expect("an id"),
            100,
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("the rows");
    // Four of the seven documents are with Company A.
    assert_eq!(preview.rows().len(), 4);
}

#[test]
fn a_negative_length_given_as_an_integer_is_refused_by_polars_and_gives_the_walk_no_dtype() {
    // Polars casts a length to an unsigned integer at schema resolution, so a negative literal is
    // refused there, and the walk, which cannot say what it gives, claims no dtype after it. A
    // negative head is allowed, and gives a string.
    let padded = col_then(
        "owner",
        vec![call(
            "Expr.str.pad_start",
            json!({ "length": integer_literal(-1) }),
        )],
    );
    let report = report_of(&selecting(padded));
    let step = &report.steps()[0];
    assert!(
        matches!(step.outcome(), Outcome::Refused(refusal) if matches!(refusal.cause(), RunCause::SchemaResolution(_))),
        "{:?}",
        step.outcome()
    );
    let expression = step
        .walk()
        .expressions()
        .iter()
        .find(|expression| {
            expression.location().path()
                == [
                    Segment::Parameter("named_exprs".to_owned()),
                    Segment::Value(0),
                ]
        })
        .expect("the walk holds the expression");
    let last = expression.insertion_points().last().cloned().flatten();
    assert_eq!(last, None, "no dtype is claimed after the pad");
    let headed = col_then(
        "owner",
        vec![call("Expr.str.head", json!({ "n": integer_literal(-1) }))],
    );
    let report = report_of(&selecting(headed));
    assert!(matches!(report.steps()[0].outcome(), Outcome::Valid { .. }));
}

#[test]
fn a_trim_that_is_given_no_characters_is_complete_and_trims_whitespace() {
    // The editor adds `strip_chars` with no argument for `characters`, which Python leaves out: the
    // step is complete, runs, and takes the whitespace off both ends.
    let trimmed = col_then(
        "owner",
        vec![
            call(
                "Expr.str.pad_start",
                json!({ "length": integer_literal(13), "fill_char": { "string": " " } }),
            ),
            call("Expr.str.pad_end", json!({ "length": integer_literal(15) })),
            call("Expr.str.strip_chars", json!({})),
        ],
    );
    let written = selecting(trimmed);
    let report = report_of(&written);
    let step = &report.steps()[0];
    assert!(
        matches!(step.outcome(), Outcome::Valid { .. }),
        "{:?}",
        step.outcome()
    );
    assert_eq!(step.walk().refusal(), None);
    let preview = Document::read(&written, TimeZonePolicy::Validate)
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
        .expect("the rows");
    let cells: Vec<Option<&str>> = preview.rows().iter().map(|row| row[0].as_deref()).collect();
    assert_eq!(cells[0], Some("Company A"));
    assert_eq!(cells[2], Some("Company B"));
}

#[test]
fn a_window_added_with_no_partition_is_refused_by_polars_until_it_is_given_one() {
    // `over` is added without `partition_by`: Polars refuses a window that has neither it nor an
    // order, with its own reason, and runs it once either is given.
    let window =
        |arguments: serde_json::Value| col_then("row_days", vec![call("Expr.over", arguments)]);
    let bare = report_of(&selecting(window(json!({}))));
    let refused = &bare.steps()[0];
    let Outcome::Refused(refusal) = refused.outcome() else {
        panic!("{:?}", refused.outcome());
    };
    assert!(
        refusal
            .to_string()
            .contains("`partition_by` and `order_by`"),
        "{refusal}"
    );
    let ordered = report_of(&selecting(window(json!({
        "partition_by": crate::support::many(vec![column_argument("owner")])
    }))));
    assert!(matches!(
        ordered.steps()[0].outcome(),
        Outcome::Valid { .. }
    ));
}

#[test]
fn a_rule_of_a_receiver_is_asked_of_each_column_of_a_root_that_reads_several() {
    // `c` and `d` are categories and `s` holds strings, which `cat.len_chars` does not take.
    let categories = DataType::from_categories(Categories::global());
    let frame = df!("c" => ["a", "bb"], "d" => ["ccc", "d"], "s" => ["e", "ff"])
        .expect("the table")
        .lazy()
        .with_columns([col("c").cast(categories.clone()), col("d").cast(categories)])
        .collect()
        .expect("two columns of categories");
    let lengths = |names: [&str; 2]| {
        let text = document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression_from(
                call("polars.col", json!({ "name": { "columns": names } })),
                vec![call("Expr.cat.len_chars", json!({}))],
            )]) }),
        )]);
        let read = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
        let context = RequestContext::within(std::time::Duration::from_secs(3600));
        let rows = working_rows(&frame);
        let report = read
            .run_on(&inputs(), &rows, engine_context(&context))
            .expect("the table has a schema");
        match report.steps()[0].outcome() {
            Outcome::Valid { .. } => {
                let id = StepId::new("s").expect("an identifier");
                let run = read
                    .rows(&inputs(), &rows, &id, 100, engine_context(&context))
                    .expect("the rows of the step");
                Ok(native_rows(&run).clone())
            }
            other => Err(format!("{other:?}")),
        }
    };
    let refused = lengths(["c", "s"]).expect_err("a refusal");
    assert!(
        refused.contains("take a `Categorical` or an `Enum` only"),
        "{refused}"
    );
    // The characters of `a` and `bb`, and of `ccc` and `d`.
    let expected = df!("c" => [1_u32, 2], "d" => [3_u32, 1]).expect("the lengths");
    let taken = lengths(["c", "d"]).expect("both columns are taken");
    assert!(taken.equals(&expected), "{taken}");
}
