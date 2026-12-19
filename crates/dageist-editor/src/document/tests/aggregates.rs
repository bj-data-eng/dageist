//! The walk counts a method as one value by a table of identifiers, for a join's key may hold an
//! aggregation and not beside a column. The tables are the authority on whether a method gives one
//! value: this holds the table of identifiers to them.

use crate::allowed::{After, Chosen, InsertionPoint, offer};
use crate::document::walk::counts::AGGREGATIONS;
use dageist_catalog::allowed::{Context, Outer, Representative, ResultLength};
use dageist_engine_contract::RequestContext;
use dageist_engine_contract::polars::QuestionContext;
use dageist_test_support::questions::FixtureQuestions;

#[test]
fn every_method_the_walk_counts_as_a_scalar_gives_a_scalar_in_the_tables() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let engine = FixtureQuestions::default();
    let questions = QuestionContext::new(&engine, &request);
    // The functions stand at the beginning of an expression, not after a value; the tests of
    // lengths hold what they give.
    for id in AGGREGATIONS.iter().filter(|id| !id.starts_with("polars.")) {
        let id = *id;
        let entry = dageist_catalog::entry(id).expect("the walk names an entry of the catalogue");
        // A `str` method takes a string, and the others take an integer.
        let gives = [Representative::Int64, Representative::String]
            .into_iter()
            .find_map(|dtype| {
                let insertion_point = InsertionPoint::new(
                    Context::step(Outer::Select),
                    After::Value {
                        dtype,
                        result_length: ResultLength::FrameLength,
                    },
                );
                offer(entry, &insertion_point, &Chosen::default(), questions)
                    .expect("aggregate questions answer")
                    .allowance()
                    .map(|allowance| allowance.result_length())
            });
        assert_eq!(gives, Some(ResultLength::Scalar), "{id}");
    }
}

#[test]
fn a_method_that_gives_a_scalar_in_the_tables_is_one_the_walk_counts_so() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let engine = FixtureQuestions::default();
    let questions = QuestionContext::new(&engine, &request);
    // The reverse: every aggregation of the catalogue that gives one value for any receiver is in
    // the walk's table, or a join's key would hold it beside a column. `first`, `last` and the
    // others that the catalogue has are the walk's; a method added without being counted is found
    // here.
    for entry in dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == dageist_catalog::Applies::Expression)
        // The count of what `gather` and `search_sorted` give is their argument's, which is
        // measured with one value; the others that take some of the values give counts,
        // which are not one.
        .filter(|entry| {
            !matches!(
                dageist_catalog::Counting::of(entry, &[]),
                Some(dageist_catalog::Counting::TheArgument(_))
            )
        })
    {
        let id = entry.id().as_str();
        let one_for_every_receiver = [Representative::Int64, Representative::String]
            .into_iter()
            .all(|dtype| {
                let insertion_point = InsertionPoint::new(
                    Context::step(Outer::Select),
                    After::Value {
                        dtype,
                        result_length: ResultLength::FrameLength,
                    },
                );
                offer(entry, &insertion_point, &Chosen::default(), questions)
                    .expect("aggregate questions answer")
                    .allowance()
                    .is_some_and(|allowance| allowance.result_length() == ResultLength::Scalar)
            });
        if one_for_every_receiver {
            assert!(
                AGGREGATIONS.contains(&id),
                "{id} gives one value, and the walk does not count it so"
            );
        }
    }
}
