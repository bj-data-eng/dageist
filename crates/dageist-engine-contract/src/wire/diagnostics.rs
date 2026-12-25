//! Portable engine diagnostics, with their original classification and wording.

use std::error::Error as _;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::error::{DiagnosticText, EngineErrorSource, PolarsPanic, StaleHandle};
use crate::limits::{Limit, LimitExceeded};
use crate::polars::{
    DateParseError, DurationError, LiteralError, PatternError, RangeEndpoint, RangeError,
};
use crate::{
    BuildError, DuplicateInput, EngineError, InputError, Refusal, RefusalSource, Rule, RunCause,
    Stage, TimeZoneError,
};

use super::dtypes::{WireDtype, WireTimeUnit};
use super::model::ModelError;
use super::numbers::decode_decimal;

pub use crate::error::IoKind as WireIoKind;

/// An engine failure a worker may send, and the operation context in which it occurred.
///
/// A stopped engine, one that ran out of memory, an unavailable engine and a stale handle are the
/// client's own conclusions about its worker. This type cannot hold one, so a worker cannot write
/// one, and a message that names one is refused when it is read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "SentEngineError")]
pub struct WireEngineError {
    context: String,
    cause: EngineCause,
}

/// An engine failure as it is read, before it is known to be one a worker may send.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SentEngineError {
    context: String,
    cause: ReadCause,
}

impl TryFrom<SentEngineError> for WireEngineError {
    type Error = String;

    fn try_from(sent: SentEngineError) -> Result<Self, String> {
        let cause = match sent.cause {
            ReadCause::Backend { message } => EngineCause::Backend { message },
            ReadCause::Io {
                category,
                raw_os_error,
                message,
            } => EngineCause::Io {
                category,
                raw_os_error,
                message,
            },
            ReadCause::Request { message } => EngineCause::Request { message },
            ReadCause::Cancelled {} => EngineCause::Cancelled {},
            ReadCause::DeadlineExceeded {} => EngineCause::DeadlineExceeded {},
            ReadCause::LimitExceeded { limit, requested } => {
                EngineCause::LimitExceeded { limit, requested }
            }
            ReadCause::Panicked { message, location } => {
                EngineCause::Panicked { message, location }
            }
            ReadCause::Stopped { message } => return Err(client_conclusion("stopped", &message)),
            ReadCause::OutOfMemory { message } => {
                return Err(client_conclusion("out_of_memory", &message));
            }
            ReadCause::Unavailable { message } => {
                return Err(client_conclusion("unavailable", &message));
            }
            ReadCause::StaleHandle { handle } => {
                return Err(client_conclusion("stale_handle", &format!("{handle:?}")));
            }
        };
        Ok(Self {
            context: sent.context,
            cause,
        })
    }
}

fn client_conclusion(kind: &str, detail: &str) -> String {
    format!(
        "an engine error of the kind `{kind}` ({detail}) is the client's own conclusion, not a worker's"
    )
}

/// The causes a worker may send.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum EngineCause {
    Backend {
        message: String,
    },
    Io {
        category: WireIoKind,
        raw_os_error: Option<i32>,
        message: String,
    },
    Request {
        message: String,
    },
    Cancelled {},
    DeadlineExceeded {},
    LimitExceeded {
        limit: Limit,
        requested: u64,
    },
    Panicked {
        message: String,
        location: Option<String>,
    },
}

/// The causes a message may name, which includes the client's own conclusions so that reading one
/// is refused with its reason instead of as an unknown tag.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum ReadCause {
    Backend {
        message: String,
    },
    Io {
        category: WireIoKind,
        #[serde(deserialize_with = "Deserialize::deserialize")]
        raw_os_error: Option<i32>,
        message: String,
    },
    Request {
        message: String,
    },
    Cancelled {},
    DeadlineExceeded {},
    Stopped {
        message: String,
    },
    OutOfMemory {
        message: String,
    },
    Unavailable {
        message: String,
    },
    StaleHandle {
        handle: StaleHandle,
    },
    LimitExceeded {
        limit: Limit,
        requested: u64,
    },
    Panicked {
        message: String,
        #[serde(deserialize_with = "Deserialize::deserialize")]
        location: Option<String>,
    },
}

impl WireEngineError {
    /// The failure of a request that has run out of time.
    pub(super) fn deadline() -> Self {
        Self::from_model(&EngineError::deadline_exceeded("engine request"))
    }

    /// Captures the diagnostic message and engine classification of an error a worker reports.
    ///
    /// A stopped engine, one out of memory, an unavailable engine and a stale handle are
    /// conclusions only a client reaches, and only the client builds them, so a worker never
    /// holds one and this is never asked for one. If a worker ever did, that is a fault of the
    /// worker's own, and it is not hidden: a build with debug assertions panics, and any other
    /// build reports the backend failure it is, with the error's message, so that the caller still
    /// gets an answer. Use [`WireEngineError::try_from_model`] to refuse such an error instead.
    ///
    /// # Panics
    ///
    /// In a build with debug assertions, when the error is one of those conclusions.
    #[must_use]
    pub fn from_model(error: &EngineError) -> Self {
        let (context, source) = error.parts();
        let cause = Self::cause_of(source).unwrap_or_else(|kind| {
            if cfg!(debug_assertions) {
                unreachable!("a worker holds `{kind}`, which only the client concludes");
            }
            EngineCause::Backend {
                message: error
                    .source()
                    .map_or_else(|| error.to_string(), ToString::to_string),
            }
        });
        Self {
            context: context.to_owned(),
            cause,
        }
    }

    /// Captures the diagnostic message and engine classification of an error a worker may report.
    ///
    /// # Errors
    ///
    /// When the error is a conclusion only a client reaches: a stopped engine, one out of memory,
    /// an unavailable engine or a stale handle.
    pub fn try_from_model(error: &EngineError) -> Result<Self, ModelError> {
        let (context, source) = error.parts();
        let cause = Self::cause_of(source).map_err(|kind| {
            ModelError::invalid(
                "engine error",
                format!("the kind `{kind}` is the client's own conclusion, not a worker's"),
            )
        })?;
        Ok(Self {
            context: context.to_owned(),
            cause,
        })
    }

    /// The cause a worker may report for an error's source, or the kind the client concludes.
    fn cause_of(source: &EngineErrorSource) -> Result<EngineCause, &'static str> {
        Ok(match source {
            EngineErrorSource::Backend(source) => EngineCause::Backend {
                message: source.to_string(),
            },
            EngineErrorSource::Io(source) => EngineCause::Io {
                category: source.kind().into(),
                raw_os_error: source.raw_os_error(),
                message: source.to_string(),
            },
            EngineErrorSource::RemoteIo {
                source,
                kind,
                raw_os_error,
            } => EngineCause::Io {
                category: *kind,
                raw_os_error: *raw_os_error,
                message: source.to_string(),
            },
            EngineErrorSource::Request(message) => EngineCause::Request {
                message: message.clone(),
            },
            EngineErrorSource::Cancelled => EngineCause::Cancelled {},
            EngineErrorSource::DeadlineExceeded => EngineCause::DeadlineExceeded {},
            EngineErrorSource::LimitExceeded(exceeded) => EngineCause::LimitExceeded {
                limit: exceeded.limit(),
                requested: exceeded.requested(),
            },
            EngineErrorSource::Panicked(panic) => EngineCause::Panicked {
                message: panic.message().to_owned(),
                location: panic.location().map(ToOwned::to_owned),
            },
            EngineErrorSource::Stopped(_) => return Err("stopped"),
            EngineErrorSource::OutOfMemory(_) => return Err("out_of_memory"),
            EngineErrorSource::Unavailable(_) => return Err("unavailable"),
            EngineErrorSource::StaleHandle(_) => return Err("stale_handle"),
        })
    }

    /// Reconstructs the diagnostic and its semantic classification.
    #[must_use]
    pub fn into_model(self) -> EngineError {
        let cause = match self.cause {
            EngineCause::Backend { message } => {
                EngineErrorSource::Backend(Box::new(DiagnosticText(message)))
            }
            EngineCause::Io {
                category,
                raw_os_error,
                message,
            } => EngineErrorSource::RemoteIo {
                source: Box::new(DiagnosticText(message)),
                kind: category,
                raw_os_error,
            },
            EngineCause::Request { message } => EngineErrorSource::Request(message),
            EngineCause::Cancelled {} => EngineErrorSource::Cancelled,
            EngineCause::DeadlineExceeded {} => EngineErrorSource::DeadlineExceeded,
            EngineCause::LimitExceeded { limit, requested } => {
                EngineErrorSource::LimitExceeded(LimitExceeded::new(limit, requested))
            }
            EngineCause::Panicked { message, location } => {
                EngineErrorSource::Panicked(PolarsPanic::new(message, location.as_deref()))
            }
        };
        EngineError::from_parts(self.context, cause)
    }
}

macro_rules! text_error {
    ($wire:ident, $model:ident, $getter:ident, $new:ident) => {
        #[doc = concat!("Portable diagnostic for [`", stringify!($model), "`].")]
        #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct $wire {
            message: String,
        }

        impl $wire {
            /// Captures the original diagnostic message.
            #[must_use]
            pub fn from_model(error: &$model) -> Self {
                Self {
                    message: error.$getter().to_owned(),
                }
            }

            /// Reconstructs the diagnostic with its original wording.
            #[must_use]
            pub fn into_model(self) -> $model {
                $model::$new(self.message)
            }
        }
    };
}

text_error!(WireLiteralError, LiteralError, reason, new);
text_error!(WireDateParseError, DateParseError, reason, new);
text_error!(WirePatternError, PatternError, reason, new);
text_error!(WireDurationError, DurationError, reason, new);
text_error!(
    WireTimeZoneError,
    TimeZoneError,
    diagnostic,
    from_diagnostic
);

/// A typed refusal recorded by a rule, Polars, or the expression structure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireRefusal {
    source: WireRefusalSource,
    reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum WireRefusalSource {
    Polars { stage: Stage },
    Rule { rule: Rule },
    Structure {},
}

impl WireRefusal {
    /// Captures the refusal source and exact reason.
    #[must_use]
    pub fn from_model(refusal: &Refusal) -> Self {
        let source = match refusal.source() {
            RefusalSource::Polars(stage) => WireRefusalSource::Polars { stage },
            RefusalSource::Rule(rule) => WireRefusalSource::Rule { rule },
            RefusalSource::Structure => WireRefusalSource::Structure {},
        };
        Self {
            source,
            reason: refusal.reason().to_owned(),
        }
    }

    /// Reconstructs the original source and reason.
    #[must_use]
    pub fn into_model(self) -> Refusal {
        let source = match self.source {
            WireRefusalSource::Polars { stage } => RefusalSource::Polars(stage),
            WireRefusalSource::Rule { rule } => RefusalSource::Rule(rule),
            WireRefusalSource::Structure {} => RefusalSource::Structure,
        };
        Refusal::new(source, self.reason)
    }
}

/// A failure to admit or build a catalogue entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WireBuildError {
    /// A missing required argument.
    Missing {
        /// The parameter name.
        parameter: String,
    },
    /// An argument of the wrong kind.
    WrongKind {
        /// The parameter name.
        parameter: String,
        /// What the entry needs.
        expected: String,
        /// What the entry was given.
        found: String,
    },
    /// A choice outside the parameter choices.
    UnknownChoice {
        /// The parameter name.
        parameter: String,
        /// The unrecognized choice.
        word: String,
    },
    /// A parameter the entry does not have.
    UnknownParameter {
        /// The parameter name.
        parameter: String,
    },
    /// An argument given twice.
    Repeated {
        /// The parameter name.
        parameter: String,
    },
    /// An argument for a parameter that stays at its default.
    Held {
        /// The parameter name.
        parameter: String,
        /// Why it stays at its default.
        reason: String,
    },
    /// A value outside the parameter range.
    OutOfRange {
        /// The parameter name.
        parameter: String,
        /// What the entry needs.
        expected: String,
    },
    /// An entry in the wrong order.
    OutOfOrder {
        /// What the entry needs.
        expected: String,
        /// What the entry was given.
        found: String,
    },
    /// A pattern the backend refused.
    NotAPattern {
        /// The parameter name.
        parameter: String,
        /// The underlying diagnostic.
        error: WirePatternError,
    },
    /// A timezone the backend refused.
    NotATimeZone {
        /// The parameter name.
        parameter: String,
        /// The underlying diagnostic.
        error: WireTimeZoneError,
    },
    /// A duration the backend refused.
    NotADuration {
        /// The parameter name.
        parameter: String,
        /// The underlying diagnostic.
        error: WireDurationError,
    },
    /// A `Datetime` in `ns` out of range for it, or with a component that is not a literal.
    NanosecondDatetime {
        /// The words that refuse it.
        reason: String,
    },
    /// A count or a length given as a literal that exceeds a limit of one call.
    OverLimit {
        /// The parameter name.
        parameter: String,
        /// The limit it exceeds.
        limit: Limit,
        /// What it asks for.
        requested: u64,
    },
    /// The engine rejected the arguments when it built the call.
    Rejected {
        /// The underlying diagnostic.
        error: WireEngineError,
    },
}

impl WireBuildError {
    /// Captures the build classification and its diagnostic fields.
    #[must_use]
    pub fn from_model(error: &BuildError) -> Self {
        match error {
            BuildError::Missing { parameter } => Self::Missing {
                parameter: parameter.to_string(),
            },
            BuildError::WrongKind {
                parameter,
                expected,
                found,
            } => Self::WrongKind {
                parameter: parameter.to_string(),
                expected: expected.to_string(),
                found: found.to_string(),
            },
            BuildError::UnknownChoice { parameter, word } => Self::UnknownChoice {
                parameter: parameter.to_string(),
                word: word.clone(),
            },
            BuildError::UnknownParameter { parameter } => Self::UnknownParameter {
                parameter: parameter.clone(),
            },
            BuildError::Repeated { parameter } => Self::Repeated {
                parameter: parameter.to_string(),
            },
            BuildError::Held { parameter, reason } => Self::Held {
                parameter: parameter.to_string(),
                reason: reason.to_string(),
            },
            BuildError::OutOfRange {
                parameter,
                expected,
            } => Self::OutOfRange {
                parameter: parameter.to_string(),
                expected: expected.to_string(),
            },
            BuildError::OutOfOrder { expected, found } => Self::OutOfOrder {
                expected: expected.to_string(),
                found: found.to_string(),
            },
            BuildError::NotAPattern { parameter, error } => Self::NotAPattern {
                parameter: parameter.to_string(),
                error: WirePatternError::from_model(error),
            },
            BuildError::NotATimeZone { parameter, error } => Self::NotATimeZone {
                parameter: parameter.to_string(),
                error: WireTimeZoneError::from_model(error),
            },
            BuildError::NotADuration { parameter, error } => Self::NotADuration {
                parameter: parameter.to_string(),
                error: WireDurationError::from_model(error),
            },
            BuildError::NanosecondDatetime(reason) => Self::NanosecondDatetime {
                reason: reason.clone(),
            },
            BuildError::OverLimit {
                parameter,
                exceeded,
            } => Self::OverLimit {
                parameter: parameter.to_string(),
                limit: exceeded.limit(),
                requested: exceeded.requested(),
            },
            BuildError::Rejected(error) => Self::Rejected {
                error: WireEngineError::from_model(error),
            },
        }
    }

    /// Reconstructs the build failure, owning any diagnostic message.
    #[must_use]
    pub fn into_model(self) -> BuildError {
        match self {
            Self::Missing { parameter } => BuildError::Missing {
                parameter: parameter.into(),
            },
            Self::WrongKind {
                parameter,
                expected,
                found,
            } => BuildError::WrongKind {
                parameter: parameter.into(),
                expected: expected.into(),
                found: found.into(),
            },
            Self::UnknownChoice { parameter, word } => BuildError::UnknownChoice {
                parameter: parameter.into(),
                word,
            },
            Self::UnknownParameter { parameter } => BuildError::UnknownParameter { parameter },
            Self::Repeated { parameter } => BuildError::Repeated {
                parameter: parameter.into(),
            },
            Self::Held { parameter, reason } => BuildError::Held {
                parameter: parameter.into(),
                reason: reason.into(),
            },
            Self::OutOfRange {
                parameter,
                expected,
            } => BuildError::OutOfRange {
                parameter: parameter.into(),
                expected: expected.into(),
            },
            Self::OutOfOrder { expected, found } => BuildError::OutOfOrder {
                expected: expected.into(),
                found: found.into(),
            },
            Self::NotAPattern { parameter, error } => BuildError::NotAPattern {
                parameter: parameter.into(),
                error: error.into_model(),
            },
            Self::NotATimeZone { parameter, error } => BuildError::NotATimeZone {
                parameter: parameter.into(),
                error: error.into_model(),
            },
            Self::NotADuration { parameter, error } => BuildError::NotADuration {
                parameter: parameter.into(),
                error: error.into_model(),
            },
            Self::NanosecondDatetime { reason } => BuildError::NanosecondDatetime(reason),
            Self::OverLimit {
                parameter,
                limit,
                requested,
            } => BuildError::OverLimit {
                parameter: parameter.into(),
                exceeded: LimitExceeded::new(limit, requested),
            },
            Self::Rejected { error } => BuildError::Rejected(error.into_model()),
        }
    }
}

/// The diagnostic explaining why a step was refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WireRunCause {
    /// The step names a table that is not connected.
    UnknownTable {
        /// The table name.
        name: String,
    },
    /// The step names a value or list that is not connected.
    UnknownInput {
        /// The input name.
        name: String,
    },
    /// The catalogue could not build the call.
    Build {
        /// The build failure.
        error: WireBuildError,
    },
    /// A rule or measured table refused the call.
    NotAllowed {
        /// The refusal.
        refusal: WireRefusal,
    },
    /// The engine rejected the step when it resolved the step's schema.
    SchemaResolution {
        /// The backend failure.
        error: WireEngineError,
    },
}

impl WireRunCause {
    /// Captures the original cause and classification.
    #[must_use]
    pub fn from_model(cause: &RunCause) -> Self {
        match cause {
            RunCause::UnknownTable(name) => Self::UnknownTable { name: name.clone() },
            RunCause::UnknownInput(name) => Self::UnknownInput { name: name.clone() },
            RunCause::Build(error) => Self::Build {
                error: WireBuildError::from_model(error),
            },
            RunCause::NotAllowed(refusal) => Self::NotAllowed {
                refusal: WireRefusal::from_model(refusal),
            },
            RunCause::SchemaResolution(error) => Self::SchemaResolution {
                error: WireEngineError::from_model(error),
            },
        }
    }

    /// Reconstructs the typed cause with the original diagnostic message.
    #[must_use]
    pub fn into_model(self) -> RunCause {
        match self {
            Self::UnknownTable { name } => RunCause::UnknownTable(name),
            Self::UnknownInput { name } => RunCause::UnknownInput(name),
            Self::Build { error } => RunCause::Build(error.into_model()),
            Self::NotAllowed { refusal } => RunCause::NotAllowed(refusal.into_model()),
            Self::SchemaResolution { error } => {
                RunCause::SchemaResolution(Arc::new(error.into_model()))
            }
        }
    }
}

/// A failure to bind or describe an input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WireInputError {
    /// Another input already has the name.
    Duplicate {
        /// The repeated name.
        name: String,
    },
    /// The value or values could not be read.
    Unreadable {
        /// The original read error.
        error: WireEngineError,
    },
}

impl WireInputError {
    /// Captures the kind of failure and its diagnostic fields.
    #[must_use]
    pub fn from_model(error: &InputError) -> Self {
        match error {
            InputError::Duplicate(DuplicateInput(name)) => Self::Duplicate { name: name.clone() },
            InputError::Unreadable(error) => Self::Unreadable {
                error: WireEngineError::from_model(error),
            },
        }
    }

    /// Reconstructs the kind of failure and its diagnostic fields.
    #[must_use]
    pub fn into_model(self) -> InputError {
        match self {
            Self::Duplicate { name } => InputError::Duplicate(DuplicateInput(name)),
            Self::Unreadable { error } => InputError::Unreadable(error.into_model()),
        }
    }
}

/// The bound that did not fit the requested dtype.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WireRangeEndpoint {
    /// The starting bound.
    Start,
    /// The ending bound.
    End,
}

impl From<RangeEndpoint> for WireRangeEndpoint {
    fn from(value: RangeEndpoint) -> Self {
        match value {
            RangeEndpoint::Start => Self::Start,
            RangeEndpoint::End => Self::End,
        }
    }
}

impl From<WireRangeEndpoint> for RangeEndpoint {
    fn from(value: WireRangeEndpoint) -> Self {
        match value {
            WireRangeEndpoint::Start => Self::Start,
            WireRangeEndpoint::End => Self::End,
        }
    }
}

/// A calendar unit refused inside a time range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WireCalendarUnit {
    /// Years.
    #[serde(rename = "y")]
    Year,
    /// Months.
    #[serde(rename = "mo")]
    Month,
    /// Weeks.
    #[serde(rename = "w")]
    Week,
    /// Days.
    #[serde(rename = "d")]
    Day,
}

impl WireCalendarUnit {
    fn from_model(unit: &str) -> Result<Self, ModelError> {
        match unit {
            "y" => Ok(Self::Year),
            "mo" => Ok(Self::Month),
            "w" => Ok(Self::Week),
            "d" => Ok(Self::Day),
            _ => Err(ModelError::invalid(
                "range interval unit",
                "expected y, mo, w or d",
            )),
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::Year => "y",
            Self::Month => "mo",
            Self::Week => "w",
            Self::Day => "d",
        }
    }
}

/// A range or repeat refused independently of its input rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WireRangeError {
    /// The integer step is zero.
    ZeroStep {},
    /// The chosen dtype does not hold integers.
    IntegerDtype {
        /// The requested dtype.
        dtype: WireDtype,
    },
    /// The bound is outside the dtype's accepted range.
    BoundOutsideDtype {
        /// The refused bound.
        endpoint: WireRangeEndpoint,
        /// Its authored value.
        value: i64,
        /// The requested dtype.
        dtype: WireDtype,
        /// The least value, as canonical signed decimal.
        least: String,
        /// The greatest value, as canonical signed decimal.
        most: String,
    },
    /// The requested number of values exceeds the column length limit.
    TooManyValues {
        /// The requested count.
        count: u64,
    },
    /// Linear spacing has a negative sample count.
    NegativeSamples {
        /// The requested sample count.
        count: i64,
    },
    /// A value is repeated a negative number of times.
    NegativeRepeats {
        /// The requested repetition count.
        count: i64,
    },
    /// The temporal interval is zero or negative.
    NonPositiveInterval {},
    /// The date interval contains less than a full day.
    DateInterval {
        /// The authored interval.
        interval: String,
    },
    /// A time range uses a calendar unit.
    TimeIntervalUnit {
        /// The calendar unit.
        unit: WireCalendarUnit,
    },
    /// A temporal interval rounds down to zero at the requested precision.
    IntervalBelowUnit {
        /// The authored interval.
        interval: String,
        /// The requested precision.
        unit: WireTimeUnit,
    },
    /// A `Datetime` in `ns` out of range for it, or with a component that is not a literal.
    NanosecondDatetime {
        /// The words that refuse it.
        reason: String,
    },
    /// A dtype conversion or range probe returned a backend diagnostic.
    Polars {
        /// The original diagnostic.
        message: String,
    },
}

impl WireRangeError {
    /// Captures the original range failure and its fields.
    ///
    /// # Errors
    ///
    /// Returns an error if a dtype cannot be represented or the reported calendar
    /// unit is outside the closed set that time ranges refuse.
    pub fn from_model(error: &RangeError) -> Result<Self, ModelError> {
        Ok(match error {
            RangeError::ZeroStep => Self::ZeroStep {},
            RangeError::IntegerDtype(dtype) => Self::IntegerDtype {
                dtype: WireDtype::from_model(dtype)?,
            },
            RangeError::BoundOutsideDtype {
                endpoint,
                value,
                dtype,
                least,
                most,
            } => Self::BoundOutsideDtype {
                endpoint: (*endpoint).into(),
                value: *value,
                dtype: WireDtype::from_model(dtype)?,
                least: least.to_string(),
                most: most.to_string(),
            },
            RangeError::TooManyValues(count) => Self::TooManyValues { count: *count },
            RangeError::NegativeSamples(count) => Self::NegativeSamples { count: *count },
            RangeError::NegativeRepeats(count) => Self::NegativeRepeats { count: *count },
            RangeError::NonPositiveInterval => Self::NonPositiveInterval {},
            RangeError::DateInterval(interval) => Self::DateInterval {
                interval: interval.clone(),
            },
            RangeError::TimeIntervalUnit(unit) => Self::TimeIntervalUnit {
                unit: WireCalendarUnit::from_model(unit)?,
            },
            RangeError::IntervalBelowUnit { interval, unit } => Self::IntervalBelowUnit {
                interval: interval.clone(),
                unit: (*unit).into(),
            },
            RangeError::NanosecondDatetime(reason) => Self::NanosecondDatetime {
                reason: reason.clone(),
            },
            RangeError::Polars(message) => Self::Polars {
                message: message.clone(),
            },
        })
    }

    /// Reconstructs the original range failure.
    ///
    /// # Errors
    ///
    /// Returns an error if the dtype or a canonical decimal field is invalid.
    pub fn into_model(self) -> Result<RangeError, ModelError> {
        Ok(match self {
            Self::ZeroStep {} => RangeError::ZeroStep,
            Self::IntegerDtype { dtype } => RangeError::IntegerDtype(dtype.into_model()?),
            Self::BoundOutsideDtype {
                endpoint,
                value,
                dtype,
                least,
                most,
            } => RangeError::BoundOutsideDtype {
                endpoint: endpoint.into(),
                value,
                dtype: dtype.into_model()?,
                least: decode_decimal("least", &least)?,
                most: decode_decimal("most", &most)?,
            },
            Self::TooManyValues { count } => RangeError::TooManyValues(count),
            Self::NegativeSamples { count } => RangeError::NegativeSamples(count),
            Self::NegativeRepeats { count } => RangeError::NegativeRepeats(count),
            Self::NonPositiveInterval {} => RangeError::NonPositiveInterval,
            Self::DateInterval { interval } => RangeError::DateInterval(interval),
            Self::TimeIntervalUnit { unit } => RangeError::TimeIntervalUnit(unit.as_str()),
            Self::IntervalBelowUnit { interval, unit } => RangeError::IntervalBelowUnit {
                interval,
                unit: unit.into(),
            },
            Self::NanosecondDatetime { reason } => RangeError::NanosecondDatetime(reason),
            Self::Polars { message } => RangeError::Polars(message),
        })
    }
}
