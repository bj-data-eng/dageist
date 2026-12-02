//! Existing persisted documents and their bounded single-source bindings.

use dageist_editor::document::Document;
use dageist_engine_contract::TimeZonePolicy;
use dageist_polars_fuzz::judge::{Case, Connections};
use polars::prelude::DataFrame;

use super::{Expected, Fixture};

// This is the saved Orders sample document, rather than a generated host DocumentView.
const ORDERS_CATEGORY: &str = include_str!(
    "../../../../../samples/orders/nodes/0198b1a0-4c21-7a10-9e01-3f5d2a7c0108/steps.json"
);

pub(super) fn category(world: &DataFrame) -> Fixture {
    let document = Document::read(ORDERS_CATEGORY, TimeZonePolicy::Validate)
        .expect("the saved Orders category document");
    assert_eq!(
        document.steps().len(),
        1,
        "the oracle asks the complete saved document"
    );
    assert_eq!(document.steps()[0].id().as_str(), "category");
    let category = world
        .column("k")
        .unwrap()
        .clone()
        .with_name("category".into());
    let working = DataFrame::new(world.height(), vec![category]).expect("the category input");
    Fixture {
        id: "orders-category",
        case: Case {
            document,
            working,
            connections: Connections::new(),
        },
        calls: ["LazyFrame.select", "polars.col"].into(),
        expected: Expected::NonemptyRows,
    }
}
