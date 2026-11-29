//! Runtime models and editor questions shared by dageist and its execution engines.

#![forbid(unsafe_code)]

mod dtype;
mod error;
mod number;
mod operation;
pub mod polars;
mod request;
mod scalar;
mod timezone;
mod types;
mod values;

pub use dtype::{DocumentDtype, DtypeError, TimeZoneDiagnostic};
pub use error::EngineError;
pub use number::format_float;
pub use operation::{Block, ColumnInfo, FileFormat, TableMetadata};
pub use request::RequestContext;
pub use scalar::{FiniteFloat, LiteralValue, NonFiniteFloat, Scalar, ScalarError, ScalarValue};
pub use timezone::{
    ResolvedTimeZone, TimeZoneError, TimeZonePolicy, resolve_time_zone, time_zone_policy,
};
pub use types::{Dtype, DuplicateField, Field, Schema, TimeUnit};
pub use values::{FIRST_VALUES, FirstValues};
