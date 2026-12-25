//! The sample workspaces, made into workspaces as the host makes them. The files of each are those
//! that a save writes. Every node of the sample the application opens on, `samples/orders`, works
//! out with no problem, and its transforms, one after another, give the summary worked out here by
//! hand from the sample's rows. The examples of `samples/gallery` are held by the host's tests.

use dageist_engine_contract::FrameRows;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use dageist::Session;
use dageist::workspace::{Options, Workspace};
use dageist_engine_contract::{StepId, TimeZonePolicy};
use dageist_graph::{Kind, NodeId};
use dageist_polars::InProcessEngine;

dageist_polars::declare_polars_allocator!();

fn engine() -> &'static InProcessEngine {
    static ENGINE: OnceLock<InProcessEngine> = OnceLock::new();
    ENGINE.get_or_init(InProcessEngine::new)
}

/// The folder of the sample called `name` in the repository.
fn sample(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("samples")
        .join(name)
}

/// The node of `session` named `name`.
fn named(session: &Session, name: &str) -> NodeId {
    session
        .graph()
        .nodes()
        .find(|(_, node)| node.name().as_str() == name)
        .map(|(id, _)| id.clone())
        .unwrap_or_else(|| panic!("the sample has no node {name}"))
}

/// A workspace made from the orders sample in a folder of its own, and the session it holds.
fn opened(name: &str) -> (PathBuf, Session) {
    opened_from("orders", name)
}

/// A workspace made from the sample called `from` in a folder of its own, and the session it holds.
fn opened_from(from: &str, name: &str) -> (PathBuf, Session) {
    let root = std::env::temp_dir().join(format!("dageist-sample-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (_, saved) = Workspace::create_from_folder(
        &sample(from),
        &root,
        dageist::unsigned_author(),
        Options::default(),
    )
    .expect("the sample is a workspace");
    (
        root,
        Session::from_saved(saved, 1, TimeZonePolicy::Validate).expect("the sample's steps read"),
    )
}

/// Saving the session that the sample `from` opens as changes nothing: its files are the ones a
/// save writes.
fn is_written_as_a_save_writes_it(from: &str) {
    let (root, session) = opened_from(from, &format!("written-{from}"));
    let (mut workspace, saved) =
        Workspace::open(&root, dageist::unsigned_author(), Options::default()).expect("opens");
    assert_eq!(session.saved(), saved);
    assert_eq!(
        workspace.save(&session.saved(), "Nothing").expect("saved"),
        None
    );
    std::fs::remove_dir_all(&root).expect("removed");
}

#[test]
fn the_sample_is_written_as_the_application_writes_a_workspace() {
    is_written_as_a_save_writes_it("orders");
}

#[test]
fn the_gallery_is_written_as_the_application_writes_a_workspace() {
    is_written_as_a_save_writes_it("gallery");
}

#[test]
fn every_node_of_the_sample_works_out_with_two_sources_of_each_format() {
    let (root, session) = opened("works");
    let workings = session
        .work_out_cached(
            dageist_engine_contract::EngineContext::new(
                engine(),
                &dageist_engine_contract::RequestContext::within(std::time::Duration::from_secs(
                    60,
                )),
            ),
            &dageist::WorkedCache::default(),
        )
        .map(|(workings, _)| workings)
        .expect("the local graph engine answers");
    let mut formats = Vec::new();
    for (id, node) in session.graph().nodes() {
        let worked = workings.node(id).expect("worked out");
        // The output names a file it has not written, which is all it is short of.
        if node.kind() != Kind::Output {
            assert_eq!(worked.problems, [], "{}", node.name());
        }
        if let dageist_graph::Body::Source { file: Some(file) } = node.body() {
            formats.push(file.format);
        }
    }
    formats.sort_by_key(|format| format!("{format:?}"));
    assert_eq!(
        formats,
        [
            dageist_graph::Format::Csv,
            dageist_graph::Format::Csv,
            dageist_graph::Format::Parquet,
            dageist_graph::Format::Parquet,
        ]
    );
    let columns = |name: &str| -> Vec<String> {
        workings
            .node(&named(&session, name))
            .expect("worked out")
            .columns
            .as_ref()
            .expect("columns")
            .iter()
            .map(|column| format!("{}: {}", column.name(), column.dtype()))
            .collect()
    };
    assert_eq!(
        columns("Order lines"),
        [
            "order_id: Int64",
            "customer_id: Int64",
            "product_id: Int64",
            "quantity: Int64",
            "ordered_at: Datetime(us)",
            "product: String",
            "category: String",
            "unit_price: Float64",
            "line_total: Float64",
        ]
    );
    assert_eq!(columns("Category names"), ["category: String"]);
    assert_eq!(
        columns("Region summary"),
        [
            "region: String",
            "Furniture: Float64",
            "Lighting: Float64",
            "Stationery: Float64",
        ]
    );
    std::fs::remove_dir_all(&root).expect("removed");
}

#[test]
fn the_chain_of_transforms_gives_each_regions_totals_by_category() {
    let editor_request =
        dageist_engine_contract::RequestContext::within(std::time::Duration::from_secs(60));
    let context = dageist_engine_contract::EngineContext::new(engine(), &editor_request);
    let (root, session) = opened("chain");
    let workings = session
        .work_out_cached(
            dageist_engine_contract::EngineContext::new(
                engine(),
                &dageist_engine_contract::RequestContext::within(std::time::Duration::from_secs(
                    60,
                )),
            ),
            &dageist::WorkedCache::default(),
        )
        .map(|(workings, _)| workings)
        .expect("the local graph engine answers");
    let summary = named(&session, "Region summary");
    let bindings = workings
        .node(&summary)
        .expect("worked out")
        .bindings
        .as_ref()
        .expect("bound");
    // The summary starts from the customer lines, which start from the order lines: the rows
    // reaching it are the orders of two or more, each with its customer's region, by region.
    let lines = engine()
        .working_rows(&editor_request, &bindings.table, 100, &|| false)
        .expect("the lines")
        .expect("the read completes");
    assert_eq!(engine().working_rows_native(&lines).unwrap().height(), 9);
    let (document, _) = session.document(&summary).expect("its steps");
    let rows = document
        .rows(
            &bindings.inputs,
            &lines,
            &StepId::new("by_category").expect("an id"),
            10,
            context,
        )
        .expect("the summary");
    let rows = engine().working_rows_native(&rows).unwrap();
    let column = |name: &str| rows.column(name).expect("a column of the summary");
    let total = |category: &str| -> Vec<Option<f64>> {
        (0..rows.height())
            .map(|row| {
                column(category)
                    .get(row)
                    .expect("a row")
                    .extract::<f64>()
                    .map(|value| (value * 100.0).round() / 100.0)
            })
            .collect()
    };
    let regions: Vec<Option<String>> = (0..rows.height())
        .map(|row| {
            column("region")
                .get(row)
                .expect("a row")
                .get_str()
                .map(str::to_owned)
        })
        .collect();
    assert_eq!(
        regions,
        [
            Some("North".to_owned()),
            Some("South".to_owned()),
            Some("West".to_owned())
        ]
    );
    // North: desks 2 × 250, chairs 4 × 120 and 6 × 120, staplers 2 × 15.
    // South: notebooks 10 × 4.5 and pens 25 × 1.2. West: lamps 3 × 45, notebooks 12 × 4.5 and
    // staplers 3 × 15. Orders of one are left out.
    assert_eq!(total("Furniture"), [Some(1700.0), Some(0.0), Some(0.0)]);
    assert_eq!(total("Lighting"), [Some(0.0), Some(0.0), Some(135.0)]);
    assert_eq!(total("Stationery"), [Some(30.0), Some(75.0), Some(99.0)]);
    std::fs::remove_dir_all(&root).expect("removed");
}
