//! The case of a refusal: what the refused call was applied to, found in the document at the
//! refusal's location, with its dtype.
//!
//! The case of a method refused in the middle of an expression is the expression before it and the
//! dtype that method follows; of an expression that may not end where it does, the whole
//! expression and its dtype; of a refused root function, which
//! nothing precedes, that function as written, with no dtype. The dtype is the one the step was
//! built with, and for a step that was not built, the class the walk reports there.
//!
//! The case of a column name in a list of column names given as an argument of the step's own
//! call, or of such a list that holds one name, is that name as written and its dtype in the table
//! the step receives: the table of the last step before it that is valid, or the source for the
//! first step. The name is matched to a column of that table by name alone, and a name that table
//! has no column of has no dtype. A list of several column names, a list of column names anywhere
//! else and its items, such as the `name` of a `polars.col` or the column name a pair gives, and
//! any other location that holds no expression, such as an option of a method, are named by their
//! parameter. A location at the step itself, or one the document does not hold, has no case.
//!
//! The case of a refusal the walk found for a column its location does not name is that column,
//! with its dtype in the table the step receives: the column a Cast columns step casts, whether
//! the step casts the columns of its pairs or every column to one dtype.

use dageist_catalog::allowed::{Representative, ResultDtype, dtype_name};
use dageist_editor::allowed::After;
use dageist_editor::document::{Document, Step, StepReport, WalkRefusal};
use dageist_engine_contract::{
    Call, ColumnDescription, Expression, Location, Resolution, Root, Segment, Value,
};
use serde::Serialize;

/// What a refused call was applied to: the text of an expression and its dtype, or the name of a
/// parameter, which has no dtype.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct CaseView {
    pub(crate) text: String,
    pub(crate) dtype: Option<String>,
}

/// What the way to a location has reached.
#[derive(Clone, Copy)]
enum Held<'a> {
    Step(&'a Step),
    Call(&'a Call),
    Value(&'a Value),
    /// The root of an expression that calls no function: a hole or an input.
    NoFunction,
    /// A column name in a list of column names.
    Column(&'a str),
}

/// Where the way to a location last went into an expression: the expression, its location, and
/// whether the way went to its root or to one of its methods.
struct Inside<'a> {
    expression: &'a Expression,
    location: Location,
    method: Option<usize>,
    /// How many segments of the way come before the one that went into it.
    depth: usize,
}

/// What the way to `location` in `document` reaches, the expression it last went into and the last
/// parameter it named; `None` where the document holds no such location.
fn follow<'a>(
    document: &'a Document,
    location: &'a Location,
) -> Option<(Held<'a>, Option<Inside<'a>>, Option<&'a str>)> {
    let index = location.step_index()?;
    let step = document.steps().get(index)?;
    if location.step_id().is_some_and(|id| id != step.id()) {
        return None;
    }
    let given = |call: &'a Call, name: &str| {
        call.arguments()
            .iter()
            .find(|given| given.parameter() == name)
            .map(|given| given.value())
    };
    let mut at = Location::of_step(index, Some(step.id().clone()));
    let mut held = Held::Step(step);
    let mut inside = None;
    let mut parameter = None;
    for (depth, segment) in location.path().iter().enumerate() {
        held = match (held, segment) {
            (Held::Step(step), Segment::Parameter(name)) => {
                parameter = Some(name.as_str());
                Held::Value(given(step.call(), name)?)
            }
            (Held::Step(step), Segment::Method(method)) => Held::Call(step.methods().get(*method)?),
            (Held::Call(call), Segment::Parameter(name)) => {
                parameter = Some(name.as_str());
                Held::Value(given(call, name)?)
            }
            (Held::Value(Value::List(items)), Segment::Item(item)) => {
                Held::Value(items.get(*item)?)
            }
            (Held::Value(Value::Columns(names)), Segment::Item(item)) => {
                Held::Column(names.get(*item)?)
            }
            (Held::Value(Value::Pairs(pairs)), Segment::Key(entry)) => {
                Held::Value(&pairs.get(*entry)?.0)
            }
            (Held::Value(Value::Pairs(pairs)), Segment::Value(entry)) => {
                Held::Value(&pairs.get(*entry)?.1)
            }
            (Held::Value(Value::Expression(expression)), Segment::Root) => {
                inside = Some(Inside {
                    expression,
                    location: at.clone(),
                    method: None,
                    depth,
                });
                match expression.root() {
                    Root::Call(call) => Held::Call(call),
                    Root::Hole | Root::Input(_) => Held::NoFunction,
                }
            }
            (Held::Value(Value::Expression(expression)), Segment::Method(method)) => {
                inside = Some(Inside {
                    expression,
                    location: at.clone(),
                    method: Some(*method),
                    depth,
                });
                Held::Call(expression.methods().get(*method)?)
            }
            _ => return None,
        };
        at = at.then(segment.clone());
    }
    Some((held, inside, parameter))
}

/// The case of a refusal at `location` of the step `step` reports, in `document`, where the step
/// receives a table of the columns `received`: see the module's words. `at_end` is whether the
/// expression there may not end where it does, and not that a call may not stand.
pub(crate) fn case_of(
    document: &Document,
    step: &StepReport,
    received: &[ColumnDescription],
    location: &Location,
    at_end: bool,
) -> Option<CaseView> {
    let (held, inside, parameter) = follow(document, location)?;
    // A column the walk refused the step for, where the location holds no name of it: the column a
    // Cast columns step casts, which one dtype for every column and a pair of several columns
    // do not tell by where they stand.
    if let Some(applied) = step
        .walk()
        .refusal()
        .filter(|found| found.location() == location)
        .and_then(WalkRefusal::column)
    {
        return Some(column(applied, received));
    }
    // An argument of the step's own call, or an item of one, read against the table the step
    // receives; not, say, the `name` of a `polars.col` in an expression read against another table.
    let own = matches!(
        location.path(),
        [Segment::Parameter(_)] | [Segment::Parameter(_), Segment::Item(_)]
    );
    match held {
        Held::Value(Value::Expression(expression)) => return whole(step, expression, location),
        Held::Column(name) if own => return Some(column(name, received)),
        Held::Value(Value::Columns(names)) if own => {
            if let [name] = names.as_slice() {
                return Some(column(name, received));
            }
        }
        _ => {}
    }
    let at_the_call = inside
        .as_ref()
        .is_some_and(|inside| inside.depth + 1 == location.path().len());
    match inside {
        Some(inside) if at_the_call => match inside.method {
            _ if at_end => whole(step, inside.expression, &inside.location),
            None => {
                let root = Expression::from_parts(inside.expression.root().clone(), Vec::new());
                Some(CaseView {
                    text: dageist_text::write_expression(&root, &inside.location).ok()?,
                    dtype: None,
                })
            }
            Some(method) => {
                let before = Expression::from_parts(
                    inside.expression.root().clone(),
                    inside.expression.methods().get(..method)?.to_vec(),
                );
                Some(CaseView {
                    text: dageist_text::write_expression(&before, &inside.location).ok()?,
                    dtype: dtype_after(step, &inside.location, method),
                })
            }
        },
        _ => parameter.map(|name| CaseView {
            text: name.to_owned(),
            dtype: None,
        }),
    }
}

/// The case of the column name `name`, with its dtype where it is a column of `received`.
fn column(name: &str, received: &[ColumnDescription]) -> CaseView {
    CaseView {
        text: name.to_owned(),
        dtype: received
            .iter()
            .find(|column| column.name() == name)
            .map(|column| column.dtype().to_owned()),
    }
}

/// The case of the whole of `expression`, which stands at `location`.
fn whole(step: &StepReport, expression: &Expression, location: &Location) -> Option<CaseView> {
    Some(CaseView {
        text: dageist_text::write_expression(expression, location).ok()?,
        dtype: dtype_after(step, location, expression.methods().len()),
    })
}

/// The dtype of the expression at `location` after its root and its first `methods`
/// methods: the one the step was built with, and otherwise the class the walk reports there, a
/// struct written with its fields where the walk knows them.
fn dtype_after(step: &StepReport, location: &Location, methods: usize) -> Option<String> {
    let built = step
        .expressions()
        .iter()
        .find(|expression| expression.location() == location)
        .and_then(|expression| match methods {
            0 => Some(expression.root()),
            _ => expression.methods().get(methods - 1),
        })
        .and_then(|resolution| match resolution {
            Resolution::Dtype(dtype) => Some(dtype_name(dtype)),
            Resolution::Several(dtypes) => {
                Some(dtypes.iter().map(dtype_name).collect::<Vec<_>>().join(", "))
            }
            Resolution::Unfinished | Resolution::NoContext | Resolution::Refused(_) => None,
        });
    built.or_else(|| {
        let walked = step
            .walk()
            .expressions()
            .iter()
            .find(|expression| expression.location() == location)?;
        match walked.insertion_points().get(methods)?.as_ref()?.after() {
            After::Value {
                dtype: Representative::Struct,
                ..
            } => Some(
                walked
                    .fields()
                    .get(methods)
                    .and_then(Option::as_ref)
                    .map_or_else(
                        || ResultDtype::struct_of_unknown_fields().to_string(),
                        |fields| fields.written(),
                    ),
            ),
            After::Value { dtype, .. } => Some(dtype.name().to_owned()),
            After::Root | After::Condition(_) => None,
        }
    })
}

#[cfg(test)]
mod tests {
    use dageist_editor::document::Report;
    use dageist_engine_contract::{EngineContext, Inputs, RequestContext, StepId, TimeZonePolicy};
    use polars::prelude::{
        Column, DataFrame, IntoLazy, IntoSeries, ListChunked, NamedFrom, Series,
    };
    use serde_json::{Value as Json, json};

    use super::*;
    use crate::report::RunView;

    /// The document whose one step is `step`, written as a document's JSON holds it.
    fn document(step: &Json) -> Document {
        steps(std::slice::from_ref(step))
    }

    /// The document of `steps`, in order, written as a document's JSON holds them.
    fn steps(steps: &[Json]) -> Document {
        let json = json!({ "version": 1, "steps": steps }).to_string();
        Document::read(&json, TimeZonePolicy::Validate).expect("a document")
    }

    /// A step that explodes the columns `names`.
    fn explodes(names: &[&str]) -> Json {
        json!({ "id": "explodes", "call": { "entry": "LazyFrame.explode", "arguments": {
            "columns": { "columns": names }
        } } })
    }

    /// A step that replaces the column `amount` with its square root, a Float64.
    fn roots() -> Json {
        json!({ "id": "roots", "call": { "entry": "LazyFrame.with_columns", "arguments": {
            "named_exprs": { "pairs": [[
                { "columns": ["amount"] },
                column("amount", &[method("Expr.sqrt")])
            ]] }
        } } })
    }

    fn column(name: &str, then: &[Json]) -> Json {
        json!({ "expression": { "root": {
            "entry": "polars.col",
            "arguments": { "name": { "columns": [name] } }
        }, "methods": then } })
    }

    fn method(entry: &str) -> Json {
        json!({ "entry": entry, "arguments": {} })
    }

    /// A step that adds the column `name` as `value`.
    fn adds(name: &str, value: &Json) -> Json {
        json!({ "id": "adds", "call": { "entry": "LazyFrame.with_columns", "arguments": {
            "named_exprs": { "pairs": [[{ "columns": [name] }, value]] }
        } } })
    }

    /// What running `document` reports, on a table of an integer column `amount` and a string
    /// column `name`.
    fn report(document: &Document) -> Report {
        let table = DataFrame::new(
            2,
            vec![
                Column::new("amount".into(), [1_i64, 2]),
                Column::new("name".into(), ["a", "b"]),
            ],
        )
        .expect("columns of one length");
        report_on(document, table)
    }

    /// What running `document` reports, on `table`.
    fn report_on(document: &Document, table: DataFrame) -> Report {
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let engine = crate::test_support::fixture_engine();
        let context = EngineContext::new(engine.as_ref(), &request);
        let frame = engine.frame_from_lazy(table.lazy());
        document
            .run_frame(&Inputs::new(), &frame, context)
            .expect("the document runs")
    }

    /// The case of the refused step of `document`, and of the walk's refusal, as the view
    /// receives them.
    fn cases(document: &Document) -> (Json, Json) {
        cases_of_step(document, 0)
    }

    /// The case of the refused step `index` of `document`, and of the walk's refusal, as the view
    /// receives them.
    fn cases_of_step(document: &Document, index: usize) -> (Json, Json) {
        cases_of_report(document, &report(document), index)
    }

    /// The case of the refused step `index` of `document`, and of the walk's refusal, as the view
    /// receives them, from what running it on a table reported.
    fn cases_of_report(document: &Document, report: &Report, index: usize) -> (Json, Json) {
        let run =
            serde_json::to_value(RunView::of_report(report, document)).expect("a view serializes");
        let step = &run["steps"][index];
        assert_eq!(step["outcome"]["status"], "refused", "{step}");
        (
            step["outcome"]["case"].clone(),
            step["walk"]["refusal"]["case"].clone(),
        )
    }

    fn at(path: Vec<Segment>) -> Location {
        path.into_iter().fold(
            Location::of_step(0, Some(StepId::new("adds").expect("a name"))),
            Location::then,
        )
    }

    /// The columns of the table `report` runs a document on.
    fn source() -> Vec<ColumnDescription> {
        vec![
            ColumnDescription::new("amount".to_owned(), "Int64".to_owned()),
            ColumnDescription::new("name".to_owned(), "String".to_owned()),
        ]
    }

    /// The location of the item `item` of the list of column names the step `explodes` is given.
    fn exploded(index: usize, item: usize) -> Location {
        Location::of_step(index, Some(StepId::new("explodes").expect("a name")))
            .then(Segment::Parameter("columns".to_owned()))
            .then(Segment::Item(item))
    }

    #[test]
    fn a_method_refused_after_others_is_applied_to_the_expression_before_it() {
        // `sum` of a String is refused; what it follows is the column after `str.to_uppercase`.
        let refused = document(&adds(
            "total",
            &column(
                "name",
                &[method("Expr.str.to_uppercase"), method("Expr.sum")],
            ),
        ));
        let expected = json!({ "text": "pl.col(\"name\").str.to_uppercase()", "dtype": "String" });
        assert_eq!(cases(&refused), (expected.clone(), expected));
    }

    #[test]
    fn a_method_refused_after_a_cast_to_binary_is_applied_to_the_cast() {
        let cast = json!({ "entry": "Expr.cast", "arguments": { "dtype": { "dtype": "Binary" } } });
        let refused = document(&adds(
            "total",
            &column("name", &[cast, method("Expr.dt.year")]),
        ));
        let expected = json!({ "text": "pl.col(\"name\").cast(pl.Binary)", "dtype": "Binary" });
        assert_eq!(cases(&refused), (expected.clone(), expected));
    }

    #[test]
    fn a_method_refused_first_is_applied_to_the_function_it_follows() {
        let refused = document(&adds("total", &column("name", &[method("Expr.sum")])));
        let expected = json!({ "text": "pl.col(\"name\")", "dtype": "String" });
        assert_eq!(cases(&refused), (expected.clone(), expected));
    }

    #[test]
    fn a_method_refused_inside_an_argument_is_applied_to_the_expression_it_is_in() {
        // The value given to `fill_null` is an expression of its own, whose `sum` of a String is
        // refused; the case is that inner expression before `sum`, not the outer one.
        let inner = column(
            "name",
            &[method("Expr.str.to_uppercase"), method("Expr.sum")],
        );
        let refused = document(&adds(
            "filled",
            &column(
                "name",
                &[json!({ "entry": "Expr.fill_null", "arguments": { "value": inner } })],
            ),
        ));
        let expected = json!({ "text": "pl.col(\"name\").str.to_uppercase()", "dtype": "String" });
        assert_eq!(cases(&refused), (expected.clone(), expected));
    }

    #[test]
    fn an_expression_that_may_not_end_where_it_does_is_the_case_whole() {
        // A filter's predicate is Boolean; an integer column may not end it.
        let refused = document(&json!({ "id": "adds", "call": {
            "entry": "LazyFrame.filter",
            "arguments": { "predicates": { "list": [column("amount", &[method("Expr.abs")])] } }
        } }));
        let expected = json!({ "text": "pl.col(\"amount\").abs()", "dtype": "Int64" });
        assert_eq!(cases(&refused), (expected.clone(), expected));
    }

    #[test]
    fn a_refused_function_is_the_case_as_written_without_a_dtype() {
        // `pl.element()` stands only in a pivot's aggregate, and nothing comes before it.
        let refused = document(&adds(
            "each",
            &json!({ "expression": { "root": method("polars.element"), "methods": [] } }),
        ));
        let expected = json!({ "text": "pl.element()", "dtype": null });
        assert_eq!(cases(&refused), (expected.clone(), expected));
    }

    #[test]
    fn a_location_that_holds_no_expression_is_named_by_its_parameter() {
        let adding = document(&adds("total", &column("amount", &[])));
        let report = report(&adding);
        let location = at(vec![
            Segment::Parameter("named_exprs".to_owned()),
            Segment::Key(0),
        ]);
        assert_eq!(
            case_of(&adding, &report.steps()[0], &source(), &location, false),
            Some(CaseView {
                text: "named_exprs".to_owned(),
                dtype: None
            })
        );
    }

    #[test]
    fn a_list_of_one_column_name_is_the_case_with_its_dtype_in_the_source() {
        // `explode` takes a list or an array; the first step receives the source's Int64 column.
        let refused = document(&explodes(&["amount"]));
        let expected = json!({ "text": "amount", "dtype": "Int64" });
        assert_eq!(cases(&refused), (expected.clone(), expected));
    }

    #[test]
    fn a_column_name_takes_its_dtype_from_the_table_the_step_before_gives() {
        // The step before replaces the source's Int64 `amount` with a Float64.
        let refused = steps(&[roots(), explodes(&["amount"])]);
        let expected = json!({ "text": "amount", "dtype": "Float64" });
        assert_eq!(cases_of_step(&refused, 1), (expected.clone(), expected));
    }

    #[test]
    fn an_item_of_a_list_of_column_names_is_the_case_with_its_dtype() {
        let refused = steps(&[roots(), explodes(&["name", "amount"])]);
        let report = report(&refused);
        // The table the second step receives, as the first step gives it.
        let received = vec![
            ColumnDescription::new("amount".to_owned(), "Float64".to_owned()),
            ColumnDescription::new("name".to_owned(), "String".to_owned()),
        ];
        let step = &report.steps()[1];
        assert_eq!(
            case_of(&refused, step, &received, &exploded(1, 0), false),
            Some(CaseView {
                text: "name".to_owned(),
                dtype: Some("String".to_owned())
            })
        );
        assert_eq!(
            case_of(&refused, step, &received, &exploded(1, 1), false),
            Some(CaseView {
                text: "amount".to_owned(),
                dtype: Some("Float64".to_owned())
            })
        );
        assert_eq!(
            case_of(&refused, step, &received, &exploded(1, 2), false),
            None
        );
    }

    #[test]
    fn a_column_name_that_is_no_column_of_the_table_received_has_no_dtype() {
        let refused = document(&explodes(&["amount", "missing"]));
        let ran = report(&refused);
        assert_eq!(
            case_of(&refused, &ran.steps()[0], &source(), &exploded(0, 1), false),
            Some(CaseView {
                text: "missing".to_owned(),
                dtype: None
            })
        );
        let missing = document(&explodes(&["missing"]));
        let ran = report(&missing);
        let whole = Location::of_step(0, Some(StepId::new("explodes").expect("a name")))
            .then(Segment::Parameter("columns".to_owned()));
        assert_eq!(
            case_of(&missing, &ran.steps()[0], &source(), &whole, false),
            Some(CaseView {
                text: "missing".to_owned(),
                dtype: None
            })
        );
    }

    #[test]
    fn a_list_of_column_names_that_is_no_argument_of_the_step_is_named_by_its_parameter() {
        // The `name` of a `polars.col` and the column name a pair gives are lists of column names
        // inside the step's arguments, not arguments of the step's own call.
        let adding = document(&adds("total", &column("amount", &[method("Expr.abs")])));
        let report = report(&adding);
        let named = |expression: &str, location: Location| {
            assert_eq!(
                case_of(&adding, &report.steps()[0], &source(), &location, false),
                Some(CaseView {
                    text: expression.to_owned(),
                    dtype: None
                }),
                "{location}"
            );
        };
        let root = vec![
            Segment::Parameter("named_exprs".to_owned()),
            Segment::Value(0),
            Segment::Root,
            Segment::Parameter("name".to_owned()),
        ];
        named("name", at(root.clone()));
        named("name", at([root, vec![Segment::Item(0)]].concat()));
        named(
            "named_exprs",
            at(vec![
                Segment::Parameter("named_exprs".to_owned()),
                Segment::Key(0),
                Segment::Item(0),
            ]),
        );
    }

    #[test]
    fn a_list_of_several_column_names_is_named_by_its_parameter() {
        let refused = document(&explodes(&["amount", "name"]));
        let expected = json!({ "text": "columns", "dtype": null });
        assert_eq!(cases(&refused), (expected.clone(), expected));
    }

    #[test]
    fn the_step_itself_and_a_location_the_document_lacks_have_no_case() {
        let adding = document(&adds("total", &column("amount", &[method("Expr.abs")])));
        let report = report(&adding);
        let step = &report.steps()[0];
        let lacking = [
            at(Vec::new()),
            at(vec![Segment::Parameter("exprs".to_owned())]),
            at(vec![
                Segment::Parameter("named_exprs".to_owned()),
                Segment::Value(0),
                Segment::Method(4),
            ]),
            at(vec![
                Segment::Parameter("named_exprs".to_owned()),
                Segment::Item(0),
            ]),
            Location::of_step(3, None),
            Location::of_step(0, Some(StepId::new("other").expect("a name"))),
        ];
        for location in lacking {
            assert_eq!(
                case_of(&adding, step, &source(), &location, false),
                None,
                "{location}"
            );
        }
    }

    #[test]
    fn a_built_step_gives_the_case_the_dtype_it_was_built_with() {
        // The step is accepted, so the dtypes are Polars' own, not the walk's classes.
        let adding = document(&adds(
            "half",
            &column("amount", &[method("Expr.abs"), method("Expr.sqrt")]),
        ));
        let report = report(&adding);
        let location = at(vec![
            Segment::Parameter("named_exprs".to_owned()),
            Segment::Value(0),
            Segment::Method(1),
        ]);
        assert_eq!(
            case_of(&adding, &report.steps()[0], &source(), &location, false),
            Some(CaseView {
                text: "pl.col(\"amount\").abs()".to_owned(),
                dtype: Some("Int64".to_owned())
            })
        );
        assert_eq!(
            case_of(&adding, &report.steps()[0], &source(), &location, true),
            Some(CaseView {
                text: "pl.col(\"amount\").abs().sqrt()".to_owned(),
                dtype: Some("Float64".to_owned())
            })
        );
    }

    /// A table of an integer column `product_id` and a string column `product`.
    fn products() -> DataFrame {
        DataFrame::new(
            2,
            vec![
                Column::new("product_id".into(), [1_i64, 2]),
                Column::new("product".into(), ["Desk", "Chair"]),
            ],
        )
        .expect("columns of one length")
    }

    /// A table of one column `tags` of lists of integers.
    fn tags() -> DataFrame {
        let lists = ListChunked::from_iter([
            Some(Series::new("".into(), [1_i64, 2])),
            Some(Series::new("".into(), [3_i64])),
        ]);
        DataFrame::new(2, vec![lists.into_series().with_name("tags".into()).into()])
            .expect("a column of two rows")
    }

    /// A step that casts the columns as `dtypes`, written as a document's JSON holds them.
    fn casts(dtypes: &Json) -> Json {
        json!({ "id": "casts", "call": { "entry": "LazyFrame.cast", "arguments": {
            "dtypes": dtypes
        } } })
    }

    /// The case of the refused step of the cast `dtypes` of `products`, and of the walk's refusal.
    fn cast_cases(dtypes: &Json) -> (Json, Json) {
        let refused = document(&casts(dtypes));
        cases_of_report(&refused, &report_on(&refused, products()), 0)
    }

    #[test]
    fn a_cast_of_pairs_refused_for_one_column_is_the_case_with_that_column_and_its_dtype() {
        // `product` is a string, which `Float64` refuses; `product_id` before it is cast.
        let expected = json!({ "text": "product", "dtype": "String" });
        assert_eq!(
            cast_cases(&json!({ "pairs": [
                [{ "columns": ["product_id"] }, { "dtype": "Float64" }],
                [{ "columns": ["product"] }, { "dtype": "Float64" }],
            ] })),
            (expected.clone(), expected)
        );
    }

    #[test]
    fn a_cast_of_a_pair_that_names_two_columns_is_the_case_with_the_second_that_is_refused() {
        // The pair names `product_id` and `product`; the first is cast and the second is a string.
        let expected = json!({ "text": "product", "dtype": "String" });
        assert_eq!(
            cast_cases(&json!({ "pairs": [
                [{ "columns": ["product_id", "product"] }, { "dtype": "Float64" }],
            ] })),
            (expected.clone(), expected)
        );
    }

    #[test]
    fn a_cast_of_a_list_column_is_the_case_with_that_column_and_its_list_dtype() {
        // The tables refuse a `List` of integers cast to a string, as `cannot cast List type`.
        let refused = document(&casts(&json!({ "pairs": [
            [{ "columns": ["tags"] }, { "dtype": "String" }],
        ] })));
        let ran = report_on(&refused, tags());
        let expected = json!({ "text": "tags", "dtype": "List(Int64)" });
        assert_eq!(
            cases_of_report(&refused, &ran, 0),
            (expected.clone(), expected)
        );
    }

    #[test]
    fn a_cast_of_one_dtype_refused_for_one_column_is_the_case_with_that_column_and_its_dtype() {
        // Every column is cast to `Float64`: `product_id` is, and `product` is a string.
        let expected = json!({ "text": "product", "dtype": "String" });
        assert_eq!(
            cast_cases(&json!({ "dtype": "Float64" })),
            (expected.clone(), expected)
        );
    }
}
