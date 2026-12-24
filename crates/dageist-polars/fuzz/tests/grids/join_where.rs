//! The grids of this file hold to Polars the refusal of an alias in a key of `join` and of
//! `join_asof`. Each asks whether the walk and Polars both refuse the step of each cell for the
//! reason the grid names, or neither does.
//!
//! What the grid of the join keys crosses:
//!
//! - every root function and every method of an expression, each as a `left_on`, a `right_on` and
//!   an `on` of `join` and of `join_asof`, and `polars.struct` with a field given by name.
//!
//! It asks schema resolution of an `alias` and of nothing else: a call that adds one is refused by
//! the walk and by Polars, and a call that adds none by neither. A refusal of Polars for another
//! reason sets the cell aside.

use dageist_catalog::Applies;
use dageist_engine_contract::{RefusalSource, Rule};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::doc::{call, column, expression_from, many, named};
use dageist_polars_fuzz::judge::{Case, Connections, Kind, Outcome, Question};
use dageist_polars_fuzz::world::{Column, World};
use serde_json::{Value, json};

/// The words Polars refuses an alias in a join key or in a predicate of `join_where` with.
const NO_ALIAS: &str = "'alias' is not allowed in a join key";

/// The one column the calls are given.
const COLUMN: &str = "Int64";

/// A form of a call: what it follows or takes, given the name of the column.
#[derive(Clone, Default)]
enum Form {
    /// A root function, given what it needs.
    Function(Option<&'static dageist_catalog::Entry>),
    /// A method after the column, given what it needs.
    Method(Option<&'static dageist_catalog::Entry>),
    /// `polars.struct` with a field given by name, which is the column.
    #[default]
    NamedStruct,
}

impl Form {
    /// The expression of the form that reads the column `name`.
    fn expression(&self, column_of: &Column, name: &str) -> Result<Value, String> {
        Ok(match self {
            Self::Function(entry) => expression_from(
                axes::call_of(entry.expect("an entry"), Some(column_of))?,
                vec![],
            ),
            Self::Method(entry) => expression_from(
                call("polars.col", json!({ "name": { "columns": [name] } })),
                vec![axes::call_of(entry.expect("an entry"), Some(column_of))?],
            ),
            Self::NamedStruct => expression_from(
                call(
                    "polars.struct",
                    json!({ "named_exprs": named(vec![("x", column(name))]) }),
                ),
                vec![],
            ),
        })
    }
}

/// Every root function and every method of the catalogue, and a named field of a struct.
fn forms() -> Choices<Form> {
    let of_world = World::get().column(COLUMN).clone();
    let mut axis = Choices::new("call");
    for entry in dageist_catalog::entries() {
        let form = match entry.applies() {
            Applies::Function => Form::Function(Some(entry)),
            Applies::Expression => Form::Method(Some(entry)),
            Applies::Condition => {
                axis = axis.leave_out(
                    entry.id().as_str(),
                    "a part of a conditional, which is no call of its own; the forms of a \
                     predicate hold conditionals by shape",
                );
                continue;
            }
            Applies::Frame | Applies::Grouped => continue,
        };
        axis = axis.with(entry.id().as_str(), form);
    }
    axis.with("polars.struct of a named field", Form::NamedStruct)
        .keep_unless(move |label, form| match label {
            "Expr.over" => {
                Some("a window needs a key, which no needed parameter gives it".to_owned())
            }
            "Expr.str.strptime" => {
                Some("the dtype a needed parameter is given, the column's, is no time".to_owned())
            }
            _ => form.expression(&of_world, &of_world.name).err(),
        })
}

/// The steps that take keys.
fn joins() -> Choices<&'static str> {
    Choices::of(
        "step",
        ["LazyFrame.join", "LazyFrame.join_asof"].map(|entry| (entry, entry)),
    )
}

/// The parameter of the keys that holds the call.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Side {
    #[default]
    Left,
    Right,
    On,
}

fn sides() -> Choices<Side> {
    Choices::of(
        "side",
        [
            ("left_on", Side::Left),
            ("right_on", Side::Right),
            ("on", Side::On),
        ],
    )
}

#[derive(Default)]
struct OfKeys {
    form: Form,
    step: &'static str,
    side: Side,
}

/// Whether the walk refuses for an alias: by its rule, by that of the functions Polars folds into
/// one, or by what the tables record that Polars says.
fn refused_for_an_alias(refusal: &dageist_editor::document::WalkRefusal) -> bool {
    matches!(
        refusal.refusal().source(),
        RefusalSource::Rule(Rule::AliasIsNoJoinKey | Rule::FoldedFunctionIsNoJoinKey)
    ) || refusal.refusal().reason().contains(NO_ALIAS)
}

fn question_of_aliases() -> Question {
    Question {
        walk_counts: refused_for_an_alias,
        polars_counts: |words| words.contains(NO_ALIAS),
        ..Question::any_refusal()
    }
}

fn judged_key(point: &OfKeys) -> Judged<Outcome> {
    let world = World::get();
    let of_world = world.column(COLUMN);
    let name = if point.side == Side::Right {
        of_world.other_name()
    } else {
        of_world.name.clone()
    };
    // `join` takes a list of keys, `join_asof` one.
    let keys = |key: Value| {
        if point.step == "LazyFrame.join" {
            many(vec![key])
        } else {
            key
        }
    };
    let built = point
        .form
        .expression(of_world, &name)
        .and_then(|expression| {
            let mut given = json!({ "other": { "table": "other" } });
            // A key of `on` names a column of both tables, so the second table is the first one.
            let other = match point.side {
                Side::Left => {
                    given["left_on"] = keys(expression);
                    given["right_on"] = keys(column("rn"));
                    world.other().clone()
                }
                Side::Right => {
                    given["left_on"] = keys(column("n"));
                    given["right_on"] = keys(expression);
                    world.other().clone()
                }
                Side::On => {
                    given["on"] = keys(expression);
                    world.of(&[COLUMN])
                }
            };
            Case::of_step(
                point.step,
                given,
                world.of(&[COLUMN]),
                Connections::new().table("other", other),
            )
        });
    question_of_aliases().judge(built)
}

#[test]
fn a_join_key_that_adds_an_alias_is_refused() {
    Grid::<OfKeys>::new("join-keys-of-an-alias")
        .axis(forms(), |point, form| point.form = form.clone())
        .axis(joins(), |point, step| point.step = step)
        .axis(sides(), |point, side| point.side = *side)
        .judge(judged_key)
        .assert_agree(
            &[Known::new(
                Kind::SetAside,
                Pattern::new(),
                "Polars refuses the key for another reason than an alias, which the grids of the \
                 join keys hold",
            )],
            150,
        );
}
