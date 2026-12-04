//! Starting a worker generation: spawning it and negotiating what it offers.

use super::{IdleCutoff, NEXT_EPOCH, STARTUP_BUDGET, Session, stopped};
use crate::failure::{Failure, ProtocolViolation, WorkerFailure};
use crate::pipes::{Incoming, Outgoing, Pipes, WriteReceipt};
use crate::pure_answers::PureAnswers;
use crate::{WorkerLaunch, WorkerReadiness};
use dageist_engine_contract::wire::{
    Capability, ControlBody, Epoch, Hello, PROTOCOL_VERSION, Welcome, WireControl,
};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use tokio::sync::{Notify, watch};
use tokio::time::Instant;

impl Session {
    pub(super) fn unproven_replacement(&self) -> bool {
        self.replacement && !self.completed_operation
    }

    pub(super) async fn open(
        launch: &WorkerLaunch,
        stop: &mut watch::Receiver<bool>,
        replacement: bool,
        required_capabilities: &[Capability],
    ) -> Result<Self, Failure> {
        let deadline = Instant::now() + STARTUP_BUDGET;
        let number = NEXT_EPOCH
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |number| {
                number.checked_add(1)
            })
            .map_err(|_| WorkerFailure::IdentityExhausted)?;
        let epoch = Epoch::new(number).ok_or(WorkerFailure::IdentityExhausted)?;
        let mut pipes = Pipes::spawn(launch, epoch)
            .map_err(|error| Failure::from(error).correlated(epoch, None).of_start())?;
        let welcome = tokio::select! {
            biased;
            () = stopped(stop) => Err(WorkerFailure::Shutdown.into()),
            () = tokio::time::sleep_until(deadline) => Err(WorkerFailure::StartupDeadline.into()),
            result = negotiate(&mut pipes, launch, epoch, required_capabilities) => result,
        };
        match welcome {
            Ok(welcome) => Ok(Self {
                pipes,
                ready: WorkerReadiness { epoch, welcome },
                next_request: 1,
                replacement,
                completed_operation: false,
                last_frame_token: 0,
                calls: HashMap::new(),
                ended_probe: None,
                write: None,
                grace: None,
                activity: Arc::new(Notify::new()),
                idle_cutoff: IdleCutoff::default(),
                pure_answers: PureAnswers::default(),
            }),
            Err(failure) => {
                let graceful = matches!(&failure, Failure::Backend(cause) if matches!(cause.as_ref(), WorkerFailure::Shutdown));
                pipes
                    .close(graceful)
                    .await
                    .map_err(|error| Failure::from(error).correlated(epoch, None))?;
                Err(failure.correlated(epoch, None).of_start())
            }
        }
    }
}

async fn negotiate(
    pipes: &mut Pipes,
    launch: &WorkerLaunch,
    epoch: Epoch,
    required_capabilities: &[Capability],
) -> Result<Welcome, Failure> {
    let hello = WireControl::new(
        epoch,
        None,
        ControlBody::Hello(Hello {
            version: PROTOCOL_VERSION,
            compatibility: launch.compatibility,
            time_zone_policy: launch.time_zone_policy,
        }),
    )
    .map_err(WorkerFailure::Control)?;
    pipes
        .writer()
        .send(Outgoing::Control(hello))
        .await?
        .require(WriteReceipt::Hello(epoch), "sent worker hello")?;
    let Incoming::Control(control) = pipes.receive().await? else {
        return Err(WorkerFailure::Protocol(ProtocolViolation::NotWelcome).into());
    };
    if control.epoch() != epoch || control.request_id().is_some() {
        return Err(WorkerFailure::Protocol(ProtocolViolation::WelcomeForOtherEpoch).into());
    }
    let ControlBody::Welcome(welcome) = control.into_body() else {
        return Err(WorkerFailure::Protocol(ProtocolViolation::NotWelcome).into());
    };
    if welcome.version != PROTOCOL_VERSION {
        return Err(WorkerFailure::Version(welcome.version).into());
    }
    if welcome.compatibility != launch.compatibility {
        return Err(WorkerFailure::Compatibility.into());
    }
    if welcome.time_zone_policy != launch.time_zone_policy {
        return Err(WorkerFailure::TimeZonePolicy.into());
    }
    for required in std::iter::once(&Capability::Questions).chain(required_capabilities) {
        if !welcome.capabilities.contains(required) {
            return Err(WorkerFailure::unavailable(*required).into());
        }
    }
    Ok(welcome)
}
