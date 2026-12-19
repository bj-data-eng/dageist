//! Which classes and result lengths an expression can be brought to, and by which methods: the
//! engine's offers taken as a graph. An expression begins with a column of the class of dtype it
//! is for, or with `element` in a pivot, and each method the engine allows after a value of one
//! class and result length and says gives another is an edge to it.

use std::collections::{HashMap, VecDeque};

use dageist_catalog::allowed::{Context, Outer, Representative, ResultLength};
use dageist_catalog::{Applies, ParameterDefault};
use dageist_editor::allowed::After;

use super::grid::{Cell, Grid};

/// What an expression is made of to stand after a value: what it begins with, and the methods that
/// follow, each with what it follows.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Route {
    /// The class of the column the expression begins with, or of the values of the pivot's group.
    pub root: Representative,
    /// The methods, in order, each with what it follows.
    pub methods: Vec<(&'static str, After)>,
}

/// The function that begins an expression in `outer`: `polars.col`, or `polars.element` in a pivot.
pub(super) const fn root_entry(outer: Outer) -> &'static str {
    match outer {
        Outer::PivotAggregate => "polars.element",
        _ => "polars.col",
    }
}

/// The classes and result lengths an expression in `context` can be brought to, by the way the
/// engine's offers lead from its first call, shortest first and, among equals, in the catalogue's
/// order.
pub(super) fn reach(
    grid: &Grid,
    context: Context,
) -> HashMap<(Representative, ResultLength), Route> {
    let at = grid.context_at(context);
    let root = grid.after_at(After::Root);
    let source = grid.entry_at(root_entry(context.outer()));
    // A way is made of the methods that need the least given first, so that a prefix is not made
    // of calls whose arguments are the matter of the expression.
    let mut order: Vec<usize> = (0..grid.entries.len())
        .filter(|number| grid.entries[*number].applies() == Applies::Expression)
        .collect();
    order.sort_by_key(|number| {
        grid.entries[*number]
            .parameters()
            .iter()
            .filter(|parameter| {
                parameter.default() == ParameterDefault::Required || parameter.is_needed()
            })
            .count()
    });
    let mut found: HashMap<(Representative, ResultLength), Route> = HashMap::new();
    let mut queue: VecDeque<(Representative, ResultLength)> = VecDeque::new();
    if matches!(grid.cell(at, root, source), Cell::Allowed { .. }) {
        for class in Representative::ALL {
            found.insert(
                (class, ResultLength::FrameLength),
                Route {
                    root: class,
                    methods: Vec::new(),
                },
            );
            queue.push_back((class, ResultLength::FrameLength));
        }
    }
    while let Some((class, result_length)) = queue.pop_front() {
        let after = After::Value {
            dtype: class,
            result_length,
        };
        let from = grid.after_at(after);
        let plan = found[&(class, result_length)].clone();
        for &number in &order {
            let entry = grid.entries[number];
            let Cell::Allowed {
                class: Some(next),
                result_length: gives,
                ..
            } = grid.cell(at, from, number)
            else {
                continue;
            };
            if found.contains_key(&(next, gives)) {
                continue;
            }
            let mut methods = plan.methods.clone();
            methods.push((entry.id().as_str(), after));
            found.insert(
                (next, gives),
                Route {
                    root: plan.root,
                    methods,
                },
            );
            queue.push_back((next, gives));
        }
    }
    found
}
