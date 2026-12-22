//! Where an entry would be added in an expression: the context it is in and what precedes it.

use dageist_catalog::allowed::table::ResultLength;
use dageist_catalog::allowed::{Context, Representative};

/// What an expression has so far, where an entry would follow it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum After {
    /// No call yet: the entry would be the root of an expression.
    Root,
    /// A value of a dtype and of a result length: an expression method follows it.
    Value {
        /// The dtype of the value. It is the dtype of the column an expression with the root
        /// `polars.col` reads. Where the root is `polars.element`, it is the dtype of what a
        /// pivot's group holds.
        dtype: Representative,
        /// The result length of the expression so far: a scalar after an aggregation.
        result_length: ResultLength,
    },
    /// A condition that is not finished: the methods that may follow it.
    Condition(ConditionState),
}

/// How far a condition has come: the call that was last made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConditionState {
    /// After `when`.
    When,
    /// After `when` and `then`.
    Then,
    /// After `then` and a further `when`.
    ChainedWhen,
    /// After a further `when` and its `then`.
    ChainedThen,
}

impl ConditionState {
    /// Every state, in the order a condition comes to them.
    pub const ALL: [Self; 4] = [Self::When, Self::Then, Self::ChainedWhen, Self::ChainedThen];

    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::When => "`when`",
            Self::Then => "`then`",
            Self::ChainedWhen => "a chained `when`",
            Self::ChainedThen => "a chained `then`",
        }
    }

    /// The state an entry that is a method of a condition continues.
    pub(super) fn needed_by(entry: &str) -> Option<Self> {
        Some(match entry {
            "When.then" => Self::When,
            "Then.otherwise" | "Then.when" => Self::Then,
            "ChainedWhen.then" => Self::ChainedWhen,
            "ChainedThen.otherwise" | "ChainedThen.when" => Self::ChainedThen,
            _ => return None,
        })
    }
}

/// Where an entry would be added: in which context, and after what.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InsertionPoint {
    pub(super) context: Context,
    pub(super) after: After,
}

impl InsertionPoint {
    /// The `InsertionPoint` after `after`, in `context`.
    #[must_use]
    pub const fn new(context: Context, after: After) -> Self {
        Self { context, after }
    }

    /// The context the expression is in.
    #[must_use]
    pub const fn context(&self) -> Context {
        self.context
    }

    /// What the expression has so far.
    #[must_use]
    pub const fn after(&self) -> After {
        self.after
    }
}
