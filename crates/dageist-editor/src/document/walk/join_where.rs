//! What `join_where` asks of its predicates that no context says: they read the columns of both
//! tables, there is one at least, and none selects columns or holds an alias. The predicates stand
//! in the context of `filter`, and the step tells the walk which of the two it is.
//!
//! That a predicate is elementwise is asked of Polars as the engine builds the step, which the walk
//! does not do.

use dageist_catalog::allowed::{Context, ContextPosition, Outer, rule_refusal};
use dageist_catalog::call::{JOIN_WHERE, adds_an_alias, join_where_suffix, selects_columns};
use dageist_catalog::columns_of_both;
use dageist_engine_contract::{Call, EngineError, Field, Refusal, Rule, Schema, Segment, Value};

use super::Walker;
use super::time::is_folded_into_a_literal;

/// The schema of the columns that the predicates of `call` read, where it is a `join_where` of a
/// second table that is known: those of `source`, then those of `other`, as
/// [`columns_of_both`] names them. `None` where two columns take one name.
pub(super) fn columns_of_the_predicates(
    call: &Call,
    source: &Schema,
    other: Option<&Schema>,
) -> Option<Schema> {
    if call.entry_id() != JOIN_WHERE {
        return None;
    }
    let columns = |schema: &Schema| {
        schema
            .iter()
            .map(|field| (field.name().to_owned(), field.dtype().clone()))
            .collect::<Vec<_>>()
    };
    let both = columns_of_both(columns(source), columns(other?), join_where_suffix(call))?;
    Schema::try_from_columns(
        both.into_iter()
            .map(|(name, dtype)| Field::new(name, dtype))
            .collect(),
    )
    .ok()
}

impl Walker<'_> {
    /// Whether the expression being walked is in a predicate of a `join_where`.
    pub(super) fn in_a_predicate_of_join_where(&self) -> bool {
        self.step.entry_id() == JOIN_WHERE
            && matches!(
                self.path.first(),
                Some(Segment::Parameter(parameter)) if parameter == "predicates"
            )
    }

    /// Why `call`, standing in `context`, may not be held there by a rule that knows the step or
    /// the whole of what it gives: a join key holds no alias, and a predicate of `join_where`
    /// selects no columns, holds no alias and no call that Polars folds into one.
    pub(super) fn refused_in_a_join(
        &self,
        call: &Call,
        context: Context,
    ) -> Result<Option<Refusal>, EngineError> {
        // The context of a body over the elements is its own, and a key that holds one holds its
        // calls.
        let held_in = match self.context_positions.first() {
            Some(ContextPosition::Outer(outer)) if self.in_a_body_of_elements() => *outer,
            _ => context.outer(),
        };
        let in_a_key = matches!(held_in, Outer::JoinLeft | Outer::JoinRight);
        let rule = if self.in_a_predicate_of_join_where() {
            if selects_columns(call) {
                Some(Rule::JoinWherePredicateIsNoSelection)
            } else if adds_an_alias(call) {
                Some(Rule::AliasIsNoJoinKey)
            } else if matches!(call.entry_id(), "polars.datetime" | "polars.duration")
                && is_folded_into_a_literal(call, self.questions)?
            {
                Some(Rule::FoldedFunctionIsNoJoinKey)
            } else {
                None
            }
        } else {
            // A field given by name makes a struct with an alias, which the tables, measured with
            // a field given by position, do not say Polars refuses in a join key.
            (in_a_key && adds_an_alias(call)).then_some(Rule::AliasIsNoJoinKey)
        };
        Ok(rule.map(rule_refusal))
    }

    /// Refuses a `join_where` of no predicate, and says where the two tables have no columns for
    /// the predicates to read.
    pub(super) fn join_where_takes_a_predicate(&mut self) {
        if self.step.entry_id() != JOIN_WHERE {
            return;
        }
        let none = match self.step.argument("predicates") {
            None => true,
            Some(Value::List(items)) => items.is_empty(),
            Some(_) => false,
        };
        if none {
            self.refuse(&rule_refusal(Rule::JoinWhereTakesAPredicate), false);
        }
        if self.other.is_some() && self.of_both.is_none() {
            self.blind("two columns of the two tables take one name");
        }
    }
}

#[cfg(test)]
mod tests {
    use dageist_engine_contract::polars::QuestionContext;
    use dageist_engine_contract::{
        Call, Dtype, EngineError, Field, InputFacts, InputLiteral, RefusalSource, RequestContext,
        Root, Rule, Schema, StepId, Value,
    };
    use dageist_test_support::questions::FixtureQuestions;

    use crate::document::model::{Step, checked_call, checked_expression, column_expression};
    use crate::document::walk::Walk;

    /// The second table `other`: an integer `k` and a string `s`.
    struct Other;

    impl InputFacts for Other {
        fn literal(&self, _name: &str) -> Option<InputLiteral<'_>> {
            None
        }

        fn table_schema(&self, name: &str) -> Result<Option<Schema>, EngineError> {
            Ok((name == "other").then(|| schema(&[("k", Dtype::Int64), ("s", Dtype::String)])))
        }
    }

    fn schema(columns: &[(&str, Dtype)]) -> Schema {
        Schema::try_from_columns(
            columns
                .iter()
                .map(|(name, dtype)| Field::new((*name).to_owned(), dtype.clone()))
                .collect(),
        )
        .expect("columns of different names")
    }

    fn call(entry: &str, arguments: Vec<(&str, Value)>) -> Call {
        checked_call(dageist_catalog::entry(entry).expect("an entry"), arguments).expect("a call")
    }

    fn column(name: &str) -> Value {
        Value::Expression(column_expression(name).expect("a column"))
    }

    /// The column `name` followed by the calls `methods`.
    fn column_then(name: &str, methods: Vec<Call>) -> Value {
        let root = column_expression(name).expect("a column").root().clone();
        Value::Expression(checked_expression(root, methods).expect("an expression"))
    }

    fn function(root: Call) -> Value {
        Value::Expression(checked_expression(Root::Call(root), vec![]).expect("an expression"))
    }

    /// The walk of a `join_where` of `other` with `arguments`, of a table of an integer `k`.
    fn walked(arguments: Vec<(&str, Value)>) -> Walk {
        let mut given = vec![("other", Value::Table("other".to_owned()))];
        given.extend(arguments);
        let step = Step::new(
            StepId::new("join").expect("a name"),
            call("LazyFrame.join_where", given),
        )
        .expect("a join step");
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let engine = FixtureQuestions {
            basic_literals: true,
            ..FixtureQuestions::default()
        };
        step.walk(
            0,
            &schema(&[("k", Dtype::Int64)]),
            &Other,
            QuestionContext::new(&engine, &request),
        )
        .expect("the walk")
    }

    fn predicates(predicates: Vec<Value>) -> Walk {
        walked(vec![("predicates", Value::List(predicates))])
    }

    fn rule_of(walk: &Walk) -> Option<Rule> {
        walk.refusal().map(|refusal| {
            let RefusalSource::Rule(rule) = refusal.refusal().source() else {
                panic!("{:?}", refusal.refusal())
            };
            rule
        })
    }

    #[test]
    fn a_predicate_reads_the_columns_of_both_tables_with_the_suffix_of_the_step() {
        let compared =
            |name: &str| column_then("k", vec![call("Expr.eq", vec![("other", column(name))])]);
        // `k` is in both tables, so that of the second one is `k_right`, or `k_x` where the step
        // gives that suffix, and the column `s` of the second keeps its name.
        for (walk, known) in [
            (predicates(vec![compared("k_right")]), true),
            (predicates(vec![compared("k_x")]), false),
            (
                walked(vec![
                    ("predicates", Value::List(vec![compared("k_x")])),
                    ("suffix", Value::String("_x".to_owned())),
                ]),
                true,
            ),
        ] {
            assert_eq!(walk.refusal(), None);
            assert_eq!(walk.not_known().is_none(), known, "{:?}", walk.not_known());
        }
        let string = predicates(vec![column_then(
            "s",
            vec![call("Expr.str.starts_with", vec![("prefix", column("s"))])],
        )]);
        assert_eq!((string.refusal(), string.not_known()), (None, None));
    }

    #[test]
    fn two_columns_that_take_one_name_leave_the_predicates_not_known() {
        let walk = walked(vec![
            ("predicates", Value::List(vec![column("s")])),
            ("suffix", Value::String(String::new())),
        ]);
        assert!(
            walk.not_known()
                .is_some_and(|words| words.contains("take one name")),
            "{:?}",
            walk.not_known()
        );
    }

    #[test]
    fn a_join_where_of_no_predicate_is_refused_at_the_step() {
        for walk in [predicates(vec![]), walked(vec![])] {
            assert_eq!(rule_of(&walk), Some(Rule::JoinWhereTakesAPredicate));
            assert!(
                walk.refusal()
                    .is_some_and(|found| found.location().path().is_empty())
            );
        }
    }

    #[test]
    fn a_predicate_that_selects_columns_or_adds_an_alias_is_refused() {
        let aliased = column_then(
            "s",
            vec![call(
                "Expr.alias",
                vec![("name", Value::String("t".to_owned()))],
            )],
        );
        let first = function(call("polars.first", vec![]));
        let unnested = column_then("k", vec![call("Expr.struct.unnest", vec![])]);
        let literals = function(call(
            "polars.datetime",
            vec![
                (
                    "year",
                    function(call("polars.lit", vec![("value", Value::Integer(2020))])),
                ),
                (
                    "month",
                    function(call("polars.lit", vec![("value", Value::Integer(1))])),
                ),
                (
                    "day",
                    function(call("polars.lit", vec![("value", Value::Integer(1))])),
                ),
            ],
        ));
        for (predicate, rule) in [
            (aliased, Rule::AliasIsNoJoinKey),
            (first, Rule::JoinWherePredicateIsNoSelection),
            (unnested, Rule::JoinWherePredicateIsNoSelection),
            (literals, Rule::FoldedFunctionIsNoJoinKey),
        ] {
            assert_eq!(rule_of(&predicates(vec![predicate])), Some(rule));
        }
    }
}
