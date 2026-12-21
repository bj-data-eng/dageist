//! The readings of memory that tell a person what the machine and the worker are using.
//!
//! The client takes three readings, each when it asks and each with the time it was taken. The
//! machine's memory and the size of the worker process come from outside the worker, from the
//! system, so they need nothing of the worker. The memory that the engine counts as its own is the
//! worker's to say, and the client asks it through [`EngineClient::memory`]. The question has a
//! slot and a channel of its own, beside those of the calls. A reading therefore starts at once and
//! leaves every slot to the calls.
//!
//! The size of the worker comes from the system, by the process identity that the client records
//! with the generation when the worker is welcomed. A reading names the process of the running
//! generation. The engine's count and its stop come from the worker. The allocator takes the count.
//! The setting that makes the worker stop gives the stop, so the host repeats nothing of how Polars
//! derives it.
//!
//! # The question of the worker's memory
//!
//! The question must not wait behind a running query. A look at the process is quick, but it lacks
//! the count and the stop of the engine. A file or a socket beside the pipe would be a second
//! channel, outside every generation and request. The worker reads its requests on a loop of its
//! own, apart from its native lanes. The loop answers a memory request at once, without a lane,
//! whatever the lanes hold. The reply carries the epoch and the request, so the client refuses the
//! reply of a replaced worker as stale.
//!
//! The writer publishes the reply as it publishes any other reply. The reply can wait behind a
//! reply that is in writing, but it waits for no query.
//!
//! The client asks the question as a probe. A probe is not a call and not work. It has a slot and a
//! channel of its own, and the worker accepts one memory request beside its outstanding calls. When
//! every slot for calls holds a question, the worker still gives the count. One probe is open at a
//! time. A reading that finds a probe open reports no count at once and does not ask again.
//!
//! A probe cannot start a worker, so a reading with no running worker holds the figures of the
//! machine. The idle time of a worker runs on during a probe. A window that stays open therefore
//! lets an idle worker retire a minute after its last work. A probe leaves a replacement unproven.
//! A replacement that failed after it answered readings alone therefore still ends the automatic
//! replacements.
//!
//! A probe ends at the deadline or the cancellation of its caller, and the worker stays in service.
//! A missed question of a call retires the generation, because the state of the worker is unknown.
//! A memory request leaves the state of the worker as it was.
//!
//! After a probe ended, the client keeps its reply expectation and its slot. It drops them when the
//! late answer comes, which the client reads and discards, or when the generation ends. A probe
//! that fails in another way is a fault of the worker and retires it. Examples are a failed write
//! and an answer that is not a memory reply.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use dageist_engine_contract::wire::Epoch;
use dageist_engine_contract::{Bytes, EngineMemory, RequestContext};
use sysinfo::{MemoryRefreshKind, Pid, ProcessRefreshKind, ProcessesToUpdate, System};

use crate::EngineClient;
use crate::request::probe;

/// A value and the time it was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading<T> {
    /// What was read.
    pub value: T,
    /// When it was read.
    pub taken: SystemTime,
}

impl<T> Reading<T> {
    fn now(value: T) -> Self {
        Self {
            value,
            taken: SystemTime::now(),
        }
    }
}

/// The memory of the machine the application runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MachineMemory {
    /// The memory the application may use: what the machine has, or less where the system limits
    /// the client's own process to less, as a control group does on Linux.
    ///
    /// This is the client's reading, taken in the client's process. It is the figure the engine's
    /// stop is a share of only as far as the worker sees the same limits: the worker gets Polars'
    /// reckoning, which also reads the limit of the worker's own control group and takes the
    /// override of the total from its environment, which the host removes. Where the worker is in
    /// a group the client is not in, the two can differ.
    pub total: Bytes,
    /// The part of it that is in use, by every process.
    pub used: Bytes,
}

/// What is known of the worker while one is running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkerMemory {
    /// The size of the worker process in physical memory, which is what the system's task manager
    /// shows. It is larger than the engine's count while the worker holds memory it has freed and
    /// not given back. `None` when the system would not say.
    pub resident: Option<Reading<Bytes>>,
    /// What the worker says of the memory it counts as its own. `None` when it did not answer in
    /// time, when a question of its memory was still open, or when it was replaced meanwhile.
    pub engine: Option<Reading<EngineMemory>>,
}

/// The memory of the machine and of the worker, as they were when the client was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryReading {
    /// The machine's.
    pub machine: Reading<MachineMemory>,
    /// The worker's, or `None` when no worker is running. Asking does not start one.
    pub worker: Option<WorkerMemory>,
}

/// The system's own account of memory, kept between readings so that each one refreshes only what
/// it reads.
#[derive(Debug)]
pub(crate) struct Meter {
    system: Mutex<System>,
}

impl Meter {
    pub(crate) fn new() -> Self {
        Self {
            system: Mutex::new(System::new()),
        }
    }

    fn system(&self) -> MutexGuard<'_, System> {
        self.system.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn machine(&self) -> Reading<MachineMemory> {
        let mut system = self.system();
        system.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
        // The least of what the machine has and what a control group lets this process use. That
        // is Polars' reckoning less the limit of the worker's own group, which only the worker can
        // read, and the override of the total, which the host removes from the worker's
        // environment, so the two agree where the worker is in the same group as the client.
        let total = system
            .cgroup_limits()
            .map_or(system.total_memory(), |limits| {
                limits.total_memory.min(system.total_memory())
            });
        let used = system.used_memory().min(total);
        Reading::now(MachineMemory {
            total: Bytes::new(total),
            used: Bytes::new(used),
        })
    }

    fn process(&self, process: u32) -> Option<Reading<Bytes>> {
        let pid = Pid::from_u32(process);
        let mut system = self.system();
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            true,
            ProcessRefreshKind::nothing().with_memory(),
        );
        system
            .process(pid)
            .map(|found| Reading::now(Bytes::new(found.memory())))
    }
}

/// What the worker of generation `running` said of its memory, from what a worker answered: the
/// answer of any other generation is not its own.
fn from_generation(running: Epoch, answer: Option<(Epoch, EngineMemory)>) -> Option<EngineMemory> {
    answer
        .filter(|(answered, _)| *answered == running)
        .map(|(_, memory)| memory)
}

impl EngineClient {
    /// The memory of the machine and of the worker, now.
    ///
    /// It starts no worker and waits for none: with no worker running it reports the machine's
    /// memory alone. The question of what the worker counts is not a call: it has the one slot of
    /// its own, which it takes without waiting, and is not queued behind the queries, so a reading
    /// taken while a long query runs, even one that holds every slot for a call, comes back as soon
    /// as the worker answers. While a question of the memory is open, asked before or given up
    /// but not yet answered, a reading reports no count at once and does not ask again. The
    /// question is ended at the request's deadline or when it is cancelled, and then the reading
    /// reports no count; ending it never retires the worker.
    pub fn memory(&self, request: &RequestContext) -> MemoryReading {
        let machine = self.meter.machine();
        let Some((epoch, process)) = self.frames.running_process() else {
            return MemoryReading {
                machine,
                worker: None,
            };
        };
        let engine = from_generation(epoch, probe(self, request)).map(Reading::now);
        // Read last, so that the two figures of the worker are as close in time as they can be.
        let resident = self.meter.process(process);
        // Retirement clears this generation before releasing the child. Discard readings made
        // across retirement, including an OS result found under a reused process ID.
        let worker = (self.frames.running_process() == Some((epoch, process)))
            .then_some(WorkerMemory { resident, engine });
        MemoryReading { machine, worker }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_answer_of_the_running_generation_is_its_memory() {
        let (running, replaced) = (Epoch::new(2).unwrap(), Epoch::new(1).unwrap());
        let memory = EngineMemory::new(Bytes::new(5), Some(Bytes::new(9)));
        assert_eq!(
            from_generation(running, Some((running, memory))),
            Some(memory)
        );
        assert_eq!(from_generation(running, Some((replaced, memory))), None);
        assert_eq!(from_generation(running, None), None);
    }
}
