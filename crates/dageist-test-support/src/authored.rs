//! Authored editor steps shared by text-form and native integration tests.

use dageist_editor::allowed::Literal;
use dageist_editor::catalog::StepFrame;
use dageist_editor::document::{Document, column_expression, column_root, literal_expression};
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{Location, Segment, Value};

const COLUMNS: [&str; 3] = ["ordered_at", "customer_id", "amount"];

fn frame_columns() -> Vec<String> {
    COLUMNS.map(str::to_owned).to_vec()
}

pub fn added(document: &Document, at: usize, entry: &str) -> Document {
    let columns = frame_columns();
    document
        .add_step(
            at,
            entry,
            &StepFrame {
                schema: None,
                columns: &columns,
                tables: &[],
            },
        )
        .expect("the step is added")
}

/// `lf.with_columns(previous_order=pl.col("ordered_at").shift(1).over(pl.col("customer_id")))`,
/// made as the step editor makes it: the step added, its new column named, its expression
/// started from a column, and each method inserted and given its argument.
pub fn previous_order(questions: QuestionContext<'_>) -> Document {
    let document = added(
        &Document::new(Vec::new()).expect("no steps"),
        0,
        "LazyFrame.with_columns",
    );
    let step = Location::of_step(0, Some(document.steps()[0].id().clone()))
        .then(Segment::Parameter("named_exprs".to_owned()));
    let expression = step.clone().then(Segment::Value(0));
    let document = document
        .set_argument(
            &step.clone().then(Segment::Key(0)),
            Value::Columns(vec!["previous_order".to_owned()]),
        )
        .expect("the column is named")
        .set_root(&expression, column_root("ordered_at").expect("a column"))
        .expect("the root of the expression is a column")
        .insert_method(&expression, 0, "Expr.shift", None, questions)
        .expect("shift is inserted")
        .insert_method(&expression, 1, "Expr.over", None, questions)
        .expect("over is inserted");
    document
        .set_argument(
            &expression
                .clone()
                .then(Segment::Method(0))
                .then(Segment::Parameter("n".to_owned())),
            Value::Expression(literal_expression(&Literal::Integer(1)).expect("a literal")),
        )
        .expect("shift is given its count")
        .set_argument(
            &expression
                .then(Segment::Method(1))
                .then(Segment::Parameter("partition_by".to_owned())),
            Value::List(vec![Value::Expression(
                column_expression("customer_id").expect("a column"),
            )]),
        )
        .expect("over is given its column")
}
