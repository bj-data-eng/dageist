//! Edits of an expression: the call it begins with, and the methods that follow.
//!
//! The `Location` of an expression is the way from its step to the argument that
//! holds it. The `Location` of a method is that way and one more segment, the
//! method's. Methods are counted from the first after the first call.

use crate::allowed::InsertionPoint;
use dageist_catalog::EntryKind;
use dageist_engine_contract::polars::QuestionContext;

use super::super::error::{CallPosition, Location, Segment};
use super::super::model::{Document, admitted_entry, check_position, checked_expression};
use super::error::{EditError, EditProblem, Thing, Wanted};
use super::path::{Fault, Leaf};
use super::starting::{method_call, root_calls, wrapping_calls};
use super::steps::entry_named;
use dageist_engine_contract::{Expression, Root, Value};

impl Document {
    /// The document with the expression at `expression` made again from
    /// `root`, with the methods it had.
    ///
    /// Picking a column, an input or a hole to begin with is this edit. To
    /// begin with a function, see [`set_root_function`](Self::set_root_function), which
    /// also makes the methods of a `pl.when` expression.
    ///
    /// # Errors
    ///
    /// When the `Location` names no expression, or the model refuses the result:
    /// `root` is a call that cannot stand there, or the methods that stay
    /// do not follow it, as those of a `pl.when` expression follow only `when`.
    pub fn set_root(&self, expression: &Location, root: Root) -> Result<Self, EditError> {
        self.with_expression(expression, expression.path().len(), &|held| {
            checked_expression(root.clone(), held.methods().to_vec()).map_err(Fault::refused)
        })
    }

    /// The document with the expression at `expression` made again to begin
    /// with the function `entry`, with the methods it had after its first call.
    ///
    /// The function is added as the catalogue says: each argument it must be
    /// given that is an expression is a hole, and `polars.when` is also added
    /// with a test, as [`insert_predicate`](Self::insert_predicate) makes one, and is
    /// followed by a `then` and an `otherwise` that are still to be picked.
    /// The methods of a `pl.when` expression the expression had are not kept,
    /// for they follow only the `when` they were made for.
    ///
    /// # Errors
    ///
    /// When the `Location` names no expression, `entry` is not in the catalogue or
    /// is not a function that begins an expression, or the model refuses the
    /// result.
    pub fn set_root_function(&self, expression: &Location, entry: &str) -> Result<Self, EditError> {
        let entry = entry_named(entry, expression)?;
        check_position(CallPosition::Root, entry).map_err(|cause| {
            EditError::new(
                expression.clone().then(Segment::Root),
                EditProblem::Refused(cause),
            )
        })?;
        let (root, methods) = root_calls(entry).map_err(|fault| fault.at(expression))?;
        self.with_expression(expression, expression.path().len(), &|held| {
            let mut all = methods.clone();
            all.extend(
                held.methods()
                    .iter()
                    .filter(|method| matches!(admitted_entry(method).kind(), EntryKind::Expression))
                    .cloned(),
            );
            checked_expression(Root::Call(root.clone()), all).map_err(Fault::refused)
        })
    }

    /// The document with the expression up to and including `location` made the first value of the
    /// function `entry`, which begins the expression instead, and the methods after `location` kept
    /// after the function.
    ///
    /// `location` is a method, which the expression comes to as its last, or the first call of an
    /// expression, which is then the whole expression. The first value is the first the function
    /// takes of an expression, as [`allowed::wrapped_parameter`](crate::allowed::wrapped_parameter)
    /// says: the one item of its list of values, or its first argument, such as the `year` of
    /// `polars.date`. The other expressions the function must be given are added as holes, as
    /// [`set_root_function`](Self::set_root_function) makes them, and `polars.when` also gets the `then` and
    /// `otherwise` it needs, which come before the methods that were kept. What dtype the
    /// function can take there is for the report to say; see
    /// [`allowed::wrap`](crate::allowed::wrap).
    ///
    /// # Errors
    ///
    /// When the `Location` names no method or first call of an expression, `entry` is not in the
    /// catalogue or is not a function that begins an expression, the function takes no expression
    /// to wrap the expression in ([`EditProblem::TakesNoExpression`]), or the model refuses the result:
    /// the expression up to `location` is not a whole expression, as a condition truncated before its
    /// `otherwise` is not.
    pub fn wrap_expression(&self, location: &Location, entry: &str) -> Result<Self, EditError> {
        let (expression, through) = wrapped_through(location)?;
        let entry = entry_named(entry, location)?;
        check_position(CallPosition::Root, entry).map_err(|cause| {
            EditError::new(
                expression.clone().then(Segment::Root),
                EditProblem::Refused(cause),
            )
        })?;
        let kept = through.map_or(0, |at| at + 1);
        self.with_expression(location, expression.path().len(), &|held| {
            if kept > held.methods().len() {
                return Err(Fault::beyond(1, EditProblem::Absent));
            }
            let expression =
                checked_expression(held.root().clone(), held.methods()[..kept].to_vec())
                    .map_err(Fault::refused)?;
            let Some((root, mut methods)) = wrapping_calls(entry, expression)? else {
                return Err(Fault::beyond(
                    1,
                    EditProblem::TakesNoExpression {
                        entry: entry.id().as_str(),
                    },
                ));
            };
            methods.extend(held.methods()[kept..].iter().cloned());
            checked_expression(Root::Call(root), methods).map_err(Fault::refused)
        })
    }

    /// The document with a call of the method `entry` put into the expression
    /// at `expression`, so that it is the `at`th method, counted from the first
    /// after the first call, and the methods from there on follow it. `at` is
    /// the number of methods to add it at the end.
    ///
    /// `insertion_point` is where the offers say the method stands: what it follows and
    /// the context of the expression, as the report gives them for the
    /// position a method would be added at, or `None` where it does not know
    /// them. The method is added with the argument the tables allow there as Polars'
    /// default for its first parameter, when it has one, and a hole for every
    /// other expression it must be given. See
    /// [`allowed::default_argument`](crate::allowed::default_argument).
    ///
    /// # Errors
    ///
    /// When the `Location` names no expression, `entry` is not in the catalogue,
    /// `at` is out of bounds, or the model refuses the result: the call cannot
    /// be a method, or a method of a `pl.when` expression would stand out of
    /// order. An engine failure while checking the default also prevents the
    /// edit.
    pub fn insert_method(
        &self,
        expression: &Location,
        at: usize,
        entry: &str,
        insertion_point: Option<&InsertionPoint>,
        questions: QuestionContext<'_>,
    ) -> Result<Self, EditError> {
        let entry = entry_named(entry, expression)?;
        let call = method_call(entry, insertion_point, None, questions)
            .map_err(|fault| fault.at(expression))?;
        self.with_expression(expression, expression.path().len(), &|held| {
            let mut methods = held.methods().to_vec();
            if at > methods.len() {
                return Err(Fault::here(EditProblem::OutOfBounds {
                    index: at,
                    length: methods.len(),
                }));
            }
            methods.insert(at, call.clone());
            checked_expression(held.root().clone(), methods).map_err(Fault::refused)
        })
    }

    /// The document with the method at `method` made a call of the method `entry`
    /// instead, in the same position of the expression.
    ///
    /// What the method had is kept where the new method takes it: the argument
    /// it had for its first parameter, when that was picked, goes to the new
    /// method's first parameter; the options it had go to the parameters of
    /// the new method of the same name, `Kind` and shape; and what the new method
    /// must be given besides is set as for a method added there. Whether the
    /// new method accepts what it is given is for the report to say.
    /// `insertion_point` is as for [`insert_method`](Self::insert_method).
    ///
    /// # Errors
    ///
    /// When the `Location` names no method, `entry` is not in the catalogue, or the
    /// model refuses the result. An engine failure while checking the default
    /// also prevents the edit.
    pub fn swap_method(
        &self,
        method: &Location,
        entry: &str,
        insertion_point: Option<&InsertionPoint>,
        questions: QuestionContext<'_>,
    ) -> Result<Self, EditError> {
        let (expression, at) = method_of(method)?;
        let entry = entry_named(entry, method)?;
        self.with_expression(method, expression.path().len(), &|held| {
            let old = held
                .methods()
                .get(at)
                .ok_or_else(|| Fault::beyond(1, EditProblem::Absent))?;
            let made = method_call(entry, insertion_point, Some(old), questions)
                .map_err(|fault| fault.shifted(1))?;
            let mut methods = held.methods().to_vec();
            if let Some(slot) = methods.get_mut(at) {
                *slot = made;
            }
            checked_expression(held.root().clone(), methods).map_err(Fault::refused)
        })
    }

    /// The document without the method at `method`.
    ///
    /// # Errors
    ///
    /// When the `Location` names no method, or the model refuses what is left: a
    /// `pl.when` expression that is left without a method it needs.
    pub fn remove_method(&self, method: &Location) -> Result<Self, EditError> {
        let (expression, at) = method_of(method)?;
        self.with_expression(method, expression.path().len(), &|held| {
            if at >= held.methods().len() {
                return Err(Fault::beyond(1, EditProblem::Absent));
            }
            let mut methods = held.methods().to_vec();
            methods.remove(at);
            checked_expression(held.root().clone(), methods).map_err(Fault::refused)
        })
    }

    /// The document with the method at `method` moved to the position `to` among
    /// the methods of its expression, and the methods between moved over by one.
    ///
    /// # Errors
    ///
    /// When the `Location` names no method, `to` is not the position of a method,
    /// or the model refuses the result: a method of a `pl.when` expression
    /// would stand out of order.
    pub fn move_method(&self, method: &Location, to: usize) -> Result<Self, EditError> {
        let (expression, at) = method_of(method)?;
        self.with_expression(method, expression.path().len(), &|held| {
            let len = held.methods().len();
            if at >= len {
                return Err(Fault::beyond(1, EditProblem::Absent));
            }
            if to >= len {
                return Err(Fault::here(EditProblem::OutOfBounds {
                    index: to,
                    length: len,
                }));
            }
            let mut methods = held.methods().to_vec();
            let moved = methods.remove(at);
            methods.insert(to, moved);
            checked_expression(held.root().clone(), methods).map_err(Fault::refused)
        })
    }

    /// The document with the expression made again by `change`, which is at
    /// the first `walk` segments of `location`; an error is for `location`.
    pub(super) fn with_expression(
        &self,
        location: &Location,
        walk: usize,
        change: &dyn Fn(&Expression) -> Result<Expression, Fault>,
    ) -> Result<Self, EditError> {
        self.edited_at(
            location,
            walk,
            &Leaf::Value(&|held| match held {
                Value::Expression(expression) => change(expression).map(Value::Expression),
                other => Err(Fault::here(EditProblem::WrongLocation {
                    needs: Wanted::Expression,
                    found: Thing::of_value(other),
                })),
            }),
        )
    }
}

/// The `Location` of the expression whose first call or method `location` is, and the index of the
/// method, which is `None` for the first call.
fn wrapped_through(location: &Location) -> Result<(Location, Option<usize>), EditError> {
    if let Some((Segment::Root, before)) = location.path().split_last() {
        let mut expression = Location::of_step(
            location.step_index().unwrap_or_default(),
            location.step_id().cloned(),
        );
        for segment in before {
            expression = expression.then(segment.clone());
        }
        return Ok((expression, None));
    }
    let (expression, at) = method_of(location)?;
    Ok((expression, Some(at)))
}

/// The `Location` of the expression a method is of, and the index of the method.
fn method_of(method: &Location) -> Result<(Location, usize), EditError> {
    let wrong = |found| {
        EditError::new(
            method.clone(),
            EditProblem::WrongLocation {
                needs: Wanted::Method,
                found,
            },
        )
    };
    let Some((last, before)) = method.path().split_last() else {
        return Err(wrong(Thing::Step));
    };
    let Segment::Method(at) = last else {
        return Err(wrong(Thing::of_segment(last)));
    };
    let mut expression = Location::of_step(
        method.step_index().unwrap_or_default(),
        method.step_id().cloned(),
    );
    for segment in before {
        expression = expression.then(segment.clone());
    }
    Ok((expression, *at))
}

#[cfg(test)]
mod tests {
    use super::super::super::model::{Step, checked_call, column_expression};
    use crate::allowed::After;
    use dageist_catalog::allowed::{Context, Outer, Representative, ResultLength};
    use dageist_catalog::entry;
    use dageist_engine_contract::RequestContext;
    use dageist_engine_contract::StepId;
    use dageist_test_support::questions::FixtureQuestions;

    use super::*;

    #[test]
    fn cancelled_default_questions_prevent_inserting_or_swapping_a_method() {
        let step = StepId::new("calc").expect("a step name");
        let select = checked_call(
            entry("LazyFrame.select").expect("select"),
            [(
                "exprs",
                Value::List(vec![Value::Expression(
                    column_expression("a").expect("a column expression"),
                )]),
            )],
        )
        .expect("a select call");
        let document = Document::new(vec![
            Step::new(step.clone(), select).expect("a select step"),
        ])
        .expect("a document");
        let expression = Location::of_step(0, Some(step))
            .then(Segment::Parameter("exprs".to_owned()))
            .then(Segment::Item(0));
        let insertion_point = InsertionPoint::new(
            Context::step(Outer::Select),
            After::Value {
                dtype: Representative::Int64,
                result_length: ResultLength::FrameLength,
            },
        );
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        request.cancel();
        let engine = FixtureQuestions::default();
        let questions = QuestionContext::new(&engine, &request);

        let error = document
            .insert_method(
                &expression,
                0,
                "Expr.shift",
                Some(&insertion_point),
                questions,
            )
            .expect_err("choosing the default needs the engine");
        assert!(matches!(
            error.problem(),
            EditProblem::Engine(error) if error.is_cancelled()
        ));

        let existing = document
            .insert_method(
                &expression,
                0,
                "Expr.abs",
                Some(&insertion_point),
                questions,
            )
            .expect("abs takes no default argument");
        let error = existing
            .swap_method(
                &expression.clone().then(Segment::Method(0)),
                "Expr.shift",
                Some(&insertion_point),
                questions,
            )
            .expect_err("the old method has no argument to carry");
        assert!(matches!(
            error.problem(),
            EditProblem::Engine(error) if error.is_cancelled()
        ));

        assert!(
            document
                .insert_method(&expression, 0, "Expr.shift", None, questions)
                .is_ok()
        );
    }
}
