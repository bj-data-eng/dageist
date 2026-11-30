//! Wire records for authored literals and resolved, checked scalars.

use serde::{Deserialize, Serialize};

use crate::{LiteralValue, Scalar, ScalarValue};

use super::dtypes::WireDtype;
use super::model::{ModelError, Postorder, check_depth};
use super::numbers::{decode_decimal, decode_hex, encode_hex};

/// An authored literal with exact numeric spelling and finite float bits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WireLiteralValue(Literal);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Literal {
    Integer { value: String },
    Float { value: String },
    String { value: String },
    Boolean { value: bool },
    Null {},
}

impl WireLiteralValue {
    /// Encodes the exact authored literal.
    #[must_use]
    pub fn from_model(value: &LiteralValue) -> Self {
        Self(match value {
            LiteralValue::Integer(value) => Literal::Integer {
                value: value.to_string(),
            },
            LiteralValue::Float(value) => Literal::Float {
                value: encode_hex(&value.to_bits().to_be_bytes()),
            },
            LiteralValue::String(value) => Literal::String {
                value: value.clone(),
            },
            LiteralValue::Boolean(value) => Literal::Boolean { value: *value },
            LiteralValue::Null => Literal::Null {},
        })
    }

    /// Reconstructs the authored literal.
    ///
    /// # Errors
    ///
    /// When a numeric string is noncanonical, out of range, or represents a nonfinite float.
    pub fn into_model(self) -> Result<LiteralValue, ModelError> {
        Ok(match self.0 {
            Literal::Integer { value } => {
                LiteralValue::Integer(decode_decimal("literal.integer", &value)?)
            }
            Literal::Float { value } => {
                let bits = u64::from_be_bytes(decode_hex("literal.float", &value)?);
                LiteralValue::float(f64::from_bits(bits))
                    .map_err(|error| ModelError::invalid("literal.float", error.to_string()))?
            }
            Literal::String { value } => LiteralValue::String(value),
            Literal::Boolean { value } => LiteralValue::Boolean(value),
            Literal::Null {} => LiteralValue::Null,
        })
    }
}

/// A resolved scalar represented by typed nodes with children before their list parent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireScalar {
    nodes: Vec<ScalarNode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ScalarNode {
    dtype: WireDtype,
    value: Payload,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Payload {
    Null {},
    Integer { value: String },
    Unsigned { value: String },
    Float16 { value: String },
    Float32 { value: String },
    Float64 { value: String },
    String { value: String },
    Boolean { value: bool },
    Date { value: String },
    Time { value: String },
    Datetime { value: String },
    Duration { value: String },
    List { children: u64 },
}

impl WireScalar {
    /// Encodes a checked scalar, including the dtype of every value and null.
    ///
    /// # Errors
    ///
    /// When the scalar or a dtype exceeds a wire model bound.
    pub fn from_model(value: &Scalar) -> Result<Self, ModelError> {
        let mut nodes = Vec::new();
        push_scalar(value, 1, &mut nodes)?;
        Ok(Self { nodes })
    }

    /// Reconstructs one scalar while checking its dtype and payload invariants.
    ///
    /// # Errors
    ///
    /// When the node order, child count, depth, numeric spelling, or scalar is invalid.
    pub fn into_model(self) -> Result<Scalar, ModelError> {
        let mut stack = Postorder::new("scalar");
        for ScalarNode { dtype, value } in self.nodes {
            stack.node(value.child_count()?, |children| {
                let dtype = dtype.into_model()?;
                let value = value.into_model(children)?;
                Scalar::new(dtype, value).map_err(ModelError::Scalar)
            })?;
        }
        stack.finish()
    }
}

fn push_scalar(
    value: &Scalar,
    depth: usize,
    nodes: &mut Vec<ScalarNode>,
) -> Result<(), ModelError> {
    check_depth(depth)?;
    let dtype = WireDtype::from_model(value.dtype())?;
    let value = match value.value() {
        ScalarValue::Null => Payload::Null {},
        ScalarValue::Integer(value) => Payload::Integer {
            value: value.to_string(),
        },
        ScalarValue::Unsigned(value) => Payload::Unsigned {
            value: value.to_string(),
        },
        ScalarValue::Float16(bits) => Payload::Float16 {
            value: encode_hex(&bits.to_be_bytes()),
        },
        ScalarValue::Float32(bits) => Payload::Float32 {
            value: encode_hex(&bits.to_be_bytes()),
        },
        ScalarValue::Float64(bits) => Payload::Float64 {
            value: encode_hex(&bits.to_be_bytes()),
        },
        ScalarValue::String(value) => Payload::String {
            value: value.clone(),
        },
        ScalarValue::Boolean(value) => Payload::Boolean { value: *value },
        ScalarValue::Date(value) => Payload::Date {
            value: value.to_string(),
        },
        ScalarValue::Time(value) => Payload::Time {
            value: value.to_string(),
        },
        ScalarValue::Datetime(value) => Payload::Datetime {
            value: value.to_string(),
        },
        ScalarValue::Duration(value) => Payload::Duration {
            value: value.to_string(),
        },
        ScalarValue::List(elements) => {
            let children = u64::try_from(elements.len()).map_err(|_| {
                ModelError::invalid("scalar.list.children", "outside the wire integer range")
            })?;
            for element in elements {
                push_scalar(element, depth + 1, nodes)?;
            }
            Payload::List { children }
        }
    };
    nodes.push(ScalarNode { dtype, value });
    Ok(())
}

impl Payload {
    fn child_count(&self) -> Result<usize, ModelError> {
        match self {
            Self::List { children } => usize::try_from(*children).map_err(|_| {
                ModelError::invalid("scalar.list.children", "outside the platform size range")
            }),
            _ => Ok(0),
        }
    }

    fn into_model(self, children: Vec<Scalar>) -> Result<ScalarValue, ModelError> {
        Ok(match self {
            Self::Null {} => ScalarValue::Null,
            Self::Integer { value } => {
                ScalarValue::Integer(decode_decimal("scalar.integer", &value)?)
            }
            Self::Unsigned { value } => {
                ScalarValue::Unsigned(decode_decimal("scalar.unsigned", &value)?)
            }
            Self::Float16 { value } => {
                ScalarValue::Float16(u16::from_be_bytes(decode_hex("scalar.float16", &value)?))
            }
            Self::Float32 { value } => {
                ScalarValue::Float32(u32::from_be_bytes(decode_hex("scalar.float32", &value)?))
            }
            Self::Float64 { value } => {
                ScalarValue::Float64(u64::from_be_bytes(decode_hex("scalar.float64", &value)?))
            }
            Self::String { value } => ScalarValue::String(value),
            Self::Boolean { value } => ScalarValue::Boolean(value),
            Self::Date { value } => ScalarValue::Date(decode_decimal("scalar.date", &value)?),
            Self::Time { value } => ScalarValue::Time(decode_decimal("scalar.time", &value)?),
            Self::Datetime { value } => {
                ScalarValue::Datetime(decode_decimal("scalar.datetime", &value)?)
            }
            Self::Duration { value } => {
                ScalarValue::Duration(decode_decimal("scalar.duration", &value)?)
            }
            Self::List { .. } => ScalarValue::List(children),
        })
    }
}
