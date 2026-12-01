//! Resolving wire bindings to native pins before the operation can wait.

use dageist_engine_contract::wire::{WireInput, WireInputs};
use dageist_engine_contract::{InputError, Inputs};

use super::{WorkerError, resources::Resources};

pub(super) fn admit(
    mut wire: WireInputs,
    resources: &Resources,
) -> Result<Result<Inputs, InputError>, WorkerError> {
    wire.validate().map_err(WorkerError::Model)?;
    wire.0.sort_unstable_by(|a, b| name(a).cmp(name(b)));
    let mut inputs = Inputs::new();
    let mut rejected = None;
    for binding in wire.0 {
        let admitted = match binding {
            WireInput::Table { name, node, frame } => resources
                .frame(frame)?
                .map_err(InputError::Unreadable)
                .and_then(|frame| {
                    inputs
                        .add_frame(name, node, &frame)
                        .map_err(InputError::from)
                }),
            WireInput::Value { name, value } => {
                let scalar = value.into_model().map_err(WorkerError::Model)?;
                inputs.add_parameter(name, scalar).map_err(InputError::from)
            }
            WireInput::List {
                name,
                origin,
                column,
            } => resources
                .column(column)?
                .map_err(InputError::Unreadable)
                .and_then(|column| {
                    inputs
                        .add_list(name, origin.into(), column)
                        .map_err(InputError::from)
                }),
        };
        // A missing resource is a domain rejection. A later malformed
        // binding is still a wire fault and is checked before returning it.
        if rejected.is_none() {
            rejected = admitted.err();
        }
    }
    Ok(rejected.map_or_else(|| Ok(inputs), Err))
}

fn name(input: &WireInput) -> &str {
    match input {
        WireInput::Table { name, .. }
        | WireInput::Value { name, .. }
        | WireInput::List { name, .. } => name,
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU64;

    use dageist_engine_contract::wire::{Epoch, HandleKind, WireHandle, WireListOrigin};

    use super::*;

    #[test]
    fn a_missing_binding_cannot_hide_a_later_invalid_wire_reference() {
        let epoch = Epoch::new(1).expect("an epoch");
        let foreign = Epoch::new(2).expect("another epoch");
        let token = NonZeroU64::new(1).expect("a token");
        let bindings = WireInputs(vec![
            WireInput::Table {
                name: "a_missing".into(),
                node: "orders".into(),
                frame: WireHandle::new(epoch, token, HandleKind::Frame),
            },
            WireInput::List {
                name: "z_foreign".into(),
                origin: WireListOrigin::Parameter,
                column: WireHandle::new(foreign, token, HandleKind::ConnectedColumn),
            },
        ]);
        assert!(matches!(
            admit(bindings, &Resources::new(epoch)),
            Err(WorkerError::Protocol("resource handle has the wrong epoch"))
        ));
    }
}
