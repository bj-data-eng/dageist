//! Waiting for the next thing a worker generation has to attend to.

use super::deadlines::wait_until;
use super::{Event, PendingWrite, Session, WriteRole, stopped};
use crate::frames::FrameLeases;
use crate::pipes::{CallSignal, Pipes};
use crate::request::{CALL_CAPACITY, Command};
use std::collections::VecDeque;
use tokio::sync::{Notify, mpsc, watch};
use tokio::time::Instant;

impl Session {
    pub(super) async fn next_event(
        &mut self,
        inbox: &mut mpsc::Receiver<Command>,
        probes: &mut mpsc::Receiver<Command>,
        stop: &mut watch::Receiver<bool>,
        frames: &FrameLeases,
        replays: &mut VecDeque<Command>,
    ) -> Event {
        let deadline = self.next_deadline();
        let idle_activity = if self.can_idle(inbox) {
            frames.idle_activity(self.ready.epoch)
        } else {
            None
        };
        let idle_at = self.idle_cutoff.observe(Instant::now(), idle_activity);
        let can_write = self.can_write();
        let can_admit = can_write && self.query_calls() < CALL_CAPACITY;
        let can_probe = can_write && !self.probe_open();
        let can_replay = can_admit && !replays.is_empty();
        let admission = async {
            tokio::select! {
                biased;
                () = frames.wait_for_releases(), if can_write => Event::Release,
                () = std::future::ready(()), if can_replay => Event::Command(replays.pop_front()),
                command = inbox.recv(), if can_admit => Event::Command(command),
                command = probes.recv(), if can_probe => Event::Probe(command),
                () = frames.wait_for_activity() => Event::Changed,
            }
        };
        next_actor_event(
            stop,
            &self.activity,
            deadline,
            idle_at,
            transport_event(&mut self.pipes, self.write.as_mut()),
            admission,
        )
        .await
    }
}

pub(super) async fn next_actor_event(
    stop: &mut watch::Receiver<bool>,
    activity: &Notify,
    deadline: Option<Instant>,
    idle_at: Option<Instant>,
    transport: impl Future<Output = Event>,
    admission: impl Future<Output = Event>,
) -> Event {
    tokio::select! {
        biased;
        () = stopped(stop) => Event::Shutdown,
        () = activity.notified() => Event::Changed,
        () = wait_until(deadline) => Event::Changed,
        event = transport => event,
        event = admission => event,
        () = wait_until(idle_at) => Event::Idle,
    }
}

async fn read_event(pipes: &mut Pipes) -> Event {
    pipes
        .receive_event()
        .await
        .map_or(Event::Changed, Event::Read)
}

async fn transport_event(pipes: &mut Pipes, write: Option<&mut PendingWrite>) -> Event {
    let Some(write) = write.filter(|_| !pipes.stdout_closed()) else {
        return read_event(pipes).await;
    };
    if matches!(write.role, WriteRole::Signal(_, CallSignal::Settle(_))) {
        tokio::select! {
            biased;
            receipt = &mut write.receipt => Event::Written(receipt),
            event = read_event(pipes) => event,
        }
    } else {
        tokio::select! {
            biased;
            event = read_event(pipes) => event,
            receipt = &mut write.receipt => Event::Written(receipt),
        }
    }
}
