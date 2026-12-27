//! The writer of a query in the text form: `.sink_parquet(...)` as the last call.
//!
//! The documents are written out as the engine reads them, by hand, not made by the reader; the
//! expected strings are written by hand from the form the crate documents.

use dageist_editor::document::Document;
use dageist_engine_contract::TimeZonePolicy;
use dageist_text::{Problem, ReadError, read, write};

/// A step of `entry` given `arguments`, as a document's JSON holds it.
fn call(id: &str, entry: &str, arguments: &str) -> String {
    format!(r#"{{"id":"{id}","call":{{"entry":"{entry}","arguments":{{{arguments}}}}}}}"#)
}

fn head(id: &str) -> String {
    call(id, "LazyFrame.head", r#""n":{"integer":5}"#)
}

/// A writer of `out.parquet` called `id`, given `more` beside its path.
fn writer(id: &str, more: &str) -> String {
    let more = if more.is_empty() {
        String::new()
    } else {
        format!(",{more}")
    };
    call(
        id,
        "LazyFrame.sink_parquet",
        &format!(r#""path":{{"path":"out.parquet"}}{more}"#),
    )
}

/// The document of `steps` that ends in `writer`, on the connected table.
fn document(steps: &[String], writer: &str) -> Document {
    Document::read(
        &format!(
            r#"{{"version":1,"steps":[{}],"writer":{writer}}}"#,
            steps.join(",")
        ),
        TimeZonePolicy::Validate,
    )
    .expect("a document")
}

/// Checks that `held` is written as `text` and read back from it as the same document.
fn written_as(held: &Document, text: &str) {
    assert_eq!(write(held).expect("written"), text);
    assert_eq!(
        &read(text, TimeZonePolicy::Validate).expect("read back"),
        held,
        "{text}"
    );
}

fn refused(text: &str) -> ReadError {
    read(text, TimeZonePolicy::Validate).expect_err(text)
}

#[test]
fn a_writer_is_the_last_call_of_the_text() {
    written_as(
        &document(&[head("head")], &writer("sink_parquet", "")),
        "(\n    lf\n    .head(5)\n    .sink_parquet(\"out.parquet\")\n)\n",
    );
    written_as(
        &document(&[], &writer("sink_parquet", "")),
        "lf.sink_parquet(\"out.parquet\")\n",
    );
    // A step and the writer are named where reading would give them other names.
    written_as(
        &document(&[head("head")], &writer("out", "")),
        "(\n    lf\n    .head(5)\n    # step: out\n    .sink_parquet(\"out.parquet\")\n)\n",
    );
    // A step that has the name of a writer is named, and so is the writer, whose name the step
    // took.
    written_as(
        &document(&[head("sink_parquet")], &writer("sink_parquet_2", "")),
        "(\n    lf\n    # step: sink_parquet\n    .head(5)\n    # step: sink_parquet_2\n    .sink_parquet(\"out.parquet\")\n)\n",
    );
}

#[test]
fn each_argument_of_sink_parquet_is_written_and_read_back() {
    written_as(
        &document(
            &[],
            &writer(
                "sink_parquet",
                r#""compression":{"choice":"gzip"},"compression_level":{"integer":9},"statistics":{"boolean":false},"row_group_size":{"integer":2},"data_page_size":{"integer":1024},"maintain_order":{"boolean":false},"metadata":{"pairs":[[{"string":"source"},{"string":"orders"}]]},"mkdir":{"boolean":true}"#,
            ),
        ),
        "lf.sink_parquet(\n    \"out.parquet\",\n    compression=\"gzip\",\n    compression_level=9,\n    statistics=False,\n    row_group_size=2,\n    data_page_size=1024,\n    maintain_order=False,\n    metadata={\"source\": \"orders\"},\n    mkdir=True,\n)\n",
    );
}

#[test]
fn a_writer_ends_the_query() {
    for text in [
        "lf.sink_parquet(\"out.parquet\").head(5)",
        "lf.sink_parquet(\"out.parquet\").sink_parquet(\"other.parquet\")",
        "pl.concat([lf.sink_parquet(\"out.parquet\"), other])",
    ] {
        let error = refused(text);
        assert!(
            matches!(
                error.problem(),
                Problem::AfterTheWriter {
                    entry: "LazyFrame.sink_parquet"
                }
            ),
            "{text}: {error}"
        );
    }
    assert_eq!(
        refused("lf.sink_parquet(\"out.parquet\").head(5)").to_string(),
        "line 1, columns 32 to 36: `LazyFrame.sink_parquet` writes the table of the query and ends it, so no call \
         follows it. Move it to the end, or remove the calls after it"
    );
    // A writer after a grouping that no call finishes is refused at the grouping.
    assert!(matches!(
        refused("lf.group_by(pl.col(\"a\")).sink_parquet(\"out.parquet\")").problem(),
        Problem::Refused(_)
    ));
}

#[test]
fn a_writer_stands_in_no_expression_and_takes_what_the_catalogue_offers() {
    for text in [
        "lf.select(pl.col(\"a\").sink_parquet(\"out.parquet\"))",
        "lf.sink_parquet(\"out.parquet\", lazy=True)",
        "lf.sink_parquet(\"out.parquet\", statistics=\"full\")",
        "lf.sink_parquet(\"out.parquet\", statistics={\"min\": True})",
        "lf.sink_parquet(\"out.parquet\", compression=\"ZSTD\")",
    ] {
        assert!(
            matches!(refused(text).problem(), Problem::Refused(_)),
            "{text}: {}",
            refused(text)
        );
    }
    assert!(
        refused("lf.sink_parquet(\"out.parquet\", statistics={\"min\": True})")
            .to_string()
            .contains("not a string or a dict, which dageist does not offer yet"),
    );
}

#[test]
fn each_argument_of_sink_csv_is_written_and_read_back() {
    let writer = |arguments: &str| {
        call(
            "sink_csv",
            "LazyFrame.sink_csv",
            &format!(r#""path":{{"path":"out.csv"}},{arguments}"#),
        )
    };
    written_as(
        &document(
            &[head("head")],
            &writer(
                r#""include_bom":{"boolean":true},"compression":{"choice":"zstd"},"compression_level":{"integer":9},"check_extension":{"boolean":false},"include_header":{"boolean":false},"separator":{"string":";"},"line_terminator":{"string":"\r\n"},"quote_char":{"string":"'"},"datetime_format":{"string":"%F %T"},"date_format":{"string":"%Y%m%d"},"time_format":{"string":"%H%M"},"float_scientific":{"boolean":true},"float_precision":{"integer":2},"decimal_comma":{"boolean":true},"null_value":{"string":"NA"},"quote_style":{"choice":"non_numeric"},"maintain_order":{"boolean":false},"mkdir":{"boolean":true}"#,
            ),
        ),
        "(\n    lf\n    .head(5)\n    .sink_csv(\n        \"out.csv\",\n        include_bom=True,\n        compression=\"zstd\",\n        compression_level=9,\n        check_extension=False,\n        include_header=False,\n        separator=\";\",\n        line_terminator=\"\\r\\n\",\n        quote_char=\"'\",\n        datetime_format=\"%F %T\",\n        date_format=\"%Y%m%d\",\n        time_format=\"%H%M\",\n        float_scientific=True,\n        float_precision=2,\n        decimal_comma=True,\n        null_value=\"NA\",\n        quote_style=\"non_numeric\",\n        maintain_order=False,\n        mkdir=True,\n    )\n)\n",
    );
}

#[test]
fn each_argument_of_sink_ipc_and_sink_ndjson_is_written_and_read_back() {
    let writer = |id: &str, entry: &str, path: &str, arguments: &str| {
        call(
            id,
            entry,
            &format!(r#""path":{{"path":"{path}"}},{arguments}"#),
        )
    };
    written_as(
        &document(
            &[head("head")],
            &writer(
                "sink_ipc",
                "LazyFrame.sink_ipc",
                "out.arrow",
                r#""compression":{"choice":"lz4"},"record_batch_size":{"integer":2},"maintain_order":{"boolean":false},"mkdir":{"boolean":true}"#,
            ),
        ),
        "(\n    lf\n    .head(5)\n    .sink_ipc(\n        \"out.arrow\",\n        compression=\"lz4\",\n        record_batch_size=2,\n        maintain_order=False,\n        mkdir=True,\n    )\n)\n",
    );
    written_as(
        &document(
            &[],
            &writer(
                "sink_ndjson",
                "LazyFrame.sink_ndjson",
                "out.ndjson.zst",
                r#""compression":{"choice":"zstd"},"compression_level":{"integer":9},"check_extension":{"boolean":false},"maintain_order":{"boolean":false},"mkdir":{"boolean":true}"#,
            ),
        ),
        "lf.sink_ndjson(\n    \"out.ndjson.zst\",\n    compression=\"zstd\",\n    compression_level=9,\n    check_extension=False,\n    maintain_order=False,\n    mkdir=True,\n)\n",
    );
}
