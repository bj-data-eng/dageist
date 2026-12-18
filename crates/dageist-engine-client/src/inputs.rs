use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::wire::{
    ModelError, WireHandle, WireInput, WireInputs, WireListOrigin, WireOperation, WireScalar,
};
use dageist_engine_contract::{
    ConnectedColumn, EngineError, Frame, InputBinding, InputDescription, InputError, Inputs,
    Origin, RequestContext, Scalar,
};

use crate::EngineClient;
use crate::failure::WorkerFailure;
use crate::frames::FrameLeases;
use crate::request::{Demand, InputPin, Response, call};

impl EngineClient {
    /// Reads a column from a frame owned by this worker.
    ///
    /// # Errors
    ///
    /// Returns a local ownership or generation error, an unreadable column, or a request
    /// or transport failure.
    pub fn read_column(
        &self,
        request: &RequestContext,
        frame: &Frame,
        column: &str,
    ) -> Result<ConnectedColumn, QueryError<InputError>> {
        request.check()?;
        let handle = self.frames.wire_handle(frame);
        request.check()?;
        let handle = handle.map_err(input_handle_error)?;
        match self.input_operation(request, || {
            Ok(Demand::operation(
                WireOperation::ReadColumn {
                    frame: handle,
                    column: column.to_owned(),
                },
                vec![InputPin::Frame {
                    _lease: frame.clone(),
                }],
            ))
        })? {
            Response::ReadColumn(outcome) => outcome,
            _ => Err(wrong_reply()),
        }
    }

    /// Reads a parameter using the worker's authored dtype and value grammar.
    ///
    /// # Errors
    ///
    /// Returns the worker's refusal of an unreadable parameter or a request or
    /// transport failure.
    pub fn parse_parameter(
        &self,
        request: &RequestContext,
        dtype: &str,
        string: &str,
    ) -> Result<Scalar, QueryError<InputError>> {
        match self.input_operation(request, || {
            Ok(Demand::operation(
                WireOperation::ParseParameter {
                    dtype: dtype.to_owned(),
                    text: string.to_owned(),
                },
                Vec::new(),
            ))
        })? {
            Response::ParseParameter(outcome) => outcome,
            _ => Err(wrong_reply()),
        }
    }

    /// Describes the named inputs in name order with the worker's displayed values.
    ///
    /// # Errors
    ///
    /// Returns a local ownership or generation error, a worker refusal, or a request
    /// or transport failure.
    pub fn describe_inputs(
        &self,
        request: &RequestContext,
        inputs: &Inputs,
    ) -> Result<Vec<InputDescription>, QueryError<InputError>> {
        request.check()?;
        let inputs = prepare_inputs(&self.frames, inputs);
        request.check()?;
        let inputs = inputs.map_err(input_handle_error)?;
        match self.input_operation(request, || {
            let (inputs, pins) = encode_inputs(inputs)?;
            Ok(Demand::operation(
                WireOperation::DescribeInputs(inputs),
                pins,
            ))
        })? {
            Response::DescribeInputs(outcome) => outcome,
            _ => Err(wrong_reply()),
        }
    }

    fn input_operation(
        &self,
        request: &RequestContext,
        demand: impl FnOnce() -> Result<Demand, ModelError>,
    ) -> Result<Response, QueryError<InputError>> {
        call(self, request, || {
            demand().map_err(WorkerFailure::Model).map_err(Into::into)
        })
        .map_err(QueryError::Engine)
    }
}

fn input_handle_error(error: QueryError<EngineError>) -> QueryError<InputError> {
    match error {
        QueryError::Rejected(error) => QueryError::Rejected(InputError::Unreadable(error)),
        QueryError::Engine(error) => QueryError::Engine(error),
    }
}

fn wrong_reply() -> QueryError<InputError> {
    QueryError::Engine(WorkerFailure::Unexpected("reply for the input operation").into())
}

pub(crate) struct PreparedInput<'a> {
    name: &'a str,
    binding: PreparedBinding<'a>,
}

enum PreparedBinding<'a> {
    Table {
        node: &'a str,
        frame: WireHandle,
        pin: Frame,
    },
    Value(&'a Scalar),
    List {
        origin: WireListOrigin,
        column: WireHandle,
        pin: ConnectedColumn,
    },
}

pub(crate) fn prepare_inputs<'a>(
    frames: &FrameLeases,
    inputs: &'a Inputs,
) -> Result<Vec<PreparedInput<'a>>, QueryError<EngineError>> {
    inputs
        .iter()
        .map(|(name, origin, binding)| {
            let binding = match (origin, binding) {
                (Origin::Node(node), InputBinding::Table(frame)) => PreparedBinding::Table {
                    node,
                    frame: frames.wire_handle(frame)?,
                    pin: frame.clone(),
                },
                (Origin::Parameter, InputBinding::Value(value)) => PreparedBinding::Value(value),
                (Origin::Column { node, column }, InputBinding::List(values)) => {
                    PreparedBinding::List {
                        origin: WireListOrigin::Column {
                            node: node.clone(),
                            column: column.clone(),
                        },
                        column: frames.column_handle(values)?,
                        pin: values.clone(),
                    }
                }
                (Origin::Parameter, InputBinding::List(values)) => PreparedBinding::List {
                    origin: WireListOrigin::Parameter,
                    column: frames.column_handle(values)?,
                    pin: values.clone(),
                },
                _ => {
                    return Err(QueryError::Engine(
                        WorkerFailure::Unexpected("input binding origin").into(),
                    ));
                }
            };
            Ok(PreparedInput { name, binding })
        })
        .collect()
}

pub(crate) fn encode_inputs(
    inputs: Vec<PreparedInput<'_>>,
) -> Result<(WireInputs, Vec<InputPin>), ModelError> {
    let mut wire = Vec::with_capacity(inputs.len());
    let mut pins = Vec::new();
    for input in inputs {
        let (binding, pin) = input.encode()?;
        wire.push(binding);
        pins.extend(pin);
    }
    Ok((WireInputs(wire), pins))
}

impl PreparedInput<'_> {
    fn encode(self) -> Result<(WireInput, Option<InputPin>), ModelError> {
        let name = self.name.to_owned();
        Ok(match self.binding {
            PreparedBinding::Table { node, frame, pin } => (
                WireInput::Table {
                    name,
                    node: node.to_owned(),
                    frame,
                },
                Some(InputPin::Frame { _lease: pin }),
            ),
            PreparedBinding::Value(value) => (
                WireInput::Value {
                    name,
                    value: WireScalar::from_model(value)?,
                },
                None,
            ),
            PreparedBinding::List {
                origin,
                column,
                pin,
            } => (
                WireInput::List {
                    name,
                    origin,
                    column,
                },
                Some(InputPin::ConnectedColumn { _lease: pin }),
            ),
        })
    }
}
