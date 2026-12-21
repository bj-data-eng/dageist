//! Fixed-seed malformed worker output and process retirement cases.

use dageist_engine_client::EngineClient;
use dageist_engine_contract::EngineError;
use dageist_engine_contract::polars::{LocalPolarsQuestions, QueryError};
use dageist_fuzz::coverage_engine::{PropertyConfig, run_property};
use dageist_fuzz::generation::property;
use dageist_fuzz::{
    BuildRequirements, Capability, CaseFormat, CaseOutcome, CaseTarget, FailureClass, FailureKey,
    FuzzError, FuzzErrorKind, Generation, GeneratorIdentity, InputEncoding, InputLimits,
    PropertyId, Result, TargetDescriptor, TargetDescriptorSpec, TargetId,
};

use dageist_engine_client::WorkerFailure;
use dageist_engine_contract::TimeZonePolicy;
use dageist_engine_contract::wire::{Epoch, FrameError, FrameKind, RequestId};

use crate::scenarios::protocol_fuzz::{CONTROL_LIMIT, EXIT_STATUS, Fault, oversized_length};
use crate::scenarios::{CALL_BUDGET, STDERR_SUFFIX, epoch_marker};
use crate::support::{
    Fixture, LaunchRecord, STDERR_LIMIT, context, lease_is_free, ready, worker_lease,
};
use std::error::Error;
use std::process;
use std::sync::Arc;
const TARGET: &str = "dageist-engine-client::worker-protocol";
const CASES: u32 = 4;
const MAX_CASE_BYTES: usize = 8;

impl Fault {
    fn property(self) -> PropertyId {
        PropertyId::new(format!("{TARGET}-{}", self.name())).expect("property identity")
    }

    fn check(self, byte: u8) -> std::result::Result<(), String> {
        let fixture = Fixture::new();
        let client = fixture.client("generated-protocol", TimeZonePolicy::Validate);
        let initial = ready(&client);
        let string = format!("{}:{byte}", self.name());
        let error = match client.parse_date(&context(CALL_BUDGET), &string) {
            Err(QueryError::Engine(error)) => error,
            other => {
                return Err(format!(
                    "expected worker failure for {string}, got {other:?}"
                ));
            }
        };
        let failure = worker_failure(&error)
            .ok_or_else(|| format!("expected typed worker failure for {string}, got {error:?}"))?;
        let correlation = Some((initial.epoch, RequestId::new(1)));
        if failure.correlation() != correlation
            || !epoch_marker(&fixture.0, "request", initial.epoch).exists()
            || !self.matches(failure.underlying(), byte)
        {
            return Err(format!(
                "unexpected worker failure for {string}: {failure:?}"
            ));
        }
        check_replacement(&fixture, &client, initial.epoch)
    }

    fn matches(self, failure: &WorkerFailure, byte: u8) -> bool {
        match (self, failure) {
            (Self::Malformed, WorkerFailure::Frame(FrameError::UnknownKind(kind))) => {
                *kind == (byte | 0x80)
            }
            (
                Self::Oversized,
                WorkerFailure::Frame(FrameError::Oversized {
                    kind,
                    length,
                    limit,
                }),
            ) => {
                *kind == FrameKind::Control
                    && *limit == CONTROL_LIMIT
                    && *length == oversized_length(byte)
            }
            (
                Self::Checksum,
                WorkerFailure::Frame(FrameError::ChecksumMismatch { expected, actual }),
            ) => expected ^ actual == u32::from(byte | 1),
            (Self::StrayBefore, WorkerFailure::Frame(FrameError::BadMarker))
            | (Self::StrayInside, WorkerFailure::Frame(FrameError::ChecksumMismatch { .. })) => {
                true
            }
            (
                Self::MidRequestExit | Self::StderrFlood,
                WorkerFailure::Exited { status, stderr },
            ) => {
                status.as_ref().and_then(process::ExitStatus::code) == Some(EXIT_STATUS)
                    && match self {
                        Self::MidRequestExit => stderr.is_empty(),
                        _ => {
                            stderr.len() == STDERR_LIMIT
                                && stderr.strip_suffix(STDERR_SUFFIX).is_some_and(|retained| {
                                    retained.iter().all(|retained| *retained == byte)
                                })
                        }
                    }
            }
            _ => false,
        }
    }
}

fn worker_failure(error: &EngineError) -> Option<&WorkerFailure> {
    let source = error.source()?;
    source
        .downcast_ref::<WorkerFailure>()
        .or_else(|| source.downcast_ref::<Arc<WorkerFailure>>().map(Arc::as_ref))
}

fn check_replacement(
    fixture: &Fixture,
    client: &EngineClient,
    original: Epoch,
) -> std::result::Result<(), String> {
    let request = context(CALL_BUDGET);
    let replacement = loop {
        match client.readiness(&request) {
            Ok(replacement) => break replacement,
            Err(error)
                if worker_failure(&error).is_some_and(|cause| {
                    matches!(cause.underlying(), WorkerFailure::GenerationRetired)
                }) =>
            {
                // The failed call may return before all work from its generation has retired.
            }
            Err(error) => return Err(format!("replacement readiness failed: {error:?}")),
        }
    };
    if replacement.epoch == original {
        return Err(format!("failed worker generation {original:?} was reused"));
    }
    let answer = client
        .parse_date(&context(CALL_BUDGET), "healthy replacement")
        .map_err(|error| format!("replacement did not answer an ordinary question: {error:?}"))?;
    if answer != "1:healthy replacement" {
        return Err(format!("wrong answer from replacement: {answer:?}"));
    }
    let launches = fixture.launches();
    let [first, second] = launches.as_slice() else {
        return Err(format!(
            "expected original and replacement launches, got {}",
            launches.len()
        ));
    };
    if (first.epoch, second.epoch) != (original, replacement.epoch) {
        return Err(format!(
            "unexpected launch epochs {:?} and {:?}",
            first.epoch, second.epoch
        ));
    }
    check_exited(fixture, first)?;
    client
        .shutdown()
        .map_err(|error| format!("replacement did not shut down: {error:?}"))?;
    check_exited(fixture, second)
}

fn check_exited(fixture: &Fixture, launch: &LaunchRecord) -> std::result::Result<(), String> {
    if !lease_is_free(&worker_lease(fixture, launch.epoch)) {
        return Err(format!("worker {:?} still holds its lease", launch.epoch));
    }
    #[cfg(unix)]
    {
        let pid = launch.pid;
        let output = process::Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "pid="])
            .output()
            .expect("inspect the former child process");
        assert!(output.stderr.is_empty(), "inspect the former child process");
        if !output.stdout.is_empty() {
            return Err(format!("worker {pid} was not reaped"));
        }
    }
    Ok(())
}

struct ProtocolTarget(TargetDescriptor);

impl ProtocolTarget {
    fn new() -> Self {
        Self(
            TargetDescriptor::new(TargetDescriptorSpec {
                id: TargetId::new(TARGET).expect("target identity"),
                owner: "dageist-engine-client".to_owned(),
                binary: "controlled-worker".to_owned(),
                properties: Fault::ALL.map(Fault::property).to_vec(),
                source_references: vec![
                    "crates/dageist-engine-contract/src/wire/mod.rs".to_owned(),
                ],
                format: CaseFormat::new(TARGET, 1).expect("case format"),
                generator_identity: GeneratorIdentity::new(TARGET, 1).expect("generator identity"),
                encoding: InputEncoding::RawBytes,
                limits: InputLimits::new(MAX_CASE_BYTES as u64, 0, 0, 0, 0)
                    .expect("bounded generated bytes"),
                requirements: BuildRequirements::new(vec![], vec![Capability::Property])
                    .expect("property runner"),
                min_evaluated: 1,
                max_generation_rejections: 0,
            })
            .expect("worker protocol descriptor"),
        )
    }
}

impl CaseTarget for ProtocolTarget {
    type Case = Vec<u8>;

    fn descriptor(&self) -> &TargetDescriptor {
        &self.0
    }

    fn decode(&self, input: &[u8]) -> Result<Vec<u8>> {
        if input.len() > MAX_CASE_BYTES {
            return Err(FuzzError::new(
                FuzzErrorKind::InvalidCase,
                "worker protocol case",
                "too many bytes",
            ));
        }
        Ok(input.to_vec())
    }

    fn encode(&self, case: &Vec<u8>) -> Result<Vec<u8>> {
        self.decode(case)
    }

    fn generate(&self, input: &[u8]) -> Result<Generation<Vec<u8>>> {
        self.decode(input).map(Generation::Generated)
    }

    fn evaluate(&self, case: &Vec<u8>) -> Result<CaseOutcome> {
        for (index, fault) in Fault::ALL.into_iter().enumerate() {
            let byte = case.get(index).copied().unwrap_or(0);
            if let Err(detail) = fault.check(byte) {
                return CaseOutcome::failure(
                    FailureKey::new(fault.property(), FailureClass::PropertyViolation, None)?,
                    detail,
                );
            }
        }
        CaseOutcome::evaluated(Fault::ALL.map(Fault::property).to_vec())
    }
}

#[test]
fn generated_faults_retire_the_worker_generation() {
    let target = ProtocolTarget::new();
    let strategy = property::bytes(MAX_CASE_BYTES, target.descriptor().limits());
    let config = PropertyConfig {
        cases: CASES,
        max_rejections: 0,
        max_shrink_iterations: 8,
        seed: 0x0da9_1268,
    };
    let report = run_property(&target, &strategy, config, &mut |_| Ok(()))
        .expect("the protocol campaign completes");
    assert!(report.failure.is_none(), "{:?}", report.failure);
    assert_eq!(report.counts.evaluated(), u64::from(CASES));
}
