//! A source and a reader each read the one file that a path names, whatever characters the path
//! holds. A reader refuses what is no regular file before Polars is asked, and reads the file
//! that it opened.

dageist_polars::declare_polars_allocator!();

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::{
    Call, DocumentDtype, FileFormat, Frame, FrameRows, FrameScans, InputReads, NamedArgument,
    RequestContext, TimeZonePolicy, Value,
};
use dageist_polars::InProcessEngine;
use polars::prelude::{IpcWriter, ParquetWriter, SerWriter, df};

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

/// The call of `polars.scan_parquet`, whose own path the engine does not read.
fn reader(arguments: Vec<NamedArgument>) -> Call {
    Call::from_parts("polars.scan_parquet", arguments)
}

fn source() -> Vec<NamedArgument> {
    vec![NamedArgument::new(
        "source",
        Value::Path("as/written.parquet".to_owned()),
    )]
}

/// The markers in the rows of `frame`.
fn markers(engine: &InProcessEngine, frame: &Frame) -> Vec<i64> {
    let request = RequestContext::within(Duration::from_secs(60));
    let rows = engine
        .working_rows(&request, frame, 100, &|| false)
        .expect("the rows of the reader")
        .expect("nothing stops the collection");
    engine
        .working_rows_native(&rows)
        .expect("the rows of this engine")
        .column("marker")
        .expect("the column that each file holds")
        .i64()
        .expect("an Int64 column")
        .into_no_null_iter()
        .collect()
}

/// Why the engine refuses to read `path` by `call`.
fn refusal(engine: &InProcessEngine, call: &Call, path: &Path) -> String {
    let request = RequestContext::within(Duration::from_secs(60));
    match engine.read_file(&request, call, path) {
        Err(QueryError::Rejected(error)) => error.to_string(),
        other => panic!("{} is refused: {other:?}", path.display()),
    }
}

#[test]
fn a_reader_reads_the_file_named_whatever_characters_its_name_holds() {
    let root = Folder::new("reader-names");
    let engine = InProcessEngine::new();
    let request = RequestContext::within(Duration::from_secs(60));
    for (number, (name, other)) in NAMES.iter().enumerate() {
        if cfg!(windows) && name.contains(['*', '?']) {
            continue;
        }
        let folder = root.folder(&number.to_string());
        let path = folder.join(format!("{name}.parquet"));
        write(&path, FileFormat::Parquet, NAMED);
        if let Some(other) = other {
            write(
                &folder.join(format!("{other}.parquet")),
                FileFormat::Parquet,
                OTHER,
            );
        }
        let frame = engine
            .read_file(&request, &reader(source()), &path)
            .expect("the file is read");
        assert_eq!(markers(&engine, &frame), [NAMED], "{name}");
    }
}

/// The reader reads the file that it opened, so a file that replaces it changes no row.
#[test]
fn a_reader_reads_the_file_it_opened_after_another_file_takes_its_name() {
    let root = Folder::new("reader-replaced");
    let folder = root.folder("data");
    let path = folder.join("data.parquet");
    write(&path, FileFormat::Parquet, NAMED);
    let engine = InProcessEngine::new();
    let request = RequestContext::within(Duration::from_secs(60));
    let frame = engine
        .read_file(&request, &reader(source()), &path)
        .expect("the file is read");
    let replacement = folder.join("replacement.parquet");
    write(&replacement, FileFormat::Parquet, OTHER);
    fs::rename(&replacement, &path).expect("replace the file at the path");
    assert_eq!(markers(&engine, &frame), [NAMED]);
    let reread = engine
        .read_file(&request, &reader(source()), &path)
        .expect("the replacement is read");
    assert_eq!(markers(&engine, &reread), [OTHER]);
}

#[cfg(unix)]
#[test]
fn a_reader_refuses_what_is_no_regular_file_before_polars_is_asked() {
    use std::os::unix::fs::symlink;
    use std::os::unix::net::UnixListener;
    use std::sync::mpsc;

    let root = Folder::new("reader-kinds");
    let folder = root.folder("folder");
    write(&folder.join("a.parquet"), FileFormat::Parquet, NAMED);
    let link = root.0.join("link.parquet");
    symlink(&folder, &link).expect("a link to a folder");
    let fifo = root.0.join("fifo.parquet");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .expect("mkfifo runs")
            .success()
    );
    let socket = root.0.join("s");
    let _listener = UnixListener::bind(&socket).expect("a socket");
    let cases = [
        (folder, "a folder"),
        (link, "a folder"),
        (fifo, "a FIFO, a device or a socket"),
        (socket, "a FIFO, a device or a socket"),
        (PathBuf::from("/dev/null"), "a FIFO, a device or a socket"),
    ];
    for (path, found) in cases {
        // An open of a FIFO waits for a writer, so the call is bounded from outside.
        let (answer, answered) = mpsc::channel();
        let asked = path.clone();
        std::thread::spawn(move || {
            answer.send(refusal(&InProcessEngine::new(), &reader(source()), &asked))
        });
        let words = answered
            .recv_timeout(Duration::from_secs(30))
            .unwrap_or_else(|_| panic!("{} is not answered", path.display()));
        assert_eq!(
            words,
            format!(
                "a reader reads one regular file, and `{}` is {found}. Choose a file.",
                path.display()
            )
        );
    }
}

#[test]
fn a_reader_names_the_file_in_an_error_of_a_file_it_cannot_read() {
    let root = Folder::new("reader-errors");
    let engine = InProcessEngine::new();
    let missing = root.0.join("missing.parquet");
    let text = root.0.join("text.parquet");
    fs::write(&text, "marker\n1\n").expect("a file of text");
    for path in [missing, text] {
        let words = refusal(&engine, &reader(source()), &path);
        let named = format!("`{}`: ", path.display());
        assert!(words.starts_with(&named), "{words}");
        assert!(words.len() > named.len(), "{words}");
    }
}

/// With `schema`, Polars reads no file for the columns, so a file that it cannot read by the
/// schema fails only where its rows are read. That error names the file too.
#[test]
fn a_reader_names_the_file_in_an_error_of_its_rows() {
    let root = Folder::new("reader-row-errors");
    let engine = InProcessEngine::new();
    let request = RequestContext::within(Duration::from_secs(60));
    let other_dtype = root.0.join("data.parquet");
    write(&other_dtype, FileFormat::Parquet, NAMED);
    let text = root.0.join("text.parquet");
    fs::write(&text, "marker\n1\n").expect("a file of text");
    let mut arguments = source();
    arguments.push(NamedArgument::new(
        "schema",
        Value::Pairs(vec![(
            Value::Columns(vec!["marker".to_owned()]),
            Value::Dtype(
                DocumentDtype::parse("String", TimeZonePolicy::Validate).expect("a dtype"),
            ),
        )]),
    ));
    let call = reader(arguments);
    for path in [other_dtype, text] {
        let frame = engine
            .read_file(&request, &call, &path)
            .expect("the schema is given without the file");
        let rows = match engine.working_rows(&request, &frame, 100, &|| false) {
            Err(QueryError::Rejected(error)) => error.to_string(),
            other => panic!("{}: {other:?}", path.display()),
        };
        let column = match engine.read_column(&request, &frame, "marker") {
            Err(QueryError::Rejected(error)) => error.to_string(),
            other => panic!("{}: {other:?}", path.display()),
        };
        for (words, operation) in [
            (rows, "collecting the working rows"),
            (column, "reading the column"),
        ] {
            let named = format!("{operation}: `{}`: ", path.display());
            assert!(words.starts_with(&named), "{words}");
            assert!(words.len() > named.len(), "{words}");
        }
    }
}

/// The call of `polars.scan_csv`, whose own path the engine does not read.
fn csv_reader() -> Call {
    Call::from_parts(
        "polars.scan_csv",
        vec![NamedArgument::new(
            "source",
            Value::Path("as/written.csv".to_owned()),
        )],
    )
}

#[test]
fn a_csv_reader_reads_the_file_named_whatever_characters_its_name_holds() {
    let root = Folder::new("csv-reader-names");
    let engine = InProcessEngine::new();
    let request = RequestContext::within(Duration::from_secs(60));
    for (number, (name, other)) in NAMES.iter().enumerate() {
        if cfg!(windows) && name.contains(['*', '?']) {
            continue;
        }
        let folder = root.folder(&number.to_string());
        let path = folder.join(format!("{name}.csv"));
        write(&path, FileFormat::Csv, NAMED);
        if let Some(other) = other {
            write(&folder.join(format!("{other}.csv")), FileFormat::Csv, OTHER);
        }
        let frame = engine
            .read_file(&request, &csv_reader(), &path)
            .expect("the file is read");
        assert_eq!(markers(&engine, &frame), [NAMED], "{name}");
    }
}

/// An empty CSV file fails where its columns are asked, and a line with more fields than its
/// header where its rows are. Each error names the file.
#[test]
fn a_csv_reader_names_the_file_in_an_error_of_its_schema_and_of_its_rows() {
    let root = Folder::new("csv-reader-errors");
    let engine = InProcessEngine::new();
    let request = RequestContext::within(Duration::from_secs(60));
    let empty = root.0.join("empty.csv");
    fs::write(&empty, "").expect("an empty file");
    let words = refusal(&engine, &csv_reader(), &empty);
    let named = format!("`{}`: ", empty.display());
    assert!(words.starts_with(&named), "{words}");

    let long = root.0.join("long.csv");
    fs::write(&long, "marker\n1,2\n").expect("a line of two fields");
    let frame = engine
        .read_file(&request, &csv_reader(), &long)
        .expect("the header gives the columns");
    let rows = match engine.working_rows(&request, &frame, 100, &|| false) {
        Err(QueryError::Rejected(error)) => error.to_string(),
        other => panic!("{other:?}"),
    };
    let named = format!("collecting the working rows: `{}`: ", long.display());
    assert!(rows.starts_with(&named), "{rows}");
}

/// The call of the reader `entry`, whose own path the engine does not read.
fn call_of(entry: &'static str) -> Call {
    Call::from_parts(
        entry,
        vec![NamedArgument::new(
            "source",
            Value::Path("as/written".to_owned()),
        )],
    )
}

/// The lines in the rows of `frame`, of `scan_lines`.
fn lines(engine: &InProcessEngine, frame: &Frame) -> Vec<String> {
    let request = RequestContext::within(Duration::from_secs(60));
    let rows = engine
        .working_rows(&request, frame, 100, &|| false)
        .expect("the rows of the reader")
        .expect("nothing stops the collection");
    engine
        .working_rows_native(&rows)
        .expect("the rows of this engine")
        .column("line")
        .expect("the column of the lines")
        .str()
        .expect("a String column")
        .iter()
        .map(|line| line.expect("a line").to_owned())
        .collect()
}

fn write_ipc(path: &Path, marker: i64) {
    let mut frame = df!("marker" => [marker]).expect("a frame");
    IpcWriter::new(fs::File::create(path).expect("a new file"))
        .finish(&mut frame)
        .expect("an IPC file");
}

#[test]
fn an_ipc_reader_and_a_lines_reader_read_the_file_named_whatever_characters_its_name_holds() {
    let root = Folder::new("ipc-lines-reader-names");
    let engine = InProcessEngine::new();
    let request = RequestContext::within(Duration::from_secs(60));
    for (number, (name, other)) in NAMES.iter().enumerate() {
        if cfg!(windows) && name.contains(['*', '?']) {
            continue;
        }
        let folder = root.folder(&number.to_string());
        let ipc = folder.join(format!("{name}.arrow"));
        write_ipc(&ipc, NAMED);
        let text = folder.join(format!("{name}.txt"));
        fs::write(&text, "named").expect("a file of lines");
        if let Some(other) = other {
            write_ipc(&folder.join(format!("{other}.arrow")), OTHER);
            fs::write(folder.join(format!("{other}.txt")), "other").expect("a file of lines");
        }
        let frame = engine
            .read_file(&request, &call_of("polars.scan_ipc"), &ipc)
            .expect("the file is read");
        assert_eq!(markers(&engine, &frame), [NAMED], "{name}");
        let frame = engine
            .read_file(&request, &call_of("polars.scan_lines"), &text)
            .expect("the file is read");
        assert_eq!(lines(&engine, &frame), ["named"], "{name}");
    }
}

/// `scan_ndjson` has no `glob`, and the engine gives it the file that it opened, so a name with a
/// pattern character is read as the name of the file.
#[test]
fn a_json_lines_reader_reads_the_file_named_whatever_characters_its_name_holds() {
    let root = Folder::new("ndjson-reader-names");
    let engine = InProcessEngine::new();
    let request = RequestContext::within(Duration::from_secs(60));
    for (number, (name, other)) in NAMES.iter().enumerate() {
        if cfg!(windows) && name.contains(['*', '?']) {
            continue;
        }
        let folder = root.folder(&number.to_string());
        let path = folder.join(format!("{name}.ndjson"));
        fs::write(&path, format!("{{\"marker\":{NAMED}}}\n")).expect("a file of JSON lines");
        if let Some(other) = other {
            fs::write(
                folder.join(format!("{other}.ndjson")),
                format!("{{\"marker\":{OTHER}}}\n"),
            )
            .expect("a file of JSON lines");
        }
        let frame = engine
            .read_file(&request, &call_of("polars.scan_ndjson"), &path)
            .expect("the file is read");
        assert_eq!(markers(&engine, &frame), [NAMED], "{name}");
    }
}

/// An IPC file that is no IPC file fails where its columns are asked, and a file of lines that is
/// not UTF-8 where its rows are. Each error names the file.
#[test]
fn an_ipc_reader_and_a_lines_reader_name_the_file_in_an_error() {
    let root = Folder::new("ipc-lines-reader-errors");
    let engine = InProcessEngine::new();
    let request = RequestContext::within(Duration::from_secs(60));
    let text = root.0.join("text.arrow");
    fs::write(&text, "marker\n1\n").expect("a file of text");
    let words = refusal(&engine, &call_of("polars.scan_ipc"), &text);
    let named = format!("`{}`: ", text.display());
    assert!(words.starts_with(&named), "{words}");

    let bytes = root.0.join("bytes.txt");
    fs::write(&bytes, b"\xff\n").expect("bytes that are not UTF-8");
    let frame = engine
        .read_file(&request, &call_of("polars.scan_lines"), &bytes)
        .expect("the column of the lines needs no byte of the file");
    let rows = match engine.working_rows(&request, &frame, 100, &|| false) {
        Err(QueryError::Rejected(error)) => error.to_string(),
        other => panic!("{other:?}"),
    };
    let named = format!("collecting the working rows: `{}`: ", bytes.display());
    assert!(rows.starts_with(&named), "{rows}");
}

/// A file of JSON lines that is none fails where its columns are asked, and one with a value of
/// another dtype past the lines that give the dtypes where its rows are. Each error names the file.
#[test]
fn a_json_lines_reader_names_the_file_in_an_error() {
    let root = Folder::new("ndjson-reader-errors");
    let engine = InProcessEngine::new();
    let request = RequestContext::within(Duration::from_secs(60));
    let text = root.0.join("text.ndjson");
    fs::write(&text, "marker\n1\n").expect("a file of text");
    let words = refusal(&engine, &call_of("polars.scan_ndjson"), &text);
    let named = format!("`{}`: ", text.display());
    assert!(words.starts_with(&named), "{words}");

    let late = root.0.join("late.ndjson");
    fs::write(
        &late,
        format!("{}{{\"marker\":true}}\n", "{\"marker\":1}\n".repeat(100)),
    )
    .expect("a file of JSON lines");
    let frame = engine
        .read_file(&request, &call_of("polars.scan_ndjson"), &late)
        .expect("the columns of the first lines");
    let rows = match engine.working_rows(&request, &frame, 200, &|| false) {
        Err(QueryError::Rejected(error)) => error.to_string(),
        other => panic!("{other:?}"),
    };
    let named = format!("collecting the working rows: `{}`: ", late.display());
    assert!(rows.starts_with(&named), "{rows}");
}

/// The engine admits the call of a reader as it admits the calls of a step.
#[test]
fn a_reader_call_that_the_catalogue_refuses_reads_no_file() {
    let root = Folder::new("reader-admission");
    let engine = InProcessEngine::new();
    // A path that is never opened: the call is refused first.
    let missing = root.0.join("missing.parquet");
    assert_eq!(
        refusal(
            &engine,
            &reader(vec![NamedArgument::new(
                "glob",
                Value::Boolean(Some(false))
            )]),
            &missing
        ),
        "the start, glob: `glob` stays at its default: a reader reads one file, by its path. \
         Remove the argument"
    );
    let column = Call::from_parts(
        "polars.col",
        vec![NamedArgument::new(
            "name",
            Value::Columns(vec!["marker".to_owned()]),
        )],
    );
    assert_eq!(
        refusal(&engine, &column, &missing),
        "the start: polars.col cannot stand as the reader of a start"
    );
}
