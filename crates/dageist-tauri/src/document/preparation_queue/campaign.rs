//! Stateful checks of the queue under a controlled clock and retained job handles.

use std::time::{Duration, Instant};

use dageist_fuzz::engine::{PropertyConfig, replay, run_property};
use dageist_fuzz::generation::property;
use dageist_fuzz::{
    BuildRequirements, CaseFormat, CaseOutcome, CaseTarget, FailureClass, FailureKey, FuzzError,
    FuzzErrorKind, Generation, GeneratorIdentity, InputEncoding, InputLimits, PropertyId, Result,
    TargetDescriptor, TargetDescriptorSpec, TargetId,
};

use super::{Completion, PreparationQueue, PreparationToken, WorkerAction, WorkerToken};

const OWNER: &str = "dageist-tauri";
const TARGET: &str = "dageist-tauri::preparation-queue";
const PARITY: &str = "dageist-tauri::preparation-queue-agrees";
const SEED: u64 = 284_200;
const STEPS: usize = 192;
const TARGETS: u8 = 4;
const KEYS: u8 = 4;

#[derive(Clone, Copy, Debug)]
enum Command {
    Save(u8),
    Advance(u64),
    Claim,
    Poll(usize),
    Register(usize, u8),
    Finish(usize),
    Read(u8, u8),
    Reset,
    Release(usize),
}

impl Command {
    fn from_byte(byte: u8) -> Self {
        let value = byte >> 4;
        let target = value % TARGETS;
        let key = (value / TARGETS) % KEYS;
        // Reuse recent handles most often, including ones the queue may already have retired.
        let age = [0, 0, 0, 0, 0, 1, 2, 3][usize::from(value % 8)];
        match byte & 15 {
            0..=3 => Self::Save(target),
            4..=6 => Self::Advance([0, 1, 50, 199, 200, 201, 400][usize::from(value % 7)]),
            7 => Self::Claim,
            8 | 9 => Self::Poll(age),
            10 | 11 => Self::Register(age, key),
            12 => Self::Finish(age),
            13 => Self::Read(target, key),
            14 => Self::Reset,
            _ => Self::Release(age),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Poll {
    Waiting(u64),
    Batch(Vec<u8>),
    Busy,
    Stopped,
}

/// The model records accepted-save ticks, logical job numbers and their observable effects.
/// It never uses a queue deadline, worker operation, or key match to form an expectation.
struct Model {
    saved_at: [Option<u64>; TARGETS as usize],
    in_flight: [Option<usize>; TARGETS as usize],
    owner: Option<usize>,
}

impl Model {
    fn poll(&self, worker: usize, now: u64) -> Poll {
        if self.owner != Some(worker) {
            return Poll::Stopped;
        }
        if self.in_flight.iter().any(Option::is_some) {
            return Poll::Busy;
        }
        let mut targets = Vec::new();
        let mut next = None;
        for target in 0..TARGETS {
            if let Some(saved_at) = self.saved_at[usize::from(target)] {
                if now - saved_at >= 200 {
                    targets.push(target);
                } else {
                    let ready_at = saved_at + 200;
                    next = Some(next.map_or(ready_at, |earliest: u64| earliest.min(ready_at)));
                }
            }
        }
        if targets.is_empty() {
            next.map_or(Poll::Stopped, Poll::Waiting)
        } else {
            Poll::Batch(targets)
        }
    }
}

struct Job {
    target: u8,
    token: PreparationToken,
    registered: Option<u8>,
    cancelled: bool,
}

type Check = std::result::Result<(), String>;

struct Case {
    start: Instant,
    now: u64,
    queue: PreparationQueue<u8, u8>,
    model: Model,
    workers: Vec<WorkerToken>,
    jobs: Vec<Job>,
}

impl Case {
    fn new() -> Self {
        Self {
            start: Instant::now(),
            now: 0,
            queue: PreparationQueue::default(),
            model: Model {
                saved_at: [None; TARGETS as usize],
                in_flight: [None; TARGETS as usize],
                owner: None,
            },
            workers: Vec::new(),
            jobs: Vec::new(),
        }
    }

    fn current_time(&self) -> Instant {
        self.start + Duration::from_millis(self.now)
    }

    fn cancel_flight(&mut self) {
        for id in self.model.in_flight.iter_mut().filter_map(Option::take) {
            self.jobs[id].cancelled = true;
        }
    }

    fn poll(&mut self, worker: usize) -> Check {
        let expected = self.model.poll(worker, self.now);
        let now = self.current_time();
        let mut action = self.queue.poll(&self.workers[worker], now);
        let actual = match &mut action {
            WorkerAction::WaitUntil(at) => {
                let millis = at.duration_since(self.start).as_millis();
                Poll::Waiting(u64::try_from(millis).map_err(|err| err.to_string())?)
            }
            WorkerAction::Prepare(batch) => {
                batch.sort_by_key(|work| work.target);
                Poll::Batch(batch.iter().map(|work| work.target).collect())
            }
            WorkerAction::Busy => Poll::Busy,
            WorkerAction::Stop => Poll::Stopped,
        };
        check("poll decision", &expected, &actual)?;
        match action {
            WorkerAction::Prepare(batch) => {
                for work in batch {
                    if self.jobs.iter().any(|job| job.token == work.token) {
                        return Err("a new preparation reused an earlier token".to_owned());
                    }
                    let target = usize::from(work.target);
                    self.model.saved_at[target] = None;
                    self.model.in_flight[target] = Some(self.jobs.len());
                    self.jobs.push(Job {
                        target: work.target,
                        token: work.token,
                        registered: None,
                        cancelled: false,
                    });
                }
            }
            WorkerAction::Stop if self.model.owner == Some(worker) => self.model.owner = None,
            _ => {}
        }
        Ok(())
    }

    fn read(&self, target: u8, key: u8) -> Check {
        let expected = self.model.in_flight[usize::from(target)]
            .map(|id| &self.jobs[id])
            .filter(|job| !job.cancelled && job.registered == Some(key))
            .map(|job| &job.token);
        let actual = self.queue.matching(&target, &key);
        check("matching preparation", &expected, &actual.as_ref())
    }

    fn check_visible_state(&self) -> Check {
        let expected_targets: Vec<_> = (0..TARGETS)
            .filter(|&target| {
                let target = usize::from(target);
                self.model.saved_at[target].is_some() || self.model.in_flight[target].is_some()
            })
            .collect();
        let mut actual_targets: Vec<_> = self.queue.targets().copied().collect();
        actual_targets.sort_unstable();
        actual_targets.dedup();
        check("affected targets", &expected_targets, &actual_targets)?;

        for target in 0..TARGETS {
            let expected_key = self.model.in_flight[usize::from(target)]
                .map(|id| &self.jobs[id])
                .filter(|job| !job.cancelled)
                .and_then(|job| job.registered.as_ref());
            check(
                "registered key",
                &expected_key,
                &self.queue.registered_key(&target),
            )?;
            for key in 0..KEYS {
                self.read(target, key)?;
            }
        }
        for job in &self.jobs {
            check("cancellation", &job.cancelled, &job.token.is_cancelled())?;
        }
        Ok(())
    }

    fn step(&mut self, command: Command) -> Check {
        match command {
            Command::Advance(by) => self.now += by,
            Command::Save(target) => {
                let saved_at = self.current_time();
                self.queue.schedule(target, saved_at);
                let target = usize::from(target);
                self.model.saved_at[target] = Some(self.now);
                if let Some(id) = self.model.in_flight[target] {
                    self.jobs[id].cancelled = true;
                }
            }
            Command::Claim => {
                let expected =
                    self.model.owner.is_none() && self.model.saved_at.iter().any(Option::is_some);
                let actual = self.queue.claim_worker();
                check("worker claim", &expected, &actual.is_some())?;
                if let Some(worker) = actual {
                    self.model.owner = Some(self.workers.len());
                    self.workers.push(worker);
                }
            }
            Command::Poll(age) => {
                if let Some(id) = self.workers.len().checked_sub(age + 1) {
                    self.poll(id)?;
                }
            }
            Command::Register(age, key) => {
                if let Some(id) = self.jobs.len().checked_sub(age + 1) {
                    let job = &mut self.jobs[id];
                    let expected = self.model.in_flight[usize::from(job.target)] == Some(id)
                        && !job.cancelled
                        && job.registered.is_none();
                    check(
                        "key registration",
                        &expected,
                        &self.queue.register_key(&job.token, key),
                    )?;
                    if expected {
                        job.registered = Some(key);
                    }
                }
            }
            Command::Finish(age) => {
                if let Some(id) = self.jobs.len().checked_sub(age + 1) {
                    let job = &self.jobs[id];
                    let slot = &mut self.model.in_flight[usize::from(job.target)];
                    let expected = if *slot != Some(id) {
                        Completion::Ignored
                    } else {
                        *slot = None;
                        if job.cancelled || job.registered.is_none() {
                            Completion::Discarded
                        } else {
                            Completion::Publishable
                        }
                    };
                    check("completion", &expected, &self.queue.finish(&job.token))?;
                }
            }
            Command::Read(target, key) => self.read(target, key)?,
            Command::Reset => {
                self.queue.reset();
                self.model.saved_at.fill(None);
                self.cancel_flight();
            }
            Command::Release(age) => {
                if let Some(id) = self.workers.len().checked_sub(age + 1) {
                    let expected = self.model.owner == Some(id);
                    let actual = self.queue.release_worker(&self.workers[id]);
                    check("worker release", &expected, &actual)?;
                    if expected {
                        self.model.owner = None;
                        self.cancel_flight();
                    }
                }
            }
        }
        self.check_visible_state()
    }
}

fn check<T: std::fmt::Debug + PartialEq>(event: &str, expected: &T, actual: &T) -> Check {
    if expected == actual {
        Ok(())
    } else {
        Err(format!(
            "{event}: expected {expected:?}, observed {actual:?}"
        ))
    }
}

struct Target(TargetDescriptor);

impl Target {
    fn new() -> Self {
        Self(
            TargetDescriptor::new(TargetDescriptorSpec {
                id: TargetId::new(TARGET).expect("queue target identifier"),
                owner: OWNER.to_owned(),
                binary: "dageist-tauri".to_owned(),
                properties: vec![parity()],
                source_references: vec![
                    "crates/dageist-tauri/src/document/preparation_queue.rs".to_owned(),
                ],
                format: CaseFormat::new(TARGET, 1).expect("queue case format"),
                generator_identity: GeneratorIdentity::new("dageist-tauri::queue-steps", 1)
                    .expect("queue command codec"),
                encoding: InputEncoding::RawBytes,
                limits: InputLimits::new(STEPS as u64, 0, 0, 0, 0).expect("finite command limit"),
                requirements: BuildRequirements::new(vec![], vec![]).expect("host unit-test build"),
                min_evaluated: 1,
                max_generation_rejections: 0,
            })
            .expect("queue campaign descriptor"),
        )
    }
}

fn parity() -> PropertyId {
    PropertyId::new(PARITY).expect("queue parity property")
}

impl CaseTarget for Target {
    type Case = Vec<u8>;

    fn descriptor(&self) -> &TargetDescriptor {
        &self.0
    }

    fn decode(&self, input: &[u8]) -> Result<Self::Case> {
        if input.len() > STEPS {
            return Err(FuzzError::new(
                FuzzErrorKind::InvalidCase,
                "preparation queue",
                "too many commands",
            ));
        }
        Ok(input.to_vec())
    }

    fn encode(&self, case: &Self::Case) -> Result<Vec<u8>> {
        self.decode(case)
    }

    fn generate(&self, input: &[u8]) -> Result<Generation<Self::Case>> {
        self.decode(input).map(Generation::Generated)
    }

    fn evaluate(&self, recipe: &Self::Case) -> Result<CaseOutcome> {
        let mut case = Case::new();
        if let Err(detail) = case.check_visible_state() {
            return CaseOutcome::failure(
                FailureKey::new(parity(), FailureClass::PropertyViolation, None)?,
                detail,
            );
        }
        for (index, byte) in recipe.iter().copied().enumerate() {
            let command = Command::from_byte(byte);
            if let Err(detail) = case.step(command) {
                return CaseOutcome::failure(
                    FailureKey::new(parity(), FailureClass::PropertyViolation, None)?,
                    format!("command {index} {command:?} at {} ms: {detail}", case.now),
                );
            }
        }
        CaseOutcome::evaluated(vec![parity()])
    }
}

#[test]
fn reset_with_an_equal_key_and_a_late_finish_replays() {
    // Save, claim and admit a job. Reopen, prepare the same key with the same worker, then
    // finish the old handle before the new one.
    let recipe = [0, 7, 0x44, 8, 0x4a, 14, 0, 0x44, 8, 0x4a, 0x5c, 12];
    let target = Target::new();
    let recorded = replay(&target, &recipe, &mut |_| Ok(())).expect("the saved sequence replays");
    assert_eq!(recorded.canonical, recipe);
    assert!(recorded.outcome.failure_key().is_none(), "{recorded:?}");
}

#[test]
fn generated_schedules_match_the_reference_queue() {
    let target = Target::new();
    let strategy = property::bytes(STEPS, target.descriptor().limits());
    let report = run_property(
        &target,
        &strategy,
        PropertyConfig {
            cases: 512,
            max_rejections: 0,
            max_shrink_iterations: 4_096,
            seed: SEED,
        },
        &mut |_| Ok(()),
    )
    .expect("queue campaign completes");
    if let Some(failure) = report.failure {
        let replayed =
            replay(&target, &failure.canonical, &mut |_| Ok(())).expect("reduced case replays");
        assert_eq!(replayed, failure);
        panic!("queue seed {SEED} reduced to {failure:?}");
    }
    assert_eq!(report.counts.evaluated(), 512);
}
