//! Cross-checks the shared condition admission transitions against native builders.

use polars::prelude::{lit, when};

use super::{Argument, Arguments, Build, Conditional, builder};
use dageist_catalog::call::ConditionStage as Stage;
use dageist_catalog::entries;

const STATES: [Stage; 4] = [
    Stage::When,
    Stage::Then,
    Stage::ChainedWhen,
    Stage::ChainedThen,
];

/// A condition in `stage`, made with Polars.
fn condition_in(stage: Stage) -> Conditional {
    let begun = when(lit(true));
    let then = begun.clone().then(lit(1));
    let chained = then.clone().when(lit(true));
    match stage {
        Stage::When => Conditional::When(begun),
        Stage::Then => Conditional::Then(then),
        Stage::ChainedWhen => Conditional::ChainedWhen(chained),
        Stage::ChainedThen => Conditional::ChainedThen(chained.then(lit(2))),
        Stage::Value => unreachable!("an expression is not a condition"),
    }
}

fn stage_of(condition: &Conditional) -> Stage {
    match condition {
        Conditional::When(_) => Stage::When,
        Conditional::Then(_) => Stage::Then,
        Conditional::ChainedWhen(_) => Stage::ChainedWhen,
        Conditional::ChainedThen(_) => Stage::ChainedThen,
    }
}

/// Complete arguments for a method: a value for a `then` and an `otherwise`,
/// a condition for a `when`.
fn arguments_for(entry: &dageist_catalog::Entry) -> Arguments {
    let argument = |name: &str| match name {
        "statement" => Argument::Expression(lit(1)),
        _ => Argument::Many(vec![Argument::Expression(lit(true))]),
    };
    Arguments::for_entry(
        entry,
        entry
            .parameters()
            .iter()
            .filter(|parameter| matches!(parameter.name(), "statement" | "predicates"))
            .map(|parameter| (parameter.name(), argument(parameter.name()))),
    )
    .expect("arguments for the method")
}

#[test]
fn the_table_of_methods_matches_what_the_catalogue_builds() {
    let mut methods = 0;
    for entry in entries() {
        let (Build::ConditionMethod(_) | Build::ConditionEnd(_)) =
            builder(&entry.id()).expect("catalogue entry has a builder")
        else {
            continue;
        };
        methods += 1;
        let id = entry.id().as_str();
        let arguments = arguments_for(entry);
        for state in STATES {
            let built = match builder(&entry.id()).expect("catalogue entry has a builder") {
                Build::ConditionMethod(build) => {
                    build(condition_in(state), &arguments).map(|next| stage_of(&next))
                }
                Build::ConditionEnd(build) => {
                    build(condition_in(state), &arguments).map(|_| Stage::Value)
                }
                _ => unreachable!("only links of a condition are looked at"),
            };
            if let Ok(leaves) = state.after(entry) {
                let left =
                    built.unwrap_or_else(|error| panic!("{id} after {}: {error}", state.name()));
                assert!(
                    left == leaves,
                    "{id} leaves {}, not {}",
                    left.name(),
                    leaves.name()
                );
            } else {
                assert!(built.is_err(), "{id} follows {} too", state.name());
            }
        }
    }
    assert_eq!(methods, 6, "the catalogue's links of a condition");
}
