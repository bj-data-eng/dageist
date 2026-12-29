//! What the host's tests write as fixtures for the view, built from the views
//! of a report: the words of its closed lists, and a report built by hand.

use serde::Serialize;

use dageist_catalog::allowed::{Context, Nested, Outer, ResultLength};
use dageist_editor::allowed::{After, ConditionState};
use dageist_engine_contract::{Change, Rule, Stage};

use super::*;

/// The words of every closed vocabulary in a report, written out by the host
/// from the engine's own lists of variants, for the view's tests to check its
/// decoders against.
pub(crate) fn vocabulary() -> serde_json::Value {
    /// Every view of a list, serialized to its word.
    fn words<T: Serialize>(views: &[T]) -> Vec<serde_json::Value> {
        views
            .iter()
            .map(|view| serde_json::to_value(view).expect("a view serializes"))
            .collect()
    }

    serde_json::json!({
        "outer": Outer::ALL.map(Outer::name),
        "nested": Nested::ALL.map(Nested::name),
        "rules": Rule::ALL.iter().map(|rule| rule.name()).collect::<Vec<_>>(),
        "stages": words(&Stage::ALL.map(stage_view)),
        "conditionStates": words(&ConditionState::ALL.map(condition_state_view)),
        "resultLengths": words(&ResultLength::ALL.map(result_length_view)),
        "changes": words(&Change::ALL.map(change_view)),
        "errorKinds": words(&crate::failure::ErrorKind::ALL),
    })
}

/// A run built by hand to hold every variant that no real document gives
/// together, so that the view's decoders are tested on each of them. It is not
/// something the engine reports; it is what the host would send if it did.
pub(crate) fn variants() -> RunView {
    let location = |path: Vec<SegmentView>| LocationView {
        step_index: Some(0),
        step_id: Some("variants".to_owned()),
        path,
    };
    // Polars' error alone, or a reason of the shape of an expression, which has no parts.
    let refusal = |source: RefusalSourceView| RefusalView {
        polars: matches!(source, RefusalSourceView::Polars { .. }).then(|| "the reason".to_owned()),
        source,
        reason: "the reason".to_owned(),
        statement: None,
        detail: None,
    };
    // A rule's refusal with all three parts, so that the view's drawing of each is tested. No
    // reason the engine gives holds all three yet, so the whole reason holds only the first two.
    let in_parts = |source: RefusalSourceView| RefusalView {
        source,
        reason: "the statement: the detail".to_owned(),
        statement: Some("the statement".to_owned()),
        detail: Some("the detail".to_owned()),
        polars: Some("the error".to_owned()),
    };
    let column = || CaseView {
        text: "pl.col(\"a\")".to_owned(),
        dtype: Some("Int64".to_owned()),
    };
    let refused = |id: &str, cause: CauseView| StepReportView {
        id: id.to_owned(),
        summary: "by a".to_owned(),
        lazy: true,
        outcome: OutcomeView::Refused {
            location: LocationView {
                step_index: Some(1),
                step_id: Some(id.to_owned()),
                path: vec![SegmentView::Root],
            },
            cause,
            case: Some(CaseView {
                text: "pl.col(\"a\")".to_owned(),
                dtype: None,
            }),
        },
        count: CountView::NotCounted,
        expressions: Vec::new(),
        walk: WalkView {
            expressions: Vec::new(),
            refusal: None,
            not_known: None,
        },
        at_default: Vec::new(),
    };
    let path = vec![
        SegmentView::Parameter {
            name: "named_exprs".to_owned(),
        },
        SegmentView::Key { index: 1 },
        SegmentView::Root,
    ];
    let variants = StepReportView {
        id: "variants".to_owned(),
        summary: "b".to_owned(),
        lazy: false,
        outcome: OutcomeView::Valid {
            columns: vec![
                NamedDtypeView {
                    name: "a".to_owned(),
                    dtype: "Int64".to_owned(),
                },
                NamedDtypeView {
                    name: "b".to_owned(),
                    dtype: "String".to_owned(),
                },
            ],
            changes: vec![
                ColumnChangeView {
                    name: "a".to_owned(),
                    change: change_view(Change::Replaced),
                },
                ColumnChangeView {
                    name: "b".to_owned(),
                    change: change_view(Change::Added),
                },
            ],
        },
        count: CountView::Counted {
            received: 9,
            kept: 6,
            first: vec![ColumnValuesView {
                name: "b".to_owned(),
                values: ValuesView {
                    shown: vec![Some("x".to_owned()), None],
                    more: 4,
                },
            }],
        },
        expressions: vec![ExpressionDtypesView {
            location: location(path.clone()),
            root: ResolutionView::Several {
                dtypes: vec!["Int64".to_owned(), "String".to_owned()],
            },
            methods: vec![ResolutionView::Refused {
                reason: "no".to_owned(),
            }],
        }],
        walk: WalkView {
            expressions: vec![WalkedExpressionView {
                location: location(path.clone()),
                context: Some(context_view(Context::inside(
                    Outer::Filter,
                    Nested::OrderBy,
                ))),
                calls: vec![
                    WalkedCallView {
                        follows: Some(after_view(After::Condition(ConditionState::ChainedWhen))),
                        verdict: Some(VerdictView::Refused {
                            refusal: refusal(RefusalSourceView::Structure),
                        }),
                    },
                    WalkedCallView {
                        follows: Some(after_view(After::Condition(ConditionState::ChainedThen))),
                        verdict: None,
                    },
                ],
                insertion_points: vec![
                    Some(InsertionPointView {
                        context: context_view(Context::step(Outer::Sort)),
                        after: after_view(After::Condition(ConditionState::ChainedThen)),
                        scalar_at_schema_resolution: false,
                    }),
                    None,
                ],
                fields: vec![
                    Some(StructView {
                        dtype: "Struct(x: Int64)".to_owned(),
                        fields: Some(vec![NamedDtypeView {
                            name: "x".to_owned(),
                            dtype: "Int64".to_owned(),
                        }]),
                    }),
                    Some(StructView {
                        dtype: "Struct".to_owned(),
                        fields: None,
                    }),
                ],
                ending: Some(EndingView::NotKnown {
                    because: "the dtype is not known".to_owned(),
                }),
            }],
            refusal: Some(WalkRefusalView {
                location: location(path),
                refusal: refusal(RefusalSourceView::Polars {
                    stage: StageView::EmptyExecution,
                }),
                at_end: true,
                case: Some(column()),
            }),
            not_known: Some("why".to_owned()),
        },
        at_default: vec![
            location(vec![SegmentView::Parameter {
                name: "descending".to_owned(),
            }]),
            location(vec![
                SegmentView::Parameter {
                    name: "named_exprs".to_owned(),
                },
                SegmentView::Value { index: 0 },
                SegmentView::Method { index: 1 },
                SegmentView::Parameter {
                    name: "mapping_strategy".to_owned(),
                },
            ]),
        ],
    };
    let mut failed = refused(
        "failed",
        CauseView::Polars {
            reason: "the reason".to_owned(),
        },
    );
    failed.outcome = OutcomeView::Valid {
        columns: Vec::new(),
        changes: Vec::new(),
    };
    failed.count = CountView::Failed {
        reason: "no rows".to_owned(),
    };
    let mut not_reached = refused(
        "not_reached",
        CauseView::Polars {
            reason: "the reason".to_owned(),
        },
    );
    not_reached.outcome = OutcomeView::Valid {
        columns: Vec::new(),
        changes: Vec::new(),
    };
    not_reached.count = CountView::NotReached {
        failed: "failed".to_owned(),
    };
    let mut rows_stage = refused(
        "rows_stage",
        CauseView::NotAllowed {
            refusal: refusal(RefusalSourceView::Polars {
                stage: StageView::Execution,
            }),
        },
    );
    rows_stage.lazy = false;
    // Polars refused the step at schema resolution, which is a refusal of the step itself.
    let mut at_the_step = refused(
        "at_the_step",
        CauseView::Polars {
            reason: "the reason".to_owned(),
        },
    );
    at_the_step.outcome = OutcomeView::Refused {
        location: LocationView {
            step_index: Some(1),
            step_id: Some("at_the_step".to_owned()),
            path: Vec::new(),
        },
        cause: CauseView::Polars {
            reason: "the reason".to_owned(),
        },
        case: None,
    };
    // A parameter that holds no expression is named, with no dtype.
    let mut parameter = refused(
        "parameter",
        CauseView::UnknownTable {
            name: "nope".to_owned(),
        },
    );
    parameter.outcome = OutcomeView::Refused {
        location: LocationView {
            step_index: Some(1),
            step_id: Some("parameter".to_owned()),
            path: vec![SegmentView::Parameter {
                name: "other".to_owned(),
            }],
        },
        cause: CauseView::UnknownTable {
            name: "nope".to_owned(),
        },
        case: Some(CaseView {
            text: "other".to_owned(),
            dtype: None,
        }),
    };
    let mut ruled = refused(
        "ruled",
        CauseView::NotAllowed {
            refusal: in_parts(RefusalSourceView::Rule {
                rule: Rule::ElementOnlyInPivotAggregate.name(),
            }),
        },
    );
    if let OutcomeView::Refused { case, .. } = &mut ruled.outcome {
        *case = Some(column());
    }
    RunView {
        source: Vec::new(),
        steps: vec![
            variants,
            refused(
                "unknown_table",
                CauseView::UnknownTable {
                    name: "nope".to_owned(),
                },
            ),
            refused(
                "unknown_input",
                CauseView::UnknownInput {
                    name: "none".to_owned(),
                },
            ),
            refused(
                "build",
                CauseView::Build {
                    reason: "a parameter is missing".to_owned(),
                },
            ),
            refused(
                "rule",
                CauseView::NotAllowed {
                    refusal: refusal(RefusalSourceView::Rule {
                        rule: Rule::ElementOnlyInPivotAggregate.name(),
                    }),
                },
            ),
            rows_stage,
            // Polars refuses a step that the tables allow: a step the tables refuse is not run.
            refused(
                "polars",
                CauseView::Polars {
                    reason: "the reason".to_owned(),
                },
            ),
            failed,
            not_reached,
            at_the_step,
            parameter,
            ruled,
        ],
    }
}
