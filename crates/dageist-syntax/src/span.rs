//! Where a part of the source text stands: a position in it, and the span between two positions.

use std::fmt;

/// A position in the source text, before one of its characters or after the last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Position {
    line: usize,
    column: usize,
    offset: usize,
}

impl Position {
    /// The position at `line` and `column`, both counted from 1, and `offset` bytes into the
    /// source text.
    #[must_use]
    pub const fn new(line: usize, column: usize, offset: usize) -> Self {
        Self {
            line,
            column,
            offset,
        }
    }

    /// The line, counted from 1. A tree made in code, not read, has 0.
    #[must_use]
    pub const fn line(&self) -> usize {
        self.line
    }

    /// The column, counted from 1 in characters, not bytes.
    #[must_use]
    pub const fn column(&self) -> usize {
        self.column
    }

    /// How many bytes of the source text come before the position.
    #[must_use]
    pub const fn offset(&self) -> usize {
        self.offset
    }
}

impl fmt::Display for Position {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "line {}, column {}", self.line, self.column)
    }
}

/// A span of the source text: from `start` up to `end`, the position after its last character.
/// A node made in code, not read, has the default span, at line 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Span {
    start: Position,
    end: Position,
}

impl Span {
    /// The span from `start` up to `end`.
    #[must_use]
    pub const fn new(start: Position, end: Position) -> Self {
        Self { start, end }
    }

    /// The position where the span begins.
    #[must_use]
    pub const fn start(&self) -> Position {
        self.start
    }

    /// The position after the span's last character.
    #[must_use]
    pub const fn end(&self) -> Position {
        self.end
    }

    /// The span from the start of `self` to the end of `other`.
    #[must_use]
    pub const fn to(self, other: Self) -> Self {
        Self {
            start: self.start,
            end: other.end,
        }
    }
}

impl fmt::Display for Span {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.start.line == self.end.line {
            write!(
                formatter,
                "line {}, columns {} to {}",
                self.start.line, self.start.column, self.end.column
            )
        } else {
            write!(formatter, "{} to {}", self.start, self.end)
        }
    }
}
