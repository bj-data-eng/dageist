//! A transform whose query starts from an empty table: it needs no connected table, gives its
//! rows to the nodes after it, and is refused where a table is connected to it.

use dageist::{Problem, Session};
use dageist_engine_contract::{EngineContext, FrameColumns, RequestContext};
use dageist_graph::{Edit, Gap, Kind, NodeId, Slot};

use super::{columns, edit, engine, problems, set_steps, source, working_rows};

/// A query that starts empty and selects two integers, as `n`.
const FROM_EMPTY: &str = r#"{"version":1,"start":{"empty":{}},"steps":[
  {"id":"rows","call":{"entry":"LazyFrame.select","arguments":{"named_exprs":{"pairs":[[{"columns":["n"]},
    {"expression":{"root":{"entry":"polars.int_range","arguments":{
      "start":{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"integer":1}}},"methods":[]}},
      "end":{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"integer":3}}},"methods":[]}}
    }},"methods":[]}}]]}}}}
]}"#;

fn transform(session: &mut Session, follows: Option<&NodeId>) -> NodeId {
    edit(
        session,
        Edit::Add {
            id: NodeId::mint(),
            kind: Kind::Transform,
            follows: follows.cloned(),
            name: None,
        },
    )
    .expect("a transform")
}

#[test]
fn a_query_that_starts_empty_needs_no_table_and_gives_its_rows_to_the_nodes_after_it() {
    let mut session = Session::new(1);
    let made = transform(&mut session, None);
    assert_eq!(
        problems(&session, &made),
        [Problem::Gap(Gap::Unconnected(Slot::Table))]
    );
    set_steps(&mut session, &made, FROM_EMPTY);
    let after = transform(&mut session, Some(&made));
    let output = edit(
        &mut session,
        Edit::Add {
            id: NodeId::mint(),
            kind: Kind::Output,
            follows: Some(after.clone()),
            name: None,
        },
    )
    .expect("an output");
    for node in [&made, &after] {
        assert_eq!(problems(&session, node), []);
        assert_eq!(columns(&session, node), ["n: Int64"]);
    }
    assert_eq!(columns(&session, &output), ["n: Int64"]);

    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let (workings, _) = session
        .work_out_cached(
            EngineContext::new(engine(), &request),
            &dageist::WorkedCache::default(),
        )
        .expect("the local graph engine answers");
    let worked = workings.node(&made).expect("the transform");
    let bindings = worked.bindings.as_ref().expect("what its steps run on");
    assert_eq!(bindings.table_name, None);
    assert_eq!(
        engine()
            .columns(&request, &bindings.table)
            .expect("the columns of the empty table"),
        []
    );
    let report = worked.report.as_ref().expect("a report");
    assert_eq!(report.source().columns(), []);
    let rows = working_rows(
        &workings
            .node(&after)
            .expect("the next")
            .bindings
            .as_ref()
            .expect("bound")
            .table,
    );
    assert_eq!(
        engine()
            .working_rows_native(&rows)
            .expect("rows of this engine")
            .height(),
        2
    );
}

#[test]
fn a_table_connected_beside_an_empty_start_is_refused_at_the_start() {
    let mut session = Session::new(1);
    let orders = source(&mut session, "Orders", "orders.csv");
    let made = transform(&mut session, Some(&orders));
    let after = transform(&mut session, Some(&made));
    set_steps(&mut session, &made, FROM_EMPTY);
    assert_eq!(problems(&session, &made), [Problem::TableBesideStart]);
    assert_eq!(
        Problem::TableBesideStart.to_string(),
        "the start: the query starts from an empty table, so it takes no connected table. \
         Disconnect the table"
    );
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let (workings, _) = session
        .work_out_cached(
            EngineContext::new(engine(), &request),
            &dageist::WorkedCache::default(),
        )
        .expect("the local graph engine answers");
    let worked = workings.node(&made).expect("the transform");
    assert!(worked.bindings.is_none());
    assert!(worked.columns.is_none());
    assert_eq!(
        problems(&session, &after),
        [Problem::NoTableGiven {
            slot: Slot::Table,
            from: made.clone(),
        }]
    );

    edit(
        &mut session,
        Edit::Disconnect {
            node: made.clone(),
            slot: Slot::Table,
        },
    );
    assert_eq!(problems(&session, &made), []);
    assert_eq!(columns(&session, &after), ["n: Int64"]);
}
