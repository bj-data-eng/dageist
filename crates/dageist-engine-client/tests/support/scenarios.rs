//! What the client tests and the controlled worker both name: scenario fixtures, their constants
//! and the markers a worker leaves for the test that started it.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use dageist_engine_contract::LiteralValue;
use dageist_engine_contract::wire::{
    BuildIdentity, CompatibilityDigest, Epoch, FrameKind, WireChunk,
};
use dageist_engine_contract::{Dtype, EngineError, Field, Schema};

use dageist_engine_contract::{
    Call, Location, NamedArgument, RunCause, StepId, StepRefusal, Value,
};

use dageist_engine_contract::{Expression, Root, Segment};

pub(crate) const COMPATIBILITY: CompatibilityDigest = CompatibilityDigest::from_bytes([0x4c; 32]);

pub(crate) const BUILD: BuildIdentity = BuildIdentity::from_bytes([0x24; 32]);

/// What the process that launches a worker has set, and what the worker must see, when the launch
/// supplies no environment of its own: the client sets and removes no variable of its own.
pub(crate) const INHERITED_ENV: [(&str, &str); 8] = [
    (
        "POLARS_IGNORE_TIMEZONE_PARSE_ERROR",
        "original policy value",
    ),
    ("POLARS_TEMP_DIR", "original spill root"),
    ("POLARS_OOC_SPILL_DIR", "original out-of-core spill root"),
    ("POLARS_VERBOSE", "1"),
    ("POLARS_VERBOSE_SENSITIVE", "1"),
    ("POLARS_LOG_CONCURRENCY", "1"),
    ("POLARS_LOG_METRICS", "1"),
    ("POLARS_OOC_LOG_METRICS", "1"),
];

/// A variable the launching process has and a launch that supplies an environment removes.
pub(crate) const DROPPED_ENV: (&str, &str) = ("DAGEIST_TEST_DROPPED", "the host's value");

pub(crate) const CALL_BUDGET: Duration = Duration::from_secs(10);

/// The scenario of a worker that holds a question and answers the question of its memory.
pub(crate) const MEMORY_BESIDE_QUESTION: &str = "memory-beside-question";

/// The scenario of a worker that holds as many questions as a client may have open at once.
pub(crate) const MEMORY_SATURATED: &str = "memory-saturated";

/// The scenario of a worker that is asked its memory and does not answer, until the test says.
pub(crate) const MEMORY_SILENT: &str = "memory-silent";

/// The scenario of a worker whose replacement answers the question of its memory and then ends
/// at the first question, as the replacement of `exit-twice` does without being asked.
pub(crate) const MEMORY_BEFORE_REPLACEMENT_EXIT: &str = "exit-twice-after-memory";

/// The scenario of a worker that answers a panic of Polars to one question while it holds another,
/// and ends.
pub(crate) const PANIC_BESIDE_QUESTION: &str = "panic-beside-question";

/// The question the worker of `PANIC_BESIDE_QUESTION` answers as a panic of Polars.
pub(crate) const PANIC_QUESTION: &str = "the question that panics";

/// What the panic says, and where it was raised.
pub(crate) const PANIC_MESSAGE: &str = "cannot get ref Float64 from Boolean";
pub(crate) const PANIC_LOCATION: &str = "vendor/polars/crates/polars-core/src/series/mod.rs:10:5";

/// How many calls a client has open at once.
pub(crate) const CALL_SLOTS: usize = dageist_engine_contract::wire::MAX_OUTSTANDING_REQUESTS;

pub(crate) const MARKER_BUDGET: Duration = Duration::from_secs(25);

pub(crate) const STDERR_SUFFIX: &[u8] = b"\0\xffend";

pub(crate) const FRAME_PATH: &str = "controlled dataframe.parquet";

pub(crate) const REJECTED_FRAME_PATH: &str = "refused controlled dataframe.parquet";

pub(crate) const FIXTURE_PARAMETER: &str = "170141183460469231731687303715884105727";

pub(crate) const WORKING_WINDOW_DIRECTORY: &str = "controlled window cache";

pub(crate) const STORED_DIRECTORY: &str = "controlled stored cache";

pub(crate) const TABLE_KEY_COLUMN: &str = "source_key";

pub(crate) const TABLE_KEYS: u32 = 7;

pub(crate) const MIXED_BLOCK_SCENARIO: &str = "frame-table-block-mixed-direct";

pub(crate) const MIXED_BLOCK_PREFIX: &str = "mixed-block-first-chunk";

pub(crate) const MIXED_FRAME_RETURNED: &str = "mixed-frame-returned-with-block-pending";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SchemaResolutionFixture {
    Complete,
    Stop,
    Empty,
    Refusal,
    Rejected,
    Deadline,
    EngineDecision,
    BeforeWalk,
    AfterAllow,
    RefusalThenValid,
    AfterEngine,
}

impl SchemaResolutionFixture {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Complete => "frame-document-schema-resolution",
            Self::Stop => "frame-document-editor-stop",
            Self::Empty => "frame-document-empty",
            Self::Refusal => "frame-document-refusal",
            Self::Rejected => "frame-document-rejected",
            Self::Deadline => "frame-document-deadline",
            Self::EngineDecision => "frame-document-gate-engine",
            Self::BeforeWalk => "frame-document-premature-report",
            Self::AfterAllow => "frame-document-truncated-report",
            Self::RefusalThenValid => "frame-document-after-refusal",
            Self::AfterEngine => "frame-document-report-after-engine",
        }
    }

    pub(crate) fn malformed(self) -> bool {
        matches!(
            self,
            Self::BeforeWalk | Self::AfterAllow | Self::RefusalThenValid | Self::AfterEngine
        )
    }

    pub(crate) fn gate_engine(self) -> bool {
        matches!(self, Self::EngineDecision | Self::AfterEngine)
    }

    pub(crate) fn produces_output(self) -> bool {
        matches!(self, Self::Complete | Self::Empty)
    }
}

pub(crate) const MULTIPART_WALK_COLUMN_TAIL: &str = "last authenticated column bytes";

pub(crate) fn multipart_walk_column_prefix_len() -> usize {
    FrameKind::Control.payload_limit() + WireChunk::data_limit() / 2
}

pub(crate) fn amount_schema() -> Schema {
    Schema::try_from_columns(vec![Field::new("amount", Dtype::Int64)]).unwrap()
}

pub(crate) fn multipart_terminal_schema_resolution_calls() -> [Call; 2] {
    let col = Root::Call(Call::from_parts(
        "polars.col",
        vec![NamedArgument::new(
            "name",
            Value::Columns(vec!["amount".to_owned()]),
        )],
    ));
    [
        Call::from_parts(
            "LazyFrame.select",
            vec![NamedArgument::new(
                "exprs",
                Value::List(vec![Value::Expression(Expression::from_parts(col, vec![]))]),
            )],
        ),
        Call::from_parts("LazyFrame.reverse", vec![]),
    ]
}

pub(crate) fn multipart_selected_column() -> String {
    const UNIT: &str = "δ-färg-列-";
    let count = (FrameKind::Control.payload_limit() + WireChunk::data_limit() / 2) / UNIT.len() + 1;
    let mut name = UNIT.repeat(count);
    name.push_str("-nämn-slut-列");
    name
}

pub(crate) fn multipart_select_call(name: &str) -> Call {
    let col = Root::Call(Call::from_parts(
        "polars.col",
        vec![NamedArgument::new(
            "name",
            Value::Columns(vec![name.to_owned()]),
        )],
    ));
    let alias = Call::from_parts(
        "Expr.alias",
        vec![NamedArgument::new("name", Value::String("kept".to_owned()))],
    );
    Call::from_parts(
        "LazyFrame.select",
        vec![NamedArgument::new(
            "exprs",
            Value::List(vec![Value::Expression(Expression::from_parts(
                col,
                vec![alias],
            ))]),
        )],
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MultipartDecideFixture {
    Report,
    Deadline,
    WrongStream,
}

impl MultipartDecideFixture {
    pub(crate) fn scenario(self) -> &'static str {
        match self {
            Self::Report => "frame-document-multipart-decide",
            Self::Deadline => "frame-document-multipart-decide-expiry",
            Self::WrongStream => "frame-document-multipart-decide-wrong-stream",
        }
    }
}

pub(crate) fn oversized_cast_literal() -> LiteralValue {
    const UNIT: &str = "χαίρε — 列 — café — ";
    let repeats =
        (FrameKind::Control.payload_limit() + WireChunk::data_limit() / 2) / UNIT.len() + 1;
    let mut string = UNIT.repeat(repeats);
    string.push_str("last cast literal bytes: λ芬\n\"end\"");
    LiteralValue::String(string)
}

pub(crate) fn cast_literal_lookup_schema() -> Schema {
    Schema::try_from_columns(vec![Field::new("category", Dtype::String)]).unwrap()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MultipartCastLiteralFixture {
    Report,
    Deadline,
    WrongStream,
}

impl MultipartCastLiteralFixture {
    pub(crate) fn scenario(self) -> &'static str {
        match self {
            Self::Report => "frame-document-multipart-literal",
            Self::Deadline => "frame-document-multipart-child-expiry",
            Self::WrongStream => "frame-document-multipart-child-wrong-stream",
        }
    }
}

pub(crate) fn epoch_marker(root: &Path, marker: &str, epoch: Epoch) -> PathBuf {
    root.join(format!("{marker}-{}", epoch.get()))
}

pub(crate) fn wait_for_path(path: &Path) {
    wait_for_path_until(path, Instant::now() + MARKER_BUDGET);
}

pub(crate) fn wait_for_path_until(path: &Path, deadline: Instant) {
    while !path.exists() {
        assert!(
            Instant::now() < deadline,
            "missing worker marker {}",
            path.display()
        );
        thread::park_timeout(Duration::from_millis(5));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CooperativeSchemaResolutionFixture {
    HeldLookup,
    HeldCastLiteral,
    LateDecision,
    Engine,
}

impl CooperativeSchemaResolutionFixture {
    pub(crate) fn holds_a_child(self) -> bool {
        matches!(self, Self::HeldLookup | Self::HeldCastLiteral)
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::HeldLookup => "frame-document-schema-resolution-stop-held-lookup",
            Self::HeldCastLiteral => "frame-document-schema-resolution-stop-held-cast-literal",
            Self::LateDecision => "frame-document-schema-resolution-stop-late-decision",
            Self::Engine => "frame-document-schema-resolution-stop-engine",
        }
    }
}

pub(crate) const COOPERATIVE_CAST_LITERAL: &str = "held cast literal é";

pub(crate) fn cooperative_schema_resolution_gate_error() -> EngineError {
    EngineError::request("fixture schema resolution editor", "ordinary gate error")
}

pub(crate) fn cooperative_schema_resolution_source_schema() -> Schema {
    Schema::try_from_columns(vec![Field::new("amount", Dtype::Int64)]).unwrap()
}

pub(crate) fn cooperative_schema_resolution_lookup_schema() -> Schema {
    Schema::try_from_columns(vec![Field::new("code", Dtype::String)]).unwrap()
}

#[derive(Clone, Copy)]
pub(crate) enum WorkingDocumentFixture {
    CountedZero,
    CountedFailure,
    PreviewPrefix,
    PreviewRefusal,
    PreviewStop,
}

impl WorkingDocumentFixture {
    pub(crate) fn case(self) -> &'static str {
        match self {
            Self::CountedZero => "frame-document-counted-zero",
            Self::CountedFailure => "frame-document-counted-failure",
            Self::PreviewPrefix => "frame-document-preview-prefix",
            Self::PreviewRefusal => "frame-document-preview-refusal",
            Self::PreviewStop => "frame-document-preview-editor-stop",
        }
    }

    pub(crate) fn counted(self) -> bool {
        matches!(self, Self::CountedZero | Self::CountedFailure)
    }

    pub(crate) fn source_limit(self) -> u64 {
        if matches!(self, Self::CountedZero) {
            0
        } else {
            3
        }
    }

    pub(crate) fn source_schema(self) -> Schema {
        use dageist_engine_contract::TimeUnit;
        if matches!(self, Self::CountedFailure) {
            Schema::try_from_columns(vec![
                Field::new("timestamp", Dtype::Datetime(TimeUnit::Microseconds, None)),
                Field::new("bad", Dtype::String),
            ])
            .unwrap()
        } else {
            amount_schema()
        }
    }

    pub(crate) fn steps_and_calls(self) -> ([StepId; 2], [Call; 2]) {
        let reverse = Call::from_parts("LazyFrame.reverse", vec![]);
        let head = Call::from_parts(
            "LazyFrame.head",
            vec![NamedArgument::new("n", Value::Integer(2))],
        );
        let column = |name: &str| {
            Root::Call(Call::from_parts(
                "polars.col",
                vec![NamedArgument::new(
                    "name",
                    Value::Columns(vec![name.to_owned()]),
                )],
            ))
        };
        let (first_id, first_call) = match self {
            Self::CountedFailure => {
                let bad = Expression::from_parts(column("bad"), vec![]);
                let offset = Expression::from_parts(
                    column("timestamp"),
                    vec![Call::from_parts(
                        "Expr.dt.offset_by",
                        vec![NamedArgument::new("by", Value::Expression(bad))],
                    )],
                );
                (
                    "date",
                    Call::from_parts(
                        "LazyFrame.with_columns",
                        vec![NamedArgument::new(
                            "exprs",
                            Value::List(vec![Value::Expression(offset)]),
                        )],
                    ),
                )
            }
            Self::PreviewRefusal => {
                let missing = Expression::from_parts(column("absent"), vec![]);
                (
                    "missing",
                    Call::from_parts(
                        "LazyFrame.select",
                        vec![NamedArgument::new(
                            "exprs",
                            Value::List(vec![Value::Expression(missing)]),
                        )],
                    ),
                )
            }
            _ => ("head", head),
        };
        (
            [
                StepId::new(first_id).unwrap(),
                StepId::new("reverse").unwrap(),
            ],
            [first_call, reverse],
        )
    }

    pub(crate) fn selected_steps(self) -> usize {
        if matches!(self, Self::PreviewPrefix) {
            1
        } else {
            2
        }
    }

    pub(crate) fn visits(self) -> usize {
        if self.counted() { 2 } else { 1 }
    }
}

pub(crate) fn working_document_preview() -> dageist_engine_contract::Preview {
    use dageist_engine_contract::{ColumnDescription, Preview};
    Preview::new(
        vec![ColumnDescription::new("amount".into(), "Int64".into())],
        vec![vec![Some("7".to_owned())]],
    )
}

pub(crate) fn working_document_row_error() -> EngineError {
    EngineError::backend(io::Error::other("cannot parse the duration in column bad"))
}

pub(crate) fn working_document_refusal(step: StepId) -> StepRefusal {
    StepRefusal::new(
        Location::of_step(0, Some(step)).then(Segment::Root),
        RunCause::SchemaResolution(Arc::new(EngineError::backend(io::Error::other(
            "column absent was not found",
        )))),
    )
}

/// The worker-protocol fault cases the generated campaign and its controlled worker both name.
pub(crate) mod protocol_fuzz {
    pub(crate) const EXIT_STATUS: i32 = 37;
    pub(crate) const CONTROL_LIMIT: usize = 8 * 1024 * 1024;

    pub(crate) fn oversized_length(byte: u8) -> usize {
        CONTROL_LIMIT + 1 + usize::from(byte)
    }

    #[derive(Clone, Copy)]
    pub(crate) enum Fault {
        Malformed,
        Oversized,
        Checksum,
        StrayBefore,
        StrayInside,
        MidRequestExit,
        StderrFlood,
    }

    impl Fault {
        pub(crate) const ALL: [Self; 7] = [
            Self::Malformed,
            Self::Oversized,
            Self::Checksum,
            Self::StrayBefore,
            Self::StrayInside,
            Self::MidRequestExit,
            Self::StderrFlood,
        ];

        pub(crate) const fn name(self) -> &'static str {
            match self {
                Self::Malformed => "malformed",
                Self::Oversized => "oversized",
                Self::Checksum => "checksum",
                Self::StrayBefore => "stray-before",
                Self::StrayInside => "stray-inside",
                Self::MidRequestExit => "mid-request-exit",
                Self::StderrFlood => "stderr-flood",
            }
        }
    }
}

/// The pure-cache scenarios the client tests and their controlled worker both name.
pub(crate) mod pure_cache {
    use dageist_engine_contract::wire::BuildIdentity;

    pub(crate) const REPEATED: &str = "2024-03-29";
    pub(crate) const DISTINCT: &str = "2024-04-02";
    pub(crate) const REJECTED: &str = "not a fixture date";
    pub(crate) const REJECT_REASON: &str = "the fixture cannot read that date";
    pub(crate) const RETIRE: &str = "retire the cache fixture";
    pub(crate) const REBUILT_ANSWER: &str = "2024-03-30";

    pub(crate) const REPLACEMENT_BUILD: BuildIdentity = BuildIdentity::from_bytes([0x8a; 32]);

    #[derive(Clone, Copy, PartialEq, Eq)]
    pub(crate) enum Case {
        Repeated,
        Rebuilt,
        SameBuild,
        ParentTurn,
        CancelledTurn,
    }

    impl Case {
        pub(crate) const fn scenario(self) -> &'static str {
            match self {
                Self::Repeated => "pure-cache-repeat",
                Self::Rebuilt => "pure-cache-rebuilt",
                Self::SameBuild => "pure-cache-same-build",
                Self::ParentTurn => "frame-document-pure-cache-parent",
                Self::CancelledTurn => "frame-document-pure-cache-cancelled",
            }
        }
    }
}
