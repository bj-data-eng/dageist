//! How long the host lets each kind of work take.
//!
//! The host chooses the time of every request it makes of the engine, because it knows what the
//! work is for. The engine and its client hold a request to the deadline it carries and supply
//! none of their own, so a command starts its work with [`Work::request`], once, and every engine
//! call the command makes shares that deadline.

use std::time::Duration;

use dageist_engine_contract::RequestContext;

/// A kind of work the host asks of the engine, with the time the whole of it may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Work {
    /// A question about the steps, such as which calls fit a position.
    Question,
    /// Working the graph out, with the run of a document or a read of a node that comes with
    /// it. The deadline covers every engine call of the work, including the walk the core makes
    /// again once after the engine ended: the second walk has only what the first left.
    Graph,
    /// Opening a table: generating the sample where it is not yet stored, and loading a window
    /// or opening the stored result.
    OpenTable,
    /// Reading one block of the open table.
    ReadBlock,
    /// Starting the engine, or starting it again at the view's request, until it is ready.
    Startup,
    /// One reading of the machine's and the worker's memory, which the view takes again and
    /// again. The worker answers it beside its work, so a reading that takes longer than this is
    /// one the view does without: it shows the figures of the system and no count.
    Memory,
}

impl Work {
    /// The time all of this work may take.
    pub(crate) const fn budget(self) -> Duration {
        Duration::from_secs(match self {
            Self::Memory => 2,
            Self::Startup => 5,
            Self::Question => 30,
            Self::Graph | Self::ReadBlock => 60,
            // The sample's generation has had up to two minutes and the load of a window one.
            Self::OpenTable => 180,
        })
    }

    /// A request that must finish within the budget of this work, counted from now.
    pub(crate) fn request(self) -> RequestContext {
        RequestContext::within(self.budget())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    #[test]
    fn a_request_made_for_a_work_has_the_deadline_of_its_budget() {
        for (work, seconds) in [
            (Work::Question, 30),
            (Work::Graph, 60),
            (Work::OpenTable, 180),
            (Work::ReadBlock, 60),
            (Work::Startup, 5),
            (Work::Memory, 2),
        ] {
            let before = Instant::now();
            let request = work.request();
            let after = Instant::now();
            assert_eq!(work.budget(), Duration::from_secs(seconds), "{work:?}");
            assert!(request.deadline() >= before + work.budget(), "{work:?}");
            assert!(request.deadline() <= after + work.budget(), "{work:?}");
        }
    }
}
