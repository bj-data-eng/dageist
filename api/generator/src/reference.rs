//! Writes and checks the two reference pages under `docs/reference/` that the generator owns: the
//! packages and the grids.
//!
//! Each page comes from the source. The check compares the files on disk with that text and
//! changes none of them.

use std::path::Path;

mod grids;
mod packages;

/// The command that writes every page that the generator owns.
pub const REFRESH_COMMAND: &str =
    "cargo run --offline --locked --manifest-path api/generator/Cargo.toml -- --write-reference";

/// A reference page: its path from the workspace root and the text that the generator writes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Page {
    pub path: String,
    pub text: String,
}

/// How a page on disk compares with the page that the generator writes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PageCheck {
    Current,
    Missing,
    /// The first line where the two pages differ, counted from 1, with the text of each there. An
    /// empty line reads `(an empty line)`, and the end of a page reads `(the end of the page)`.
    Different {
        line: usize,
        on_disk: String,
        written: String,
    },
}

/// The pages of the workspace at `root`, as the generator writes them from its source.
pub fn reference_pages(root: &Path) -> Result<Vec<Page>, String> {
    Ok(vec![packages::page(root)?, grids::page(root)?])
}

/// Compares a page on disk, if there is one, with the text that the generator writes.
pub fn compare_page(on_disk: Option<&str>, written: &str) -> PageCheck {
    let Some(on_disk) = on_disk else {
        return PageCheck::Missing;
    };
    if on_disk == written {
        return PageCheck::Current;
    }
    let mut disk_lines = on_disk.split('\n');
    let mut written_lines = written.split('\n');
    let mut line = 1;
    loop {
        match (disk_lines.next(), written_lines.next()) {
            (Some(left), Some(right)) if left == right => line += 1,
            (left, right) => {
                return PageCheck::Different {
                    line,
                    on_disk: describe(left),
                    written: describe(right),
                };
            }
        }
    }
}

/// The text of a line for a message. The end of a page and an empty line have a description,
/// because a message that shows an empty string tells the reader nothing.
fn describe(line: Option<&str>) -> String {
    match line {
        None => "(the end of the page)".to_owned(),
        Some("") => "(an empty line)".to_owned(),
        Some(text) => text.to_owned(),
    }
}

/// Compares each page with its file under `root`. The result is an error that names each stale
/// page, with the refresh command.
pub fn check_pages(root: &Path, pages: &[Page]) -> Result<(), String> {
    let mut stale = Vec::new();
    for page in pages {
        let file = root.join(&page.path);
        let on_disk = if file.exists() {
            Some(
                std::fs::read_to_string(&file)
                    .map_err(|error| format!("read {}: {error}", file.display()))?,
            )
        } else {
            None
        };
        match compare_page(on_disk.as_deref(), &page.text) {
            PageCheck::Current => println!("current {}", page.path),
            PageCheck::Missing => {
                eprintln!("{} is missing.", page.path);
                stale.push(page.path.clone());
            }
            PageCheck::Different {
                line,
                on_disk,
                written,
            } => {
                eprintln!(
                    "{} differs from the source at line {line}.\n  on disk: {on_disk}\n  from \
                     the source: {written}",
                    page.path
                );
                stale.push(page.path.clone());
            }
        }
    }
    if stale.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "stale reference pages: {}. To refresh them, run `{REFRESH_COMMAND}`.",
            stale.join(", ")
        ))
    }
}

/// Writes each page under `root`.
pub fn write_pages(root: &Path, pages: &[Page]) -> Result<(), String> {
    for page in pages {
        let file = root.join(&page.path);
        if let Some(directory) = file.parent() {
            std::fs::create_dir_all(directory)
                .map_err(|error| format!("create {}: {error}", directory.display()))?;
        }
        std::fs::write(&file, &page.text)
            .map_err(|error| format!("write {}: {error}", file.display()))?;
        println!("wrote {}", page.path);
    }
    Ok(())
}

/// The text of a Markdown table: a row of headings, the delimiter row, then the rows.
fn table(headings: &[&str], rows: &[Vec<String>]) -> Vec<String> {
    let mut lines = vec![
        format!("| {} |", headings.join(" | ")),
        format!("| {} |", vec!["---"; headings.len()].join(" | ")),
    ];
    lines.extend(rows.iter().map(|row| format!("| {} |", row.join(" | "))));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_is_the_same_is_current() {
        assert_eq!(
            compare_page(Some("# A\n\nB\n"), "# A\n\nB\n"),
            PageCheck::Current
        );
    }

    #[test]
    fn a_page_that_is_absent_is_missing() {
        assert_eq!(compare_page(None, "# A\n"), PageCheck::Missing);
    }

    #[test]
    fn a_changed_line_is_the_first_difference() {
        assert_eq!(
            compare_page(Some("# A\n\nold\nsame\n"), "# A\n\nnew\nsame\n"),
            PageCheck::Different {
                line: 3,
                on_disk: "old".to_owned(),
                written: "new".to_owned(),
            }
        );
    }

    #[test]
    fn a_page_on_disk_that_ends_early_differs_at_its_end() {
        assert_eq!(
            compare_page(Some("# A\n"), "# A\nB\n"),
            PageCheck::Different {
                line: 2,
                on_disk: "(an empty line)".to_owned(),
                written: "B".to_owned(),
            }
        );
    }

    #[test]
    fn pages_that_differ_only_in_the_final_newline_name_the_cause() {
        assert_eq!(
            compare_page(Some("# A\n"), "# A"),
            PageCheck::Different {
                line: 2,
                on_disk: "(an empty line)".to_owned(),
                written: "(the end of the page)".to_owned(),
            }
        );
    }

    #[test]
    fn the_check_names_each_stale_page_and_the_refresh_command() {
        let root = std::env::temp_dir().join(format!(
            "reference-check-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(root.join("docs/reference")).unwrap();
        std::fs::write(root.join("docs/reference/current.md"), "# Current\n").unwrap();
        std::fs::write(root.join("docs/reference/changed.md"), "# Old\n").unwrap();
        let page = |path: &str, text: &str| Page {
            path: path.to_owned(),
            text: text.to_owned(),
        };
        let pages = [
            page("docs/reference/current.md", "# Current\n"),
            page("docs/reference/changed.md", "# New\n"),
            page("docs/reference/absent.md", "# Absent\n"),
        ];

        let checked = check_pages(&root, &pages);
        let current_alone = check_pages(&root, &pages[..1]);
        std::fs::remove_dir_all(&root).unwrap();

        assert_eq!(
            checked.unwrap_err(),
            format!(
                "stale reference pages: docs/reference/changed.md, docs/reference/absent.md. To \
                 refresh them, run `{REFRESH_COMMAND}`."
            )
        );
        assert_eq!(current_alone, Ok(()));
    }

    #[test]
    fn the_write_makes_the_folder_and_the_check_then_passes() {
        let root = std::env::temp_dir().join(format!(
            "reference-write-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let pages = [Page {
            path: "docs/reference/page.md".to_owned(),
            text: "# Page\n".to_owned(),
        }];

        let written = write_pages(&root, &pages);
        let checked = check_pages(&root, &pages);
        let text = std::fs::read_to_string(root.join("docs/reference/page.md"));
        std::fs::remove_dir_all(&root).unwrap();

        assert_eq!(written, Ok(()));
        assert_eq!(checked, Ok(()));
        assert_eq!(text.unwrap(), "# Page\n");
    }

    #[test]
    fn a_table_has_a_delimiter_row_under_its_headings() {
        assert_eq!(
            table(
                &["A", "B"],
                &[
                    vec!["1".to_owned(), "2".to_owned()],
                    vec!["3".to_owned(), "4".to_owned()]
                ]
            ),
            ["| A | B |", "| --- | --- |", "| 1 | 2 |", "| 3 | 4 |"]
        );
    }
}
