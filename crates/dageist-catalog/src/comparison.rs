//! The comparisons a test makes of a column and a value.
//!
//! Each is an entry of the catalogue, a method of an expression that takes what
//! the column is compared with as `other`.
//!
//! Python spells each comparison of this list as an operator, such as `==`. `eq_missing` and
//! `ne_missing` are plain method calls, so they are entries beside this list.

/// A comparison of a column with a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Comparison {
    /// Equal to: `Expr.eq`.
    Equal,
    /// Not equal to: `Expr.ne`.
    NotEqual,
    /// Greater than: `Expr.gt`.
    Greater,
    /// At least: `Expr.ge`.
    AtLeast,
    /// Less than: `Expr.lt`.
    Less,
    /// At most: `Expr.le`.
    AtMost,
}

impl Comparison {
    /// Every comparison, in the order they are offered.
    pub const ALL: [Self; 6] = [
        Self::Equal,
        Self::NotEqual,
        Self::Greater,
        Self::AtLeast,
        Self::Less,
        Self::AtMost,
    ];

    /// The identifier of the entry that makes the comparison.
    #[must_use]
    pub const fn entry(self) -> &'static str {
        match self {
            Self::Equal => "Expr.eq",
            Self::NotEqual => "Expr.ne",
            Self::Greater => "Expr.gt",
            Self::AtLeast => "Expr.ge",
            Self::Less => "Expr.lt",
            Self::AtMost => "Expr.le",
        }
    }

    /// The comparison the entry with identifier `id` makes, or `None` where it
    /// makes none.
    #[must_use]
    pub fn of_entry(id: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|comparison| comparison.entry() == id)
    }
}
