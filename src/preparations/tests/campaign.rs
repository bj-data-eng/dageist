//! Model the lifetime of collected rows across saves, source replacement, and workspace reopen.

use std::time::Duration;

use dageist_fuzz::coverage_engine::{PropertyConfig, replay, run_property};
use dageist_fuzz::generation::property;
use dageist_fuzz::{
    BuildRequirements, CaseFormat, CaseOutcome, CaseTarget, FailureClass, FailureKey, FuzzError,
    FuzzErrorKind, Generation, GeneratorIdentity, InputEncoding, InputLimits, PropertyId, Result,
    TargetDescriptor, TargetDescriptorSpec, TargetId,
};

use super::*;

const TARGET: &str = "dageist-core::prepared-input-publication";
const PARITY: &str = "dageist-core::published-input-is-current";
const SEED: u64 = 284_202;
const STEPS: usize = 96;
const CASES: u32 = 128;

#[derive(Clone, Copy, Debug)]
enum Event {
    Hold(Route),
    Finish(usize),
    Read(usize),
    SaveAncestor,
    SaveTarget,
    ReplaceSource,
    Close,
    Reopen,
}

impl Event {
    fn decode(byte: u8) -> Self {
        let age = [0, 0, 0, 1, 1, 2, 3, 4][usize::from((byte >> 4) % 8)];
        match byte & 15 {
            0..=3 => Self::Hold(Route::Foreground),
            4 | 5 => Self::Hold(Route::Background),
            6..=9 => Self::Finish(age),
            10 => Self::Read(age),
            11 => Self::SaveAncestor,
            12 => Self::ReplaceSource,
            13 => Self::Close,
            14 => Self::Reopen,
            _ => Self::SaveTarget,
        }
    }
}

/// These epochs are driven by the recipe, independently of the actor's measured input key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Version {
    generation: u64,
    ancestor: u64,
    source: u64,
}

impl Version {
    fn rows(self) -> [&'static str; 3] {
        match (self.source % 2, self.ancestor % 2) {
            (0, 0) => ["1", "2", "3"],
            (0, _) => ["3", "2", "1"],
            (_, 0) => ["4", "5", "6"],
            _ => ["6", "5", "4"],
        }
    }
}

struct Held {
    version: Version,
    key: Key,
    attempt: u64,
    input: Arc<PreparedInput>,
    token: Option<PreparationToken>,
    cancelled: bool,
}

/// Two different producers for each source and ancestor combination.
type Samples = [[[Arc<PreparedInput>; 2]; 2]; 2];
type Check<T = ()> = std::result::Result<T, String>;

fn replace_source(fixture: &Fixture, source: usize) {
    let string = ["value\n1\n2\n3\n", "value\n4\n5\n6\n"][source];
    let next = fixture.files.file("replacement.csv", string);
    fs::rename(next, &fixture.source).expect("replace the fixture source at its configured path");
}

fn sample_inputs() -> Samples {
    let fixture = Fixture::new();
    std::array::from_fn(|source| {
        if source == 1 {
            replace_source(&fixture, source);
        }
        std::array::from_fn(|ancestor| {
            set_steps(
                &mut fixture.workspace.lock(),
                &fixture.ancestor,
                ["LazyFrame.reverse", "LazyFrame.head"][ancestor],
            );
            std::array::from_fn(|_| fixture.candidate(Route::Foreground).entry.input)
        })
    })
}

struct Case<'a> {
    fixture: Fixture,
    samples: &'a Samples,
    version: Version,
    open: bool,
    /// Index of the input the model expects the actor to hold, even if its key is now stale.
    stored: Option<usize>,
    pending: bool,
    /// A native call drains even when its reservation is cancelled or the workspace is closed.
    background: Option<usize>,
    worker: Option<WorkerToken>,
    held: Vec<Held>,
    time: Instant,
}

impl<'a> Case<'a> {
    fn new(samples: &'a Samples) -> Self {
        Self {
            fixture: Fixture::new(),
            samples,
            version: Version::default(),
            open: true,
            stored: None,
            pending: false,
            background: None,
            worker: None,
            held: Vec::new(),
            time: Instant::now(),
        }
    }

    fn current_key(&self) -> Check<Key> {
        Key::read(&self.fixture.workspace.snapshot(), &self.fixture.target)
            .ok_or_else(|| "the current fixture lost its supported input key".to_owned())
    }

    fn hold(&mut self, route: Route) -> Check {
        if !self.open || (matches!(route, Route::Background) && self.background.is_some()) {
            return Ok(());
        }
        if matches!(route, Route::Background)
            && self
                .stored
                .is_some_and(|id| self.held[id].version == self.version)
        {
            return Ok(());
        }
        let key = self.current_key()?;
        let attempt = self.fixture.workspace.preparations().lock().attempt;
        let token = match route {
            Route::Foreground => None,
            Route::Background => {
                let mut state = self.fixture.workspace.preparations().lock();
                state.queue.schedule(self.fixture.target.clone(), self.time);
                let worker = if let Some(worker) = &self.worker {
                    worker
                } else {
                    let token = state
                        .queue
                        .claim_worker()
                        .ok_or_else(|| "scheduled work had no worker".to_owned())?;
                    self.worker.insert(token)
                };
                let WorkerAction::Prepare(mut jobs) = state
                    .queue
                    .poll(worker, self.time + Duration::from_millis(200))
                else {
                    return Err("the scheduled preparation was not admitted".to_owned());
                };
                let Some(job) = jobs.pop() else {
                    return Err("the admitted batch was empty".to_owned());
                };
                if !jobs.is_empty() || job.target != self.fixture.target {
                    return Err(
                        "the admitted batch did not hold only the scheduled target".to_owned()
                    );
                }
                if !state.queue.register_key(&job.token, key.clone()) {
                    return Err("the admitted preparation could not register its key".to_owned());
                }
                self.background = Some(self.held.len());
                self.pending = false;
                Some(job.token)
            }
        };
        let source = usize::from(!self.version.source.is_multiple_of(2));
        let ancestor = usize::from(!self.version.ancestor.is_multiple_of(2));
        let input = Arc::clone(&self.samples[source][ancestor][self.held.len() % 2]);
        self.held.push(Held {
            version: self.version,
            key,
            attempt,
            input,
            token,
            cancelled: false,
        });
        Ok(())
    }

    fn finish(&mut self, age: usize) {
        let Some(id) = self.held.len().checked_sub(age + 1) else {
            return;
        };
        let held = &self.held[id];
        let entry = Entry {
            target: self.fixture.target.clone(),
            key: held.key.clone(),
            attempt: held.attempt,
            input: Arc::clone(&held.input),
        };
        let actor = self.fixture.workspace.preparations();
        let allowed = if let Some(token) = &held.token {
            actor.complete(
                self.fixture.workspace.preparation_session(),
                held.version.generation,
                token,
                Some(entry),
            );
            let running = self.background == Some(id);
            if running {
                self.background = None;
            }
            running && !held.cancelled
        } else {
            if let Some(entry) = entry.revalidate() {
                actor.publish(
                    &self.fixture.workspace.lock(),
                    held.version.generation,
                    entry,
                );
            }
            true
        };
        if self.open
            && allowed
            && held.version == self.version
            && self
                .stored
                .is_none_or(|prior| self.held[prior].version != self.version)
        {
            self.stored = Some(id);
        }
    }

    fn cancel_background(&mut self) {
        if let Some(active) = self.background {
            self.held[active].cancelled = true;
        }
    }

    fn replace_workspace(&mut self, open: bool) {
        let _session = self.fixture.workspace.lock();
        self.fixture
            .workspace
            .preparations()
            .replace_workspace(open);
        self.version.generation += 1;
        self.stored = None;
        self.pending = false;
        self.open = open;
        if let Some(active) = self.background {
            self.held[active].cancelled = true;
        }
    }

    fn step(&mut self, event: Event) -> Check {
        // Move the queue clock without a worker thread or wall-clock wait.
        self.time += Duration::from_millis(201);
        match event {
            Event::Hold(route) => self.hold(route)?,
            Event::Finish(age) => self.finish(age),
            Event::Read(age) => self.read_held(age)?,
            Event::SaveAncestor if self.open => {
                self.version.ancestor += 1;
                let ancestor = usize::from(!self.version.ancestor.is_multiple_of(2));
                let mut session = self.fixture.workspace.lock();
                set_steps(
                    &mut session,
                    &self.fixture.ancestor,
                    ["LazyFrame.reverse", "LazyFrame.head"][ancestor],
                );
                let reserved = self.background.is_some_and(|active| {
                    self.held[active].version.generation == self.version.generation
                });
                if self.stored.is_some() || self.pending || reserved {
                    self.fixture
                        .workspace
                        .preparations()
                        .lock()
                        .queue
                        .schedule(self.fixture.target.clone(), self.time);
                    self.pending = true;
                }
                drop(session);
                self.cancel_background();
            }
            Event::SaveTarget if self.open => set_steps(
                &mut self.fixture.workspace.lock(),
                &self.fixture.target,
                "LazyFrame.reverse",
            ),
            Event::ReplaceSource => {
                self.version.source += 1;
                replace_source(
                    &self.fixture,
                    usize::from(!self.version.source.is_multiple_of(2)),
                );
            }
            Event::Close => self.replace_workspace(false),
            Event::Reopen => self.replace_workspace(true),
            Event::SaveAncestor | Event::SaveTarget => {}
        }
        self.check_visible_state(matches!(event, Event::Read(_) | Event::Finish(_)))
    }

    fn read_held(&self, age: usize) -> Check {
        let Some(id) = self.held.len().checked_sub(age + 1) else {
            return Ok(());
        };
        let held = &self.held[id];
        let actual = self.fixture.workspace.preparations().read(
            held.version.generation,
            &self.fixture.target,
            &held.key,
            false,
        );
        let expected = self
            .stored
            .map(|stored| &self.held[stored])
            .filter(|stored| {
                self.open
                    && held.version.generation == self.version.generation
                    && held.version.source == self.version.source
                    && held.version == stored.version
            });
        check_identity("held request", expected, actual.as_ref())
    }

    fn check_visible_state(&self, check_rows: bool) -> Check {
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let context = EngineContext::new(self.fixture.workspace.engine(), &request);
        let actor = self.fixture.workspace.preparations();
        let key = self.current_key()?;
        {
            let state = actor.lock();
            if state.generation != self.version.generation || state.enabled != self.open {
                return Err("the workspace generation or availability differs".to_owned());
            }
            let expected = self.stored.map(|id| &self.held[id]);
            if state.ready.len() != usize::from(expected.is_some()) {
                return Err("the actor retained a different number of ready entries".to_owned());
            }
            let actual = state.ready.front();
            check_identity("stored entry", expected, actual.map(|entry| &entry.input))?;
            if let (Some(expected), Some(actual)) = (expected, actual)
                && (actual.target != self.fixture.target || actual.key != expected.key)
            {
                return Err(
                    "the stored rows were labelled with a different key or target".to_owned(),
                );
            }
            let reserved = self.background.is_some_and(|active| {
                self.held[active].version.generation == self.version.generation
            });
            let targets: Vec<_> = state.queue.targets().collect();
            if targets.len() != usize::from(reserved) + usize::from(self.pending)
                || targets.iter().any(|target| *target != &self.fixture.target)
            {
                return Err("the outstanding queue targets differ".to_owned());
            }
            let joinable = self
                .background
                .map(|id| &self.held[id])
                .filter(|held| self.open && !held.cancelled && held.version == self.version)
                .and_then(|held| held.token.as_ref());
            if state.queue.matching(&self.fixture.target, &key).as_ref() != joinable {
                return Err("the current request matched a different preparation token".to_owned());
            }
        }
        for held in &self.held {
            if let Some(token) = &held.token
                && token.is_cancelled() != held.cancelled
            {
                return Err("a held token has the wrong cancellation state".to_owned());
            }
        }
        let expected = self
            .stored
            .map(|id| &self.held[id])
            .filter(|held| self.open && held.version == self.version);
        let actual = self
            .fixture
            .request()
            .ready(self.fixture.workspace.preparations(), false);
        check_identity("current request", expected, actual.as_ref())?;
        if check_rows && let Some(input) = actual {
            let snapshot = self.fixture.workspace.snapshot();
            let document = snapshot
                .document(&self.fixture.target)
                .expect("the target")
                .0;
            let step = StepId::new("step").expect("the target step");
            let preview = input
                .preview(document, &Inputs::new(), &step, 4, context)
                .map_err(|error| format!("prepared rows did not read: {error}"))?;
            let expected = self.version.rows().map(|row| vec![Some(row.to_owned())]);
            if preview.rows() != expected.as_slice() {
                return Err(format!(
                    "expected rows {expected:?}, observed {:?}",
                    preview.rows()
                ));
            }
        }
        Ok(())
    }
}

fn check_identity(
    read: &str,
    expected: Option<&Held>,
    actual: Option<&Arc<PreparedInput>>,
) -> Check {
    match (expected, actual) {
        (None, None) => Ok(()),
        (Some(expected), Some(actual)) if Arc::ptr_eq(&expected.input, actual) => Ok(()),
        _ => Err(format!("{read} returned a different prepared input")),
    }
}

struct Target {
    descriptor: TargetDescriptor,
    samples: Samples,
}

impl Target {
    fn new() -> Self {
        Self {
            descriptor: TargetDescriptor::new(TargetDescriptorSpec {
                id: TargetId::new(TARGET).expect("publication target identifier"),
                owner: "dageist-core".to_owned(),
                binary: "dageist".to_owned(),
                properties: vec![parity()],
                source_references: vec![
                    "src/preparations.rs".to_owned(),
                    "src/preparations/input.rs".to_owned(),
                ],
                format: CaseFormat::new(TARGET, 1).expect("publication case format"),
                generator_identity: GeneratorIdentity::new("dageist-core::publication-events", 1)
                    .expect("publication event codec"),
                encoding: InputEncoding::RawBytes,
                limits: InputLimits::new(STEPS as u64, 0, 0, 0, 0).expect("finite event limit"),
                requirements: BuildRequirements::new(vec![], vec![]).expect("core unit-test build"),
                min_evaluated: 1,
                max_generation_rejections: 0,
            })
            .expect("publication campaign descriptor"),
            samples: sample_inputs(),
        }
    }
}

fn parity() -> PropertyId {
    PropertyId::new(PARITY).expect("publication parity property")
}

impl CaseTarget for Target {
    type Case = Vec<u8>;

    fn descriptor(&self) -> &TargetDescriptor {
        &self.descriptor
    }

    fn decode(&self, input: &[u8]) -> Result<Self::Case> {
        if input.len() > STEPS {
            return Err(FuzzError::new(
                FuzzErrorKind::InvalidCase,
                "prepared input publication",
                "too many events",
            ));
        }
        Ok(input.to_vec())
    }

    fn encode(&self, recipe: &Self::Case) -> Result<Vec<u8>> {
        self.decode(recipe)
    }

    fn generate(&self, input: &[u8]) -> Result<Generation<Self::Case>> {
        self.decode(input).map(Generation::Generated)
    }

    fn evaluate(&self, recipe: &Self::Case) -> Result<CaseOutcome> {
        let mut case = Case::new(&self.samples);
        for (index, byte) in recipe.iter().copied().enumerate() {
            let event = Event::decode(byte);
            if let Err(detail) = case.step(event) {
                return CaseOutcome::failure(
                    FailureKey::new(parity(), FailureClass::PropertyViolation, None)?,
                    format!("event {index} {event:?} at {:?}: {detail}", case.version),
                );
            }
        }
        CaseOutcome::evaluated(vec![parity()])
    }
}

#[test]
fn generated_publication_sequences_match_the_live_input_model() {
    let target = Target::new();
    let strategy = property::bytes(STEPS, target.descriptor().limits());
    let report = run_property(
        &target,
        &strategy,
        PropertyConfig {
            cases: CASES,
            max_rejections: 0,
            max_shrink_iterations: 2_048,
            seed: SEED,
        },
        &mut |_| Ok(()),
    )
    .expect("publication campaign completes");
    if let Some(failure) = report.failure {
        let replayed =
            replay(&target, &failure.canonical, &mut |_| Ok(())).expect("reduced case replays");
        assert_eq!(replayed, failure);
        panic!("publication seed {SEED} reduced to {failure:?}");
    }
    assert_eq!(report.counts.evaluated(), u64::from(CASES));
}

#[test]
fn two_source_versions_and_an_equal_key_reopen_replay() {
    // Publish original rows, hold old background rows on a second source, reopen at that exact
    // key, publish foreground rows, then finish the old background job and inspect both requests.
    let recipe = [0, 6, 12, 4, 13, 14, 0, 6, 0x36, 10, 0x3a];
    let target = Target::new();
    let checked = replay(&target, &recipe, &mut |_| Ok(())).expect("the retained sequence replays");
    assert_eq!(checked.canonical, recipe);
    assert!(checked.outcome.failure_key().is_none(), "{checked:?}");
}
