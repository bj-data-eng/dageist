//! Native access and rendering for neutral named document bindings.

use std::sync::Arc;

use dageist_catalog::allowed::{describe_columns, dtype_name};
use dageist_engine_contract::limits::{Limit, MAX_COLUMN_VALUES};
use dageist_engine_contract::{
    ConnectedColumn, EngineError, InputBinding, InputDescription, InputError, InputKind, Inputs,
    RequestContext, Scalar, ScalarValue,
};
use polars::prelude::{
    AnyValue, DataType, Expr, IdxSize, LazyFrame, PolarsError, Scalar as PolarsScalar, Series, col,
    lit, pf16,
};

use crate::engine::handle_error;
use crate::frame::parameter_value;
use crate::polars_types::{
    from_polars_dtype, from_polars_scalar, from_polars_schema, try_to_polars_dtype,
};
use crate::questions::InProcessEngine;
use crate::text::text_of;
use crate::values::first_values_of_series;

impl InProcessEngine {
    test_util_pub! {
        /// Issues a connected column from existing Polars values for native fixtures.
        #[must_use]
        fn connected_column_from_native(&self, values: Series) -> ConnectedColumn {
            let dtype = from_polars_dtype(values.dtype());
            ConnectedColumn::with_payload(self.handle_owner(), values, dtype)
        }
    }
}

pub(crate) fn read_column(
    engine: &InProcessEngine,
    frame: &LazyFrame,
    column: &str,
    request: &RequestContext,
) -> Result<ConnectedColumn, InputError> {
    crate::startup::ensure();
    let unreadable = |error: PolarsError| {
        InputError::Unreadable(EngineError::with_backend("reading the column", error))
    };
    // One value past the limit shows the column is too long, without reading it whole.
    let most = MAX_COLUMN_VALUES + 1;
    // The column of another node may be made by a call that the budget holds, whose refusal is the
    // limit it passed and no unreadable column.
    let collected = crate::catalog::collect(
        frame
            .clone()
            .select([col(column)])
            .limit(IdxSize::try_from(most).unwrap_or(IdxSize::MAX)),
        request,
    )
    .map_err(|error| {
        InputError::Unreadable(crate::catalog::engine_error("reading the column", error))
    })?;
    Limit::ColumnValues
        .check(collected.height() as u64)
        .map_err(InputError::Unreadable)?;
    let values = collected
        .column(column)
        .map_err(unreadable)?
        .as_materialized_series()
        .clone();
    Ok(engine.connected_column_from_native(values))
}

pub(crate) fn read_parameter(dtype: &str, text: &str) -> Result<Scalar, InputError> {
    let value = parameter_value(dtype, text)
        .map_err(|reason| InputError::Unreadable(EngineError::request("", reason)))?;
    from_polars_scalar(&value).map_err(|error| InputError::Unreadable(EngineError::backend(error)))
}

pub(crate) fn validate_handles(
    engine: &InProcessEngine,
    inputs: &Inputs,
) -> Result<(), EngineError> {
    for (_, _, binding) in inputs.iter() {
        match binding {
            InputBinding::Table(frame) => {
                engine.frame_native(frame).map_err(handle_error)?;
            }
            InputBinding::List(values) => {
                series(engine, values)?;
            }
            InputBinding::Value(_) => {}
        }
    }
    Ok(())
}

pub(crate) fn describe_inputs(
    engine: &InProcessEngine,
    inputs: &Inputs,
) -> Result<Vec<InputDescription>, InputError> {
    validate_handles(engine, inputs).map_err(InputError::Unreadable)?;
    crate::startup::ensure();
    inputs
        .iter()
        .map(|(name, origin, binding)| {
            let kind = describe(engine, binding).map_err(InputError::Unreadable)?;
            Ok(InputDescription::new(name, origin.clone(), kind))
        })
        .collect()
}

fn describe(engine: &InProcessEngine, binding: &InputBinding) -> Result<InputKind, EngineError> {
    match binding {
        InputBinding::Table(frame) => {
            let schema = engine
                .frame_native(frame)
                .map_err(handle_error)?
                .clone()
                .collect_schema()
                .map_err(EngineError::backend)?;
            Ok(InputKind::Table(describe_columns(&from_polars_schema(
                &schema,
            ))))
        }
        InputBinding::Value(value) => {
            let native = native_scalar(value)?;
            Ok(InputKind::Value {
                dtype: dtype_name(&from_polars_dtype(native.dtype())),
                value: text_of(native.value()),
            })
        }
        InputBinding::List(values) => Ok(InputKind::List {
            dtype: dtype_name(values.dtype()),
            values: first_values_of_series(series(engine, values)?)
                .map_err(EngineError::backend)?,
        }),
    }
}

fn series<'a>(
    engine: &InProcessEngine,
    values: &'a ConnectedColumn,
) -> Result<&'a Series, EngineError> {
    values
        .payload::<Series>(engine.handle_owner())
        .map_err(handle_error)
}

pub(crate) fn table(
    engine: &InProcessEngine,
    inputs: &Inputs,
    name: &str,
) -> Result<Option<LazyFrame>, EngineError> {
    match inputs.get(name) {
        Some(InputBinding::Table(frame)) => engine
            .frame_native(frame)
            .map(|native| Some(native.clone()))
            .map_err(handle_error),
        _ => Ok(None),
    }
}

pub(crate) fn literal(
    engine: &InProcessEngine,
    inputs: &Inputs,
    name: &str,
) -> Result<Option<Expr>, EngineError> {
    Ok(match inputs.get(name) {
        Some(InputBinding::Value(value)) => Some(lit(native_scalar(value)?)),
        Some(InputBinding::List(values)) => Some(lit(series(engine, values)?.clone())),
        _ => None,
    })
}

fn native_scalar(value: &Scalar) -> Result<PolarsScalar, EngineError> {
    let dtype = try_to_polars_dtype(value.dtype()).map_err(EngineError::backend)?;
    let value = native_value(&dtype, value.value())?;
    Ok(PolarsScalar::new(dtype, value))
}

fn native_value(dtype: &DataType, value: &ScalarValue) -> Result<AnyValue<'static>, EngineError> {
    use AnyValue as A;
    use DataType as D;
    use ScalarValue as S;

    Ok(match (dtype, value) {
        (_, S::Null) => A::Null,
        (D::Boolean, S::Boolean(value)) => A::Boolean(*value),
        (D::String, S::String(value)) => A::StringOwned(value.as_str().into()),
        (D::Int8, S::Integer(value)) => {
            A::Int8(i8::try_from(*value).map_err(EngineError::backend)?)
        }
        (D::Int16, S::Integer(value)) => {
            A::Int16(i16::try_from(*value).map_err(EngineError::backend)?)
        }
        (D::Int32, S::Integer(value)) => {
            A::Int32(i32::try_from(*value).map_err(EngineError::backend)?)
        }
        (D::Int64, S::Integer(value)) => {
            A::Int64(i64::try_from(*value).map_err(EngineError::backend)?)
        }
        (D::Int128, S::Integer(value)) => A::Int128(*value),
        (D::UInt8, S::Unsigned(value)) => {
            A::UInt8(u8::try_from(*value).map_err(EngineError::backend)?)
        }
        (D::UInt16, S::Unsigned(value)) => {
            A::UInt16(u16::try_from(*value).map_err(EngineError::backend)?)
        }
        (D::UInt32, S::Unsigned(value)) => {
            A::UInt32(u32::try_from(*value).map_err(EngineError::backend)?)
        }
        (D::UInt64, S::Unsigned(value)) => {
            A::UInt64(u64::try_from(*value).map_err(EngineError::backend)?)
        }
        (D::UInt128, S::Unsigned(value)) => A::UInt128(*value),
        (D::Float16, S::Float16(bits)) => A::Float16(pf16::from_bits(*bits)),
        (D::Float32, S::Float32(bits)) => A::Float32(f32::from_bits(*bits)),
        (D::Float64, S::Float64(bits)) => A::Float64(f64::from_bits(*bits)),
        (D::Date, S::Date(value)) => A::Date(*value),
        (D::Time, S::Time(value)) => A::Time(*value),
        (D::Datetime(unit, zone), S::Datetime(value)) => {
            A::DatetimeOwned(*value, *unit, zone.clone().map(Arc::new))
        }
        (D::Duration(unit), S::Duration(value)) => A::Duration(*value, *unit),
        (D::List(element), S::List(values)) => {
            let values = values
                .iter()
                .map(|value| native_value(element, value.value()))
                .collect::<Result<Vec<_>, _>>()?;
            A::List(
                Series::from_any_values_and_dtype("".into(), &values, element, true)
                    .map_err(EngineError::backend)?,
            )
        }
        _ => {
            return Err(EngineError::request(
                "",
                format!("the scalar value does not match {dtype}"),
            ));
        }
    })
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use dageist_engine_contract::{
        Dtype, HandleError, HandleOwner, InputFacts, ListOrigin, RequestContext, TimeUnit,
    };
    use polars::prelude::{IntoLazy, LazyFrame, col, df};

    use super::*;

    fn scalar(dtype: Dtype, value: ScalarValue) -> Scalar {
        Scalar::new(dtype, value).expect("a checked scalar")
    }

    fn broken_frame(engine: &InProcessEngine) -> dageist_engine_contract::Frame {
        engine.frame_from_lazy(
            df!("present" => [1_i64])
                .expect("a table")
                .lazy()
                .select([col("absent")]),
        )
    }

    /// The lazy frame of `rows` texts of which column `s` is padded to the `length` characters its
    /// column `n` holds, by the builder of the call, as a document builds it.
    fn padded(rows: usize, length: i64) -> LazyFrame {
        use crate::catalog::{Argument, Arguments, Build, builder};

        let entry = dageist_catalog::entry("Expr.str.pad_start").expect("an entry");
        let arguments = Arguments::for_entry(entry, [("length", Argument::Expression(col("n")))])
            .expect("a length");
        let Some(Build::Expression(build)) = builder(&entry.id()) else {
            panic!("pad_start is a method");
        };
        let pad = build(col("s"), &arguments).expect("a padding");
        df!("s" => vec!["a"; rows], "n" => vec![length; rows])
            .expect("a table")
            .lazy()
            .with_column(pad)
    }

    #[test]
    fn a_column_another_node_makes_of_more_than_the_budget_is_refused_as_the_limit_it_passed() {
        let engine = InProcessEngine::new();
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        // A text of two million characters, which the rows decide, passes the budget.
        let error = read_column(&engine, &padded(1, 2_000_000), "s", &request)
            .expect_err("a padding of more than the budget is refused");
        let InputError::Unreadable(error) = error else {
            panic!("expected an unreadable column: {error}");
        };
        assert_eq!(
            error.limit().map(|exceeded| exceeded.limit()),
            Some(dageist_engine_contract::limits::Limit::MadeCharacters),
            "{error}"
        );
        // The same call that makes less is read.
        assert!(read_column(&engine, &padded(3, 5), "s", &request).is_ok());
    }

    #[test]
    fn binding_facts_separate_a_schema_rejection_from_request_cancellation() {
        let engine = InProcessEngine::new();
        let mut inputs = Inputs::new();
        inputs
            .add_frame("other", "Other", &broken_frame(&engine))
            .expect("binding a frame does not ask for its schema");
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let facts = inputs.facts(&engine, &request);

        assert!(
            facts
                .table_schema("other")
                .expect("a native schema rejection leaves the schema unknown")
                .is_none()
        );
        request.cancel();
        assert!(
            facts
                .table_schema("other")
                .expect_err("cancellation is distinct from unknown schema")
                .is_cancelled()
        );
    }

    #[test]
    fn input_descriptions_check_foreign_handles_before_asking_for_a_schema() {
        let engine = InProcessEngine::new();
        let mut inputs = Inputs::new();
        inputs
            .add_frame("a", "Broken", &broken_frame(&engine))
            .expect("a frame");
        let foreign = ConnectedColumn::with_payload(&HandleOwner::new(), (), Dtype::Int64);
        inputs
            .add_list("z", ListOrigin::Parameter, foreign)
            .expect("a list");

        let error = describe_inputs(&engine, &inputs).expect_err("a foreign handle");
        let InputError::Unreadable(error) = error else {
            panic!("expected an unreadable input: {error}");
        };
        assert_eq!(
            error
                .source()
                .and_then(|source| source.downcast_ref::<HandleError>()),
            Some(&HandleError::ForeignOwner)
        );
    }

    #[test]
    fn input_scalars_keep_logical_dtypes_and_exact_payloads_in_polars() {
        let time = Dtype::Datetime(TimeUnit::Microseconds, Some("Europe/Berlin".to_owned()));
        let element = Dtype::List(Box::new(Dtype::Int16));
        let nested = scalar(
            Dtype::List(Box::new(element.clone())),
            ScalarValue::List(vec![
                scalar(element.clone(), ScalarValue::Null),
                scalar(
                    element,
                    ScalarValue::List(vec![
                        scalar(Dtype::Int16, ScalarValue::Integer(-2)),
                        scalar(Dtype::Int16, ScalarValue::Null),
                    ]),
                ),
            ]),
        );
        for checked in [
            scalar(Dtype::Int64, ScalarValue::Null),
            scalar(Dtype::UInt128, ScalarValue::Unsigned(u128::MAX)),
            scalar(Dtype::Float16, ScalarValue::Float16(0x7e03)),
            scalar(Dtype::Float32, ScalarValue::Float32(0x8000_0000)),
            scalar(Dtype::Float64, ScalarValue::Float64(0x7ff8_0000_0000_0003)),
            scalar(time.clone(), ScalarValue::Null),
            scalar(time, ScalarValue::Datetime(-1)),
            nested,
        ] {
            let native = native_scalar(&checked).expect("the binding has a native scalar");
            assert_eq!(
                from_polars_scalar(&native).expect("the exact scalar can be read back"),
                checked
            );
        }
    }
}
