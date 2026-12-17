//! Checked reconstruction shared by the portable wire values.

use std::{error::Error, fmt};

use crate::{DtypeError, DuplicateColumn, ScalarError, TimeZoneError};

/// A wire representation cannot be admitted to the engine's model.
#[derive(Debug)]
pub enum ModelError {
    /// A block announces more bytes than a block may carry.
    BlockTooLarge {
        /// The announced length in bytes.
        length: u64,
        /// The most bytes a block may carry.
        maximum: u64,
    },
    /// A recursive value exceeds the supported model depth.
    TooDeep {
        /// The maximum number of nested model nodes.
        limit: usize,
    },
    /// A node sequence cannot produce the required model shape.
    Shape {
        /// The model being reconstructed.
        model: &'static str,
        /// The shape the decoder requires at this position.
        expected: &'static str,
    },
    /// A field does not have its canonical value or encoding.
    Invalid {
        /// The field the decoder rejected.
        field: &'static str,
        /// The reason it was rejected.
        detail: String,
    },
    /// An authored dtype violates the document dtype grammar.
    DocumentDtype(DtypeError),
    /// A timezone does not resolve under the agreed policy.
    TimeZone(TimeZoneError),
    /// Ordered schema fields contain a repeated name.
    Schema(DuplicateColumn),
    /// A scalar's dtype and payload do not agree.
    Scalar(ScalarError),
}

impl ModelError {
    pub(crate) const fn shape(model: &'static str, expected: &'static str) -> Self {
        Self::Shape { model, expected }
    }

    pub(crate) fn invalid(field: &'static str, detail: impl Into<String>) -> Self {
        Self::Invalid {
            field,
            detail: detail.into(),
        }
    }
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BlockTooLarge { length, maximum } => write!(
                f,
                "block length: {length} bytes are more than the {maximum} a block may carry"
            ),
            Self::TooDeep { limit } => write!(f, "wire model nesting exceeds {limit}"),
            Self::Shape { model, expected } => write!(f, "{model} expects {expected}"),
            Self::Invalid { field, detail } => write!(f, "{field}: {detail}"),
            Self::DocumentDtype(error) => error.fmt(f),
            Self::TimeZone(error) => error.fmt(f),
            Self::Schema(error) => error.fmt(f),
            Self::Scalar(error) => error.fmt(f),
        }
    }
}

impl Error for ModelError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::DocumentDtype(error) => Some(error),
            Self::TimeZone(error) => Some(error),
            Self::Schema(error) => Some(error),
            Self::Scalar(error) => Some(error),
            _ => None,
        }
    }
}

pub(crate) const MAX_MODEL_DEPTH: usize = 128;

pub(crate) fn check_depth(depth: usize) -> Result<(), ModelError> {
    if depth > MAX_MODEL_DEPTH {
        return Err(ModelError::TooDeep {
            limit: MAX_MODEL_DEPTH,
        });
    }
    Ok(())
}

pub(crate) struct Postorder<T> {
    stack: Vec<(T, usize)>,
    model: &'static str,
}

impl<T> Postorder<T> {
    pub(crate) const fn new(model: &'static str) -> Self {
        Self {
            stack: Vec::new(),
            model,
        }
    }

    fn start(&self, count: usize) -> Result<usize, ModelError> {
        self.stack
            .len()
            .checked_sub(count)
            .ok_or_else(|| ModelError::shape(self.model, "the declared children"))
    }

    pub(crate) fn children(
        &self,
        count: usize,
    ) -> Result<impl ExactSizeIterator<Item = &T>, ModelError> {
        let start = self.start(count)?;
        Ok(self.stack[start..].iter().map(|(value, _)| value))
    }

    pub(crate) fn node(
        &mut self,
        count: usize,
        build: impl FnOnce(Vec<T>) -> Result<T, ModelError>,
    ) -> Result<(), ModelError> {
        let start = self.start(count)?;
        let depth = 1 + self.stack[start..]
            .iter()
            .map(|(_, depth)| *depth)
            .max()
            .unwrap_or(0);
        check_depth(depth)?;
        let children = self.stack.drain(start..).map(|(value, _)| value).collect();
        self.stack.push((build(children)?, depth));
        Ok(())
    }

    pub(crate) fn finish(mut self) -> Result<T, ModelError> {
        let root = self.stack.pop();
        match (root, self.stack.is_empty()) {
            (Some((value, _)), true) => Ok(value),
            _ => Err(ModelError::shape(self.model, "one root")),
        }
    }
}

pub(crate) fn required_option<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    <Option<T> as serde::Deserialize>::deserialize(deserializer)
}
