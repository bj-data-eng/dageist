//! Which of the adapter's sources its build identity covers.
//!
//! The identity covers what the worker runs, so a change to a test does not change it. The build
//! script reads every source file of the adapter and leaves out what only a test build compiles:
//! a module declared under `#[cfg(test)]`, with the files below it, and a module of tests that
//! ends a file, which rustfmt keeps at the left margin from its first line to its last. Where a
//! file does not end that way, the whole of it is covered: more than the production code is safe,
//! less is not.

use std::path::{Path, PathBuf};

/// The names of the modules `source` declares under `#[cfg(test)]` with a semicolon, as
/// `#[cfg(test)]` and `mod tests;` on lines of their own do.
pub(super) fn test_only_modules(source: &str) -> Vec<String> {
    let mut lines = source.lines().map(str::trim).peekable();
    let mut found = Vec::new();
    while let Some(line) = lines.next() {
        if line != "#[cfg(test)]" {
            continue;
        }
        let Some(next) = lines.peek() else { break };
        let declaration = next
            .strip_prefix("pub(crate) ")
            .or_else(|| next.strip_prefix("pub(super) "))
            .or_else(|| next.strip_prefix("pub "))
            .unwrap_or(next);
        if let Some(name) = declaration
            .strip_prefix("mod ")
            .and_then(|rest| rest.strip_suffix(';'))
        {
            found.push(name.trim().to_owned());
        }
    }
    found
}

/// The file and the directory that the module `name`, declared in the file `source`, is: the
/// file `name.rs` and the directory `name`, which hold it beside `mod.rs`, `lib.rs` or
/// `main.rs`, and below the directory of `source` otherwise.
pub(super) fn test_only_paths(source: &Path, name: &str) -> [PathBuf; 2] {
    let base = match source.file_name().and_then(|file| file.to_str()) {
        Some("mod.rs" | "lib.rs" | "main.rs") => source.parent().map(Path::to_path_buf),
        _ => Some(source.with_extension("")),
    }
    .unwrap_or_default();
    [base.join(format!("{name}.rs")), base.join(name)]
}

/// `source` without a module of tests that ends it, if one does.
///
/// The module is `#[cfg(test)]` and `mod name {` at the left margin, and every line after them
/// is empty or indented, but for the closing brace, which is the last line there is.
pub(super) fn without_trailing_tests(source: &str) -> &str {
    let mut offset = 0;
    let mut marker = None;
    let lines: Vec<&str> = source.split_inclusive('\n').collect();
    for (at, line) in lines.iter().enumerate() {
        if line.trim_end() == "#[cfg(test)]"
            && lines
                .get(at + 1)
                .is_some_and(|next| next.starts_with("mod ") && next.trim_end().ends_with(" {"))
            && closes_the_file(&lines[at + 2..])
        {
            marker = Some(offset);
            break;
        }
        offset += line.len();
    }
    marker.map_or(source, |end| &source[..end])
}

/// Whether the lines that follow the opening of a module end it and the file: each is empty or
/// indented, and the last that is not empty is the closing brace.
fn closes_the_file(rest: &[&str]) -> bool {
    let mut last_non_empty = None;
    for (at, line) in rest.iter().enumerate() {
        let line = line.trim_end();
        if line.is_empty() {
            continue;
        }
        if !line.starts_with(char::is_whitespace) && line != "}" {
            return false;
        }
        last_non_empty = Some((at, line));
    }
    match last_non_empty {
        Some((at, line)) => {
            line == "}" && rest[..at].iter().all(|earlier| earlier.trim_end() != "}")
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_of_tests_that_ends_the_file_is_left_out() {
        let source = "fn run() {}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn it() {\n        assert!(true);\n    }\n}\n";
        assert_eq!(without_trailing_tests(source), "fn run() {}\n\n");
    }

    #[test]
    fn a_file_where_code_follows_the_tests_is_kept_whole() {
        let source = "#[cfg(test)]\nmod tests {\n    fn it() {}\n}\n\nfn run() {}\n";
        assert_eq!(without_trailing_tests(source), source);
    }

    #[test]
    fn a_file_with_a_test_item_other_than_a_module_is_kept_whole() {
        let source = "#[cfg(test)]\nfn hook() {}\n\nfn run() {}\n";
        assert_eq!(without_trailing_tests(source), source);
    }

    #[test]
    fn a_string_at_the_left_margin_inside_the_module_keeps_the_file_whole() {
        let source = "fn run() {}\n#[cfg(test)]\nmod tests {\n    const A: &str = \"\nleft\";\n}\n";
        assert_eq!(without_trailing_tests(source), source);
    }

    #[test]
    fn a_module_declared_under_cfg_test_is_found_by_name() {
        let source = "mod real;\n\n#[cfg(test)]\nmod condition_stages;\n#[cfg(test)]\npub(crate) mod tests;\n#[cfg(feature = \"x\")]\nmod other;\n";
        assert_eq!(test_only_modules(source), ["condition_stages", "tests"]);
    }

    #[test]
    fn a_declared_module_is_its_file_and_its_directory_beside_the_declaring_file() {
        assert_eq!(
            test_only_paths(Path::new("src/catalog/mod.rs"), "tests"),
            [
                PathBuf::from("src/catalog/tests.rs"),
                PathBuf::from("src/catalog/tests")
            ]
        );
        assert_eq!(
            test_only_paths(Path::new("src/execution.rs"), "tests"),
            [
                PathBuf::from("src/execution/tests.rs"),
                PathBuf::from("src/execution/tests")
            ]
        );
    }
}
