//! Rows collected before the engine that owns them ended cannot be published afterwards.
//!
//! A report that finds its ready rows retired invalidates them and collects again. These
//! tests make that call at the point where the host makes it, with candidates collected
//! before it still outstanding.

use std::sync::Arc;

use dageist_engine_contract::{EngineContext, RequestContext};
use dageist_graph::NodeId;

use super::super::ENTRY_LIMIT;
use super::{Entry, Fixture, Key, PreparedInput, Route, bindings_of, fixture_engine};

/// Each neighboring target starts from the same ancestor, so these collected rows are a
/// complete input for its distinct key. Normal bounded publication evicts the oldest entry.
fn evict_while_the_reader_holds_the_input(
    fixture: &Fixture,
    neighbors: &[NodeId],
    warm: &Arc<PreparedInput>,
) {
    let (snapshot, generation) = fixture.workspace.preparation_snapshot();
    assert_eq!(neighbors.len(), ENTRY_LIMIT);
    let attempt = fixture.workspace.preparations().current_attempt();
    let entries: Vec<_> = neighbors
        .iter()
        .map(|target| {
            Entry {
                target: target.clone(),
                key: Key::read(&snapshot, target).expect("a valid sibling preparation"),
                attempt,
                input: Arc::clone(warm),
            }
            .revalidate()
            .expect("the neighboring file observation is current")
        })
        .collect();
    let actor = fixture.workspace.preparations();
    let key = Key::read(&snapshot, &fixture.target).expect("the observed input key");
    assert!(Arc::ptr_eq(
        &actor
            .lock()
            .ready(&fixture.target, &key)
            .expect("the reader holds a cache hit"),
        warm,
    ));
    let session = fixture.workspace.lock();
    for entry in entries {
        actor.publish(&session, generation, entry);
    }
    drop(session);
    let state = actor.lock();
    assert!(state.accepts(generation));
    assert_eq!(state.ready.len(), ENTRY_LIMIT);
    assert!(
        state.ready(&fixture.target, &key).is_none(),
        "ordinary capacity eviction"
    );
}

fn late_completion_after_the_engine_ended(late_route: Route, evicted_during_hit: bool) {
    let (fixture, neighbors) = Fixture::with_neighbors(
        fixture_engine().clone(),
        if evicted_during_hit { ENTRY_LIMIT } else { 0 },
    );
    // Admit both collections before the engine ends, holding one completion across the
    // report's handoff of fresh input.
    let late = fixture.candidate(late_route);
    let warm = fixture.candidate(Route::Foreground);
    let key = late.entry.key.clone();
    let late_input = Arc::clone(&late.entry.input);
    assert_eq!(warm.entry.key, key);
    let ready = Arc::clone(&warm.entry.input);
    fixture.assert_rows(&late_input, &["1", "2", "3"]);
    fixture.finish(warm);
    fixture.assert_ready(&ready, &["1", "2", "3"]);

    // The report reads its ready rows and finds their engine ended.
    let request = fixture.request();
    assert_eq!(request.key.as_ref(), Some(&key));
    let observed = fixture
        .ready(&request, false)
        .expect("the reader holds a cache hit");
    assert!(Arc::ptr_eq(&observed, &ready));
    if evicted_during_hit {
        evict_while_the_reader_holds_the_input(&fixture, &neighbors, &observed);
    }
    let actor = fixture.workspace.preparations();
    request.invalidate_ready(actor, &observed);

    // The report collects fresh rows under the attempt that follows, and holds its successful
    // result before publication.
    let snapshot = fixture.workspace.worked_snapshot();
    assert_eq!(late.generation, snapshot.generation);
    let attempt = actor.current_attempt();
    let bindings = bindings_of(
        &snapshot.session,
        &fixture.target,
        fixture.workspace.engine(),
    );
    let engine_request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = EngineContext::new(fixture.workspace.engine(), &engine_request);
    let seed = fixture
        .request()
        .seed(attempt, &bindings, context)
        .expect("the report collects fresh rows")
        .expect("the eligible source can seed the cache");
    fixture.assert_rows(seed.input(), &["1", "2", "3"]);
    assert!(fixture.stored(&key).is_none());

    fixture.finish(late);
    assert!(
        fixture
            .stored(&key)
            .is_none_or(|offered| !Arc::ptr_eq(&offered, &late_input)),
        "a same-key completion cannot offer rows collected before the engine ended",
    );
    let fresh = Arc::clone(&seed.entry.input);
    seed.revalidate()
        .expect("the fresh observation is current")
        .publish(actor, &fixture.workspace.lock());
    fixture.assert_ready(&fresh, &["1", "2", "3"]);
}

#[test]
fn a_late_completion_cannot_publish_retired_rows_at_the_same_key() {
    for route in Route::BOTH {
        late_completion_after_the_engine_ended(route, false);
    }
}

#[test]
fn an_evicted_hit_still_fences_a_late_foreground_completion() {
    late_completion_after_the_engine_ended(Route::Foreground, true);
}

#[test]
fn an_evicted_hit_still_fences_a_late_background_completion() {
    late_completion_after_the_engine_ended(Route::Background, true);
}
