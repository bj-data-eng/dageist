//! Connection-scoped wire identifiers and resource references.

use std::num::NonZeroU64;

use serde::{Deserialize, Serialize};

use super::model::ModelError;

macro_rules! identifier {
    ($(#[$attribute:meta])* $name:ident) => {
        $(#[$attribute])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(NonZeroU64);

        impl $name {
            /// Constructs an identifier from a nonzero wire value.
            #[must_use]
            pub const fn new(value: u64) -> Option<Self> {
                match NonZeroU64::new(value) {
                    Some(value) => Some(Self(value)),
                    None => None,
                }
            }

            /// Returns the unsigned wire value.
            #[must_use]
            pub const fn get(self) -> u64 {
                self.0.get()
            }
        }
    };
}

identifier!(
    /// The nonzero epoch of a worker connection.
    Epoch
);
identifier!(
    /// The correlation identifier for one request in an epoch.
    RequestId
);
identifier!(
    /// An addressed byte stream within a request.
    StreamId
);

/// The resource category carried by a wire token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HandleKind {
    /// A lazy frame.
    Frame,
    /// A materialized working window.
    WorkingRows,
    /// A connected column or parameter list.
    ConnectedColumn,
    /// A materialized table.
    Table,
    /// A stored Parquet table.
    ParquetTable,
}

/// A token for a resource in one connection's epoch.
///
/// The client checks its local owner before sending a token. The worker owns
/// the lifetime and lookup of the resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireHandle {
    epoch: Epoch,
    token: NonZeroU64,
    kind: HandleKind,
}

impl WireHandle {
    /// Constructs the portable reference issued for a resource.
    #[must_use]
    pub const fn new(epoch: Epoch, token: NonZeroU64, kind: HandleKind) -> Self {
        Self { epoch, token, kind }
    }

    /// The issuing connection epoch.
    #[must_use]
    pub const fn epoch(self) -> Epoch {
        self.epoch
    }

    /// The resource's token in the issuing connection.
    #[must_use]
    pub const fn token(self) -> NonZeroU64 {
        self.token
    }

    /// The resource category.
    #[must_use]
    pub const fn kind(self) -> HandleKind {
        self.kind
    }

    /// Checks the kind before the reference enters an operation.
    ///
    /// # Errors
    ///
    /// Returns a model error when the reference names a different kind.
    pub fn require_kind(self, expected: HandleKind) -> Result<(), ModelError> {
        if self.kind != expected {
            return Err(ModelError::invalid(
                "handle kind",
                format!("expected {expected:?}, got {:?}", self.kind),
            ));
        }
        Ok(())
    }
}
