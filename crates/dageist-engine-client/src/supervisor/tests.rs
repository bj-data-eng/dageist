use std::future::{pending, ready};

use dageist_engine_contract::wire::{Epoch, RequestId, WireHandle, WireReply};

use super::events::next_actor_event;
use super::retirement::fail_waiting_snapshot;
use super::*;
use crate::reply::reply_channel;
use crate::request::CALL_CAPACITY;

const TEST_BUDGET: Duration = Duration::from_secs(30);

#[test]
fn hosted_child_grace_requires_the_child_attempt_and_stream() {
    let epoch = Epoch::new(7).unwrap();
    let parent = ReplyScope {
        epoch,
        id: RequestId::new(3).unwrap(),
    };
    let child = ReplyScope {
        epoch,
        id: RequestId::new(5).unwrap(),
    };
    let stream = StreamId::new(5).unwrap();
    let grace = TerminalGrace::new(
        parent,
        GraceKind::StreamedWrite {
            attempt: child,
            stream,
        },
        WorkerFailure::Unexpected("controlled writer fault").into(),
    );

    assert_eq!(grace.scope, parent);
    assert!(!grace.kind.matches_expiry(parent, Some(stream)));
    assert!(!grace.kind.matches_expiry(child, StreamId::new(4)));
    assert!(grace.kind.matches_expiry(child, Some(stream)));
}

#[test]
fn an_early_child_result_requires_its_exact_opening_receipt() {
    let epoch = Epoch::new(7).unwrap();
    let child = ReplyScope {
        epoch,
        id: RequestId::new(9).unwrap(),
    };
    let parent = WireDocumentTurn {
        request: RequestId::new(8).unwrap(),
        ordinal: 1,
    };
    let sibling_turn = WireDocumentTurn {
        ordinal: 0,
        ..parent
    };
    let stream = StreamId::new(9);
    let mut progress = ChildProgress::default();
    let schema = dageist_engine_contract::Schema::try_from_columns(vec![]).unwrap();
    progress.observed = Some(Response::Schema(Ok(schema.clone())));

    assert!(progress.take_ready().is_none());
    assert!(
        progress
            .acknowledge(child, parent, stream, WriteReceipt::Open(child))
            .is_err()
    );
    assert!(
        progress
            .acknowledge(
                child,
                parent,
                stream,
                WriteReceipt::OpenChild(child, sibling_turn, stream)
            )
            .is_err()
    );
    assert!(
        progress
            .acknowledge(
                child,
                parent,
                stream,
                WriteReceipt::OpenChild(child, parent, None)
            )
            .is_err()
    );
    assert!(
        progress
            .acknowledge(
                child,
                parent,
                stream,
                WriteReceipt::OpenChild(child, parent, StreamId::new(2))
            )
            .is_err()
    );
    assert!(progress.take_ready().is_none());
    progress
        .acknowledge(
            child,
            parent,
            stream,
            WriteReceipt::OpenChild(child, parent, stream),
        )
        .unwrap();
    assert!(
        matches!(progress.take_ready(), Some(Response::Schema(Ok(result))) if result == schema)
    );
    assert!(progress.take_ready().is_none());
}

#[test]
fn an_earlier_decide_receipt_cannot_unlock_the_pending_document_result() {
    let (walks, _walk) = reply_channel();
    let (_action, actions) = std::sync::mpsc::sync_channel(1);
    let mut document = DocumentCall::new(DocumentPort { walks, actions });
    let scope = ReplyScope {
        epoch: Epoch::new(1).unwrap(),
        id: RequestId::new(2).unwrap(),
    };
    let stream = StreamId::new(3);
    let claim = Arc::new(DecisionClaim::default());
    document.deciding = Some(PendingDecision {
        ordinal: 2,
        claim: Arc::clone(&claim),
    });
    assert!(
        document
            .acknowledge(scope, 2, WriteReceipt::Decide(scope, 2, stream))
            .is_err()
    );
    claim.commit(stream).unwrap();
    assert!(
        document
            .acknowledge(scope, 1, WriteReceipt::Decide(scope, 1, stream))
            .is_err()
    );
    assert!(
        document
            .acknowledge(scope, 2, WriteReceipt::Decide(scope, 2, None))
            .is_err()
    );
    assert!(
        document
            .acknowledge(scope, 2, WriteReceipt::Decide(scope, 2, StreamId::new(4)))
            .is_err()
    );
    assert!(!document.receipt_cleared());
    document
        .acknowledge(scope, 2, WriteReceipt::Decide(scope, 2, stream))
        .unwrap();
    assert!(document.receipt_cleared());
}

#[test]
fn retirement_snapshot_discards_only_the_observed_queued_calls() {
    let (inbox_tx, mut inbox) = mpsc::channel(CALL_CAPACITY);
    let capacity = Arc::new(tokio::sync::Semaphore::new(CALL_CAPACITY));
    let enqueue = || {
        let state = Arc::new(CallState::new(std::time::Instant::now() + TEST_BUDGET));
        let (reply, response) = reply_channel();
        inbox_tx
            .try_send(Command {
                demand: Demand::operation(crate::questions::any_question(), Vec::new()),
                state: Arc::clone(&state),
                reply,
                _permit: Arc::clone(&capacity).try_acquire_owned().unwrap(),
            })
            .ok()
            .unwrap();
        (state, response)
    };

    let (discarded, discarded_reply) = enqueue();
    let waiting = inbox.len();
    let (later, later_reply) = enqueue();
    let epoch = Epoch::new(7).unwrap();
    fail_waiting_snapshot(&mut inbox, waiting, &retired(epoch, None));

    assert!(matches!(
        discarded_reply.try_recv(),
        Ok(Err(Failure::Backend(cause))) if cause.correlation() == Some((epoch, None))
            && matches!(cause.underlying(), WorkerFailure::GenerationRetired)
    ));
    assert!(!discarded.may_have_written());
    assert!(matches!(
        later_reply.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Empty)
    ));
    let retained = inbox.try_recv().unwrap();
    assert!(Arc::ptr_eq(&later, &retained.state));
    assert_eq!(capacity.available_permits(), CALL_CAPACITY - 1);
}

#[test]
fn a_retirement_trigger_replies_after_the_cohort_snapshot_and_keeps_its_credit() {
    for pop_ready in [false, true] {
        assert_retirement_cohort_credits(pop_ready);
    }
}

fn assert_retirement_cohort_credits(pop_ready: bool) {
    let (inbox_tx, mut inbox) = mpsc::channel(CALL_CAPACITY);
    let capacity = Arc::new(tokio::sync::Semaphore::new(CALL_CAPACITY));
    let deadline = std::time::Instant::now() + TEST_BUDGET;
    let (reply, trigger_reply) = reply_channel();
    let trigger = CallOwner {
        state: Arc::new(CallState::new(deadline)),
        reply,
        permit: Arc::clone(&capacity).try_acquire_owned().unwrap(),
    };
    trigger.state.claim(None).unwrap();

    let cohort = (1..CALL_CAPACITY)
        .map(|_| {
            let (reply, response) = reply_channel();
            inbox_tx
                .try_send(Command {
                    demand: Demand::Ready,
                    state: Arc::new(CallState::new(deadline)),
                    reply,
                    _permit: Arc::clone(&capacity).try_acquire_owned().unwrap(),
                })
                .ok()
                .unwrap();
            response
        })
        .collect::<Vec<_>>();

    let epoch = Epoch::new(7).unwrap();
    let cause = retired(epoch, RequestId::new(1));
    let mut retirement = trigger
        .complete(Err(Failure::Deadline), Some(cause))
        .unwrap();
    if pop_ready {
        retirement.popped_ready = Some(inbox.try_recv().unwrap());
    }
    assert!(matches!(
        trigger_reply.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Empty)
    ));
    assert!(Arc::clone(&capacity).try_acquire_owned().is_err());

    let waiting_failure = retired(epoch, None);
    retire_waiting(
        None,
        &mut inbox,
        &FrameLeases::new(),
        &waiting_failure,
        &waiting_failure,
        retirement.popped_ready.as_ref(),
        None,
    );
    assert!(inbox.is_empty());
    for reply in cohort {
        assert!(matches!(
            reply.try_recv(),
            Ok(Err(Failure::Backend(cause))) if cause.correlation() == Some((epoch, None))
                && matches!(cause.underlying(), WorkerFailure::GenerationRetired)
        ));
    }
    let permit = retirement.reply.take().unwrap().publish();
    assert!(matches!(
        trigger_reply.try_recv(),
        Ok(Err(Failure::Deadline))
    ));
    let held = 1 + usize::from(pop_ready);
    assert_eq!(capacity.available_permits(), CALL_CAPACITY - held);
    drop((retirement, permit));
    assert_eq!(capacity.available_permits(), CALL_CAPACITY);
}

#[test]
fn idle_cutoff_requires_a_continuous_minute() {
    let frames = FrameLeases::new();
    let epoch = Epoch::new(1).unwrap();
    frames.publish(epoch);
    let activity = frames.idle_activity(epoch);
    assert!(activity.is_some());
    let start = Instant::now();
    let mut idle = IdleCutoff::default();
    let first = start + Duration::from_secs(60);
    assert_eq!(idle.observe(start, activity), Some(first));
    assert!(idle.reached(first - Duration::from_millis(1)).is_none());
    assert_eq!(idle.reached(first), activity);

    assert_eq!(idle.observe(first, None), None);
    assert!(idle.reached(first).is_none());
    let later = first + Duration::from_secs(1);
    let cutoff = later + Duration::from_secs(60);
    assert_eq!(idle.observe(later, activity), Some(cutoff));
    assert_eq!(
        idle.observe(first + Duration::from_secs(10), activity),
        Some(cutoff)
    );
    assert!(idle.reached(cutoff - Duration::from_millis(1)).is_none());
    assert_eq!(idle.reached(cutoff), activity);
}

#[test]
fn idle_cutoff_starts_over_after_activity_between_observations() {
    use std::num::NonZeroU64;

    use dageist_engine_contract::wire::{HandleKind, WireResult};

    let frames = Arc::new(FrameLeases::new());
    let epoch = Epoch::new(1).unwrap();
    frames.publish(epoch);
    let start = Instant::now();
    let expired = start + WORKER_IDLE_BUDGET;
    let mut idle = IdleCutoff::default();
    assert_eq!(
        idle.observe(start, frames.idle_activity(epoch)),
        Some(expired)
    );

    let handle = WireHandle::new(epoch, NonZeroU64::MIN, HandleKind::Frame);
    let (received, _) = frames
        .decode_reply(WireReply::Scan(WireResult::Value(handle)), epoch, &mut 0)
        .unwrap();
    drop(received);
    assert_eq!(frames.take_releases(epoch), [handle]);

    assert!(!frames.retire_if_idle(epoch, idle.reached(expired).unwrap()));
    let postpone_to = expired + WORKER_IDLE_BUDGET;
    assert_eq!(
        idle.observe(expired, frames.idle_activity(epoch)),
        Some(postpone_to)
    );
    assert!(
        idle.reached(postpone_to - Duration::from_nanos(1))
            .is_none()
    );
    assert!(frames.retire_if_idle(epoch, idle.reached(postpone_to).unwrap()));
}

#[tokio::test]
async fn expired_idle_cutoff_waits_for_admission_and_observed_transport() {
    let (_stop, mut receiver) = watch::channel(false);
    let activity = Notify::new();
    let expired = Some(Instant::now() - Duration::from_secs(1));
    let capacity = Arc::new(tokio::sync::Semaphore::new(1));
    let (reply, _result) = reply_channel();
    let command = Command {
        demand: Demand::Ready,
        state: Arc::new(CallState::new(std::time::Instant::now() + TEST_BUDGET)),
        reply,
        _permit: capacity.try_acquire_owned().unwrap(),
    };
    let event = next_actor_event(
        &mut receiver,
        &activity,
        None,
        expired,
        pending(),
        ready(Event::Command(Some(command))),
    )
    .await;
    assert!(matches!(event, Event::Command(Some(_))));

    let event = next_actor_event(
        &mut receiver,
        &activity,
        None,
        expired,
        ready(Event::Read(Err(WorkerFailure::Exited {
            status: None,
            stderr: Vec::new(),
        }))),
        pending(),
    )
    .await;
    assert!(matches!(
        event,
        Event::Read(Err(WorkerFailure::Exited { .. }))
    ));

    let event = tokio::time::timeout(
        Duration::from_secs(2),
        next_actor_event(
            &mut receiver,
            &activity,
            None,
            expired,
            pending(),
            pending(),
        ),
    )
    .await;
    assert!(
        matches!(event, Ok(Event::Idle)),
        "an elapsed idle cutoff must be selected once transport and the inbox are quiet"
    );
}

#[tokio::test]
async fn stalled_release_observes_supervisor_shutdown() {
    let (stop, mut receiver) = watch::channel(false);
    let activity = Notify::new();
    let release = next_actor_event(&mut receiver, &activity, None, None, pending(), pending());
    let shutdown = async { stop.send_replace(true) };
    let (result, _) = tokio::join!(release, shutdown);
    assert!(matches!(result, Event::Shutdown));
}

#[tokio::test]
async fn stalled_release_observes_eof_and_its_own_budget() {
    let (_stop, mut receiver) = watch::channel(false);
    let activity = Notify::new();
    let eof = Event::Read(Err(WorkerFailure::Exited {
        status: None,
        stderr: Vec::new(),
    }));
    let event = next_actor_event(
        &mut receiver,
        &activity,
        Some(Instant::now() + TEST_BUDGET),
        None,
        ready(eof),
        pending(),
    )
    .await;
    assert!(matches!(
        event,
        Event::Read(Err(WorkerFailure::Exited { .. }))
    ));

    let event = next_actor_event(
        &mut receiver,
        &activity,
        Some(Instant::now()),
        None,
        pending(),
        pending(),
    )
    .await;
    assert!(matches!(event, Event::Changed));
}

#[test]
fn a_question_of_the_memory_with_no_worker_and_a_failure_latched_starts_none() {
    use std::error::Error as _;
    use std::io::ErrorKind;

    use dageist_engine_contract::RequestContext;

    let root = std::env::temp_dir().join(format!("dageist-client-probe-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let spill = root.join("spill");
    let client = crate::EngineClient::new(WorkerLaunch {
        executable: root.join("missing-worker"),
        arguments: Vec::new(),
        spill_root: spill.clone(),
        environment: Vec::new(),
        compatibility: dageist_engine_contract::wire::CompatibilityDigest::from_bytes([0; 32]),
        time_zone_policy: dageist_engine_contract::TimeZonePolicy::Validate,
    })
    .unwrap();
    let context = || RequestContext::new(std::time::Instant::now() + Duration::from_secs(5));
    // The first start fails, which is latched until a retry.
    let error = client.readiness(&context()).unwrap_err();
    let failure = error
        .source()
        .unwrap()
        .downcast_ref::<Arc<WorkerFailure>>()
        .unwrap();
    assert!(
        matches!(failure.underlying(), WorkerFailure::Io("launch engine worker", cause)
            if cause.kind() == ErrorKind::NotFound),
        "expected the missing worker to fail at launch: {error:?}"
    );
    // Each launch attempt creates the spill directory before trying to spawn the worker.
    std::fs::remove_dir(&spill).expect("the initial launch created the spill directory");

    let started = std::time::Instant::now();
    // The actor has no worker to ask, and answers at once without starting one.
    assert!(crate::request::probe(&client, &context()).is_none());
    assert!(started.elapsed() < Duration::from_secs(2));
    // Its slot is free again.
    assert!(crate::request::probe(&client, &context()).is_none());
    client.shutdown().unwrap();
    assert!(
        !spill.try_exists().unwrap(),
        "a probe tried to start a worker"
    );
    std::fs::remove_dir(&root).unwrap();
}
