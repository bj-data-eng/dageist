//! Converts the pinned Polars schemas, dtypes and scalars at the engine boundary.

use polars::prelude::{
    AnyValue, CategoricalPhysical as PolarsPhysical, Categories as PolarsCategories, DataType,
    Field as PolarsField, FrozenCategories, PolarsError, Scalar as PolarsScalar,
    Schema as PolarsSchema, TimeUnit as PolarsTimeUnit, TimeZone,
};

use dageist_engine_contract::{
    CategoricalPhysical, Categories, DocumentDtype, Dtype, EnumCategories, Field, Scalar,
    ScalarError, ScalarValue, Schema, TimeUnit, TimeZonePolicy,
};

/// Reads a runtime dtype, preserving its parameters and the order of struct fields. An `Enum` of
/// more categories than a schema lists is read by the count and the digest of its categories.
pub fn from_polars_dtype(dtype: &DataType) -> Dtype {
    match dtype {
        DataType::Int8 => Dtype::Int8,
        DataType::Int16 => Dtype::Int16,
        DataType::Int32 => Dtype::Int32,
        DataType::Int64 => Dtype::Int64,
        DataType::Int128 => Dtype::Int128,
        DataType::UInt8 => Dtype::UInt8,
        DataType::UInt16 => Dtype::UInt16,
        DataType::UInt32 => Dtype::UInt32,
        DataType::UInt64 => Dtype::UInt64,
        DataType::UInt128 => Dtype::UInt128,
        DataType::Float16 => Dtype::Float16,
        DataType::Float32 => Dtype::Float32,
        DataType::Float64 => Dtype::Float64,
        DataType::String => Dtype::String,
        DataType::Binary => Dtype::Binary,
        DataType::Categorical(categories, _) => Dtype::Categorical(Categories::new(
            categories.name().as_str(),
            categories.namespace().as_str(),
            from_polars_physical(categories.physical()),
        )),
        DataType::Enum(categories, _) => {
            // An `Enum` holds no null category, so each value of the array is one.
            let array = categories.categories();
            Dtype::Enum(EnumCategories::of_column(
                (0..array.len()).map(|at| array.value(at)),
            ))
        }
        DataType::Boolean => Dtype::Boolean,
        DataType::Null => Dtype::Null,
        DataType::Date => Dtype::Date,
        DataType::Time => Dtype::Time,
        DataType::Datetime(unit, zone) => Dtype::Datetime(
            from_polars_unit(*unit),
            zone.as_ref().map(ToString::to_string),
        ),
        DataType::Duration(unit) => Dtype::Duration(from_polars_unit(*unit)),
        DataType::Decimal(precision, scale) => Dtype::Decimal(*precision, *scale),
        DataType::List(inner) => Dtype::List(Box::new(from_polars_dtype(inner))),
        DataType::Array(inner, width) => Dtype::Array(Box::new(from_polars_dtype(inner)), *width),
        DataType::Struct(fields) => Dtype::Struct(
            fields
                .iter()
                .map(|field| Field::new(field.name().as_str(), from_polars_dtype(field.dtype())))
                .collect(),
        ),
        // This is the short name the editor already displays for an unclassified Polars dtype.
        other => Dtype::Unclassified {
            name: <&'static str>::from(other).to_owned(),
            display: other.to_string(),
        },
    }
}

/// The dtype as Python Polars writes it, such as `Date` or `Duration(time_unit='us')`, for a
/// message that gives Python's error. A dtype that a step document cannot hold keeps Polars'
/// debug name.
pub(crate) fn python_dtype_name(dtype: &DataType) -> String {
    DocumentDtype::new(from_polars_dtype(dtype), TimeZonePolicy::Bypass)
        .map_or_else(|_| format!("{dtype:?}"), |written| written.to_string())
}

/// Reads the fields of a Polars schema in their original order.
pub fn from_polars_schema(schema: &PolarsSchema) -> Schema {
    let fields = schema
        .iter()
        .map(|(name, dtype)| Field::new(name.as_str(), from_polars_dtype(dtype)))
        .collect();
    Schema::try_from_columns(fields).expect("a Polars schema has unique names")
}

/// Reconstructs a native dtype for probes and execution.
///
/// # Errors
///
/// When the dtype or a nested dtype only holds a display name, or Polars refuses the time zone.
/// Timezone admission uses the pinned Polars constructor and the policy in effect at execution.
pub fn try_to_polars_dtype(dtype: &Dtype) -> Result<DataType, PolarsError> {
    Ok(match dtype {
        Dtype::Int8 => DataType::Int8,
        Dtype::Int16 => DataType::Int16,
        Dtype::Int32 => DataType::Int32,
        Dtype::Int64 => DataType::Int64,
        Dtype::Int128 => DataType::Int128,
        Dtype::UInt8 => DataType::UInt8,
        Dtype::UInt16 => DataType::UInt16,
        Dtype::UInt32 => DataType::UInt32,
        Dtype::UInt64 => DataType::UInt64,
        Dtype::UInt128 => DataType::UInt128,
        Dtype::Float16 => DataType::Float16,
        Dtype::Float32 => DataType::Float32,
        Dtype::Float64 => DataType::Float64,
        Dtype::String => DataType::String,
        Dtype::Binary => DataType::Binary,
        Dtype::Categorical(categories) => {
            DataType::from_categories(if categories.is_global() {
                // The registry gives the global categories only where they were made first.
                PolarsCategories::global()
            } else {
                PolarsCategories::new(
                    categories.name().into(),
                    categories.namespace().into(),
                    to_polars_physical(categories.physical()),
                )
            })
        }
        Dtype::Enum(categories) => {
            let listed = categories.listed().ok_or_else(|| {
                PolarsError::InvalidOperation(
                    format!(
                        "the {} categories of an `Enum` are not listed",
                        categories.count()
                    )
                    .into(),
                )
            })?;
            DataType::from_frozen_categories(FrozenCategories::new(
                listed.iter().map(String::as_str),
            )?)
        }
        Dtype::Boolean => DataType::Boolean,
        Dtype::Null => DataType::Null,
        Dtype::Date => DataType::Date,
        Dtype::Time => DataType::Time,
        Dtype::Datetime(unit, zone) => DataType::Datetime(
            to_polars_unit(*unit),
            TimeZone::opt_try_new(zone.as_deref())?,
        ),
        Dtype::Duration(unit) => DataType::Duration(to_polars_unit(*unit)),
        Dtype::Decimal(precision, scale) => DataType::Decimal(*precision, *scale),
        Dtype::List(inner) => DataType::List(Box::new(try_to_polars_dtype(inner)?)),
        Dtype::Array(inner, width) => {
            DataType::Array(Box::new(try_to_polars_dtype(inner)?), *width)
        }
        Dtype::Struct(fields) => DataType::Struct(
            fields
                .iter()
                .map(|field| {
                    Ok(PolarsField::new(
                        field.name().into(),
                        try_to_polars_dtype(field.dtype())?,
                    ))
                })
                .collect::<Result<_, PolarsError>>()?,
        ),
        Dtype::Unclassified { name, .. } => {
            return Err(PolarsError::InvalidOperation(
                format!("a display name cannot reconstruct the Polars dtype {name:?}").into(),
            ));
        }
    })
}

/// Reads a resolved Polars scalar, retaining the dtype of a null and the original float bits.
///
/// # Errors
///
/// When the dtype belongs to the backend, the value disagrees with its declared dtype, or
/// the value is outside its dtype's range.
pub fn from_polars_scalar(scalar: &PolarsScalar) -> Result<Scalar, ScalarError> {
    from_polars_value(from_polars_dtype(scalar.dtype()), scalar.value())
}

fn from_polars_value(dtype: Dtype, value: &AnyValue<'_>) -> Result<Scalar, ScalarError> {
    let payload = match (&dtype, value) {
        (_, AnyValue::Null) => ScalarValue::Null,
        (Dtype::Boolean, AnyValue::Boolean(value)) => ScalarValue::Boolean(*value),
        (Dtype::String, AnyValue::String(value)) => ScalarValue::String((*value).to_owned()),
        (Dtype::String, AnyValue::StringOwned(value)) => ScalarValue::String(value.to_string()),
        (Dtype::Int8, AnyValue::Int8(value)) => ScalarValue::Integer(i128::from(*value)),
        (Dtype::Int16, AnyValue::Int16(value)) => ScalarValue::Integer(i128::from(*value)),
        (Dtype::Int32, AnyValue::Int32(value)) => ScalarValue::Integer(i128::from(*value)),
        (Dtype::Int64, AnyValue::Int64(value)) => ScalarValue::Integer(i128::from(*value)),
        (Dtype::Int128, AnyValue::Int128(value)) => ScalarValue::Integer(*value),
        (Dtype::UInt8, AnyValue::UInt8(value)) => ScalarValue::Unsigned(u128::from(*value)),
        (Dtype::UInt16, AnyValue::UInt16(value)) => ScalarValue::Unsigned(u128::from(*value)),
        (Dtype::UInt32, AnyValue::UInt32(value)) => ScalarValue::Unsigned(u128::from(*value)),
        (Dtype::UInt64, AnyValue::UInt64(value)) => ScalarValue::Unsigned(u128::from(*value)),
        (Dtype::UInt128, AnyValue::UInt128(value)) => ScalarValue::Unsigned(*value),
        (Dtype::Float16, AnyValue::Float16(value)) => ScalarValue::Float16(value.to_bits()),
        (Dtype::Float32, AnyValue::Float32(value)) => ScalarValue::Float32(value.to_bits()),
        (Dtype::Float64, AnyValue::Float64(value)) => ScalarValue::Float64(value.to_bits()),
        (Dtype::Date, AnyValue::Date(value)) => ScalarValue::Date(*value),
        (Dtype::Time, AnyValue::Time(value)) => ScalarValue::Time(*value),
        (Dtype::Datetime(unit, zone), AnyValue::Datetime(value, native_unit, native_zone))
            if *unit == from_polars_unit(*native_unit)
                && zone.as_deref() == native_zone.map(|zone| zone.as_str()) =>
        {
            ScalarValue::Datetime(*value)
        }
        (Dtype::Datetime(unit, zone), AnyValue::DatetimeOwned(value, native_unit, native_zone))
            if *unit == from_polars_unit(*native_unit)
                && zone.as_deref() == native_zone.as_deref().map(|zone| zone.as_str()) =>
        {
            ScalarValue::Datetime(*value)
        }
        (Dtype::Duration(unit), AnyValue::Duration(value, native_unit))
            if *unit == from_polars_unit(*native_unit) =>
        {
            ScalarValue::Duration(*value)
        }
        (Dtype::List(element), AnyValue::List(values)) => {
            if element.as_ref() != &from_polars_dtype(values.dtype()) {
                return Err(ScalarError::MismatchedValue(dtype));
            }
            let mut elements = Vec::with_capacity(values.len());
            for index in 0..values.len() {
                let value = values
                    .get(index)
                    .map_err(|_| ScalarError::MismatchedValue(dtype.clone()))?;
                elements.push(from_polars_value(element.as_ref().clone(), &value)?);
            }
            ScalarValue::List(elements)
        }
        (
            Dtype::Binary
            | Dtype::Decimal(..)
            | Dtype::Array(..)
            | Dtype::Struct(_)
            | Dtype::Categorical(_)
            | Dtype::Enum(_)
            | Dtype::Unclassified { .. },
            _,
        ) => {
            return Err(ScalarError::UnsupportedDtype(dtype));
        }
        _ => return Err(ScalarError::MismatchedValue(dtype)),
    };
    Scalar::new(dtype, payload)
}

const fn from_polars_physical(physical: PolarsPhysical) -> CategoricalPhysical {
    match physical {
        PolarsPhysical::U8 => CategoricalPhysical::UInt8,
        PolarsPhysical::U16 => CategoricalPhysical::UInt16,
        PolarsPhysical::U32 => CategoricalPhysical::UInt32,
    }
}

const fn to_polars_physical(physical: CategoricalPhysical) -> PolarsPhysical {
    match physical {
        CategoricalPhysical::UInt8 => PolarsPhysical::U8,
        CategoricalPhysical::UInt16 => PolarsPhysical::U16,
        CategoricalPhysical::UInt32 => PolarsPhysical::U32,
    }
}

pub(crate) const fn from_polars_unit(unit: PolarsTimeUnit) -> TimeUnit {
    match unit {
        PolarsTimeUnit::Nanoseconds => TimeUnit::Nanoseconds,
        PolarsTimeUnit::Microseconds => TimeUnit::Microseconds,
        PolarsTimeUnit::Milliseconds => TimeUnit::Milliseconds,
    }
}

pub(crate) const fn to_polars_unit(unit: TimeUnit) -> PolarsTimeUnit {
    match unit {
        TimeUnit::Nanoseconds => PolarsTimeUnit::Nanoseconds,
        TimeUnit::Microseconds => PolarsTimeUnit::Microseconds,
        TimeUnit::Milliseconds => PolarsTimeUnit::Milliseconds,
    }
}

/// Builds the exact native fixture dtype for a measured representative.
#[cfg(feature = "test-util")]
#[must_use]
pub fn polars_example_dtype(class: dageist_catalog::allowed::Representative) -> DataType {
    try_to_polars_dtype(&class.example_dtype())
        .expect("a measured example dtype has a native representation")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches_native(native: &DataType, neutral: &Dtype) {
        assert_eq!(&from_polars_dtype(native), neutral);
        assert_eq!(
            &try_to_polars_dtype(neutral).expect("a native dtype"),
            native
        );
    }

    #[test]
    fn a_binary_is_a_dtype_of_its_own_and_so_is_a_list_of_it() {
        matches_native(&DataType::Binary, &Dtype::Binary);
        matches_native(
            &DataType::List(Box::new(DataType::Binary)),
            &Dtype::List(Box::new(Dtype::Binary)),
        );
    }

    /// A `Categorical` is told apart by the name, the namespace and the physical dtype of its
    /// categories, and an `Enum` by its categories, up to the bound of a schema and by their digest
    /// past it.
    #[test]
    fn categoricals_and_enums_keep_what_polars_tells_them_apart_by() {
        matches_native(
            &DataType::from_categories(PolarsCategories::global()),
            &Dtype::Categorical(Categories::global()),
        );
        matches_native(
            &DataType::from_categories(PolarsCategories::new(
                "n".into(),
                "s".into(),
                PolarsPhysical::U8,
            )),
            &Dtype::Categorical(Categories::new("n", "s", CategoricalPhysical::UInt8)),
        );
        let frozen = |words: &[String]| {
            DataType::from_frozen_categories(
                FrozenCategories::new(words.iter().map(String::as_str)).expect("categories"),
            )
        };
        let words = vec!["b".to_owned(), "a".to_owned()];
        matches_native(
            &frozen(&words),
            &Dtype::Enum(EnumCategories::listed_of(words.clone())),
        );
        let many: Vec<String> = (0..=dageist_engine_contract::limits::MAX_WALKED_CATEGORIES)
            .map(|at| at.to_string())
            .collect();
        let read = from_polars_dtype(&frozen(&many));
        assert_eq!(read, Dtype::Enum(EnumCategories::listed_of(many.clone())));
        let Dtype::Enum(categories) = &read else {
            panic!("an enum");
        };
        assert_eq!(categories.listed(), None);
        assert_eq!(categories.count(), many.len());
        assert!(try_to_polars_dtype(&read).is_err());
    }

    #[test]
    fn primitive_dtypes_map_to_the_neutral_dtype_of_their_width() {
        for (native, neutral) in [
            (DataType::Int8, Dtype::Int8),
            (DataType::Int16, Dtype::Int16),
            (DataType::Int32, Dtype::Int32),
            (DataType::Int64, Dtype::Int64),
            (DataType::Int128, Dtype::Int128),
            (DataType::UInt8, Dtype::UInt8),
            (DataType::UInt16, Dtype::UInt16),
            (DataType::UInt32, Dtype::UInt32),
            (DataType::UInt64, Dtype::UInt64),
            (DataType::UInt128, Dtype::UInt128),
            (DataType::Float16, Dtype::Float16),
            (DataType::Float32, Dtype::Float32),
            (DataType::Float64, Dtype::Float64),
            (DataType::String, Dtype::String),
            (DataType::Boolean, Dtype::Boolean),
            (DataType::Null, Dtype::Null),
            (DataType::Date, Dtype::Date),
            (DataType::Time, Dtype::Time),
        ] {
            matches_native(&native, &neutral);
        }
    }

    #[test]
    fn temporal_dtypes_keep_units_absence_and_observed_zone_spelling() {
        for (native, neutral) in [
            (PolarsTimeUnit::Nanoseconds, TimeUnit::Nanoseconds),
            (PolarsTimeUnit::Microseconds, TimeUnit::Microseconds),
            (PolarsTimeUnit::Milliseconds, TimeUnit::Milliseconds),
        ] {
            matches_native(&DataType::Duration(native), &Dtype::Duration(neutral));
            for zone in [None, Some("US/Eastern"), Some("*")] {
                let native_zone = TimeZone::opt_try_new(zone).expect("a pinned Polars zone");
                matches_native(
                    &DataType::Datetime(native, native_zone),
                    &Dtype::Datetime(neutral, zone.map(str::to_owned)),
                );
            }
        }
    }

    #[test]
    fn nested_dtypes_keep_decimal_parameters_array_width_and_struct_field_order() {
        matches_native(
            &DataType::Struct(vec![
                PolarsField::new("z".into(), DataType::Decimal(18, 4)),
                PolarsField::new(
                    "a".into(),
                    DataType::List(Box::new(DataType::Array(Box::new(DataType::Int16), 3))),
                ),
            ]),
            &Dtype::Struct(vec![
                Field::new("z", Dtype::Decimal(18, 4)),
                Field::new(
                    "a",
                    Dtype::List(Box::new(Dtype::Array(Box::new(Dtype::Int16), 3))),
                ),
            ]),
        );
    }

    #[test]
    fn schema_fields_keep_order_and_exact_names() {
        let schema = PolarsSchema::from_iter([
            PolarsField::new("z".into(), DataType::UInt128),
            PolarsField::new("a".into(), DataType::String),
            PolarsField::new("A".into(), DataType::Boolean),
        ]);
        let neutral = from_polars_schema(&schema);
        assert_eq!(
            neutral.columns(),
            [
                Field::new("z", Dtype::UInt128),
                Field::new("a", Dtype::String),
                Field::new("A", Dtype::Boolean),
            ],
        );
        assert_eq!(neutral.get("a"), Some(&Dtype::String));
        assert_eq!(neutral.get("A"), Some(&Dtype::Boolean));
        assert!(neutral.get("Z").is_none());
    }

    #[test]
    fn unclassified_dtypes_keep_the_short_name_without_native_egress() {
        let neutral = from_polars_dtype(&DataType::BinaryOffset);
        assert_eq!(
            neutral,
            Dtype::Unclassified {
                name: "BinaryOffset".to_owned(),
                display: "binary[offset]".to_owned()
            }
        );
        assert!(try_to_polars_dtype(&neutral).is_err());
        let nested = from_polars_dtype(&DataType::List(Box::new(DataType::BinaryOffset)));
        assert_eq!(nested, Dtype::List(Box::new(neutral)));
        assert!(try_to_polars_dtype(&nested).is_err());
    }

    #[test]
    fn numeric_scalars_keep_signedness_width_and_float_bits() {
        use polars::prelude::pf16;

        let f16_bits = 0x7e15;
        let f32_bits = 0x8000_0000;
        let f64_bits = 0xfff8_0000_0000_1234;
        for (native, value, dtype, payload) in [
            (
                DataType::Int8,
                AnyValue::Int8(i8::MIN),
                Dtype::Int8,
                ScalarValue::Integer(-128),
            ),
            (
                DataType::Int16,
                AnyValue::Int16(i16::MIN),
                Dtype::Int16,
                ScalarValue::Integer(-32_768),
            ),
            (
                DataType::Int32,
                AnyValue::Int32(i32::MIN),
                Dtype::Int32,
                ScalarValue::Integer(i128::from(i32::MIN)),
            ),
            (
                DataType::Int64,
                AnyValue::Int64(i64::MIN),
                Dtype::Int64,
                ScalarValue::Integer(i128::from(i64::MIN)),
            ),
            (
                DataType::Int128,
                AnyValue::Int128(i128::MIN),
                Dtype::Int128,
                ScalarValue::Integer(i128::MIN),
            ),
            (
                DataType::UInt8,
                AnyValue::UInt8(u8::MAX),
                Dtype::UInt8,
                ScalarValue::Unsigned(255),
            ),
            (
                DataType::UInt16,
                AnyValue::UInt16(u16::MAX),
                Dtype::UInt16,
                ScalarValue::Unsigned(65_535),
            ),
            (
                DataType::UInt32,
                AnyValue::UInt32(u32::MAX),
                Dtype::UInt32,
                ScalarValue::Unsigned(u128::from(u32::MAX)),
            ),
            (
                DataType::UInt64,
                AnyValue::UInt64(u64::MAX),
                Dtype::UInt64,
                ScalarValue::Unsigned(u128::from(u64::MAX)),
            ),
            (
                DataType::UInt128,
                AnyValue::UInt128(u128::MAX),
                Dtype::UInt128,
                ScalarValue::Unsigned(u128::MAX),
            ),
            (
                DataType::Float16,
                AnyValue::Float16(pf16::from_bits(f16_bits)),
                Dtype::Float16,
                ScalarValue::Float16(f16_bits),
            ),
            (
                DataType::Float32,
                AnyValue::Float32(f32::from_bits(f32_bits)),
                Dtype::Float32,
                ScalarValue::Float32(f32_bits),
            ),
            (
                DataType::Float64,
                AnyValue::Float64(f64::from_bits(f64_bits)),
                Dtype::Float64,
                ScalarValue::Float64(f64_bits),
            ),
        ] {
            let scalar = from_polars_scalar(&PolarsScalar::new(native, value)).expect("a scalar");
            assert_eq!(scalar.into_parts(), (dtype, payload));
        }
    }

    #[test]
    fn scalar_ingress_keeps_the_actual_dtype_returned_by_the_literal_cast() {
        use crate::catalog::{Argument, cast_literal};

        for (argument, native, dtype, value) in [
            (
                Argument::String("127".to_owned()),
                DataType::Int8,
                Dtype::Int8,
                ScalarValue::Integer(127),
            ),
            (
                Argument::Boolean(None),
                DataType::Float64,
                Dtype::Float64,
                ScalarValue::Null,
            ),
            (
                Argument::Float(-0.0),
                DataType::Float32,
                Dtype::Float32,
                ScalarValue::Float32(0x8000_0000),
            ),
        ] {
            let cast = cast_literal(&argument, &native).expect("the Polars cast");
            let scalar = from_polars_scalar(&cast).expect("a literal scalar");
            assert_eq!(scalar.into_parts(), (dtype, value));
        }
    }

    #[test]
    fn temporal_scalars_keep_the_units_and_payload() {
        use std::sync::Arc;

        let zone = TimeZone::UTC;
        let timestamp = PolarsScalar::new(
            DataType::Datetime(PolarsTimeUnit::Microseconds, Some(zone.clone())),
            AnyValue::DatetimeOwned(-33, PolarsTimeUnit::Microseconds, Some(Arc::new(zone))),
        );
        for (native, dtype, value) in [
            (
                timestamp,
                Dtype::Datetime(TimeUnit::Microseconds, Some("UTC".to_owned())),
                ScalarValue::Datetime(-33),
            ),
            (
                PolarsScalar::new(DataType::Date, AnyValue::Date(-1)),
                Dtype::Date,
                ScalarValue::Date(-1),
            ),
            (
                PolarsScalar::new(DataType::Time, AnyValue::Time(86_399_999_999_999)),
                Dtype::Time,
                ScalarValue::Time(86_399_999_999_999),
            ),
            (
                PolarsScalar::new(
                    DataType::Duration(PolarsTimeUnit::Milliseconds),
                    AnyValue::Duration(-12, PolarsTimeUnit::Milliseconds),
                ),
                Dtype::Duration(TimeUnit::Milliseconds),
                ScalarValue::Duration(-12),
            ),
        ] {
            let scalar = from_polars_scalar(&native).expect("a temporal scalar");
            assert_eq!(scalar.into_parts(), (dtype, value));
        }
    }

    #[test]
    fn list_scalars_keep_nested_values_order_and_nulls_with_dtype() {
        use polars::prelude::{NamedFrom, Series};

        let native_inner = DataType::List(Box::new(DataType::Int64));
        let row = Series::new("element".into(), [Some(42_i64), None, Some(-7)]);
        let values = Series::from_any_values_and_dtype(
            "values".into(),
            &[AnyValue::List(row), AnyValue::Null],
            &native_inner,
            true,
        )
        .expect("a list series");
        let native = PolarsScalar::new(
            DataType::List(Box::new(native_inner)),
            AnyValue::List(values),
        );
        let scalar = from_polars_scalar(&native).expect("a nested scalar");
        let inner_dtype = Dtype::List(Box::new(Dtype::Int64));
        assert_eq!(scalar.dtype(), &Dtype::List(Box::new(inner_dtype.clone())));
        let ScalarValue::List(lists) = scalar.value() else {
            panic!("a list of lists");
        };
        assert_eq!(lists.len(), 2);
        assert!(lists.iter().all(|list| list.dtype() == &inner_dtype));
        assert!(lists[1].is_null());
        let ScalarValue::List(elements) = lists[0].value() else {
            panic!("a list of integers");
        };
        assert!(
            elements
                .iter()
                .all(|element| element.dtype() == &Dtype::Int64)
        );
        assert_eq!(
            elements.iter().map(Scalar::value).collect::<Vec<_>>(),
            [
                &ScalarValue::Integer(42),
                &ScalarValue::Null,
                &ScalarValue::Integer(-7)
            ],
        );
    }

    #[test]
    fn scalar_ingress_rejects_backend_values_mismatches_and_out_of_day_times() {
        assert_eq!(
            from_polars_scalar(&PolarsScalar::new(
                DataType::Binary,
                AnyValue::Binary(b"bytes")
            )),
            Err(ScalarError::UnsupportedDtype(Dtype::Binary)),
        );
        assert_eq!(
            from_polars_scalar(&PolarsScalar::null(DataType::List(Box::new(
                DataType::Binary
            )))),
            Err(ScalarError::UnsupportedDtype(Dtype::List(Box::new(
                Dtype::Binary
            )))),
        );
        assert_eq!(
            from_polars_scalar(&PolarsScalar::new(DataType::Int8, AnyValue::Int16(1))),
            Err(ScalarError::MismatchedValue(Dtype::Int8)),
        );
        assert_eq!(
            from_polars_scalar(&PolarsScalar::new(
                DataType::Datetime(PolarsTimeUnit::Microseconds, Some(TimeZone::UTC)),
                AnyValue::Datetime(1, PolarsTimeUnit::Microseconds, None),
            )),
            Err(ScalarError::MismatchedValue(Dtype::Datetime(
                TimeUnit::Microseconds,
                Some("UTC".to_owned())
            ))),
        );
        assert_eq!(
            from_polars_scalar(&PolarsScalar::new(
                DataType::Time,
                AnyValue::Time(86_400_000_000_000)
            )),
            Err(ScalarError::OutOfRange(Dtype::Time)),
        );
    }
}
