//! A source reads the one file that its path names, whatever characters the path holds.

dageist_polars::declare_polars_allocator!();

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use dageist_engine_contract::{FileFormat, FrameRows, FrameScans, RequestContext};
use dageist_polars::InProcessEngine;
use polars::prelude::{ParquetWriter, df};

/// File names, each with the name of a second file that the first name matches as a pattern or as
/// a brace expansion, where there is one.
const NAMES: [(&str, Option<&str>); 8] = [
    ("any*", Some("anyone")),
    ("one?", Some("one1")),
    ("set[1]", Some("set1")),
    ("open[", None),
    ("close]", None),
    ("brace{1,2}", Some("brace1")),
    ("open{", None),
    ("close}", None),
];

/// What the file that a source names holds, and what every other file holds.
const NAMED: i64 = 1;
const OTHER: i64 = -1;

struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "dageist-source-paths-{}-{test}",
            std::process::id()
        ));
        fs::create_dir(&path).expect("an owned temporary folder");
        Self(path)
    }

    fn folder(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir(&path).expect("a folder");
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn extension(format: FileFormat) -> &'static str {
    match format {
        FileFormat::Parquet => "parquet",
        FileFormat::Csv => "csv",
    }
}

fn write(path: &Path, format: FileFormat, marker: i64) {
    match format {
        FileFormat::Parquet => {
            let mut frame = df!("marker" => [marker]).expect("a frame");
            let file = fs::File::create(path).expect("a new file");
            ParquetWriter::new(file)
                .finish(&mut frame)
                .expect("a Parquet file");
        }
        FileFormat::Csv => fs::write(path, format!("marker\n{marker}\n")).expect("a CSV file"),
    }
}

/// The markers in the rows of the source at `path`.
fn read(path: &Path, format: FileFormat) -> Result<Vec<i64>, String> {
    let engine = InProcessEngine::new();
    let request = RequestContext::within(Duration::from_secs(60));
    let frame = engine
        .scan(&request, path, format)
        .map_err(|error| error.to_string())?;
    let rows = engine
        .working_rows(&request, &frame, 100, &|| false)
        .map_err(|error| error.to_string())?
        .expect("nothing stops the collection");
    let rows = engine
        .working_rows_native(&rows)
        .expect("the rows of this engine");
    Ok(rows
        .column("marker")
        .expect("the column that each file holds")
        .i64()
        .expect("an Int64 column")
        .into_no_null_iter()
        .collect())
}

fn reads_the_file_named_whatever_characters_its_name_holds(format: FileFormat) {
    let extension = extension(format);
    let root = Folder::new(&format!("names-{extension}"));
    let mut wrong = Vec::new();
    for (number, (name, other)) in NAMES.iter().enumerate() {
        // Windows permits neither character in a file name.
        if cfg!(windows) && name.contains(['*', '?']) {
            continue;
        }
        let folder = root.folder(&number.to_string());
        let path = folder.join(format!("{name}.{extension}"));
        write(&path, format, NAMED);
        if let Some(other) = other {
            write(&folder.join(format!("{other}.{extension}")), format, OTHER);
        }
        let rows = read(&path, format);
        if rows != Ok(vec![NAMED]) {
            wrong.push(format!("{name}.{extension}: {rows:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn reads_a_file_in_a_folder_whose_name_holds_brackets(format: FileFormat) {
    let extension = extension(format);
    let root = Folder::new(&format!("folders-{extension}"));
    // The second folder stands beside one that its name matches as a pattern.
    let folders = [root.folder("p [2024]"), root.folder("q [2024]")];
    let other = root.folder("q 2");
    write(&other.join(format!("data.{extension}")), format, OTHER);
    let mut wrong = Vec::new();
    for folder in &folders {
        let path = folder.join(format!("data.{extension}"));
        write(&path, format, NAMED);
        let rows = read(&path, format);
        if rows != Ok(vec![NAMED]) {
            wrong.push(format!("{}: {rows:?}", path.display()));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn refuses_a_path_that_names_a_folder(format: FileFormat) {
    let extension = extension(format);
    let root = Folder::new(&format!("refused-{extension}"));
    let two_files = root.folder("two-files");
    write(&two_files.join(format!("a.{extension}")), format, NAMED);
    write(&two_files.join(format!("b.{extension}")), format, OTHER);
    let empty = root.folder("empty");
    let named_as_a_file = root.folder(&format!("table.{extension}"));
    write(
        &named_as_a_file.join(format!("part.{extension}")),
        format,
        NAMED,
    );
    let engine = InProcessEngine::new();
    let request = RequestContext::within(Duration::from_secs(60));
    let mut wrong = Vec::new();
    for folder in [two_files, empty, named_as_a_file] {
        match engine.scan(&request, &folder, format) {
            Err(error) if error.to_string().contains("a source reads one file") => {}
            Err(error) => wrong.push(format!("{}: {error}", folder.display())),
            Ok(_) => wrong.push(format!(
                "{}: planned, and reads {:?}",
                folder.display(),
                read(&folder, format)
            )),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_parquet_source_reads_the_file_it_names_whatever_characters_its_name_holds() {
    reads_the_file_named_whatever_characters_its_name_holds(FileFormat::Parquet);
}

#[test]
fn a_csv_source_reads_the_file_it_names_whatever_characters_its_name_holds() {
    reads_the_file_named_whatever_characters_its_name_holds(FileFormat::Csv);
}

#[test]
fn a_parquet_source_reads_a_file_in_a_folder_whose_name_holds_brackets() {
    reads_a_file_in_a_folder_whose_name_holds_brackets(FileFormat::Parquet);
}

#[test]
fn a_csv_source_reads_a_file_in_a_folder_whose_name_holds_brackets() {
    reads_a_file_in_a_folder_whose_name_holds_brackets(FileFormat::Csv);
}

#[test]
fn a_parquet_source_whose_path_names_a_folder_is_refused() {
    refuses_a_path_that_names_a_folder(FileFormat::Parquet);
}

#[test]
fn a_csv_source_whose_path_names_a_folder_is_refused() {
    refuses_a_path_that_names_a_folder(FileFormat::Csv);
}
