use serde::{Deserialize, Deserializer, Serialize, de::Error as _};

use super::model::{ModelError, Postorder, check_depth, required_option};
use crate::{
    CategoricalPhysical, Categories, DocumentDtype, Dtype, EnumCategories, Field, Schema, TimeUnit,
    TimeZonePolicy,
};

/// A fixed temporal unit used by dtype and operation messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum WireTimeUnit {
    /// Nanoseconds.
    #[serde(rename = "ns")]
    Nanoseconds,
    /// Microseconds.
    #[serde(rename = "us")]
    Microseconds,
    /// Milliseconds.
    #[serde(rename = "ms")]
    Milliseconds,
}

impl<'de> Deserialize<'de> for WireTimeUnit {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let unit = String::deserialize(deserializer)?;
        match unit.as_str() {
            "ns" => Ok(Self::Nanoseconds),
            "us" => Ok(Self::Microseconds),
            "ms" => Ok(Self::Milliseconds),
            _ => Err(D::Error::unknown_variant(&unit, &["ns", "us", "ms"])),
        }
    }
}

impl From<TimeUnit> for WireTimeUnit {
    fn from(unit: TimeUnit) -> Self {
        match unit {
            TimeUnit::Nanoseconds => Self::Nanoseconds,
            TimeUnit::Microseconds => Self::Microseconds,
            TimeUnit::Milliseconds => Self::Milliseconds,
        }
    }
}

impl From<WireTimeUnit> for TimeUnit {
    fn from(unit: WireTimeUnit) -> Self {
        match unit {
            WireTimeUnit::Nanoseconds => Self::Nanoseconds,
            WireTimeUnit::Microseconds => Self::Microseconds,
            WireTimeUnit::Milliseconds => Self::Milliseconds,
        }
    }
}

/// The physical dtype of the codes of a `Categorical`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum WirePhysical {
    UInt8,
    UInt16,
    UInt32,
}

impl From<CategoricalPhysical> for WirePhysical {
    fn from(physical: CategoricalPhysical) -> Self {
        match physical {
            CategoricalPhysical::UInt8 => Self::UInt8,
            CategoricalPhysical::UInt16 => Self::UInt16,
            CategoricalPhysical::UInt32 => Self::UInt32,
        }
    }
}

impl From<WirePhysical> for CategoricalPhysical {
    fn from(physical: WirePhysical) -> Self {
        match physical {
            WirePhysical::UInt8 => Self::UInt8,
            WirePhysical::UInt16 => Self::UInt16,
            WirePhysical::UInt32 => Self::UInt32,
        }
    }
}

/// A runtime dtype in postorder, with children immediately before their parent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireDtype {
    nodes: Vec<DtypeNode>,
}

impl WireDtype {
    /// Encodes a runtime dtype, preserving observed names and field order.
    ///
    /// # Errors
    /// Returns an error if depth or an integer dimension exceeds its wire limit.
    pub fn from_model(dtype: &Dtype) -> Result<Self, ModelError> {
        let mut nodes = Vec::new();
        DtypeNode::encode(dtype, 1, &mut nodes)?;
        Ok(Self { nodes })
    }

    /// Reconstructs the dtype after checking node order, arities, and depth.
    ///
    /// # Errors
    /// Returns an error for malformed nodes or an unrepresentable dimension.
    pub fn into_model(self) -> Result<Dtype, ModelError> {
        let mut stack = Postorder::new("dtype");
        for node in self.nodes {
            stack.node(node.child_count(), |children| node.into_dtype(children))?;
        }
        stack.finish()
    }
}

/// A schema in column order. The receiver rebuilds its name index.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireSchema {
    columns: Vec<WireColumn>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireColumn {
    name: String,
    dtype: WireDtype,
}

impl WireSchema {
    /// Encodes a schema in the order of its columns.
    ///
    /// # Errors
    /// Returns an error if a column's dtype exceeds its wire limits.
    pub fn from_model(schema: &Schema) -> Result<Self, ModelError> {
        let columns = schema
            .columns()
            .iter()
            .map(|column| {
                Ok(WireColumn {
                    name: column.name().to_owned(),
                    dtype: WireDtype::from_model(column.dtype())?,
                })
            })
            .collect::<Result<_, ModelError>>()?;
        Ok(Self { columns })
    }

    /// Reconstructs the ordered columns and checks that each name occurs once.
    ///
    /// # Errors
    /// Returns an error if a dtype is invalid or a column name is repeated.
    pub fn into_model(self) -> Result<Schema, ModelError> {
        let columns = self
            .columns
            .into_iter()
            .map(|column| Ok(Field::new(column.name, column.dtype.into_model()?)))
            .collect::<Result<_, ModelError>>()?;
        Schema::try_from_columns(columns).map_err(ModelError::Schema)
    }
}

/// Canonical authored spelling and the observed timezone-check status.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireDocumentDtype {
    spelling: String,
    unchecked_time_zone: bool,
}

impl WireDocumentDtype {
    /// Encodes the canonical spelling and timezone-check status.
    ///
    /// # Errors
    /// This conversion is infallible for an admitted document dtype.
    #[allow(clippy::unnecessary_wraps)] // The wire model conversion API is consistently fallible.
    pub fn from_model(dtype: &DocumentDtype) -> Result<Self, ModelError> {
        Ok(Self {
            spelling: dtype.to_string(),
            unchecked_time_zone: dtype.has_unchecked_time_zone(),
        })
    }

    /// Reads the spelling under the session policy and verifies the unchecked bit.
    ///
    /// # Errors
    /// Returns an error if the spelling is invalid under the policy or its
    /// timezone-check status differs from the received bit.
    pub fn into_model(self, policy: TimeZonePolicy) -> Result<DocumentDtype, ModelError> {
        let dtype =
            DocumentDtype::parse(&self.spelling, policy).map_err(ModelError::DocumentDtype)?;
        if dtype.has_unchecked_time_zone() != self.unchecked_time_zone {
            return Err(ModelError::invalid(
                "unchecked_time_zone",
                "does not match the timezone check under the session policy",
            ));
        }
        Ok(dtype)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum DtypeNode {
    Int8 {},
    Int16 {},
    Int32 {},
    Int64 {},
    Int128 {},
    #[serde(rename = "uint8")]
    UInt8 {},
    #[serde(rename = "uint16")]
    UInt16 {},
    #[serde(rename = "uint32")]
    UInt32 {},
    #[serde(rename = "uint64")]
    UInt64 {},
    #[serde(rename = "uint128")]
    UInt128 {},
    Float16 {},
    Float32 {},
    Float64 {},
    String {},
    Boolean {},
    Null {},
    Date {},
    Time {},
    Datetime {
        unit: WireTimeUnit,
        #[serde(deserialize_with = "required_option")]
        zone: Option<String>,
    },
    Duration {
        unit: WireTimeUnit,
    },
    Decimal {
        precision: u64,
        scale: u64,
    },
    List {},
    Array {
        width: u64,
    },
    Struct {
        field_names: Vec<String>,
    },
    Unclassified {
        name: String,
        display: String,
    },
    Binary {},
    Categorical {
        name: String,
        namespace: String,
        physical: WirePhysical,
    },
    Enum {
        categories: Vec<String>,
    },
    UnlistedEnum {
        count: u64,
        digest: [u8; 32],
    },
}

impl DtypeNode {
    fn encode(dtype: &Dtype, depth: usize, nodes: &mut Vec<Self>) -> Result<(), ModelError> {
        check_depth(depth)?;
        let node = match dtype {
            Dtype::Int8 => Self::Int8 {},
            Dtype::Int16 => Self::Int16 {},
            Dtype::Int32 => Self::Int32 {},
            Dtype::Int64 => Self::Int64 {},
            Dtype::Int128 => Self::Int128 {},
            Dtype::UInt8 => Self::UInt8 {},
            Dtype::UInt16 => Self::UInt16 {},
            Dtype::UInt32 => Self::UInt32 {},
            Dtype::UInt64 => Self::UInt64 {},
            Dtype::UInt128 => Self::UInt128 {},
            Dtype::Float16 => Self::Float16 {},
            Dtype::Float32 => Self::Float32 {},
            Dtype::Float64 => Self::Float64 {},
            Dtype::String => Self::String {},
            Dtype::Binary => Self::Binary {},
            Dtype::Categorical(categories) => Self::Categorical {
                name: categories.name().to_owned(),
                namespace: categories.namespace().to_owned(),
                physical: categories.physical().into(),
            },
            Dtype::Enum(categories) => match categories.count_and_digest() {
                Some((count, digest)) => Self::UnlistedEnum {
                    count: wire_dimension(count, "count")?,
                    digest,
                },
                None => Self::Enum {
                    categories: categories.listed().unwrap_or_default().to_vec(),
                },
            },
            Dtype::Boolean => Self::Boolean {},
            Dtype::Null => Self::Null {},
            Dtype::Date => Self::Date {},
            Dtype::Time => Self::Time {},
            Dtype::Datetime(unit, zone) => Self::Datetime {
                unit: (*unit).into(),
                zone: zone.clone(),
            },
            Dtype::Duration(unit) => Self::Duration {
                unit: (*unit).into(),
            },
            Dtype::Decimal(precision, scale) => Self::Decimal {
                precision: wire_dimension(*precision, "precision")?,
                scale: wire_dimension(*scale, "scale")?,
            },
            Dtype::List(inner) => {
                Self::encode(inner, depth + 1, nodes)?;
                Self::List {}
            }
            Dtype::Array(inner, width) => {
                Self::encode(inner, depth + 1, nodes)?;
                Self::Array {
                    width: wire_dimension(*width, "width")?,
                }
            }
            Dtype::Struct(fields) => {
                let mut field_names = Vec::with_capacity(fields.len());
                for field in fields {
                    Self::encode(field.dtype(), depth + 1, nodes)?;
                    field_names.push(field.name().to_owned());
                }
                Self::Struct { field_names }
            }
            Dtype::Unclassified { name, display } => Self::Unclassified {
                name: name.clone(),
                display: display.clone(),
            },
        };
        nodes.push(node);
        Ok(())
    }

    fn child_count(&self) -> usize {
        match self {
            Self::List {} | Self::Array { .. } => 1,
            Self::Struct { field_names } => field_names.len(),
            _ => 0,
        }
    }

    fn into_dtype(self, children: Vec<Dtype>) -> Result<Dtype, ModelError> {
        let mut children = children.into_iter();
        let dtype = match self {
            Self::Int8 {} => Dtype::Int8,
            Self::Int16 {} => Dtype::Int16,
            Self::Int32 {} => Dtype::Int32,
            Self::Int64 {} => Dtype::Int64,
            Self::Int128 {} => Dtype::Int128,
            Self::UInt8 {} => Dtype::UInt8,
            Self::UInt16 {} => Dtype::UInt16,
            Self::UInt32 {} => Dtype::UInt32,
            Self::UInt64 {} => Dtype::UInt64,
            Self::UInt128 {} => Dtype::UInt128,
            Self::Float16 {} => Dtype::Float16,
            Self::Float32 {} => Dtype::Float32,
            Self::Float64 {} => Dtype::Float64,
            Self::String {} => Dtype::String,
            Self::Binary {} => Dtype::Binary,
            Self::Categorical {
                name,
                namespace,
                physical,
            } => Dtype::Categorical(Categories::new(name, namespace, physical.into())),
            Self::Enum { categories } => Dtype::Enum(EnumCategories::listed_of(categories)),
            Self::UnlistedEnum { count, digest } => Dtype::Enum(EnumCategories::unlisted(
                model_dimension(count, "count")?,
                digest,
            )),
            Self::Boolean {} => Dtype::Boolean,
            Self::Null {} => Dtype::Null,
            Self::Date {} => Dtype::Date,
            Self::Time {} => Dtype::Time,
            Self::Datetime { unit, zone } => Dtype::Datetime(unit.into(), zone),
            Self::Duration { unit } => Dtype::Duration(unit.into()),
            Self::Decimal { precision, scale } => Dtype::Decimal(
                model_dimension(precision, "precision")?,
                model_dimension(scale, "scale")?,
            ),
            Self::List {} => Dtype::List(inner(&mut children)?),
            Self::Array { width } => {
                Dtype::Array(inner(&mut children)?, model_dimension(width, "width")?)
            }
            Self::Struct { field_names } => Dtype::Struct(
                field_names
                    .into_iter()
                    .zip(children)
                    .map(|(name, dtype)| Field::new(name, dtype))
                    .collect(),
            ),
            Self::Unclassified { name, display } => Dtype::Unclassified { name, display },
        };
        Ok(dtype)
    }
}

fn inner(children: &mut impl Iterator<Item = Dtype>) -> Result<Box<Dtype>, ModelError> {
    children
        .next()
        .map(Box::new)
        .ok_or_else(|| ModelError::shape("dtype", "one inner dtype"))
}

fn wire_dimension(value: usize, field: &'static str) -> Result<u64, ModelError> {
    u64::try_from(value).map_err(|_| ModelError::invalid(field, "does not fit a 64-bit integer"))
}

fn model_dimension(value: u64, field: &'static str) -> Result<usize, ModelError> {
    usize::try_from(value).map_err(|_| ModelError::invalid(field, "does not fit usize"))
}
