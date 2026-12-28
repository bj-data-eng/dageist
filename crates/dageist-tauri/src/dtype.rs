//! A dtype as the view draws it and as an edit gives it: by its parts, so that the view reads and
//! writes no spelling of a dtype. The shape mirrors `DtypeView` in
//! `ui/packages/host/src/contract.ts`.

use dageist_engine_contract::{DocumentDtype, Dtype, EnumCategories, TimeUnit, TimeZonePolicy};
use serde::{Deserialize, Serialize};

use crate::failure::{ErrorKind, ErrorView};

/// The unit that a datetime or a duration counts its ticks in, by its abbreviation in Python.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TimeUnitView {
    Ns,
    Us,
    Ms,
}

impl From<TimeUnit> for TimeUnitView {
    fn from(unit: TimeUnit) -> Self {
        match unit {
            TimeUnit::Nanoseconds => Self::Ns,
            TimeUnit::Microseconds => Self::Us,
            TimeUnit::Milliseconds => Self::Ms,
        }
    }
}

impl From<TimeUnitView> for TimeUnit {
    fn from(unit: TimeUnitView) -> Self {
        match unit {
            TimeUnitView::Ns => Self::Nanoseconds,
            TimeUnitView::Us => Self::Microseconds,
            TimeUnitView::Ms => Self::Milliseconds,
        }
    }
}

/// A dtype that a document can hold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum DtypeView {
    /// A dtype with no parameters, by its name.
    Simple {
        name: String,
    },
    /// `Datetime`, with a time zone or none.
    Datetime {
        time_unit: TimeUnitView,
        time_zone: Option<String>,
    },
    Duration {
        time_unit: TimeUnitView,
    },
    /// `Enum`, with its categories in order.
    Enum {
        categories: Vec<String>,
    },
    /// `List`, with the dtype of its values.
    List {
        inner: Box<Self>,
    },
}

impl From<&DocumentDtype> for DtypeView {
    fn from(dtype: &DocumentDtype) -> Self {
        view_of(dtype.as_dtype())
    }
}

/// The parts of `dtype`, which a document holds.
fn view_of(dtype: &Dtype) -> DtypeView {
    match dtype {
        Dtype::Datetime(unit, zone) => DtypeView::Datetime {
            time_unit: (*unit).into(),
            time_zone: zone.clone(),
        },
        Dtype::Duration(unit) => DtypeView::Duration {
            time_unit: (*unit).into(),
        },
        Dtype::List(inner) => DtypeView::List {
            inner: Box::new(view_of(inner)),
        },
        // A document lists the categories of each `Enum` it holds.
        Dtype::Enum(categories) if categories.listed().is_some() => DtypeView::Enum {
            categories: categories.listed().unwrap_or_default().to_vec(),
        },
        simple => DtypeView::Simple {
            name: simple_dtypes()
                .find(|listed| listed.as_dtype() == simple)
                .map_or_else(|| simple.to_string(), |listed| listed.to_string()),
        },
    }
}

/// The dtypes with no parameters that a document can hold.
fn simple_dtypes() -> impl Iterator<Item = DocumentDtype> {
    DocumentDtype::listed().into_iter().filter(|listed| {
        !matches!(
            listed.as_dtype(),
            Dtype::Datetime(..) | Dtype::Duration(_) | Dtype::List(_)
        )
    })
}

impl DtypeView {
    /// The dtype for a document, with its time zones read under `policy`.
    pub(crate) fn dtype(&self, policy: TimeZonePolicy) -> Result<DocumentDtype, ErrorView> {
        DocumentDtype::new(self.structural()?, policy)
            .map_err(|error| ErrorView::of(ErrorKind::UnknownName, error.to_string()))
    }

    fn structural(&self) -> Result<Dtype, ErrorView> {
        Ok(match self {
            Self::Simple { name } => simple_dtypes()
                .find(|listed| listed.to_string() == *name)
                .ok_or_else(|| {
                    ErrorView::of(
                        ErrorKind::UnknownName,
                        format!("{name:?} is not a dtype without parameters"),
                    )
                })?
                .into_dtype(),
            Self::Datetime {
                time_unit,
                time_zone,
            } => Dtype::Datetime((*time_unit).into(), time_zone.clone()),
            Self::Duration { time_unit } => Dtype::Duration((*time_unit).into()),
            Self::Enum { categories } => Dtype::Enum(EnumCategories::listed_of(categories.clone())),
            Self::List { inner } => Dtype::List(Box::new(inner.structural()?)),
        })
    }
}

#[cfg(test)]
mod tests {
    use dageist_engine_contract::{DocumentDtype, Dtype, EnumCategories, TimeZonePolicy};
    use serde_json::json;

    use super::DtypeView;

    #[test]
    fn an_enum_is_viewed_with_its_categories_and_read_back() {
        let enumeration = Dtype::Enum(EnumCategories::listed_of(vec![
            "open".to_owned(),
            "closed".to_owned(),
        ]));
        let dtype =
            DocumentDtype::new(Dtype::List(Box::new(enumeration)), TimeZonePolicy::Validate)
                .expect("a dtype");
        let view = DtypeView::from(&dtype);
        assert_eq!(
            serde_json::to_value(&view).expect("serializes"),
            json!({
                "kind": "list",
                "inner": { "kind": "enum", "categories": ["open", "closed"] }
            })
        );
        let read = view.dtype(TimeZonePolicy::Validate).expect("a dtype");
        assert_eq!(read, dtype);
    }
}
