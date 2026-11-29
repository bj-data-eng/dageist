//! A bounded preview of rendered column values.

/// How many values of a column or a list are written out.
pub const FIRST_VALUES: usize = 4;

/// The first values of a column or a list, and how many more there are.
///
/// A value is `None` where it is null.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirstValues {
    shown: Vec<Option<String>>,
    more: usize,
}

impl FirstValues {
    /// Holds the rendered values and the number of values that follow them.
    #[must_use]
    pub const fn new(shown: Vec<Option<String>>, more: usize) -> Self {
        Self { shown, more }
    }

    /// The values shown, in order.
    #[must_use]
    pub fn shown(&self) -> &[Option<String>] {
        &self.shown
    }

    /// How many values follow those shown.
    #[must_use]
    pub const fn more(&self) -> usize {
        self.more
    }
}
