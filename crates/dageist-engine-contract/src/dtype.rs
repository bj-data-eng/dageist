//! Polars dtypes as a document spells them.
//!
//! A dtype is written as Python Polars prints it: `Int64`, `String`,
//! `Datetime(time_unit='us', time_zone=None)`, `Duration(time_unit='ms')`,
//! `List(Int64)`. There is one spelling for each dtype, so what is read is
//! what is written back. The dtypes are the integers, the floats, `String`,
//! `Binary`, `Boolean`, `Date`, `Time`, `Null`, `Datetime`, `Duration` and `List` of any
//! of them, nested up to 32 deep.

use super::types::{Dtype, TimeUnit};
use crate::timezone::{ResolvedTimeZone, TimeZonePolicy, resolve_time_zone};
use std::fmt;

/// How many `List` a dtype may nest, as in `List(List(Int64))`, which is two.
/// A string with more is no dtype of the document.
const MAX_LIST_NESTING: usize = 32;

/// A Polars dtype the document can hold.
///
/// Every value reads back, from its spelling, as itself: the dtype is one of those
/// above, and a time zone is written as Polars spells it.
#[derive(Debug, Clone, PartialEq)]
pub struct DocumentDtype {
    dtype: Dtype,
    unchecked_time_zone: bool,
}

/// Why a dtype was refused.
#[derive(Debug)]
pub enum DtypeError {
    /// The string names no dtype of the document.
    Unknown(String),
    /// Polars does not know the time zone.
    TimeZone {
        /// The zone as written.
        zone: String,
        /// Polars' reason.
        source: TimeZoneDiagnostic,
    },
    /// Polars spells the time zone another way.
    ZoneNotCanonical {
        /// The zone as written.
        written: String,
        /// The zone as Polars spells it.
        canonical: String,
    },
    /// A Polars dtype the document cannot hold.
    Unsupported(Dtype),
}

/// The full diagnostic from timezone validation, retained as a document error source.
#[derive(Debug)]
pub struct TimeZoneDiagnostic(String);

impl fmt::Display for TimeZoneDiagnostic {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for TimeZoneDiagnostic {}

impl fmt::Display for DtypeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown(string) => write!(formatter, "{string:?} is not a dtype"),
            Self::TimeZone { zone, source } => {
                write!(formatter, "{zone:?} is not a time zone: {source}")
            }
            Self::ZoneNotCanonical { written, canonical } => write!(
                formatter,
                "the time zone {written:?} is written {canonical:?}"
            ),
            Self::Unsupported(dtype) => write!(formatter, "{dtype} is not a dtype of a document"),
        }
    }
}

impl std::error::Error for DtypeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::TimeZone { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl DocumentDtype {
    /// The dtype `dtype`, whose time zones are read under `policy`.
    ///
    /// # Errors
    ///
    /// When the document cannot hold it, or when it would not read back as
    /// itself under `policy`.
    pub fn new(dtype: Dtype, policy: TimeZonePolicy) -> Result<Self, DtypeError> {
        let Some(written) = string(&dtype, 0) else {
            return Err(DtypeError::Unsupported(dtype));
        };
        let read = Self::parse(&written, policy)?;
        if read.dtype == dtype {
            Ok(read)
        } else {
            Err(DtypeError::Unsupported(dtype))
        }
    }

    /// Each dtype a document can name, for a list that offers them, in the order a list gives
    /// them. One with parameters is as a list sets it when it is picked: `Datetime` and `Duration`
    /// as Python makes them with no argument, and `List` with `String` as its inner dtype, which
    /// is a choice of dageist.
    #[must_use]
    pub fn listed() -> Vec<Self> {
        let mut listed = Vec::with_capacity(SIMPLE.len() + 3);
        for (_, dtype) in &SIMPLE {
            listed.push(dtype.clone());
            // The two that count time stand after the other dtypes of time.
            if *dtype == Dtype::Time {
                listed.push(Dtype::Datetime(TimeUnit::Microseconds, None));
                listed.push(Dtype::Duration(TimeUnit::Microseconds));
            }
        }
        listed.push(Dtype::List(Box::new(Dtype::String)));
        listed
            .into_iter()
            .map(Self::without_unchecked_time_zone)
            .collect()
    }

    /// The structural dtype.
    #[must_use]
    pub const fn as_dtype(&self) -> &Dtype {
        &self.dtype
    }

    /// Whether the time zone, including one inside a list, was accepted by the parse-error bypass.
    #[must_use]
    pub const fn has_unchecked_time_zone(&self) -> bool {
        self.unchecked_time_zone
    }

    /// Reads a dtype from its spelling, with the time zones of `policy`: under
    /// validation a zone the pinned database does not know is refused, and under
    /// the bypass it is kept and marked unchecked.
    ///
    /// # Errors
    ///
    /// When the string is no dtype of the document, or names a time zone that is
    /// refused under `policy` or is not spelled as Polars spells it.
    pub fn parse(written: &str, policy: TimeZonePolicy) -> Result<Self, DtypeError> {
        parse(written, 0, policy)
    }

    /// The structural dtype, by value.
    #[must_use]
    pub fn into_dtype(self) -> Dtype {
        self.dtype
    }

    const fn without_unchecked_time_zone(dtype: Dtype) -> Self {
        Self {
            dtype,
            unchecked_time_zone: false,
        }
    }
}

impl fmt::Display for DocumentDtype {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // `new` and `parse` only make dtypes that have a spelling.
        formatter.write_str(&string(&self.dtype, 0).unwrap_or_default())
    }
}

/// The dtypes with no parameters, each with its name, in the order a list of
/// them is given. Reading a name and writing a dtype are both made from it.
const SIMPLE: [(&str, Dtype); 19] = [
    ("Boolean", Dtype::Boolean),
    ("Date", Dtype::Date),
    ("Time", Dtype::Time),
    ("Null", Dtype::Null),
    ("String", Dtype::String),
    ("Binary", Dtype::Binary),
    ("Float16", Dtype::Float16),
    ("Float32", Dtype::Float32),
    ("Float64", Dtype::Float64),
    ("Int8", Dtype::Int8),
    ("Int16", Dtype::Int16),
    ("Int32", Dtype::Int32),
    ("Int64", Dtype::Int64),
    ("Int128", Dtype::Int128),
    ("UInt8", Dtype::UInt8),
    ("UInt16", Dtype::UInt16),
    ("UInt32", Dtype::UInt32),
    ("UInt64", Dtype::UInt64),
    ("UInt128", Dtype::UInt128),
];

/// The dtype with no parameters called `name`.
fn simple(name: &str) -> Option<Dtype> {
    SIMPLE
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, dtype)| dtype.clone())
}

/// The name of a dtype with no parameters.
fn simple_name(dtype: &Dtype) -> Option<&'static str> {
    SIMPLE
        .iter()
        .find(|(_, known)| known == dtype)
        .map(|(name, _)| *name)
}

/// The spelling of `dtype`, if the document can hold it. `lists` is how many
/// `List` are open around it.
fn string(dtype: &Dtype, lists: usize) -> Option<String> {
    if let Some(name) = simple_name(dtype) {
        return Some(name.to_owned());
    }
    match dtype {
        Dtype::Datetime(unit, zone) => Some(format!(
            "Datetime(time_unit='{}', time_zone={})",
            unit.to_ascii(),
            zone.as_ref()
                .map_or_else(|| "None".to_owned(), |zone| format!("'{zone}'")),
        )),
        Dtype::Duration(unit) => Some(format!("Duration(time_unit='{}')", unit.to_ascii())),
        Dtype::List(inner) if lists < MAX_LIST_NESTING => {
            string(inner, lists + 1).map(|inner| format!("List({inner})"))
        }
        _ => None,
    }
}

/// `lists` is how many `List` are open around `written`.
fn parse(written: &str, lists: usize, policy: TimeZonePolicy) -> Result<DocumentDtype, DtypeError> {
    let unknown = || DtypeError::Unknown(written.to_owned());
    if let Some(dtype) = simple(written) {
        return Ok(DocumentDtype::without_unchecked_time_zone(dtype));
    }
    if let Some(inner) = written
        .strip_prefix("List(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        if lists >= MAX_LIST_NESTING {
            return Err(unknown());
        }
        let DocumentDtype {
            dtype,
            unchecked_time_zone,
        } = parse(inner, lists + 1, policy)?;
        return Ok(DocumentDtype {
            dtype: Dtype::List(Box::new(dtype)),
            unchecked_time_zone,
        });
    }
    if let Some(unit) = written
        .strip_prefix("Duration(time_unit='")
        .and_then(|rest| rest.strip_suffix("')"))
    {
        let unit = TimeUnit::from_ascii(unit).ok_or_else(unknown)?;
        return Ok(DocumentDtype::without_unchecked_time_zone(Dtype::Duration(
            unit,
        )));
    }
    if let Some((unit, zone)) = written
        .strip_prefix("Datetime(time_unit='")
        .and_then(|rest| rest.strip_suffix(')'))
        .and_then(|rest| rest.split_once("', time_zone="))
    {
        let unit = TimeUnit::from_ascii(unit).ok_or_else(unknown)?;
        let zone = zone_named(zone, written, policy)?;
        let unchecked_time_zone = zone.as_ref().is_some_and(ResolvedTimeZone::is_unchecked);
        return Ok(DocumentDtype {
            dtype: Dtype::Datetime(unit, zone.map(ResolvedTimeZone::into_name)),
            unchecked_time_zone,
        });
    }
    Err(unknown())
}

/// The zone of a `Datetime`: `None`, or a name between single quotes.
fn zone_named(
    zone: &str,
    written: &str,
    policy: TimeZonePolicy,
) -> Result<Option<ResolvedTimeZone>, DtypeError> {
    if zone == "None" {
        return Ok(None);
    }
    let name = zone
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
        .filter(|name| !name.contains('\''))
        .ok_or_else(|| DtypeError::Unknown(written.to_owned()))?;
    let canonical = resolve_time_zone(name, policy).map_err(|source| DtypeError::TimeZone {
        zone: name.to_owned(),
        source: TimeZoneDiagnostic(source.diagnostic().to_owned()),
    })?;
    match canonical {
        Some(zone) if zone.as_str() == name => Ok(Some(zone)),
        Some(zone) => Err(DtypeError::ZoneNotCanonical {
            written: name.to_owned(),
            canonical: zone.into_name(),
        }),
        None => Err(DtypeError::Unknown(written.to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_document_subset_preserves_its_list_depth_limit_and_native_diagnostic() {
        let at_limit = (0..32).fold(Dtype::Int64, |dtype, _| Dtype::List(Box::new(dtype)));
        let policy = TimeZonePolicy::Validate;
        let document = DocumentDtype::new(at_limit.clone(), policy).unwrap();
        assert_eq!(document.as_dtype(), &at_limit);
        let round_trip = DocumentDtype::parse(&document.to_string(), policy).unwrap();
        assert_eq!(round_trip.as_dtype(), &at_limit);
        let extra = Dtype::List(Box::new(at_limit));
        assert!(matches!(
            DocumentDtype::new(extra, policy),
            Err(DtypeError::Unsupported(_))
        ));
        assert_eq!(
            DocumentDtype::new(Dtype::Decimal(10, 2), policy)
                .unwrap_err()
                .to_string(),
            "decimal[10,2] is not a dtype of a document"
        );
    }

    #[test]
    fn document_timezone_requires_the_canonical_spelling() {
        let canonical = "Datetime(time_unit='us', time_zone='UTC')";
        let noncanonical = "Datetime(time_unit='us', time_zone='utc')";
        for policy in [TimeZonePolicy::Validate, TimeZonePolicy::Bypass] {
            let parsed = DocumentDtype::parse(canonical, policy).unwrap();
            assert_eq!(parsed.to_string(), canonical);
            assert!(matches!(
                DocumentDtype::parse(noncanonical, policy),
                Err(DtypeError::ZoneNotCanonical { .. })
            ));
        }
    }
}
