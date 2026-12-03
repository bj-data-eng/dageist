//! The resources the host gives an engine worker: how many threads it runs on, the memory past
//! which it stops and the memory past which it spills to disk.
//!
//! The host chooses them once, when it starts, and launches the worker with them. Each is
//! optional, and one that is not chosen is the engine's own default. They are values of the
//! application, not of an engine: the engine's side turns them into whatever it reads, so that a
//! settings panel can offer them without naming an engine.

use std::error::Error;
use std::fmt;
use std::num::{NonZeroU8, NonZeroU32, NonZeroU64};

/// A setting that is not a value the engine can be given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingError {
    /// A worker cannot run on no threads.
    NoThreads,
    /// An amount of memory cannot be no megabytes.
    NoMegabytes,
    /// A share of the machine's memory is from one percent to all of it.
    PercentOutOfRange(u8),
}

impl fmt::Display for SettingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoThreads => formatter.write_str("a worker needs at least one thread"),
            Self::NoMegabytes => formatter.write_str("an amount of memory is at least a megabyte"),
            Self::PercentOutOfRange(percent) => write!(
                formatter,
                "{percent} percent is not a share of the machine's memory: it is from 1 to 100"
            ),
        }
    }
}

impl Error for SettingError {}

/// How many threads the engine runs its work on: at least one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ThreadCount(NonZeroU32);

impl ThreadCount {
    /// `threads` threads.
    ///
    /// # Errors
    ///
    /// [`SettingError::NoThreads`] for none.
    pub const fn new(threads: u32) -> Result<Self, SettingError> {
        match NonZeroU32::new(threads) {
            Some(threads) => Ok(Self(threads)),
            None => Err(SettingError::NoThreads),
        }
    }

    /// The number of threads.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0.get()
    }
}

impl TryFrom<u32> for ThreadCount {
    type Error = SettingError;

    fn try_from(threads: u32) -> Result<Self, SettingError> {
        Self::new(threads)
    }
}

/// An amount of memory in megabytes of a million bytes each, at least one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Megabytes(NonZeroU64);

impl Megabytes {
    /// `megabytes` megabytes.
    ///
    /// # Errors
    ///
    /// [`SettingError::NoMegabytes`] for none.
    pub const fn new(megabytes: u64) -> Result<Self, SettingError> {
        match NonZeroU64::new(megabytes) {
            Some(megabytes) => Ok(Self(megabytes)),
            None => Err(SettingError::NoMegabytes),
        }
    }

    /// The number of megabytes.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0.get()
    }
}

impl TryFrom<u64> for Megabytes {
    type Error = SettingError;

    fn try_from(megabytes: u64) -> Result<Self, SettingError> {
        Self::new(megabytes)
    }
}

/// A share of the machine's memory in whole percent, from 1 to 100.
///
/// The machine's memory is the one the engine itself reckons, which is the memory it may use
/// where the system limits it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MachinePercent(NonZeroU8);

impl MachinePercent {
    /// `percent` percent of the machine's memory.
    ///
    /// # Errors
    ///
    /// [`SettingError::PercentOutOfRange`] for none and for more than all of it.
    pub const fn new(percent: u8) -> Result<Self, SettingError> {
        match NonZeroU8::new(percent) {
            Some(percent) if percent.get() <= 100 => Ok(Self(percent)),
            _ => Err(SettingError::PercentOutOfRange(percent)),
        }
    }

    /// The share, in percent.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0.get()
    }
}

impl TryFrom<u8> for MachinePercent {
    type Error = SettingError;

    fn try_from(percent: u8) -> Result<Self, SettingError> {
        Self::new(percent)
    }
}

/// An amount of memory, either fixed or a share of what the machine has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MemoryAmount {
    /// Exactly this much.
    Fixed(Megabytes),
    /// This share of the machine's memory.
    Share(MachinePercent),
}

impl From<Megabytes> for MemoryAmount {
    fn from(megabytes: Megabytes) -> Self {
        Self::Fixed(megabytes)
    }
}

impl From<MachinePercent> for MemoryAmount {
    fn from(percent: MachinePercent) -> Self {
        Self::Share(percent)
    }
}

/// The resources a worker is launched with, each optional: what is not chosen is the engine's
/// default.
///
/// A worker that passes `memory_stop` ends, and the client reports that it ran out of memory.
/// Where the engine spills to disk to stay within a budget, a `memory_stop` under the budget
/// stops a query the engine would have kept within it, so the stop is chosen above the budget.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct EngineSettings {
    threads: Option<ThreadCount>,
    memory_stop: Option<MemoryAmount>,
    spill_budget: Option<MemoryAmount>,
}

impl EngineSettings {
    /// Settings that choose nothing: the engine's own defaults.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            threads: None,
            memory_stop: None,
            spill_budget: None,
        }
    }

    /// These settings with the worker running on `threads` threads.
    #[must_use]
    pub const fn with_threads(mut self, threads: ThreadCount) -> Self {
        self.threads = Some(threads);
        self
    }

    /// These settings with the worker stopping once it holds more than `amount` of memory.
    #[must_use]
    pub fn with_memory_stop(mut self, amount: impl Into<MemoryAmount>) -> Self {
        self.memory_stop = Some(amount.into());
        self
    }

    /// These settings with the engine spilling to disk to stay within `amount` of memory.
    #[must_use]
    pub fn with_spill_budget(mut self, amount: impl Into<MemoryAmount>) -> Self {
        self.spill_budget = Some(amount.into());
        self
    }

    /// The threads the worker runs on, where chosen.
    #[must_use]
    pub const fn threads(&self) -> Option<ThreadCount> {
        self.threads
    }

    /// The memory past which the worker stops, where chosen.
    #[must_use]
    pub const fn memory_stop(&self) -> Option<MemoryAmount> {
        self.memory_stop
    }

    /// The memory the engine spills to disk to stay within, where chosen.
    #[must_use]
    pub const fn spill_budget(&self) -> Option<MemoryAmount> {
        self.spill_budget
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_count_or_an_amount_of_nothing_is_refused() {
        assert_eq!(ThreadCount::new(0), Err(SettingError::NoThreads));
        assert_eq!(Megabytes::new(0), Err(SettingError::NoMegabytes));
        assert_eq!(ThreadCount::new(8).map(ThreadCount::get), Ok(8));
        assert_eq!(Megabytes::new(1).map(Megabytes::get), Ok(1));
    }

    #[test]
    fn a_share_of_the_machine_is_from_one_percent_to_all_of_it() {
        for refused in [0, 101, 255] {
            assert_eq!(
                MachinePercent::try_from(refused),
                Err(SettingError::PercentOutOfRange(refused))
            );
        }
        for chosen in [1, 50, 100] {
            assert_eq!(
                MachinePercent::new(chosen).map(MachinePercent::get),
                Ok(chosen)
            );
        }
    }

    #[test]
    fn settings_that_choose_nothing_are_the_default_and_each_choice_is_kept() {
        let none = EngineSettings::default();
        assert_eq!(none, EngineSettings::new());
        assert!(none.threads().is_none() && none.memory_stop().is_none());
        assert!(none.spill_budget().is_none());

        let threads = ThreadCount::new(3).unwrap();
        let stop = Megabytes::new(900).unwrap();
        let spill = MachinePercent::new(40).unwrap();
        let chosen = EngineSettings::new()
            .with_threads(threads)
            .with_memory_stop(stop)
            .with_spill_budget(spill);
        assert_eq!(chosen.threads(), Some(threads));
        assert_eq!(chosen.memory_stop(), Some(MemoryAmount::Fixed(stop)));
        assert_eq!(chosen.spill_budget(), Some(MemoryAmount::Share(spill)));
    }
}
