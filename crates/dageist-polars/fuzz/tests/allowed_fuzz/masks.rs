//! The subexpression that Polars does not evaluate, and a refusal that it does.
//!
//! The tables refuse a subexpression, and Polars allows the step because it never evaluates
//! the subexpression: the target asks Polars about the subexpression with a probe, and counts the
//! case as refused where Polars does not evaluate it. That is so only with the cause that
//! makes Polars skip the subexpression. The same subexpression without the cause is evaluated, and
//! Polars refuses it for the tables' reason, which is agreement, not a subexpression Polars
//! does not evaluate. Each cause is shown here by a case that has it and one that
//! differs from it in that alone, both run in Polars. A literal in the subexpression hides
//! the cause from a probe, so the subexpression is also shown beside a literal that is the
//! cause instead: the limit for a literal excuses it, and no probe settles it.

use dageist_fuzz::{CaseTarget, OutcomeKind};

use super::case::Case;
use super::limits::Limit;
use super::target::{AllowedTarget, REFUSED_FOR_ANOTHER_REASON, STRICTER_WHERE_UNEVALUATED};

/// `a.cum_sum().len()` of a `Date`, the only item of a `select`: Polars never reads what the length
/// counts.
const LEN_IN_A_SELECT_OF_ONE_VALUES: &str = r#"{"a":"Date","b":"Int64","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.select","arguments":{"exprs":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["a"]}}},"methods":[{"entry":"Expr.cum_sum","arguments":{}},{"entry":"Expr.len","arguments":{}}]}}]}}}}]}"#;

/// The same length beside a column item of the `select`: Polars reads what it counts.
const LEN_BESIDE_A_COLUMN: &str = r#"{"a":"Date","b":"Int64","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.select","arguments":{"exprs":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["a"]}}},"methods":[{"entry":"Expr.cum_sum","arguments":{}},{"entry":"Expr.len","arguments":{}}]}},{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["k"]}}},"methods":[]}}]}}}}]}"#;

/// The same length in `with_columns`.
const LEN_IN_WITH_COLUMNS: &str = r#"{"a":"Date","b":"Int64","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.with_columns","arguments":{"exprs":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["a"]}}},"methods":[{"entry":"Expr.cum_sum","arguments":{}},{"entry":"Expr.len","arguments":{}}]}}]}}}}]}"#;

/// The same length compared in a `filter`.
const LEN_IN_A_FILTER: &str = r#"{"a":"Date","b":"Int64","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.filter","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["a"]}}},"methods":[{"entry":"Expr.cum_sum","arguments":{}},{"entry":"Expr.len","arguments":{}},{"entry":"Expr.gt","arguments":{"other":{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"integer":1},"dtype":{"dtype":"UInt32"}}},"methods":[]}}}}]}}]}}}}]}"#;

/// A sort key that is a scalar, whose condition's predicate (a `Date`) Polars never evaluates: it
/// drops the key.
const SORT_KEY_OF_ONE_VALUE: &str = r#"{"a":"Date","b":"Date","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.sort","arguments":{"by":{"list":[{"expression":{"root":{"entry":"polars.when","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["b"]}}},"methods":[]}}]}}},"methods":[{"entry":"When.then","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["g"]}}},"methods":[]}}}},{"entry":"Expr.min","arguments":{}}]}}]}}}}]}"#;

/// The same condition as the key, not a scalar: Polars evaluates its predicate.
const SORT_KEY_OF_A_CONDITION: &str = r#"{"a":"Date","b":"Date","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.sort","arguments":{"by":{"list":[{"expression":{"root":{"entry":"polars.when","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["b"]}}},"methods":[]}}]}}},"methods":[{"entry":"When.then","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["g"]}}},"methods":[]}}}}]}}]}}}}]}"#;

/// A condition whose two values are one expression, which Polars takes for that expression and
/// drops the predicate of.
const BRANCHES_THAT_ARE_ONE: &str = r#"{"a":"Int64","b":"Int64","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.select","arguments":{"exprs":{"list":[{"expression":{"root":{"entry":"polars.when","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["h"]}}},"methods":[{"entry":"Expr.dt.month_start","arguments":{}},{"entry":"Expr.is_not_null","arguments":{}}]}}]}}},"methods":[{"entry":"When.then","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["f"]}}},"methods":[]}}}},{"entry":"Then.otherwise","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["f"]}}},"methods":[]}}}}]}}]}}}}]}"#;

/// The same condition whose values differ: Polars evaluates the predicate.
const BRANCHES_THAT_DIFFER: &str = r#"{"a":"Int64","b":"Int64","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.select","arguments":{"exprs":{"list":[{"expression":{"root":{"entry":"polars.when","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["h"]}}},"methods":[{"entry":"Expr.dt.month_start","arguments":{}},{"entry":"Expr.is_not_null","arguments":{}}]}}]}}},"methods":[{"entry":"When.then","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["f"]}}},"methods":[]}}}},{"entry":"Then.otherwise","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["g"]}}},"methods":[]}}}}]}}]}}}}]}"#;

/// A condition that the literal `true` decides: Polars drops the predicates after it.
const DECIDED_CONDITION: &str = r#"{"a":"Date","b":"Date","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.select","arguments":{"exprs":{"list":[{"expression":{"root":{"entry":"polars.when","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"boolean":true}}},"methods":[]}}]}}},"methods":[{"entry":"When.then","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["g"]}}},"methods":[]}}}},{"entry":"Then.when","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["h"]}}},"methods":[{"entry":"Expr.dt.month_start","arguments":{}}]}}]}}},{"entry":"ChainedWhen.then","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["g"]}}},"methods":[]}}}},{"entry":"ChainedThen.otherwise","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["g"]}}},"methods":[]}}}}]}}]}}}}]}"#;

/// The same condition where the first predicate is a column: Polars evaluates the predicates after
/// it.
const UNDECIDED_CONDITION: &str = r#"{"a":"Date","b":"Date","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.select","arguments":{"exprs":{"list":[{"expression":{"root":{"entry":"polars.when","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["f"]}}},"methods":[]}}]}}},"methods":[{"entry":"When.then","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["g"]}}},"methods":[]}}}},{"entry":"Then.when","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["h"]}}},"methods":[{"entry":"Expr.dt.month_start","arguments":{}}]}}]}}},{"entry":"ChainedWhen.then","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["g"]}}},"methods":[]}}}},{"entry":"ChainedThen.otherwise","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["g"]}}},"methods":[]}}}}]}}]}}}}]}"#;

/// A predicate inside a predicate of a condition whose last values are one expression.
const PREDICATE_IN_BRANCHES_THAT_ARE_ONE: &str = r#"{"a":"Date","b":"Date","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.with_columns","arguments":{"exprs":{"list":[{"expression":{"root":{"entry":"polars.when","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.when","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["b"]}}},"methods":[]}}]}}},"methods":[{"entry":"When.then","arguments":{"statement":{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"boolean":null}}},"methods":[]}}}},{"entry":"Expr.le","arguments":{"other":{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"integer":1}}},"methods":[]}}}}]}}]}}},"methods":[{"entry":"When.then","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["h"]}}},"methods":[]}}}},{"entry":"Then.when","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["b"]}}},"methods":[{"entry":"Expr.ge","arguments":{"other":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["a"]}}},"methods":[]}}}}]}}]}}},{"entry":"ChainedWhen.then","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["h"]}}},"methods":[]}}}},{"entry":"ChainedThen.otherwise","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["h"]}}},"methods":[]}}}}]}}]}}}}]}"#;

/// The same where the last value differs.
const PREDICATE_IN_BRANCHES_THAT_DIFFER: &str = r#"{"a":"Date","b":"Date","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.with_columns","arguments":{"exprs":{"list":[{"expression":{"root":{"entry":"polars.when","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.when","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["b"]}}},"methods":[]}}]}}},"methods":[{"entry":"When.then","arguments":{"statement":{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"boolean":null}}},"methods":[]}}}},{"entry":"Expr.le","arguments":{"other":{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"integer":1}}},"methods":[]}}}}]}}]}}},"methods":[{"entry":"When.then","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["h"]}}},"methods":[]}}}},{"entry":"Then.when","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["b"]}}},"methods":[{"entry":"Expr.ge","arguments":{"other":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["a"]}}},"methods":[]}}}}]}}]}}},{"entry":"ChainedWhen.then","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["h"]}}},"methods":[]}}}},{"entry":"ChainedThen.otherwise","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["g"]}}},"methods":[]}}}}]}}]}}}}]}"#;

/// A comparison with a null literal of another dtype in a `then` that no row takes (`k > k` is
/// false in each): Polars never evaluates the comparison, and the column of its dtype alone is
/// refused as the tables say.
const LITERAL_IN_A_THEN_NO_ROW_TAKES: &str = r#"{"a":"Date","b":"Date","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.select","arguments":{"exprs":{"list":[{"expression":{"root":{"entry":"polars.when","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["k"]}}},"methods":[{"entry":"Expr.gt","arguments":{"other":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["k"]}}},"methods":[]}}}}]}}]}}},"methods":[{"entry":"When.then","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["f"]}}},"methods":[{"entry":"Expr.lt","arguments":{"other":{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"boolean":null},"dtype":{"dtype":"List(String)"}}},"methods":[]}}}}]}}}}]}}]}}}}]}"#;

/// The same where some rows take it (`f` is true in two): Polars folds the comparison with the null
/// literal and allows it, where a column of its dtype is refused. The literal is why.
const LITERAL_IN_A_THEN_SOME_ROW_TAKES: &str = r#"{"a":"Date","b":"Date","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.select","arguments":{"exprs":{"list":[{"expression":{"root":{"entry":"polars.when","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["f"]}}},"methods":[]}}]}}},"methods":[{"entry":"When.then","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["f"]}}},"methods":[{"entry":"Expr.lt","arguments":{"other":{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"boolean":null},"dtype":{"dtype":"List(String)"}}},"methods":[]}}}}]}}}}]}}]}}}}]}"#;

/// A comparison with a null literal in a sort key that is a scalar (a `max`), which Polars drops.
const LITERAL_IN_A_SORT_KEY_OF_ONE_VALUE: &str = r#"{"a":"Date","b":"Date","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.sort","arguments":{"by":{"list":[{"expression":{"root":{"entry":"polars.when","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["h"]}}},"methods":[{"entry":"Expr.le","arguments":{"other":{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"boolean":null},"dtype":{"dtype":"UInt8"}}},"methods":[]}}}}]}}]}}},"methods":[{"entry":"When.then","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["k"]}}},"methods":[]}}}},{"entry":"Expr.max","arguments":{}}]}}]}}}}]}"#;

/// The same sort key that is not a scalar: Polars evaluates it, and folds the comparison with the
/// null literal, where a column of its dtype is refused. The literal is why.
const LITERAL_IN_A_SORT_KEY_OF_A_CONDITION: &str = r#"{"a":"Date","b":"Date","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.sort","arguments":{"by":{"list":[{"expression":{"root":{"entry":"polars.when","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["h"]}}},"methods":[{"entry":"Expr.le","arguments":{"other":{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"boolean":null},"dtype":{"dtype":"UInt8"}}},"methods":[]}}}}]}}]}}},"methods":[{"entry":"When.then","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["k"]}}},"methods":[]}}}}]}}]}}}}]}"#;

/// A non-Boolean predicate in a sort key that is a scalar (`has_nulls`), which Polars drops: it
/// never evaluates the predicate. On its own, Polars refuses that predicate for the comparison of
/// a string with a float.
const A_SORT_KEY_OF_ONE_VALUE_WITH_A_NON_BOOLEAN_PREDICATE: &str = r#"{"a":"Date","b":"List(Int64)","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.sort","arguments":{"by":{"list":[{"expression":{"root":{"entry":"polars.when","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["g"]}}},"methods":[{"entry":"Expr.ne","arguments":{"other":{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"float":1.5}}},"methods":[]}}}},{"entry":"Expr.truediv","arguments":{"other":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["b"]}}},"methods":[]}}}}]}}]}}},"methods":[{"entry":"When.then","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["b"]}}},"methods":[]}}}},{"entry":"Expr.has_nulls","arguments":{}}]}}]}}}}]}"#;

/// The same condition as the key, not a scalar: Polars evaluates its predicate, and refuses it.
const A_SORT_KEY_WITH_A_NON_BOOLEAN_PREDICATE: &str = r#"{"a":"Date","b":"List(Int64)","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.sort","arguments":{"by":{"list":[{"expression":{"root":{"entry":"polars.when","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["g"]}}},"methods":[{"entry":"Expr.ne","arguments":{"other":{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"float":1.5}}},"methods":[]}}}},{"entry":"Expr.truediv","arguments":{"other":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["b"]}}},"methods":[]}}}}]}}]}}},"methods":[{"entry":"When.then","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["b"]}}},"methods":[]}}}}]}}]}}}}]}"#;

/// The same predicate under `or_(true)`, which Polars folds to `true`: it never evaluates the
/// predicate.
const A_FOLD_BY_OR_TRUE_OVER_A_NON_BOOLEAN_PREDICATE: &str = r#"{"a":"Date","b":"List(Int64)","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.select","arguments":{"exprs":{"list":[{"expression":{"root":{"entry":"polars.when","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["g"]}}},"methods":[{"entry":"Expr.ne","arguments":{"other":{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"float":1.5}}},"methods":[]}}}},{"entry":"Expr.truediv","arguments":{"other":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["b"]}}},"methods":[]}}}}]}}]}}},"methods":[{"entry":"When.then","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["b"]}}},"methods":[]}}}},{"entry":"Expr.has_nulls","arguments":{}},{"entry":"Expr.or_","arguments":{"others":{"list":[{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"boolean":true}}},"methods":[]}}]}}}]}}]}}}}]}"#;

/// The same without the fold: Polars evaluates the predicate, and refuses it.
const NO_FOLD_OVER_A_NON_BOOLEAN_PREDICATE: &str = r#"{"a":"Date","b":"List(Int64)","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.select","arguments":{"exprs":{"list":[{"expression":{"root":{"entry":"polars.when","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["g"]}}},"methods":[{"entry":"Expr.ne","arguments":{"other":{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"float":1.5}}},"methods":[]}}}},{"entry":"Expr.truediv","arguments":{"other":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["b"]}}},"methods":[]}}}}]}}]}}},"methods":[{"entry":"When.then","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["b"]}}},"methods":[]}}}},{"entry":"Expr.has_nulls","arguments":{}}]}}]}}}}]}"#;

/// A pivot's aggregate that holds a non-Boolean predicate (`element().abs()`, an `Int16`) under
/// `or_(true)`, which Polars folds to `true`: it never evaluates the predicate.
const A_PIVOT_AGGREGATE_FOLDED_BY_OR_TRUE: &str = r#"{"a":"Int16","b":"Date","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.pivot","arguments":{"on":{"columns":["h"]},"on_columns":{"table":"on_h"},"values":{"columns":["a"]},"aggregate_function":{"expression":{"root":{"entry":"polars.when","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.element","arguments":{}},"methods":[{"entry":"Expr.abs","arguments":{}}]}}]}}},"methods":[{"entry":"When.then","arguments":{"statement":{"expression":{"root":{"entry":"polars.element","arguments":{}},"methods":[]}}}},{"entry":"Expr.has_nulls","arguments":{}},{"entry":"Expr.or_","arguments":{"others":{"list":[{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"boolean":true}}},"methods":[]}}]}}}]}}}}}]}"#;

/// The same aggregate without the fold: Polars evaluates the predicate for each group, and refuses
/// it as a predicate that is not a `Boolean`.
const A_PIVOT_AGGREGATE_NOT_FOLDED: &str = r#"{"a":"Int16","b":"Date","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.pivot","arguments":{"on":{"columns":["h"]},"on_columns":{"table":"on_h"},"values":{"columns":["a"]},"aggregate_function":{"expression":{"root":{"entry":"polars.when","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.element","arguments":{}},"methods":[{"entry":"Expr.abs","arguments":{}}]}}]}}},"methods":[{"entry":"When.then","arguments":{"statement":{"expression":{"root":{"entry":"polars.element","arguments":{}},"methods":[]}}}},{"entry":"Expr.has_nulls","arguments":{}}]}}}}}]}"#;

/// What the target made of `text`: the kind of outcome, and what it said.
fn outcome_of(text: &'static str) -> (OutcomeKind, String) {
    let case = Case::decode(text.as_bytes()).expect("a case");
    let outcome = std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(move || AllowedTarget::new().evaluate(&case))
        .expect("a thread")
        .join()
        .expect("the case is evaluated")
        .expect("an outcome");
    (
        outcome.kind(),
        outcome.detail().unwrap_or_default().to_owned(),
    )
}

/// The tables refuse a subexpression and Polars allows the step because it skips the subexpression.
fn assert_skipped(text: &'static str) {
    let (kind, said) = outcome_of(text);
    assert_eq!(kind, OutcomeKind::ExpectedRejection, "{text}: {said}");
    assert!(said.starts_with(STRICTER_WHERE_UNEVALUATED), "{said}");
}

/// The tables refuse a subexpression and Polars allows the step because a literal in it is a
/// scalar, which Polars broadcasts and casts as it does not a column of its dtype.
fn assert_excused_by_the_literal(text: &'static str) {
    let (kind, said) = outcome_of(text);
    assert_eq!(kind, OutcomeKind::ExpectedRejection, "{text}: {said}");
    assert_eq!(said, Limit::ALiteral.statement(), "{text}");
}

/// The tables refuse a subexpression and Polars refuses it too, for the same reason.
fn assert_refused_by_polars(text: &'static str) {
    let (kind, said) = outcome_of(text);
    assert_eq!(kind, OutcomeKind::Evaluated, "{text}: {said}");
}

/// The tables refuse a subexpression by a rule and Polars refuses it too, in words that are not the
/// rule's: it evaluates the subexpression, and meets a refusal inside it first.
fn assert_refused_by_polars_for_another_reason(text: &'static str) {
    let (kind, said) = outcome_of(text);
    assert_eq!(kind, OutcomeKind::ExpectedRejection, "{text}: {said}");
    assert!(said.starts_with(REFUSED_FOR_ANOTHER_REASON), "{said}");
}

#[test]
fn a_length_is_not_read_only_in_a_select_whose_items_are_all_scalars() {
    assert_skipped(LEN_IN_A_SELECT_OF_ONE_VALUES);
    for read in [LEN_BESIDE_A_COLUMN, LEN_IN_WITH_COLUMNS, LEN_IN_A_FILTER] {
        assert_refused_by_polars(read);
    }
}

#[test]
fn a_sort_key_that_is_a_scalar_is_dropped_and_one_that_is_not_is_evaluated() {
    assert_skipped(SORT_KEY_OF_ONE_VALUE);
    assert_refused_by_polars(SORT_KEY_OF_A_CONDITION);
}

#[test]
fn a_condition_whose_values_are_one_expression_drops_its_predicate_and_one_that_differs_does_not() {
    assert_skipped(BRANCHES_THAT_ARE_ONE);
    assert_refused_by_polars(BRANCHES_THAT_DIFFER);
    assert_skipped(PREDICATE_IN_BRANCHES_THAT_ARE_ONE);
    assert_refused_by_polars(PREDICATE_IN_BRANCHES_THAT_DIFFER);
}

#[test]
fn a_condition_that_a_literal_decides_drops_the_predicates_after_it_and_one_that_is_not_decided_does_not()
 {
    assert_skipped(DECIDED_CONDITION);
    assert_refused_by_polars(UNDECIDED_CONDITION);
}

#[test]
fn a_literal_is_skipped_where_no_row_takes_its_branch_and_is_the_cause_where_one_does() {
    assert_skipped(LITERAL_IN_A_THEN_NO_ROW_TAKES);
    assert_excused_by_the_literal(LITERAL_IN_A_THEN_SOME_ROW_TAKES);
}

#[test]
fn a_literal_is_skipped_in_a_scalar_sort_key_and_is_the_cause_in_one_that_is_not() {
    assert_skipped(LITERAL_IN_A_SORT_KEY_OF_ONE_VALUE);
    assert_excused_by_the_literal(LITERAL_IN_A_SORT_KEY_OF_A_CONDITION);
}

#[test]
fn a_non_boolean_predicate_is_skipped_in_a_scalar_sort_key_and_evaluated_in_one_that_is_not() {
    assert_skipped(A_SORT_KEY_OF_ONE_VALUE_WITH_A_NON_BOOLEAN_PREDICATE);
    assert_refused_by_polars_for_another_reason(A_SORT_KEY_WITH_A_NON_BOOLEAN_PREDICATE);
}

#[test]
fn a_non_boolean_predicate_is_skipped_under_a_fold_to_true_and_evaluated_without_it() {
    assert_skipped(A_FOLD_BY_OR_TRUE_OVER_A_NON_BOOLEAN_PREDICATE);
    assert_refused_by_polars_for_another_reason(NO_FOLD_OVER_A_NON_BOOLEAN_PREDICATE);
}

#[test]
fn a_non_boolean_predicate_is_skipped_in_a_pivot_aggregate_folded_to_true_and_evaluated_without_it()
{
    assert_skipped(A_PIVOT_AGGREGATE_FOLDED_BY_OR_TRUE);
    assert_refused_by_polars(A_PIVOT_AGGREGATE_NOT_FOLDED);
}
