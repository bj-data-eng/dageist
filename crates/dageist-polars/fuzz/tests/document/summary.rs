//! Reported summary wording from an executed document.

use crate::support::{RequestContext, engine_context, working_rows};
use dageist_editor::document::Document;
use dageist_engine_contract::TimeZonePolicy;

#[test]
fn a_step_report_carries_the_summary_of_its_step() {
    let storyboard = Document::read(
        &crate::documents::storyboard_text(),
        TimeZonePolicy::Validate,
    )
    .expect("the corpus's steps");
    let report = storyboard
        .run_on(
            &crate::documents::inputs(),
            &working_rows(&crate::documents::documents()),
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("a run");
    for (reported, step) in report.steps().iter().zip(storyboard.steps()) {
        assert_eq!(
            reported.summary(),
            step.summary(dageist_editor::catalog::english())
        );
    }
    assert_eq!(report.steps()[0].summary(), "by document_id, timestamp");
}
