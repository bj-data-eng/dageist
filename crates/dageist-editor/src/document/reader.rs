//! Judging the reader of the start of a query before the engine reads by it: which file it
//! reads.

use std::fmt;
use std::path::{Path, PathBuf};

use dageist_catalog::allowed::{rule_refusal, rule_refusal_because};
use dageist_catalog::call::path_refused;
use dageist_engine_contract::{BuildError, Call, Location, Refusal, Rule, Segment, Value};

/// The parameter of a reader that names its file.
const SOURCE: &str = "source";

/// Why the reader of a start cannot read, and where in the start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReaderRefusal {
    location: Location,
    refusal: Refusal,
}

impl ReaderRefusal {
    fn at_the_source(refusal: Refusal) -> Self {
        Self {
            location: Location::of_start().then(Segment::Parameter(SOURCE.to_owned())),
            refusal,
        }
    }

    /// Where, in the start.
    #[must_use]
    pub const fn location(&self) -> &Location {
        &self.location
    }

    /// Why.
    #[must_use]
    pub const fn refusal(&self) -> &Refusal {
        &self.refusal
    }
}

impl fmt::Display for ReaderRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.location, self.refusal)
    }
}

impl std::error::Error for ReaderRefusal {}

/// The absolute path of the one file that `call`, the call of a reader, reads. A relative path is
/// inside `folder`, the folder of the workspace.
///
/// The rules on the text of a path are judged here and not where a document is read, so that one
/// path that they refuse does not stop a workspace from opening. The kind of the file at the path
/// is the engine's to judge.
///
/// # Errors
///
/// When the call gives no path, when a rule refuses the path, or when it is relative and there is
/// no folder.
pub fn reader_file(call: &Call, folder: Option<&Path>) -> Result<PathBuf, ReaderRefusal> {
    let Some(Value::Path(text)) = call.argument(SOURCE) else {
        let missing = BuildError::Missing {
            parameter: SOURCE.into(),
        };
        return Err(ReaderRefusal::at_the_source(Refusal::structure(
            missing.to_string(),
        )));
    };
    let refused = |rule: Rule| {
        ReaderRefusal::at_the_source(if text.is_empty() {
            rule_refusal(rule)
        } else {
            rule_refusal_because(rule, &format_args!("The path is `{text}`."))
        })
    };
    if let Some(rule) = path_refused(text) {
        return Err(refused(rule));
    }
    let path = Path::new(text);
    if path.is_absolute() {
        return Ok(path.to_owned());
    }
    folder
        .map(|folder| folder.join(path))
        .ok_or_else(|| refused(Rule::RelativePathNeedsAWorkspace))
}
