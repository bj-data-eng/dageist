//! The folder of the tables: what differs in it from the files made, writing it again, and the
//! combinations that a refresh changes.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

use dageist_catalog::allowed::text_form::{self, Table};

use super::write::{Combinations, files};

/// The files of the folder that the engine embeds, which no entry makes.
const EMBEDDED_STILL: [&str; 3] = ["contexts.txt", "dtypes.txt", "options.txt"];

/// The files of `folder`, by their path in it.
pub(super) fn found(folder: &Path) -> io::Result<BTreeMap<String, String>> {
    let mut files = text_form::read_folder(folder)?;
    files.retain(|path, _| !EMBEDDED_STILL.contains(&path.as_str()));
    Ok(files)
}

/// The paths at which the files of the folder are not those made.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Difference {
    /// Files made that the folder lacks.
    pub missing: Vec<String>,
    /// Files of the folder that no entry makes.
    pub extra: Vec<String>,
    /// Files whose text is not what was made.
    pub changed: Vec<String>,
}

impl Difference {
    pub(super) fn between(
        made: &BTreeMap<String, String>,
        found: &BTreeMap<String, String>,
    ) -> Self {
        let mut difference = Self::default();
        for (path, text) in made {
            match found.get(path) {
                None => difference.missing.push(path.clone()),
                Some(found) if found != text => difference.changed.push(path.clone()),
                Some(_) => {}
            }
        }
        difference.extra = found
            .keys()
            .filter(|path| !made.contains_key(*path))
            .cloned()
            .collect();
        difference
    }

    pub(super) fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}

impl fmt::Display for Difference {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (what, paths) in [
            ("missing", &self.missing),
            ("made by no entry", &self.extra),
            ("changed", &self.changed),
        ] {
            if paths.is_empty() {
                continue;
            }
            let first: Vec<&str> = paths.iter().take(8).map(String::as_str).collect();
            writeln!(formatter, "{} {what}: {}", paths.len(), first.join(", "))?;
        }
        Ok(())
    }
}

/// Writes `made` to `folder` and removes each file of it that is not made.
///
/// The lists of classes and contexts are removed first and written last. A folder that is written
/// in part has none, so it does not read, and no build takes its tables.
pub(super) fn write(folder: &Path, made: &BTreeMap<String, String>) -> io::Result<()> {
    if let Err(error) = fs::remove_file(folder.join(text_form::CLASSES_FILE))
        && error.kind() != io::ErrorKind::NotFound
    {
        return Err(error);
    }
    for path in found(folder)?.keys() {
        if !made.contains_key(path) {
            fs::remove_file(folder.join(path))?;
        }
    }
    let mut files: Vec<(&String, &String)> = made.iter().collect();
    files.sort_by_key(|(path, _)| *path == text_form::CLASSES_FILE);
    for (path, text) in files {
        let path = folder.join(path);
        fs::create_dir_all(path.parent().expect("a file is in a folder"))?;
        fs::write(path, text)?;
    }
    Ok(())
}

/// The fields of a combination of `table` that say which it is, and what Polars did with it.
fn key_and_value(table: Table, line: &str) -> (String, String) {
    let (fields, of_key) = match table {
        Table::Dtypes => (5, 4),
        Table::Contexts => (7, 3),
        Table::Options => (4, 3),
        Table::Counts => (3, 2),
    };
    let fields: Vec<&str> = line.splitn(fields, " | ").collect();
    let of_key = of_key.min(fields.len());
    (fields[..of_key].join(" | "), fields[of_key..].join(" | "))
}

/// The combinations that are not the same in `committed` and `made`, one line for each with what
/// it was and what it is, `-` where there is no such combination.
pub(super) fn changes(committed: &Combinations, made: &Combinations) -> Vec<String> {
    let mut changes = Vec::new();
    for table in Table::ALL {
        let of = |combinations: &Combinations| -> BTreeMap<String, String> {
            combinations
                .of(table)
                .iter()
                .map(|line| key_and_value(table, line))
                .collect()
        };
        let (was, is) = (of(committed), of(made));
        let keys: BTreeSet<&String> = was.keys().chain(is.keys()).collect();
        for key in keys {
            let (was, is) = (was.get(key), is.get(key));
            if was == is {
                continue;
            }
            let said = |value: Option<&String>| value.map_or("-", String::as_str).to_owned();
            changes.push(format!(
                "{} | {key} | was: {} | is: {}",
                table.name(),
                said(was),
                said(is)
            ));
        }
    }
    changes
}

/// Each combination that two lines of the committed files hold, one line of text for each, with
/// the file, the line and the value of each place that holds it.
///
/// The build refuses such a combination, and a comparison takes one of its values alone.
fn held_twice(held: &[text_form::Combination<'_>]) -> Vec<String> {
    let mut places: BTreeMap<(&str, String), Vec<String>> = BTreeMap::new();
    for combination in held {
        let (key, value) = key_and_value(combination.table, &combination.text);
        places
            .entry((combination.table.name(), key))
            .or_default()
            .push(format!(
                "at api/catalogue/{}, line {}: {value}",
                combination.file, combination.line
            ));
    }
    places
        .into_iter()
        .filter(|(_, places)| places.len() > 1)
        .map(|((table, key), places)| format!("{table} | {key} | {}", places.join(" | ")))
        .collect()
}

/// What differs between the combinations of the committed files and those made.
pub(super) struct Report {
    /// Each file, line or name of the committed files that the reader of the form cannot read.
    pub unread: Vec<text_form::TextError>,
    /// Each combination that two lines of the committed files hold, with both values.
    pub twice: Vec<String>,
    /// Each combination that is not as it was, of those that read.
    pub changes: Vec<String>,
}

impl Report {
    pub(super) fn of(committed: &BTreeMap<String, String>, made: &Combinations) -> Self {
        let reading = text_form::read(committed);
        let twice = held_twice(&reading.combinations);
        let committed = Combinations::of_read(reading.combinations);
        Self {
            unread: reading.unread,
            twice,
            changes: changes(&committed, made),
        }
    }

    /// The lines of `tmp/table-changes.txt`: what does not read, what is held twice and then the
    /// changes.
    pub(super) fn lines(&self) -> impl Iterator<Item = String> {
        self.unread
            .iter()
            .map(|error| format!("not read | {error}"))
            .chain(self.twice.iter().map(|held| format!("held twice | {held}")))
            .chain(self.changes.iter().cloned())
    }
}

/// A folder of the temporary folder for one test.
fn scratch(name: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("dageist-folder-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).expect("a folder for the test");
    folder
}

/// The files of a few combinations, as the generator makes them.
fn example() -> (Combinations, BTreeMap<String, String>) {
    let mut combinations = Combinations {
        dtypes: [
            "Expr.abs | - | Int64 | - | allowed Int64 many",
            "Expr.abs | - | Int8 | - | allowed Int8 many",
            "Expr.abs | - | String | - | refused schema: `abs` of `str`",
            "Expr.len | - | String | - | allowed UInt32 one",
        ]
        .map(str::to_owned)
        .into(),
        contexts: vec!["Expr.abs | select | ends | Int64 | - | - | allowed Int64 many".to_owned()],
        options: vec!["Expr.len | Int8 | a=true | allowed Int8 many".to_owned()],
        counts: vec!["select | one | allowed -".to_owned()],
    };
    combinations.sort();
    let made = files(&combinations, "# the form\n".to_owned());
    (combinations, made)
}

#[test]
fn a_changed_outcome_an_extra_file_and_a_missing_file_each_differ_and_a_refresh_corrects_them() {
    let (_, made) = example();
    let folder = scratch("differs");
    let differs = |folder: &Path| {
        Difference::between(&made, &text_form::read_folder(folder).expect("it reads"))
    };
    write(&folder, &made).expect("the files are written");
    assert!(differs(&folder).is_empty(), "{}", differs(&folder));

    let entry = folder.join("dtypes/Expr.abs.txt");
    let text = fs::read_to_string(&entry).expect("the file of the entry");
    let changed = text.replace("allowed {R} many", "allowed {R} one");
    assert_ne!(changed, text, "{text}");
    fs::write(&entry, changed).expect("an outcome is changed");
    assert_eq!(differs(&folder).changed, ["dtypes/Expr.abs.txt"]);

    fs::write(folder.join("options/Expr.abs.txt"), "= -\n").expect("a file is added");
    assert_eq!(differs(&folder).extra, ["options/Expr.abs.txt"]);

    fs::remove_file(folder.join("contexts/Expr.abs.txt")).expect("a file is removed");
    assert_eq!(differs(&folder).missing, ["contexts/Expr.abs.txt"]);

    write(&folder, &made).expect("the files are written again");
    assert!(differs(&folder).is_empty(), "{}", differs(&folder));
    fs::remove_dir_all(&folder).expect("the folder of the test is removed");
}

/// A refresh that ends before it has written each file leaves no lists, so no build takes the
/// folder that it leaves.
#[test]
fn a_folder_that_is_written_in_part_has_no_lists_and_does_not_read() {
    let (_, made) = example();
    let folder = scratch("part");
    write(&folder, &made).expect("the files are written");
    // A folder in the place of a file stops the writing there.
    let entry = folder.join("options/Expr.len.txt");
    fs::remove_file(&entry).expect("a file is removed");
    fs::create_dir(&entry).expect("a folder takes its place");
    write(&folder, &made).expect_err("the file of the entry cannot be written");
    assert!(!folder.join(text_form::CLASSES_FILE).exists());
    let left = text_form::read_folder(&folder).expect("it reads");
    text_form::combinations(&left).expect_err("the lists are missing");
    fs::remove_dir_all(&folder).expect("the folder of the test is removed");
}

/// A refresh compares each combination that still reads, whatever stopped the build, and names
/// what it cannot compare.
#[test]
fn a_report_compares_what_reads_and_names_what_does_not() {
    let (was, made) = example();
    let report = Report::of(&made, &was);
    assert_eq!(report.lines().count(), 0);

    let mut without_lists = made.clone();
    without_lists.remove(text_form::CLASSES_FILE);
    let report = Report::of(&without_lists, &was);
    assert_eq!(report.unread.len(), 1);
    assert_eq!(report.unread[0].file, text_form::CLASSES_FILE);
    assert_eq!(report.changes, Vec::<String>::new());

    let mut broken = made.clone();
    broken.insert(
        "options/Expr.len.txt".to_owned(),
        "= Int8\nInt8 | a=true\n".to_owned(),
    );
    let report = Report::of(&broken, &was);
    assert_eq!(
        report.lines().collect::<Vec<_>>(),
        [
            "not read | api/catalogue/options/Expr.len.txt, line 2: expected 3 fields separated \
             by \" | \"",
            "options | Expr.len | Int8 | a=true | was: - | is: allowed Int8 many",
        ]
    );
}

/// Two lines can hold one combination, as after a merge. The value that the comparison takes can
/// be the one that was made, so the report names the combination with the value of each line.
#[test]
fn a_report_names_each_combination_that_two_committed_lines_hold() {
    let (was, made) = example();
    let mut committed = made.clone();
    committed.insert(
        "options/Expr.len.txt".to_owned(),
        "= Int8\nInt8 | a=true | allowed {R} counted\nInt8 | a=true | allowed {R} many\n"
            .to_owned(),
    );
    let report = Report::of(&committed, &was);
    assert_eq!(
        report.lines().collect::<Vec<_>>(),
        ["held twice | options | Expr.len | Int8 | a=true | at \
             api/catalogue/options/Expr.len.txt, line 2: allowed Int8 counted | at \
             api/catalogue/options/Expr.len.txt, line 3: allowed Int8 many"]
    );
}

#[test]
fn the_changes_name_each_combination_that_is_not_as_it_was() {
    let (was, _) = example();
    let (mut is, _) = example();
    is.dtypes.retain(|line| !line.starts_with("Expr.len"));
    is.dtypes
        .push("Expr.abs | - | UInt8 | - | allowed UInt8 many".to_owned());
    is.counts = vec!["select | one | refused rows: no | and no".to_owned()];
    is.sort();
    assert_eq!(
        changes(&was, &is),
        [
            "dtypes | Expr.abs | - | UInt8 | - | was: - | is: allowed UInt8 many",
            "dtypes | Expr.len | - | String | - | was: allowed UInt32 one | is: -",
            "counts | select | one | was: allowed - | is: refused rows: no | and no",
        ]
    );
}

#[test]
fn the_files_give_back_the_combinations_they_are_written_from() {
    let (combinations, made) = example();
    let read = Combinations::read(&made).expect("what is written reads");
    for table in Table::ALL {
        assert_eq!(read.of(table), combinations.of(table), "{}", table.name());
    }
    assert!(
        changes(&combinations, &read).is_empty(),
        "what is read back is what was written"
    );
}
