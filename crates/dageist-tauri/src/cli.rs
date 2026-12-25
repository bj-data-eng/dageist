//! The command line: which of the binary's jobs to run.
//!
//! The binary has no command-line design yet, so its few arguments are read
//! here with the standard library. With none it opens the application; the
//! subcommand `bridge` serves the host's commands to a browser instead.

use std::ffi::OsString;
use std::fmt;
use std::path::PathBuf;

/// The port the bridge listens on unless it is given one.
pub const DEFAULT_BRIDGE_PORT: u16 = 7878;

/// What the usage message says, after the problem.
pub const USAGE: &str = "usage: dageist [bridge [--port <port>] [--from <folder>]]\n\
    \n  dageist                    open the application\
    \n  dageist bridge [--port N]  serve the host's commands to a browser on 127.0.0.1 (default port 7878)\
    \n    --from <folder>          serve a new copy of the workspace files in <folder>, and not the sample";

/// What the binary was asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invocation {
    /// Open the application window.
    Application,
    /// Serve the host's commands over HTTP on the loopback address, without a window.
    Bridge {
        port: u16,
        /// The folder whose workspace files are copied and served, or `None` for the sample.
        from: Option<PathBuf>,
    },
}

/// Why the arguments are not a command the binary knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UsageError {
    /// An argument that is not valid Unicode.
    NotUnicode,
    /// A first argument that names no subcommand.
    UnknownCommand(String),
    /// An option the subcommand does not take.
    UnknownOption(String),
    /// `--port` without a value.
    MissingPort,
    /// A `--port` value that is not a port number, 0 to 65535.
    InvalidPort(String),
    /// `--port` given twice.
    RepeatedPort,
    /// `--from` without a folder.
    MissingFolder,
    /// `--from` given twice.
    RepeatedFolder,
}

impl fmt::Display for UsageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotUnicode => write!(formatter, "an argument is not valid Unicode"),
            Self::UnknownCommand(name) => write!(formatter, "unknown command `{name}`"),
            Self::UnknownOption(name) => write!(formatter, "unknown option `{name}`"),
            Self::MissingPort => write!(formatter, "`--port` needs a port number"),
            Self::InvalidPort(value) => {
                write!(formatter, "`{value}` is not a port number from 0 to 65535")
            }
            Self::RepeatedPort => write!(formatter, "`--port` is given more than once"),
            Self::MissingFolder => write!(formatter, "`--from` needs a folder"),
            Self::RepeatedFolder => write!(formatter, "`--from` is given more than once"),
        }
    }
}

impl std::error::Error for UsageError {}

/// Reads the arguments after the program's name.
///
/// # Errors
///
/// Returns the first argument that is not part of a command the binary knows.
pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Invocation, UsageError> {
    let mut arguments = arguments.into_iter().map(|argument| {
        argument
            .into_string()
            .map_err(|_unreadable| UsageError::NotUnicode)
    });
    let Some(first) = arguments.next().transpose()? else {
        return Ok(Invocation::Application);
    };
    if first != "bridge" {
        return Err(UsageError::UnknownCommand(first));
    }
    let mut port = None;
    let mut from = None;
    while let Some(argument) = arguments.next().transpose()? {
        let folder = if argument == "--from" {
            Some(arguments.next().transpose()?.unwrap_or_default())
        } else {
            argument.strip_prefix("--from=").map(str::to_owned)
        };
        if let Some(folder) = folder {
            if folder.is_empty() {
                return Err(UsageError::MissingFolder);
            }
            if from.replace(PathBuf::from(folder)).is_some() {
                return Err(UsageError::RepeatedFolder);
            }
            continue;
        }
        let value = if argument == "--port" {
            arguments
                .next()
                .transpose()?
                .ok_or(UsageError::MissingPort)?
        } else if let Some(value) = argument.strip_prefix("--port=") {
            value.to_owned()
        } else {
            return Err(UsageError::UnknownOption(argument));
        };
        let number = value
            .parse::<u16>()
            .map_err(|_invalid| UsageError::InvalidPort(value))?;
        if port.replace(number).is_some() {
            return Err(UsageError::RepeatedPort);
        }
    }
    Ok(Invocation::Bridge {
        port: port.unwrap_or(DEFAULT_BRIDGE_PORT),
        from,
    })
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::PathBuf;

    use super::{DEFAULT_BRIDGE_PORT, Invocation, UsageError, parse};

    fn arguments(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    #[test]
    fn no_arguments_open_the_application() {
        assert_eq!(parse(arguments(&[])), Ok(Invocation::Application));
    }

    #[test]
    fn the_bridge_listens_on_its_default_port_unless_given_one() {
        assert_eq!(
            parse(arguments(&["bridge"])),
            Ok(Invocation::Bridge {
                port: DEFAULT_BRIDGE_PORT,
                from: None,
            })
        );
    }

    #[test]
    fn the_bridge_takes_a_port_as_a_separate_argument_or_after_an_equals_sign() {
        let expected = Ok(Invocation::Bridge {
            port: 9000,
            from: None,
        });

        assert_eq!(parse(arguments(&["bridge", "--port", "9000"])), expected);
        assert_eq!(parse(arguments(&["bridge", "--port=9000"])), expected);
    }

    #[test]
    fn port_zero_asks_the_system_for_a_free_port() {
        assert_eq!(
            parse(arguments(&["bridge", "--port", "0"])),
            Ok(Invocation::Bridge {
                port: 0,
                from: None,
            })
        );
    }

    #[test]
    fn the_bridge_takes_a_folder_beside_a_port_in_either_order() {
        let expected = Ok(Invocation::Bridge {
            port: 9000,
            from: Some(PathBuf::from("samples/a folder")),
        });

        assert_eq!(
            parse(arguments(&[
                "bridge",
                "--port",
                "9000",
                "--from",
                "samples/a folder"
            ])),
            expected
        );
        assert_eq!(
            parse(arguments(&[
                "bridge",
                "--from=samples/a folder",
                "--port=9000"
            ])),
            expected
        );
    }

    #[test]
    fn a_folder_option_without_a_folder_or_given_twice_is_refused() {
        for lacking in [&["bridge", "--from"][..], &["bridge", "--from="][..]] {
            assert_eq!(parse(arguments(lacking)), Err(UsageError::MissingFolder));
        }
        assert_eq!(
            parse(arguments(&["bridge", "--from", "a", "--from=b"])),
            Err(UsageError::RepeatedFolder)
        );
    }

    #[test]
    fn a_port_that_is_not_a_port_number_is_refused_with_the_argument_given() {
        for port in ["http", "65536", "-1", "", "8 080"] {
            assert_eq!(
                parse(arguments(&["bridge", "--port", port])),
                Err(UsageError::InvalidPort(port.to_owned())),
                "port {port:?}"
            );
        }
    }

    #[test]
    fn a_port_option_without_a_value_is_refused() {
        assert_eq!(
            parse(arguments(&["bridge", "--port"])),
            Err(UsageError::MissingPort)
        );
    }

    #[test]
    fn a_port_given_twice_is_refused() {
        assert_eq!(
            parse(arguments(&["bridge", "--port", "1", "--port=2"])),
            Err(UsageError::RepeatedPort)
        );
    }

    #[test]
    fn an_unknown_option_or_command_is_refused_by_name() {
        assert_eq!(
            parse(arguments(&["bridge", "--host", "0.0.0.0"])),
            Err(UsageError::UnknownOption("--host".to_owned()))
        );
        assert_eq!(
            parse(arguments(&["bridge", "9000"])),
            Err(UsageError::UnknownOption("9000".to_owned()))
        );
        assert_eq!(
            parse(arguments(&["serve"])),
            Err(UsageError::UnknownCommand("serve".to_owned()))
        );
        assert_eq!(
            parse(arguments(&["--port", "9000"])),
            Err(UsageError::UnknownCommand("--port".to_owned()))
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_argument_that_is_not_unicode_is_refused() {
        use std::os::unix::ffi::OsStringExt;

        assert_eq!(
            parse([OsString::from_vec(vec![0xff, 0xfe])]),
            Err(UsageError::NotUnicode)
        );
    }
}
