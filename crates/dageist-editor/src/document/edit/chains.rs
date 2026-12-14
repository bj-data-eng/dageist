//! Edits of an expression: what it starts from, and the links that follow.
//!
//! The place of an expression is the way from its step to the argument that
//! holds it. The place of a link is that way and one more segment, the link's.
//! Links are counted from the first after the start.

use crate::allowed::OfferPlace;
use dageist_catalog::EntryKind;
use dageist_engine_contract::polars::QuestionContext;

use super::super::error::{CallPosition, Place, Segment};
use super::super::model::{Document, admitted_entry, check_position, checked_expression};
use super::error::{EditError, EditProblem, Thing, Wanted};
use super::path::{Fault, Leaf};
use super::starting::{link_call, start_calls, wrapping_calls};
use super::steps::entry_named;
use dageist_engine_contract::{Expression, Start, Value};

impl Document {
    /// The document with the expression at `expression` made again from
    /// `start`, with the links it had.
    ///
    /// Picking a field, an input or a hole to start from is this edit. To
    /// start from a function, see [`start_with`](Self::start_with), which
    /// also makes a condition's links.
    ///
    /// # Errors
    ///
    /// When the place names no expression, or the model refuses the result:
    /// the start is a call that cannot stand there, or the links that stay
    /// do not follow it, as those of a condition follow only `when`.
    pub fn set_start(&self, expression: &Place, start: Start) -> Result<Self, EditError> {
        self.with_expression(expression, expression.path().len(), &|held| {
            checked_expression(start.clone(), held.links().to_vec()).map_err(Fault::refused)
        })
    }

    /// The document with the expression at `expression` made again to start
    /// from the function `entry`, with the methods it had after its start.
    ///
    /// The function starts as the catalogue says: each argument it must be
    /// given that is an expression is a hole, and `polars.when` also starts
    /// with a test, as [`insert_test`](Self::insert_test) makes one, and is
    /// followed by a `then` and an `otherwise` that are still to be picked.
    /// The links of a condition the expression had are not kept, for they
    /// follow only the `when` they were made for.
    ///
    /// # Errors
    ///
    /// When the place names no expression, `entry` is not in the catalogue or
    /// is not a function that starts an expression, or the model refuses the
    /// result.
    pub fn start_with(&self, expression: &Place, entry: &str) -> Result<Self, EditError> {
        let entry = entry_named(entry, expression)?;
        check_position(CallPosition::Start, entry).map_err(|cause| {
            EditError::new(
                expression.clone().then(Segment::Start),
                EditProblem::Refused(cause),
            )
        })?;
        let (start, links) = start_calls(entry).map_err(|fault| fault.at(expression))?;
        self.with_expression(expression, expression.path().len(), &|held| {
            let mut all = links.clone();
            all.extend(
                held.links()
                    .iter()
                    .filter(|link| matches!(admitted_entry(link).kind(), EntryKind::Expression))
                    .cloned(),
            );
            checked_expression(Start::Call(start.clone()), all).map_err(Fault::refused)
        })
    }

    /// The document with the chain up to and including `place` made the first value of the
    /// function `entry`, which starts the expression instead, and the links after `place` kept
    /// after the function.
    ///
    /// `place` is a link, which the chain comes to as its last, or the start of an expression,
    /// which is then all the chain there is. The first value is the first the function takes of an
    /// expression, as [`allowed::wrapped_parameter`](crate::allowed::wrapped_parameter) says: the
    /// one item of its list of values, or its first part, such as the `year` of `polars.date`. The
    /// other expressions the function must be given start as holes, as
    /// [`start_with`](Self::start_with) makes them, and `polars.when` also starts with the `then`
    /// and `otherwise` it needs, which come before the links that were kept. What dtype the function
    /// can take there is for the report to say; see [`allowed::wrap`](crate::allowed::wrap).
    ///
    /// # Errors
    ///
    /// When the place names no link or start of an expression, `entry` is not in the catalogue or
    /// is not a function that starts an expression, the function takes no expression to hold the
    /// chain ([`EditProblem::TakesNoChain`]), or the model refuses the result: the chain up to
    /// `place` is not a whole expression, as a condition cut before its `otherwise` is not.
    pub fn wrap_chain(&self, place: &Place, entry: &str) -> Result<Self, EditError> {
        let (expression, through) = wrapped_through(place)?;
        let entry = entry_named(entry, place)?;
        check_position(CallPosition::Start, entry).map_err(|cause| {
            EditError::new(
                expression.clone().then(Segment::Start),
                EditProblem::Refused(cause),
            )
        })?;
        let kept = through.map_or(0, |at| at + 1);
        self.with_expression(place, expression.path().len(), &|held| {
            if kept > held.links().len() {
                return Err(Fault::beyond(1, EditProblem::Nothing));
            }
            let chain = checked_expression(held.start().clone(), held.links()[..kept].to_vec())
                .map_err(Fault::refused)?;
            let Some((start, mut links)) = wrapping_calls(entry, chain)? else {
                return Err(Fault::beyond(
                    1,
                    EditProblem::TakesNoChain {
                        entry: entry.id().as_str(),
                    },
                ));
            };
            links.extend(held.links()[kept..].iter().cloned());
            checked_expression(Start::Call(start), links).map_err(Fault::refused)
        })
    }

    /// The document with a link of the method `entry` put into the expression
    /// at `expression`, so that it is the `at`th link, counted from the first
    /// after the start, and the links from there on follow it. `at` is the
    /// number of links to add it at the end.
    ///
    /// `standing` is where the offers say the link stands: what it follows and
    /// the context of the expression, as the report gives them for the
    /// place a link would be added at, or `None` where it does not know them.
    /// The link starts with the argument the tables allow there as Polars'
    /// default for its first parameter, when it has one, and a hole for every
    /// other expression it must be given. See
    /// [`allowed::default_argument`](crate::allowed::default_argument).
    ///
    /// # Errors
    ///
    /// When the place names no expression, `entry` is not in the catalogue,
    /// `at` is past the end, or the model refuses the result: the call cannot
    /// be a link, or a link of a condition would stand out of order. An
    /// engine failure while checking the default also prevents the edit.
    pub fn insert_link(
        &self,
        expression: &Place,
        at: usize,
        entry: &str,
        standing: Option<&OfferPlace>,
        questions: QuestionContext<'_>,
    ) -> Result<Self, EditError> {
        let entry = entry_named(entry, expression)?;
        let call =
            link_call(entry, standing, None, questions).map_err(|fault| fault.at(expression))?;
        self.with_expression(expression, expression.path().len(), &|held| {
            let mut links = held.links().to_vec();
            if at > links.len() {
                return Err(Fault::here(EditProblem::OutOfRange {
                    index: at,
                    len: links.len(),
                }));
            }
            links.insert(at, call.clone());
            checked_expression(held.start().clone(), links).map_err(Fault::refused)
        })
    }

    /// The document with the link at `link` made a link of the method `entry`
    /// instead, in the same place of the expression.
    ///
    /// What the link had is kept where the new method takes it: the argument
    /// it had for its first parameter, when that was picked, goes to the new
    /// method's first parameter; the options it had go to the parameters of
    /// the new method of the same name, kind and shape; and what the new method
    /// must be given besides starts as a link added there does. Whether the
    /// new method accepts what it is given is for the report to say.
    /// `standing` is as for [`insert_link`](Self::insert_link).
    ///
    /// # Errors
    ///
    /// When the place names no link, `entry` is not in the catalogue, or the
    /// model refuses the result. An engine failure while checking the default
    /// also prevents the edit.
    pub fn swap_link(
        &self,
        link: &Place,
        entry: &str,
        standing: Option<&OfferPlace>,
        questions: QuestionContext<'_>,
    ) -> Result<Self, EditError> {
        let (expression, at) = link_of(link)?;
        let entry = entry_named(entry, link)?;
        self.with_expression(link, expression.path().len(), &|held| {
            let old = held
                .links()
                .get(at)
                .ok_or_else(|| Fault::beyond(1, EditProblem::Nothing))?;
            let made = link_call(entry, standing, Some(old), questions)
                .map_err(|fault| fault.shifted(1))?;
            let mut links = held.links().to_vec();
            if let Some(slot) = links.get_mut(at) {
                *slot = made;
            }
            checked_expression(held.start().clone(), links).map_err(Fault::refused)
        })
    }

    /// The document without the link at `link`.
    ///
    /// # Errors
    ///
    /// When the place names no link, or the model refuses what is left: a
    /// condition that is left without a link it needs.
    pub fn remove_link(&self, link: &Place) -> Result<Self, EditError> {
        let (expression, at) = link_of(link)?;
        self.with_expression(link, expression.path().len(), &|held| {
            if at >= held.links().len() {
                return Err(Fault::beyond(1, EditProblem::Nothing));
            }
            let mut links = held.links().to_vec();
            links.remove(at);
            checked_expression(held.start().clone(), links).map_err(Fault::refused)
        })
    }

    /// The document with the link at `link` moved to the position `to` among
    /// the links of its expression, and the links between moved over by one.
    ///
    /// # Errors
    ///
    /// When the place names no link, `to` is not the position of a link, or
    /// the model refuses the result: a link of a condition would stand out of
    /// order.
    pub fn move_link(&self, link: &Place, to: usize) -> Result<Self, EditError> {
        let (expression, at) = link_of(link)?;
        self.with_expression(link, expression.path().len(), &|held| {
            let len = held.links().len();
            if at >= len {
                return Err(Fault::beyond(1, EditProblem::Nothing));
            }
            if to >= len {
                return Err(Fault::here(EditProblem::OutOfRange { index: to, len }));
            }
            let mut links = held.links().to_vec();
            let moved = links.remove(at);
            links.insert(to, moved);
            checked_expression(held.start().clone(), links).map_err(Fault::refused)
        })
    }

    /// The document with the expression made again by `change`, which is at
    /// the first `walk` segments of `place`; an error is for `place`.
    pub(super) fn with_expression(
        &self,
        place: &Place,
        walk: usize,
        change: &dyn Fn(&Expression) -> Result<Expression, Fault>,
    ) -> Result<Self, EditError> {
        self.edited_at(
            place,
            walk,
            &Leaf::Value(&|held| match held {
                Value::Expression(expression) => change(expression).map(Value::Expression),
                other => Err(Fault::here(EditProblem::WrongPlace {
                    needs: Wanted::Expression,
                    found: Thing::of_value(other),
                })),
            }),
        )
    }
}

/// The place of the expression `place` is the start or a link of, and the link, which is `None`
/// for the start.
fn wrapped_through(place: &Place) -> Result<(Place, Option<usize>), EditError> {
    if let Some((Segment::Start, before)) = place.path().split_last() {
        let mut expression = Place::of_step(
            place.step_index().unwrap_or_default(),
            place.step_id().cloned(),
        );
        for segment in before {
            expression = expression.then(segment.clone());
        }
        return Ok((expression, None));
    }
    let (expression, at) = link_of(place)?;
    Ok((expression, Some(at)))
}

/// The place of the expression a link is of, and where the link is.
fn link_of(link: &Place) -> Result<(Place, usize), EditError> {
    let wrong = |found| {
        EditError::new(
            link.clone(),
            EditProblem::WrongPlace {
                needs: Wanted::Link,
                found,
            },
        )
    };
    let Some((last, before)) = link.path().split_last() else {
        return Err(wrong(Thing::Step));
    };
    let Segment::Link(at) = last else {
        return Err(wrong(Thing::of_segment(last)));
    };
    let mut expression = Place::of_step(
        link.step_index().unwrap_or_default(),
        link.step_id().cloned(),
    );
    for segment in before {
        expression = expression.then(segment.clone());
    }
    Ok((expression, *at))
}

#[cfg(test)]
mod tests {
    use super::super::super::model::{Step, checked_call, field_expression};
    use crate::allowed::After;
    use dageist_catalog::allowed::{Context, Outer, Representative, Shape};
    use dageist_catalog::entry;
    use dageist_engine_contract::RequestContext;
    use dageist_engine_contract::StepId;
    use dageist_test_support::questions::FixtureQuestions;

    use super::*;

    #[test]
    fn cancelled_default_questions_prevent_inserting_or_swapping_a_link() {
        let step = StepId::new("calc").expect("a step name");
        let select = checked_call(
            entry("LazyFrame.select").expect("select"),
            [(
                "exprs",
                Value::Many(vec![Value::Expression(
                    field_expression("a").expect("a column expression"),
                )]),
            )],
        )
        .expect("a select call");
        let document = Document::new(vec![
            Step::new(step.clone(), select).expect("a select step"),
        ])
        .expect("a document");
        let expression = Place::of_step(0, Some(step))
            .then(Segment::Parameter("exprs".to_owned()))
            .then(Segment::Item(0));
        let standing = OfferPlace::new(
            Context::step(Outer::Select),
            After::Value {
                dtype: Representative::Int64,
                shape: Shape::Many,
            },
        );
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        request.cancel();
        let engine = FixtureQuestions::default();
        let questions = QuestionContext::new(&engine, &request);

        let error = document
            .insert_link(&expression, 0, "Expr.shift", Some(&standing), questions)
            .expect_err("choosing the default needs the engine");
        assert!(matches!(
            error.problem(),
            EditProblem::Engine(error) if error.is_cancelled()
        ));

        let existing = document
            .insert_link(&expression, 0, "Expr.abs", Some(&standing), questions)
            .expect("abs takes no default argument");
        let error = existing
            .swap_link(
                &expression.clone().then(Segment::Link(0)),
                "Expr.shift",
                Some(&standing),
                questions,
            )
            .expect_err("the old method has no argument to carry");
        assert!(matches!(
            error.problem(),
            EditProblem::Engine(error) if error.is_cancelled()
        ));

        assert!(
            document
                .insert_link(&expression, 0, "Expr.shift", None, questions)
                .is_ok()
        );
    }
}
