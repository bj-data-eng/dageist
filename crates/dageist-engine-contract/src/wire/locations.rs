//! Portable step identities and document paths.

use serde::{Deserialize, Serialize};

use crate::{Location, Segment, StepId};

use super::model::ModelError;

/// An authored step identifier as an exact string.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WireStepId(String);

impl WireStepId {
    /// Copies the identifier to its wire representation.
    #[must_use]
    pub fn from_model(id: &StepId) -> Self {
        Self(id.as_str().to_owned())
    }

    /// Reconstructs an authored step identifier.
    ///
    /// # Errors
    ///
    /// Returns an error when the identifier is empty.
    pub fn into_model(self) -> Result<StepId, ModelError> {
        StepId::new(self.0).map_err(|error| ModelError::invalid("step_id", error.to_string()))
    }
}

/// A relative document location or a location anchored at an indexed step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireLocation {
    #[serde(deserialize_with = "super::model::required_option")]
    step_index: Option<u64>,
    #[serde(deserialize_with = "super::model::required_option")]
    step_id: Option<WireStepId>,
    path: Vec<WireSegment>,
}

impl WireLocation {
    /// Encodes the location and its path in outermost-first order.
    ///
    /// # Errors
    ///
    /// Returns an error if an index cannot be represented on the wire.
    pub fn from_model(location: &Location) -> Result<Self, ModelError> {
        let step_index = location
            .step_index()
            .map(|index| encode_index("step_index", index))
            .transpose()?;
        let step_id = location.step_id().map(WireStepId::from_model);
        let path = location
            .path()
            .iter()
            .map(WireSegment::from_model)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            step_index,
            step_id,
            path,
        })
    }

    /// Reconstructs the location with its relative or indexed anchor.
    ///
    /// # Errors
    ///
    /// Returns an error if an index does not fit the receiving model, the
    /// identifier is empty, or an identifier is supplied without an index.
    pub fn into_model(self) -> Result<Location, ModelError> {
        let base = match (self.step_index, self.step_id) {
            (None, None) => Location::default(),
            (Some(index), id) => Location::of_step(
                decode_index("step_index", index)?,
                id.map(WireStepId::into_model).transpose()?,
            ),
            (None, Some(_)) => {
                return Err(ModelError::invalid("step_id", "requires a step index"));
            }
        };
        let path = self
            .path
            .into_iter()
            .map(WireSegment::into_model)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(base.under_all(path))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum WireSegment {
    Start {},
    Writer {},
    Parameter { name: String },
    Item { index: u64 },
    Key { index: u64 },
    Value { index: u64 },
    Root {},
    Method { index: u64 },
}

impl WireSegment {
    fn from_model(segment: &Segment) -> Result<Self, ModelError> {
        Ok(match segment {
            Segment::Start => Self::Start {},
            Segment::Writer => Self::Writer {},
            Segment::Parameter(name) => Self::Parameter { name: name.clone() },
            Segment::Item(index) => Self::Item {
                index: encode_index("path item index", *index)?,
            },
            Segment::Key(index) => Self::Key {
                index: encode_index("path key index", *index)?,
            },
            Segment::Value(index) => Self::Value {
                index: encode_index("path value index", *index)?,
            },
            Segment::Root => Self::Root {},
            Segment::Method(index) => Self::Method {
                index: encode_index("path method index", *index)?,
            },
        })
    }

    fn into_model(self) -> Result<Segment, ModelError> {
        Ok(match self {
            Self::Start {} => Segment::Start,
            Self::Writer {} => Segment::Writer,
            Self::Parameter { name } => Segment::Parameter(name),
            Self::Item { index } => Segment::Item(decode_index("path item index", index)?),
            Self::Key { index } => Segment::Key(decode_index("path key index", index)?),
            Self::Value { index } => Segment::Value(decode_index("path value index", index)?),
            Self::Root {} => Segment::Root,
            Self::Method { index } => Segment::Method(decode_index("path method index", index)?),
        })
    }
}

fn encode_index(field: &'static str, index: usize) -> Result<u64, ModelError> {
    u64::try_from(index).map_err(|_| ModelError::invalid(field, "index does not fit in u64"))
}

fn decode_index(field: &'static str, index: u64) -> Result<usize, ModelError> {
    usize::try_from(index).map_err(|_| ModelError::invalid(field, "index does not fit in usize"))
}
