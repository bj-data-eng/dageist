//! Portable messages and observations for a document execution.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::{
    Change, ColumnChange, ColumnValues, Counted, EngineError, ExpressionDtypes, NativeOutcome,
    NativeStep, Resolution, StepDecision, StepRefusal, StepRows, TimeZonePolicy, WalkTurn,
};

use super::{
    HandleKind, ModelError, WireCall, WireDtype, WireEngineError, WireFirstValues, WireHandle,
    WireInputs, WireLocation, WireRunCause, WireSchema, WireStepId, WireWorkingRows,
    model::required_option,
};

/// Initial document execution request, with step identities in document order.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireDocumentRequest {
    /// Execution mode and source owned by the active engine.
    pub mode: WireDocumentMode,
    /// Step identities in their original document order.
    pub steps: Vec<WireStepId>,
    /// Ordered connected inputs for this run.
    pub inputs: WireInputs,
}

impl WireDocumentRequest {
    /// Check source kind, portable indices, step IDs and connected input metadata.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid model or a handle with the wrong kind.
    pub fn validate(&self) -> Result<(), ModelError> {
        match self.mode {
            WireDocumentMode::SchemaResolution { source } => {
                source.require_kind(HandleKind::Frame)?
            }
            WireDocumentMode::Counted { source } => {
                source.require_kind(HandleKind::WorkingRows)?;
            }
            WireDocumentMode::Preview { source, limit } => {
                source.require_kind(HandleKind::WorkingRows)?;
                decode_size("preview limit", limit)?;
            }
        }
        for id in &self.steps {
            id.clone().into_model()?;
        }
        self.inputs.validate()
    }
}

/// The source handle and requested observations for a document run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WireDocumentMode {
    /// Resolve the schema from a lazy frame.
    SchemaResolution {
        /// The source frame.
        source: WireHandle,
    },
    /// Walk and count from working rows.
    Counted {
        /// The source working rows.
        source: WireHandle,
    },
    /// Walk and collect at most the requested number of preview rows.
    Preview {
        /// The source working rows.
        source: WireHandle,
        /// Maximum preview height.
        limit: u64,
    },
}

/// A worker's request for the editor's next decision using the exact live schema.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireWalkTurn {
    /// Document index of the step.
    pub index: u64,
    /// Step identity.
    pub id: WireStepId,
    /// Turn ordinal within the request.
    pub ordinal: u64,
    /// Schema immediately before this step.
    pub schema: WireSchema,
}

impl WireWalkTurn {
    /// Project a gate turn into its portable fields. Live input facts stay with the run.
    ///
    /// # Errors
    ///
    /// Returns an error if an index or the schema exceeds the wire representation.
    pub fn from_model(turn: &WalkTurn<'_>) -> Result<Self, ModelError> {
        Ok(Self {
            index: encode_size("step index", turn.index)?,
            id: WireStepId::from_model(turn.id),
            ordinal: encode_size("turn ordinal", turn.ordinal)?,
            schema: WireSchema::from_model(turn.schema)?,
        })
    }

    /// Check that the portable turn fields can be decoded into the local model.
    ///
    /// # Errors
    ///
    /// Returns an error for an out-of-range index, invalid ID or invalid schema.
    pub fn validate(&self) -> Result<(), ModelError> {
        decode_size("step index", self.index)?;
        self.id.clone().into_model()?;
        decode_size("turn ordinal", self.ordinal)?;
        self.schema.clone().into_model()?;
        Ok(())
    }
}

/// The editor's decision for the active turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WireDecision {
    /// Execute exactly one admitted step.
    Allow {
        /// Document index of the admitted step.
        index: u64,
        /// Identity of the admitted step.
        id: WireStepId,
        /// Ordinal of its turn.
        ordinal: u64,
        /// The admitted call the step begins with.
        call: WireCall,
        /// Admitted methods in execution order.
        methods: Vec<WireCall>,
        /// Whether the step is admitted through unjudged syntax.
        unjudged: bool,
    },
    /// End the walk at the current turn.
    Stop {},
    /// End the request because the editor's gate encountered an engine failure.
    Engine {
        /// The gate failure.
        error: WireEngineError,
    },
}

impl WireDecision {
    /// Encode either the editor's decision or the engine failure from its gate.
    ///
    /// # Errors
    ///
    /// Returns an error if an index or call exceeds the wire representation.
    pub fn from_model(
        decision: &Result<StepDecision<'_>, EngineError>,
    ) -> Result<Self, ModelError> {
        Ok(match decision {
            Ok(StepDecision::Allow(step)) => Self::Allow {
                index: encode_size("step index", step.index)?,
                id: WireStepId::from_model(step.id),
                ordinal: encode_size("turn ordinal", step.ordinal)?,
                call: WireCall::from_model(step.call)?,
                methods: step
                    .methods
                    .iter()
                    .map(WireCall::from_model)
                    .collect::<Result<_, _>>()?,
                unjudged: step.unjudged,
            },
            Ok(StepDecision::Stop) => Self::Stop {},
            Err(error) => Self::Engine {
                error: WireEngineError::try_from_model(error)?,
            },
        })
    }

    /// Check model bounds and authored calls with the explicitly supplied zone policy.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid model or an authored zone the policy rejects.
    pub fn validate(&self, policy: TimeZonePolicy) -> Result<(), ModelError> {
        if let Self::Allow {
            index,
            id,
            ordinal,
            call,
            methods,
            ..
        } = self
        {
            decode_size("step index", *index)?;
            id.clone().into_model()?;
            decode_size("turn ordinal", *ordinal)?;
            call.clone().into_model(policy)?;
            for method in methods {
                method.clone().into_model(policy)?;
            }
        }
        Ok(())
    }
}

/// The final observations of a completed document execution.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WireDocumentExecution {
    /// Source schema, visited steps, and any resulting lazy frame.
    Report {
        /// Schema of the source frame.
        source: WireSchema,
        /// Native step observations in execution order.
        steps: Vec<WireNativeStep>,
        /// Resulting frame if execution reached one.
        #[serde(deserialize_with = "required_option")]
        output: Option<WireHandle>,
    },
    /// Materialized preview rows and any reported refusal.
    Preview {
        /// Engine-owned preview data, with its byte estimate.
        #[serde(deserialize_with = "required_option")]
        rows: Option<WireWorkingRows>,
        /// Refusal observed while executing the preview.
        #[serde(deserialize_with = "required_option")]
        refusal: Option<WireStepRefusal>,
    },
}

impl WireDocumentExecution {
    /// Check the portable observations and each output handle's declared kind.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid model or a handle with the wrong kind.
    pub fn validate(&self) -> Result<(), ModelError> {
        match self {
            Self::Report {
                source,
                steps,
                output,
            } => {
                source.clone().into_model()?;
                for step in steps {
                    step.clone().into_model()?;
                }
                if let Some(output) = output {
                    output.require_kind(HandleKind::Frame)?;
                }
            }
            Self::Preview { rows, refusal } => {
                if let Some(rows) = rows {
                    rows.validate()?;
                }
                if let Some(refusal) = refusal {
                    refusal.clone().into_model()?;
                }
            }
        }
        Ok(())
    }
}

/// Native observations for one visited step, in their original order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireNativeStep {
    /// Document index of the visited step.
    pub index: u64,
    /// Step identity.
    pub id: WireStepId,
    /// Expression dtype observations.
    pub expressions: Vec<WireExpressionDtypes>,
    /// Schema resolution outcome.
    pub outcome: WireNativeOutcome,
    /// Row observations, when requested and reached.
    pub rows: WireStepRows,
}

impl WireNativeStep {
    /// Encode all observations of a visited step.
    ///
    /// # Errors
    ///
    /// Returns an error if an observation exceeds the wire representation.
    pub fn from_model(step: &NativeStep) -> Result<Self, ModelError> {
        Ok(Self {
            index: encode_size("step index", step.index)?,
            id: WireStepId::from_model(&step.id),
            expressions: step
                .expressions
                .iter()
                .map(WireExpressionDtypes::from_model)
                .collect::<Result<_, _>>()?,
            outcome: WireNativeOutcome::from_model(&step.outcome)?,
            rows: WireStepRows::from_model(&step.rows)?,
        })
    }

    /// Decode all observations into the neutral local model.
    ///
    /// # Errors
    ///
    /// Returns an error if the step contains an invalid ID, position, dtype or row count.
    pub fn into_model(self) -> Result<NativeStep, ModelError> {
        Ok(NativeStep {
            index: decode_size("step index", self.index)?,
            id: self.id.into_model()?,
            expressions: self
                .expressions
                .into_iter()
                .map(WireExpressionDtypes::into_model)
                .collect::<Result<_, _>>()?,
            outcome: self.outcome.into_model()?,
            rows: self.rows.into_model()?,
        })
    }
}

/// Dtype observations for what an expression begins with and each of its methods in order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireExpressionDtypes {
    location: WireLocation,
    root: WireResolution,
    methods: Vec<WireResolution>,
}

impl WireExpressionDtypes {
    fn from_model(expression: &ExpressionDtypes) -> Result<Self, ModelError> {
        Ok(Self {
            location: WireLocation::from_model(expression.location())?,
            root: WireResolution::from_model(expression.root())?,
            methods: expression
                .methods()
                .iter()
                .map(WireResolution::from_model)
                .collect::<Result<_, _>>()?,
        })
    }

    fn into_model(self) -> Result<ExpressionDtypes, ModelError> {
        Ok(ExpressionDtypes::new(
            self.location.into_model()?,
            self.root.into_model()?,
            self.methods
                .into_iter()
                .map(WireResolution::into_model)
                .collect::<Result<_, _>>()?,
        ))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum WireResolution {
    Dtype { dtype: WireDtype },
    Several { dtypes: Vec<WireDtype> },
    Unfinished {},
    NoContext {},
    Refused { error: WireEngineError },
}

impl WireResolution {
    fn from_model(resolution: &Resolution) -> Result<Self, ModelError> {
        Ok(match resolution {
            Resolution::Dtype(dtype) => Self::Dtype {
                dtype: WireDtype::from_model(dtype)?,
            },
            Resolution::Several(dtypes) => Self::Several {
                dtypes: dtypes
                    .iter()
                    .map(WireDtype::from_model)
                    .collect::<Result<_, _>>()?,
            },
            Resolution::Unfinished => Self::Unfinished {},
            Resolution::NoContext => Self::NoContext {},
            Resolution::Refused(error) => Self::Refused {
                error: WireEngineError::from_model(error),
            },
        })
    }

    fn into_model(self) -> Result<Resolution, ModelError> {
        Ok(match self {
            Self::Dtype { dtype } => Resolution::Dtype(dtype.into_model()?),
            Self::Several { dtypes } => Resolution::Several(
                dtypes
                    .into_iter()
                    .map(WireDtype::into_model)
                    .collect::<Result<_, _>>()?,
            ),
            Self::Unfinished {} => Resolution::Unfinished,
            Self::NoContext {} => Resolution::NoContext,
            Self::Refused { error } => Resolution::Refused(Arc::new(error.into_model())),
        })
    }
}

/// The placement and cause of a refused step.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireStepRefusal {
    location: WireLocation,
    cause: WireRunCause,
}

impl WireStepRefusal {
    /// Encode the refusal, preserving its exact location and typed cause.
    ///
    /// # Errors
    ///
    /// Returns an error if a position exceeds the wire representation.
    pub fn from_model(refusal: &StepRefusal) -> Result<Self, ModelError> {
        Ok(Self {
            location: WireLocation::from_model(refusal.location())?,
            cause: WireRunCause::from_model(refusal.cause()),
        })
    }

    /// Decode the refusal into the neutral local model.
    ///
    /// # Errors
    ///
    /// Returns an error if the refusal's location is invalid.
    pub fn into_model(self) -> Result<StepRefusal, ModelError> {
        Ok(StepRefusal::new(
            self.location.into_model()?,
            self.cause.into_model(),
        ))
    }
}

/// The observed result of resolving the schema of one step.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WireNativeOutcome {
    /// The step's schema was resolved.
    Valid {
        /// Exact ordered schema after the step.
        schema: WireSchema,
        /// Columns added or replaced by the step.
        changes: Vec<WireColumnChange>,
    },
    /// The step was refused.
    Refused {
        /// Exact location and cause.
        refusal: WireStepRefusal,
    },
}

impl WireNativeOutcome {
    fn from_model(outcome: &NativeOutcome) -> Result<Self, ModelError> {
        Ok(match outcome {
            NativeOutcome::Valid { schema, changes } => Self::Valid {
                schema: WireSchema::from_model(schema)?,
                changes: changes.iter().map(WireColumnChange::from_model).collect(),
            },
            NativeOutcome::Refused(refusal) => Self::Refused {
                refusal: WireStepRefusal::from_model(refusal)?,
            },
        })
    }

    fn into_model(self) -> Result<NativeOutcome, ModelError> {
        Ok(match self {
            Self::Valid { schema, changes } => NativeOutcome::Valid {
                schema: schema.into_model()?,
                changes: changes
                    .into_iter()
                    .map(WireColumnChange::into_model)
                    .collect(),
            },
            Self::Refused { refusal } => NativeOutcome::Refused(refusal.into_model()?),
        })
    }
}

/// An added or replaced column, named by the engine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WireColumnChange {
    /// The step added the named column.
    Added {
        /// Column name.
        name: String,
    },
    /// The step replaced the named column.
    Replaced {
        /// Column name.
        name: String,
    },
}

impl WireColumnChange {
    fn from_model(change: &ColumnChange) -> Self {
        let name = change.name().to_owned();
        match change.change() {
            Change::Added => Self::Added { name },
            Change::Replaced => Self::Replaced { name },
        }
    }

    fn into_model(self) -> ColumnChange {
        match self {
            Self::Added { name } => ColumnChange::new(name, Change::Added),
            Self::Replaced { name } => ColumnChange::new(name, Change::Replaced),
        }
    }
}

/// The outcome of row observation for one step.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WireStepRows {
    /// The execution did not count rows.
    NotCounted {},
    /// A preceding step failed before this step could be counted.
    NotReached {
        /// Identity of the step that failed.
        failed: WireStepId,
    },
    /// The step received and kept the given counts.
    Counted {
        /// Rows received before the step.
        received: u64,
        /// Rows kept after the step.
        kept: u64,
        /// First values by observed column.
        first: Vec<WireColumnValues>,
    },
    /// The collection of rows failed.
    Failed {
        /// The engine's diagnostic.
        error: WireEngineError,
    },
}

impl WireStepRows {
    fn from_model(rows: &StepRows) -> Result<Self, ModelError> {
        Ok(match rows {
            StepRows::NotCounted => Self::NotCounted {},
            StepRows::NotReached { failed } => Self::NotReached {
                failed: WireStepId::from_model(failed),
            },
            StepRows::Counted(counted) => Self::Counted {
                received: encode_size("received row count", counted.received())?,
                kept: encode_size("kept row count", counted.kept())?,
                first: counted
                    .first()
                    .iter()
                    .map(WireColumnValues::from_model)
                    .collect::<Result<_, _>>()?,
            },
            StepRows::Failed(error) => Self::Failed {
                error: WireEngineError::from_model(error),
            },
        })
    }

    fn into_model(self) -> Result<StepRows, ModelError> {
        Ok(match self {
            Self::NotCounted {} => StepRows::NotCounted,
            Self::NotReached { failed } => StepRows::NotReached {
                failed: failed.into_model()?,
            },
            Self::Counted {
                received,
                kept,
                first,
            } => StepRows::Counted(Counted::new(
                decode_size("received row count", received)?,
                decode_size("kept row count", kept)?,
                first
                    .into_iter()
                    .map(WireColumnValues::into_model)
                    .collect::<Result<_, _>>()?,
            )),
            Self::Failed { error } => StepRows::Failed(Arc::new(error.into_model())),
        })
    }
}

/// A column and the first displayed values the engine observed in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireColumnValues {
    name: String,
    values: WireFirstValues,
}

impl WireColumnValues {
    fn from_model(values: &ColumnValues) -> Result<Self, ModelError> {
        Ok(Self {
            name: values.name().to_owned(),
            values: WireFirstValues::from_model(values.values())?,
        })
    }

    fn into_model(self) -> Result<ColumnValues, ModelError> {
        Ok(ColumnValues::new(self.name, self.values.into_model()?))
    }
}

fn encode_size(field: &'static str, size: usize) -> Result<u64, ModelError> {
    u64::try_from(size).map_err(|error| ModelError::invalid(field, error.to_string()))
}

fn decode_size(field: &'static str, size: u64) -> Result<usize, ModelError> {
    usize::try_from(size).map_err(|error| ModelError::invalid(field, error.to_string()))
}
