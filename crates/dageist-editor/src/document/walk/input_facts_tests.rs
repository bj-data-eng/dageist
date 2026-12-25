use std::cell::RefCell;

use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{
    EngineError, InputFacts, InputLiteral, RequestContext, Schema, StepId, Value,
};
use dageist_test_support::questions::FixtureQuestions;

use crate::document::model::{Step, checked_call};

struct FailingTableFacts {
    requested: RefCell<Vec<String>>,
}

impl InputFacts for FailingTableFacts {
    fn literal(&self, _name: &str) -> Option<InputLiteral<'_>> {
        None
    }

    fn table_schema(&self, name: &str) -> Result<Option<Schema>, EngineError> {
        self.requested.borrow_mut().push(name.to_owned());
        Err(EngineError::cancelled("reading the connected table"))
    }
}

#[test]
fn a_walk_asks_only_for_its_named_other_table_and_propagates_engine_failure() {
    let facts = FailingTableFacts {
        requested: RefCell::new(Vec::new()),
    };
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let engine = FixtureQuestions::default();
    let questions = QuestionContext::new(&engine, &request);
    let schema = Schema::default();

    let select = checked_call(
        dageist_catalog::entry("LazyFrame.select").expect("select"),
        [],
    )
    .expect("a select call");
    let step = Step::new(StepId::new("select").expect("a name"), select).expect("a select step");
    step.walk(0, &schema, &facts, questions)
        .expect("select does not ask for another table");
    assert!(facts.requested.borrow().is_empty());

    let join = checked_call(
        dageist_catalog::entry("LazyFrame.join").expect("join"),
        [("other", Value::Table("wanted".to_owned()))],
    )
    .expect("a join call");
    let step = Step::new(StepId::new("join").expect("a name"), join).expect("a join step");
    let error = step
        .walk(0, &schema, &facts, questions)
        .expect_err("the requested table schema needs the engine");
    assert!(error.is_cancelled());
    assert_eq!(facts.requested.replace(Vec::new()), ["wanted"]);

    let update = checked_call(
        dageist_catalog::entry("LazyFrame.update").expect("update"),
        [("other", Value::Table("newer".to_owned()))],
    )
    .expect("an update call");
    let step = Step::new(StepId::new("update").expect("a name"), update).expect("an update step");
    let error = step
        .walk(0, &schema, &facts, questions)
        .expect_err("the requested table schema needs the engine");
    assert!(error.is_cancelled());
    assert_eq!(facts.requested.replace(Vec::new()), ["newer"]);

    let join_where = checked_call(
        dageist_catalog::entry("LazyFrame.join_where").expect("join_where"),
        [("other", Value::Table("paired".to_owned()))],
    )
    .expect("a join_where call");
    let step = Step::new(StepId::new("join_where").expect("a name"), join_where)
        .expect("a join_where step");
    let error = step
        .walk(0, &schema, &facts, questions)
        .expect_err("the requested table schema needs the engine");
    assert!(error.is_cancelled());
    assert_eq!(facts.requested.replace(Vec::new()), ["paired"]);

    let concat = checked_call(
        dageist_catalog::entry("polars.concat").expect("concat"),
        [("items", Value::List(vec![Value::Table("first".to_owned())]))],
    )
    .expect("a concat call");
    let step = Step::new(StepId::new("concat").expect("a name"), concat).expect("a concat step");
    let error = step
        .walk(0, &schema, &facts, questions)
        .expect_err("the requested table schema needs the engine");
    assert!(error.is_cancelled());
    assert_eq!(facts.requested.into_inner(), ["first"]);
}
