//! Report and request controls that run the native engine.

mod tests {
    use serde_json::json;

    use dageist_editor::document::{Document, Outcome, RunError};
    use std::sync::Arc;

    use dageist_engine_contract::{Dtype, EngineContext, Inputs, RequestContext, TimeZonePolicy};
    use dageist_polars::InProcessEngine;
    use polars::prelude::{DataFrame, DataType, Field, IntoLazy, Schema as NativeSchema, col};

    #[test]
    fn the_editor_retains_a_walk_but_reports_a_hole_before_its_refusal() {
        let bad_pattern = json!({"expression": {
            "root": {"entry": "polars.lit", "arguments": {"value": {"string": "("}}},
            "methods": []
        }});
        let text = json!({"version": 1, "steps": [
            {"id": "index", "call": {"entry": "LazyFrame.with_row_index", "arguments": {}}},
            {"id": "project", "call": {"entry": "LazyFrame.select", "arguments": {
                "exprs": {"list": [
                    {"expression": {
                        "root": {"entry": "polars.col", "arguments": {"name": {"columns": ["index"]}}},
                        "methods": []
                    }},
                    {"expression": {
                        "root": {"entry": "polars.col", "arguments": {"name": {"columns": ["a"]}}},
                        "methods": []
                    }}
                ]}
            }}},
            {"id": "select", "call": {"entry": "LazyFrame.select", "arguments": {
                "exprs": {"list": [
                    {"expression": {
                        "root": {"entry": "polars.col", "arguments": {"name": {"columns": ["a"]}}},
                        "methods": [{"entry": "Expr.str.split", "arguments": {
                            "by": bad_pattern, "literal": {"boolean": false}
                        }}]
                    }},
                    {"expression": {"root": {"hole": null}, "methods": []}}
                ]}
            }}},
            {"id": "blocked", "call": {"entry": "LazyFrame.head", "arguments": {}}}
        ]})
        .to_string();
        let document = Document::read(&text, TimeZonePolicy::Validate).unwrap();
        let schema: NativeSchema = [Field::new("a".into(), DataType::String)]
            .into_iter()
            .collect();
        let engine = InProcessEngine::new();
        let source = engine.frame_from_lazy(DataFrame::empty_with_schema(&schema).lazy());
        let request = RequestContext::within(std::time::Duration::from_secs(3600));
        let report = document
            .run_frame(
                &Inputs::new(),
                &source,
                EngineContext::new(&engine, &request),
            )
            .unwrap();

        assert_eq!(report.source().get("a"), Some(&Dtype::String));
        assert_eq!(
            report.steps()[0].schema().unwrap().get("index"),
            Some(&Dtype::UInt32)
        );
        assert!(matches!(report.steps()[1].outcome(), Outcome::Valid { .. }));
        assert_eq!(
            report.steps()[1].schema().unwrap().get("index"),
            Some(&Dtype::UInt32)
        );
        assert!(report.steps()[2].walk().refusal().is_some());
        assert!(matches!(
            report.steps()[2].outcome(),
            Outcome::Incomplete { .. }
        ));
        assert!(
            matches!(report.steps()[3].outcome(), Outcome::NotRun { blocked_by }
            if blocked_by.as_str() == "select")
        );
        assert!(report.output().is_none());
    }

    #[test]
    fn a_source_schema_failure_preserves_cancellation_arriving_during_the_query() {
        let document =
            Document::read(r#"{"version": 1, "steps": []}"#, TimeZonePolicy::Validate).unwrap();
        let run = |cancel| {
            let request = Arc::new(RequestContext::within(std::time::Duration::from_secs(3600)));
            let schema_request = Arc::clone(&request);
            let engine = InProcessEngine::new();
            let source = engine.frame_from_lazy(
                DataFrame::default()
                    .lazy()
                    .map(
                        Ok,
                        Default::default(),
                        Some(Arc::new(move |schema: &NativeSchema| {
                            if cancel {
                                schema_request.cancel();
                            }
                            Ok(Arc::new(schema.clone()))
                        })),
                        Some("test source"),
                    )
                    .select([col("missing_source_column")]),
            );
            document.run_frame(
                &Inputs::new(),
                &source,
                EngineContext::new(&engine, &request),
            )
        };

        assert!(matches!(
            run(false),
            Err(RunError::SchemaResolution(error)) if error.to_string().contains("missing_source_column")
        ));
        assert!(matches!(
            run(true),
            Err(RunError::Engine(error)) if error.is_cancelled()
        ));
    }
}
