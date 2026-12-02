//! The environment a worker process is launched with, as data the launching host supplies.

use std::ffi::OsString;

/// One change to the environment a worker inherits from the process that launches it.
///
/// A launch lists its changes in order, and a later change to a name overrides an earlier one.
/// What no change names stays as the launching process has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvironmentChange {
    /// The worker sees this variable set to this value, whatever the launching process has.
    Set {
        /// The variable's name.
        name: OsString,
        /// The value the worker sees.
        value: OsString,
    },
    /// The worker does not see this variable, whatever the launching process has.
    Remove {
        /// The variable's name.
        name: OsString,
    },
}

impl EnvironmentChange {
    /// Sets the variable for the worker.
    #[must_use]
    pub fn set(name: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        Self::Set {
            name: name.into(),
            value: value.into(),
        }
    }

    /// Hides the variable from the worker.
    #[must_use]
    pub fn remove(name: impl Into<OsString>) -> Self {
        Self::Remove { name: name.into() }
    }
}
