# User Guide

This guide is for the people who use dageist. It tells you how to prepare a
checkout, open the application and use its parts.

- [Prerequisites](#prerequisites)
- [Prepare A Checkout](#prepare-a-checkout)
- [Open The Application](#open-the-application)
- [The Window](#the-window)
- [The Canvas And Its Nodes](#the-canvas-and-its-nodes)
- [Edit The Graph](#edit-the-graph)
- [Edit The Steps Of A Transform](#edit-the-steps-of-a-transform)
- [The Workspace On Disk](#the-workspace-on-disk)
- [The Sample Workspace](#the-sample-workspace)
- [The Sample Table](#the-sample-table)
- [Current Limitations](#current-limitations)

## Prerequisites

Install these tools before you prepare a checkout:

- Git.
- Rust, installed through rustup. The file
  [rust-toolchain.toml](../rust-toolchain.toml) selects the toolchain
  `nightly-2026-09-01`. rustup installs this toolchain at the first Cargo
  command in the checkout.
- A C compiler and `make`. On macOS and Linux, they build the jemalloc
  allocator that Polars uses.
- Node.js 20.19 or a later 20 release, or Node.js 22.12 or later, with npm.
  The file [ui/package.json](../ui/package.json) sets these versions.
- The Tauri 2 system dependencies of your platform. On macOS, these are the
  Xcode Command Line Tools. For Linux and Windows, see the
  [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

The preparation of a checkout downloads the dependencies. After it, the other
commands in this guide run offline.

## Prepare A Checkout

1. Clone the repository.

   ```sh
   git clone https://github.com/bj-data-eng/dageist.git
   ```

2. Go to the root folder of the checkout.

   ```sh
   cd dageist
   ```

3. Download the Polars source into `vendor/polars`.

   ```sh
   git submodule update --init --depth 1
   ```

   With `--depth 1`, Git downloads one commit of Polars: the commit that
   dageist builds from.

4. Download the locked Rust dependencies into the Cargo cache.

   ```sh
   cargo fetch --locked
   ```

5. Install the locked dependencies of the view into `ui/node_modules/`.

   ```sh
   npm --prefix ui ci
   ```

## Open The Application

Run these commands from the root folder of the checkout.

1. Build the view into `ui/dist/`.

   ```sh
   npm --prefix ui run build
   ```

   The application includes this folder. Do this step before step 3.

2. Build the engine worker.

   ```sh
   cargo build --offline --locked --profile measure -p dageist-polars --bin dageist-polars-engine
   ```

   The engine worker is the executable of the engine, the process that runs
   Polars. The first build compiles Polars and takes more time than later ones.

3. Open the application.

   ```sh
   cargo run --offline --locked -p dageist-tauri
   ```

   The first build of the application compiles Tauri and takes several
   minutes.

A dark window opens on the `Graph` page with the sample workspace. The status
at the foot of the side panel shows `Connecting to the host…`. When the host
answers, the status shows `dageist 0.1.0`.

If the status shows `Host unavailable: …`, the view loaded but the host did not
answer.

If the engine worker is missing, the canvas shows `The engine cannot be
started.` in place of the graph. To correct this, do these steps:

1. Close the window.
2. Build the engine worker (step 2).
3. Open the application again (step 3).

To stop the application, close the window.

### Build One Application Executable

This build puts the engine in the application executable. It needs no separate
engine worker.

1. Build the view.

   ```sh
   npm --prefix ui run build
   ```

2. Build the application.

   ```sh
   cargo build --release --offline --locked -p dageist-tauri --features embedded-polars
   ```

3. Open the application.

   ```sh
   target/release/dageist
   ```

## The Window

A side panel at the left lists four pages. The canvas fills the rest of the
window. The page that you choose shows on top of the canvas.

| Page | What it shows |
| --- | --- |
| `Graph` | The canvas with the graph of the open workspace. |
| `Transform` | The steps of one transform and the rows after each step. |
| `Sample table` | A generated table of about two million rows. |
| `Step editor prototypes` | Design prototypes of the controls of the step editor. They use made-up samples and do not change the graph. |

The side panel also has the `Open workspace…` button. The foot of the side
panel shows the status of the host and the memory figures. To show or hide the
panel, click the button at the top left of the window. The shortcut is ⌘B on
macOS and Ctrl+B on other platforms.

The memory figures have two lines:

- `Memory` shows two figures: the amount in use on the machine, and the total
  that the application can use.
- `Engine` shows the size of the engine in memory. `counts` gives the memory
  that the engine counts as its own, and `stops at` gives its memory limit. If
  the engine does not run, the line shows `Engine not running`.

## The Canvas And Its Nodes

The canvas shows the directed acyclic graph of the nodes in the open
workspace. Each node is a box. Each reference is a wire between two boxes.

- To pan the canvas, drag its background.
- To zoom, scroll on the canvas, or use the controls at the bottom left.
- The map at the bottom right shows the whole graph.

A node has one of four kinds:

| Kind | Holds | Reads | Gives |
| --- | --- | --- | --- |
| Source | a Parquet or CSV file | nothing | its table |
| Transform | a step document | its connected table, and named inputs | the table that its last step gives |
| Output | a file and its format | one table | nothing |
| Parameters | named values, each a dtype and a literal | nothing | each value |

A node holds its own references. Each reference names what the node reads. A
named input of a transform takes one of these:

- a table that another node gives
- a value of a parameters node
- the values of one column of a table, which the box calls `column values`

A box shows these parts:

- The header shows the name of the node.
- The line below the header shows the file name of a source or an output. For
  a transform, it shows the number of steps. For a parameters node, it shows
  the number of values.
- The problems of the node show in red.
- The slots have pins on the left edge. Each slot line shows what fills it,
  or `Not connected`.
- The outputs have pins on the right edge, with the columns and dtypes of the
  table.
- The buttons of the node are at the foot of the box.

dageist resolves the schema of each node in order. Each node comes after the
nodes that it reads. If dageist cannot resolve a node, its box shows a problem.
These are the problems:

- A slot is not connected.
- A source or an output has no file.
- The file cannot be read.
- A value of a parameters node is not a value of its dtype.
- A slot reads a column that is not in its table.
- The input of a slot cannot be connected. The box shows the reason.
- A step of the transform is refused or still to be completed.
- The steps of the transform cannot run. The box shows the reason.
- The node reads a node that gives no table.

## Edit The Graph

Each change on the canvas is an edit of the graph. dageist checks each edit
before it makes it. If dageist refuses an edit, the graph stays the same. The
reason shows at the bottom of the canvas. Click the reason to close it.

dageist refuses these edits:

- a name that another node has, in any letter case
- a wire that would make a node read itself, directly or through other nodes
- a wire from an output of the wrong kind, such as a value into a table slot

### Add A Node

1. Click `+ Source`, `+ Transform`, `+ Output` or `+ Parameters` at the top
   right of the canvas.

The new node shows at the center of the window.

To add a node after a source or a transform, click `+ Transform` or
`+ Output` on its box. The new node reads the table of that box.

### Rename A Node

1. Double-click the name of the node.
2. Type the new name.
3. Push Enter.

To cancel the change, push Escape.

### Choose The File Of A Source Or An Output

1. Click `Choose file…` on the box. If the node has a file, the button shows
   `Change file…`.
2. Choose a file in the dialog of the system.

A file with the extension `.csv` has the CSV format. A file with a different
extension has the Parquet format.

### Connect Two Nodes

1. Drag from an output pin on the right edge of a box.
2. Drop the wire on a slot pin on the left edge of another box.

While you drag, the canvas accepts only the pins that fit the output.

To add a named input to a transform, drop the wire on the `+ Input` pin of the
transform.

### Read An Input From A Column

1. Click `Column…` on an input that takes `column values`.
2. Choose a column in the list.

The list shows the columns of each table that can fill the input.

### Disconnect A Slot

1. Click `×` on the slot line.

To use the keyboard, select the wire of the slot. Then push Backspace.

When you remove a node, dageist deletes the references to it. The slots that
read it then show `Not connected`.

### Remove An Input Or A Node

- To remove a named input, click `−` on its line. This button shows on an input
  that is not connected.
- To remove a node, click `×` in the header of its box. To use the keyboard,
  select the box. Then push Backspace.

### Set The Values Of A Parameters Node

1. Click `+ Value` on the box.
2. Type the name of the value.
3. Choose its dtype: `Int64`, `Float64`, `Boolean`, `String` or `Date`.
4. Type the literal.
5. Click `Add`.

To change a literal, do these steps:

1. Type the new literal in the box of the value.
2. Push Enter.

To remove a value, click `×` on its line.

### Move Or Resize A Box

- To move a box, drag it.
- To resize a box, drag one of its edges or corners.

dageist keeps the node bounds in the file `layout.json` of the workspace. A box
that you move does not change what the pipeline does.

## Edit The Steps Of A Transform

1. Click `Edit steps` on the box of a transform.

The `Transform` page opens with the steps of that transform. If you open the
page from the side panel, it shows the transform that you chose last. If you
chose no transform, the page shows the first one of the graph.

The `Transform` page shows a table in the center and the steps on the right.
The steps run on the working rows: at most the first 10,000 rows of the table
that they start from.

- To see the rows after a step, click the step.
- To move a step, drag it to a different position in the list.

### Open The Step Editor

1. Click `Open the editor`.

The step editor opens in a separate window with the title `dageist · steps`.
The heading in the window is `Steps · <name>`. A double-click on a step also
opens this window. While the step editor is open, the button shows
`Go to the editor`.

In the step editor, click a step, method or argument to change it. The list
that a step opens also has `Add a step after <name>` and `Remove <name>`. To
move a step, drag it by its number.

The step editor offers the operations of the catalogue. The engine shows the
columns, dtypes, refusals and rows of each step. The `Transform` page and the
step editor show the same steps. An edit in one of them shows in the other at
once.

## The Workspace On Disk

A workspace is a folder that holds a graph, its step documents and their
history. The folder is a git repository. dageist saves each edit as one commit
on the branch. The files on disk are a copy of the latest one.

```text
my-workspace/
  .git/
  .gitignore          holds .dageist/ and data/
  .dageist/           the state of the application, not committed
  data/               the data files that the sources read, not committed
  workspace.json      the version of the format
  layout.json         the node bounds
  nodes/
    0198b1a0-4c21-7a10-9e01-3f5d2a7c0101/
      node.json       a source: its name and its file
    0198b1a0-4c21-7a10-9e01-3f5d2a7c0106/
      node.json       a transform: its name, its table and its inputs
      steps.json      its step document
```

Each node has a folder under `nodes/` with the id of the node as its name. The
id stays the same when you rename the node. The files are JSON. If a file does
not agree with the format, dageist shows an error with the path of the file.

By default, the steps of a transform start from its connected table. A `steps.json` with
`"start": { "empty": {} }` beside its `version` starts from an empty table
instead, and its `select` step makes the rows. Such a transform takes no
connected table. The step editor has no control for the start.

If a data file is inside the workspace, its path is relative to the workspace
folder. The separator is `/`. This lets you move or clone a workspace. A path
outside the workspace stays absolute. Put the data files of a workspace in its
`data/` folder. git ignores this folder, so the history holds the graph and not
the data.

A `start` with a `reader` reads a Parquet, CSV or IPC file, a file of JSON lines
or the lines of a file. The reader has an `id` that no step has, and a call of
`polars.scan_parquet`, `polars.scan_csv`, `polars.scan_ipc`,
`polars.scan_ndjson` or `polars.scan_lines`:

```json
{
  "version": 1,
  "start": {
    "reader": {
      "id": "scan_parquet",
      "call": {
        "entry": "polars.scan_parquet",
        "arguments": { "source": { "path": "data/orders.parquet" } }
      }
    }
  },
  "steps": []
}
```

The `source` of a reader is the path of one file, relative to the workspace
folder or absolute, and dageist keeps it as you write it. A relative path has
`/` between its names, with no `.` part and no empty part. dageist refuses an
empty path, a URL, a `~` at the start and a `..` part.
It takes a letter and then one or more letters, digits, `+`, `-` or `.` before a
`:` at the start, as in `sales:q1.parquet` or `q1:sales.parquet`, for the scheme
of a URL. Polars reads no pattern in the path. Such a transform takes no
connected table.

Beside `source`, `polars.scan_parquet` takes these arguments, as Python's
`pl.scan_parquet` does. Write each value as a literal:

| Argument | Value in `steps.json` | Effect |
| --- | --- | --- |
| `n_rows` | `{ "integer": 100 }` | Read the first `n` rows of the file. |
| `row_index_name` | `{ "string": "i" }` | Insert a first column of this name that numbers the rows. |
| `row_index_offset` | `{ "integer": 1 }` | Number the rows from this integer. It has no effect without `row_index_name`. |
| `schema` | `{ "pairs": [[{ "columns": ["amount"] }, { "dtype": "Int64" }]] }` | Give the columns of the file and their dtypes, in order. |
| `missing_columns` | `{ "choice": "insert" }` | Insert nulls for a column of `schema` that the file lacks. The default, `raise`, refuses the file. |
| `extra_columns` | `{ "choice": "ignore" }` | Leave out a column of the file that `schema` lacks. The default, `raise`, refuses the file. |

dageist refuses a negative `n_rows`, a `row_index_offset` out of the range
`0 <= n <= 2^32 - 1` beside a `row_index_name`, a column that `schema` names
twice and a `row_index_name` that is also a column of `schema`. With `schema`,
Polars reads the columns from the argument and not from the file. So a file that
is broken shows its columns, and reading its rows fails.

Beside `source`, `polars.scan_csv` takes these arguments, as Python's
`pl.scan_csv` does:

| Argument | Value in `steps.json` | Effect |
| --- | --- | --- |
| `has_header` | `{ "boolean": false }` | Read the first line as a row. The columns are `column_0`, `column_1` and so on, unless `schema` or `new_columns` names them. The default is `true`. |
| `separator` | `{ "string": ";" }` | Split the fields at this byte. The default is `,`. |
| `quote_char` | `{ "string": "'" }` | Quote fields with this byte. An empty string or `{ "none": null }`, Python's `None`, turns quoting off. The default is `"`. |
| `eol_char` | `{ "string": ";" }` | End each line at this byte. The default is `\n`. |
| `comment_prefix` | `{ "string": "#" }` | Skip each line that begins with this string. |
| `skip_rows` | `{ "integer": 1 }` | Skip this many CSV rows before the header. A comment line is no row. |
| `skip_lines` | `{ "integer": 1 }` | Skip this many lines before the header, quoted line ends included. |
| `skip_rows_after_header` | `{ "integer": 1 }` | Skip this many rows after the header. |
| `n_rows` | `{ "integer": 100 }` | Read the first `n` rows of the file. |
| `row_index_name` | `{ "string": "i" }` | Insert a first column of this name that numbers the rows. |
| `row_index_offset` | `{ "integer": 1 }` | Number the rows from this integer. It has no effect without `row_index_name`. |
| `encoding` | `{ "choice": "utf8-lossy" }` | Replace bytes that are not UTF-8. The default, `utf8`, refuses the rows. |
| `truncate_ragged_lines` | `{ "boolean": true }` | Drop the fields of a line past the header. By default, such a line is refused, except with `extra_columns` at `ignore`, which drops those fields. |
| `raise_if_empty` | `{ "boolean": false }` | Give an empty file as a table with no row: it has the columns of `schema`, and without a `schema` no column of the file. By default, an empty file is refused, except with a `schema` and `has_header` at `false`, which gives the columns of `schema` with no row. |
| `ignore_errors` | `{ "boolean": true }` | Give a value that does not parse as null. |
| `schema` | `{ "pairs": [[{ "columns": ["amount"] }, { "dtype": "Int64" }]] }` | Name the columns and give their dtypes. Polars infers no dtype. |
| `schema_overrides` | `{ "pairs": [[{ "columns": ["amount"] }, { "dtype": "String" }]] }` | Give these columns these dtypes, and infer the rest. |
| `new_columns` | `{ "list": [{ "string": "id" }, { "string": "amount" }] }` | Name the columns of the file. |
| `extra_columns` | `{ "choice": "ignore" }` | Leave out a column of the file that `schema` or `new_columns` lacks. The default, `raise`, refuses the file. |
| `missing_columns` | `{ "choice": "insert" }` | Insert a column of `schema` that the file lacks, as nulls. Without `schema`, `insert` also adds a column for each name of `new_columns` past the columns of the file. Polars plans such a column as `Null` and then refuses the rows, unless `schema_overrides` gives it a dtype. The default, `raise`, refuses the file. |
| `infer_schema` | `{ "boolean": false }` | Infer no dtype. Each column of the file that neither `schema` nor `schema_overrides` types is a `String`. |
| `infer_schema_length` | `{ "integer": 1000 }` or `{ "none": null }` | Infer the dtypes from this many rows, or from each row for `None`. The default is 100. It has no effect with a `schema` or with `infer_schema` at `false`. |
| `null_values` | `{ "list": [{ "string": "NA" }] }` | Read a field that is one of these strings as null. |
| `empty_string_is_null` | `{ "boolean": false }` | Read an empty field of a `String` column as an empty string. By default, it is null. |
| `try_parse_dates` | `{ "boolean": true }` | Infer a `Date`, `Time` or `Datetime` dtype for a column of such strings. |
| `decimal_comma` | `{ "boolean": true }` | Read `,` as the decimal separator of a float. Give a `separator` other than `,`, or quote the field. |

By default, and without `schema`, Polars reads the dtypes from the first 100 rows
of the file. Polars decompresses a gzip, zlib or zstd file and reads the text
inside it. It takes a file that begins `x^`, `x` and the byte 1, or `x` and a
character from U+0680 to U+06BF, for a zlib file, so it refuses such a text file
or gives other rows. A `Datetime` with a time zone in `schema` or
`schema_overrides` reads a value without an offset as UTC.

dageist refuses these arguments:

- a `separator` or an `eol_char` that is not one byte, and a `quote_char` of more
  than one byte;
- a `quote_char` that is the byte of the `separator` or of the `eol_char`, and an
  empty `comment_prefix`;
- a negative count of rows or lines, and a `row_index_offset` out of its range;
- an `infer_schema_length` above `1_000_000` that Polars reads, because Polars
  reserves memory for that many rows at once;
- a column that `schema`, `schema_overrides` or `new_columns` names twice, and a
  `row_index_name` that is a column of `schema`;
- `schema_overrides` beside `schema`, because Polars does not read it there;
- a `new_columns` that holds a name beside `schema` with `has_header` at
  `false`, because Polars then takes the names of `schema`;
- `extra_columns` at `ignore` beside `truncate_ragged_lines` at `false`, as
  Python does;
- a dtype of `Null`, `Duration` or `List`, of which the CSV reader reads no value.

The list form of `schema_overrides` and the dict form of `null_values` are not
offered yet. The other arguments of `pl.scan_csv` stay at their defaults.

Beside `source`, `polars.scan_ipc` takes these arguments, as Python's
`pl.scan_ipc` does, for an IPC file, also called a Feather v2 file:

| Argument | Value in `steps.json` | Effect |
| --- | --- | --- |
| `n_rows` | `{ "integer": 100 }` | Read the first `n` rows of the file. |
| `row_index_name` | `{ "string": "i" }` | Insert a first column of this name that numbers the rows. |
| `row_index_offset` | `{ "integer": 1 }` | Number the rows from this integer. It has no effect without `row_index_name`. |

Beside `source`, `polars.scan_lines` takes these arguments, as Python's
`pl.scan_lines` does. It gives each line of the file as one row of a `String`
column. Polars marks `pl.scan_lines` as unstable:

| Argument | Value in `steps.json` | Effect |
| --- | --- | --- |
| `name` | `{ "string": "text" }` | Name the column of the lines. The default is `line`. |
| `n_rows` | `{ "integer": 100 }` | Read the first `n` lines of the file. |
| `row_index_name` | `{ "string": "i" }` | Insert a first column of this name that numbers the rows. |
| `row_index_offset` | `{ "integer": 1 }` | Number the rows from this integer. It has no effect without `row_index_name`. |

A line ends at `\n`. A `\r` at the end of a line, before the `\n` or at the end
of the file, is no part of it. An empty line is a row, and a byte order mark
stays in the first line. Polars decompresses a gzip, zlib or zstd file and reads
its lines. It takes a file that begins `x^`, `x` and the byte 1, or `x` and a
character from U+0680 to U+06BF, for a zlib file, so it refuses such a text file
or gives other lines.

For both readers, dageist refuses a negative `n_rows` and a `row_index_offset`
out of the range `0 <= n <= 2^32 - 1` beside a `row_index_name`. For
`polars.scan_lines`, it also refuses a `row_index_name` that is `name`, the
default `line` included, because Polars puts the row index in the place of the
column of the lines. The other arguments of `pl.scan_ipc` and `pl.scan_lines`
stay at their defaults.

Beside `source`, `polars.scan_ndjson` takes these arguments, as Python's
`pl.scan_ndjson` does, for a file of one JSON object on each line:

| Argument | Value in `steps.json` | Effect |
| --- | --- | --- |
| `schema` | `{ "pairs": [[{ "columns": ["amount"] }, { "dtype": "Int64" }]] }` | Give the columns of the table and their dtypes. Polars infers none, reads no other key of the file and gives null for a key that a line lacks. With no column, it gives a row of no column for each line that is not blank, and reads none of them. |
| `schema_overrides` | `{ "pairs": [[{ "columns": ["amount"] }, { "dtype": "String" }]] }` | Give these columns these dtypes, and infer the rest. |
| `infer_schema_length` | `{ "integer": 1000 }` or `{ "none": null }` | Infer the columns and dtypes from this many lines, or from each line for `None`. The default is 100. It has no effect with a `schema`. |
| `n_rows` | `{ "integer": 100 }` | Read the first `n` rows of the file. |
| `row_index_name` | `{ "string": "i" }` | Insert a first column of this name that numbers the rows. |
| `row_index_offset` | `{ "integer": 1 }` | Number the rows from this integer. It has no effect without `row_index_name`. |
| `ignore_errors` | `{ "boolean": true }` | Give null for a value that does not parse as the dtype of its column. With a `schema`, or past the lines that infer the columns, also give a row of nulls for a line that holds a JSON value other than an object. On an inferred line, such a value can fail the scan. A value inside a `List` can be cast instead. It does not cover a line that is no valid JSON. Polars infers the columns and their dtypes the same way with it. |

A line ends at `\n`, and a line of spaces, tabs and `\r` alone is no row.
Polars decompresses a gzip, zlib or zstd file and reads its lines. By default,
Polars infers the columns and their dtypes from the first 100 lines. A key that a
later line first holds is then no column, and Polars gives no error. Of a key that
a line holds twice, Polars reads the first value. A `Datetime` with a time zone
in `schema` or `schema_overrides` reads a value without an offset as UTC.

dageist refuses an `infer_schema_length` below `1`, as Python does, also with a
`schema`. It refuses a negative `n_rows`, a `row_index_offset` out of the range
`0 <= n <= 2^32 - 1` beside a `row_index_name`, a column that `schema` or
`schema_overrides` names twice and a `row_index_name` that is a column of
`schema`. It refuses `schema_overrides` beside `schema`, because Polars does not
read it there. It refuses a `Time` or a `Duration` dtype, inside a `List` too,
because Polars reads no string of the file as one. The other arguments of
`pl.scan_ndjson` stay at their defaults.

A `writer` ends a query: it writes the table of the last step to a file. The
writer has an `id` that no step and no reader has, and a call of
`LazyFrame.sink_csv`, `LazyFrame.sink_ipc`, `LazyFrame.sink_ndjson` or
`LazyFrame.sink_parquet`:

```json
{
  "version": 1,
  "steps": [],
  "writer": {
    "id": "sink_parquet",
    "call": {
      "entry": "LazyFrame.sink_parquet",
      "arguments": { "path": { "path": "data/result.parquet" } }
    }
  }
}
```

The application writes no file for a writer. It checks the writer, and the box
of the transform shows the first refusal of the writer. The preview, the counts of rows and the
nodes after the transform use the table before the writer. The `path` follows
the rules of the `source` of a reader. In the text form, the writer is the last
call, as in `lf.sink_parquet("data/result.parquet")`.

Beside `path`, `LazyFrame.sink_parquet` takes these arguments, as Python's
`LazyFrame.sink_parquet` does:

| Argument | Value in `steps.json` | Effect |
| --- | --- | --- |
| `compression` | `{ "choice": "gzip" }` | Compress the data pages with this codec: `uncompressed`, `snappy`, `gzip`, `brotli`, `lz4` or `zstd`. The default is `zstd`. |
| `compression_level` | `{ "integer": 9 }` | Set the level of `gzip`, `brotli` or `zstd`. The other codecs ignore it. |
| `statistics` | `{ "boolean": false }` | Write no statistics. By default, each column chunk holds its `min`, `max` and `null_count`. |
| `row_group_size` | `{ "integer": 100000 }` | Write row groups of this many rows. Without it, or with `0`, Polars chooses the size. |
| `data_page_size` | `{ "integer": 1048576 }` | Aim for data pages of about this many bytes. |
| `maintain_order` | `{ "boolean": false }` | Let the order of the rows change. The default is `true`. |
| `metadata` | `{ "pairs": [[{ "string": "source" }, { "string": "orders" }]] }` | Add these entries to the key-value metadata of the file. |
| `mkdir` | `{ "boolean": true }` | Make the missing folders of the path. |

dageist refuses these arguments and tables:

- a `compression_level` out of `0..=9` for `gzip`, `0..=11` for `brotli` or
  `1..=22` for `zstd`, and a level out of the `Int32` range for another codec;
- a `row_group_size` out of `0 <= n <= 2^32 - 1`, and a negative
  `data_page_size`;
- a `metadata` that names a key twice, or holds the key `ARROW:schema`;
- a table with a `Struct` with no field, at any depth of a `List`, an `Array` or
  a `Struct`.

The `"full"` word and the dict form of `statistics` are not offered. The other
arguments of `pl.LazyFrame.sink_parquet` stay at their defaults.

Beside `path`, `LazyFrame.sink_csv` takes these arguments, as Python's
`LazyFrame.sink_csv` does:

| Argument | Value in `steps.json` | Effect |
| --- | --- | --- |
| `include_bom` | `{ "boolean": true }` | Begin the file with a UTF-8 byte order mark. |
| `compression` | `{ "choice": "gzip" }` | Compress the file with `gzip` or `zstd`. The default is `uncompressed`. |
| `compression_level` | `{ "integer": 9 }` | Set the level of `gzip` or `zstd`. An uncompressed file ignores it. |
| `check_extension` | `{ "boolean": false }` | Accept an ending of the path that does not fit `compression`. |
| `include_header` | `{ "boolean": false }` | Write no row of the column names. |
| `separator` | `{ "string": ";" }` | Separate the fields with this byte. |
| `line_terminator` | `{ "string": "\r\n" }` | End each row with this string. |
| `quote_char` | `{ "string": "'" }` | Quote a field with this byte. |
| `datetime_format`, `date_format`, `time_format` | `{ "string": "%Y%m%d" }` | Format each value of a temporal dtype. |
| `float_scientific` | `{ "boolean": true }` | Write each float in scientific notation, or with `false` none. Without it, the value decides. |
| `float_precision` | `{ "integer": 2 }` | Write each float with this many decimals. |
| `decimal_comma` | `{ "boolean": true }` | Write a comma as the decimal separator. |
| `null_value` | `{ "string": "NA" }` | Write this string for a null. The default is the empty string. |
| `quote_style` | `{ "choice": "always" }` | Quote each field (`always`), each field that is not numeric (`non_numeric`), none (`never`) or each that needs it (`necessary`, the default). |
| `maintain_order` | `{ "boolean": false }` | Let the order of the rows change. The default is `true`. |
| `mkdir` | `{ "boolean": true }` | Make the missing folders of the path. |

dageist refuses these arguments and tables of `sink_csv`:

- an ending of the path that does not fit `compression`, unless
  `check_extension` is `false`: `.gz` or none for `gzip`, `.zst` or none for
  `zstd`, and not `.gz`, `.zst` or `.zstd` for an uncompressed file;
- a `compression_level` out of `0..=9` for `gzip`, or out of the `UInt32` range,
  and a `float_precision` out of `0 <= n <= 65535`;
- a `separator` or `quote_char` that is not one byte, or that is a line end, an
  ASCII letter or digit, `+`, `-` or `.`;
- a `separator` and a `quote_char` that are the same byte, and a `quote_char`
  of `,` with `decimal_comma`;
- a `line_terminator` that is empty, that holds the `separator` or the
  `quote_char`, or that consists of ASCII letters, digits, `+`, `-` and `.`
  alone, with `,` among them under `decimal_comma`;
- a `null_value` that holds the `quote_char`, or, unless `quote_style` is
  `always`, the `separator` or a line end;
- a temporal format that writes the `quote_char`, or, under the `quote_style`
  `necessary` or `never`, the `separator` or a line end;
- `decimal_comma` with `float_scientific` and no `float_precision`;
- a table of zero columns, or with a column of `List`, `Array`, `Struct`,
  `Duration`, `Binary`, `Map` or an extension dtype.

Polars writes the offset of a time zone in whole minutes, so a `Datetime` whose
offset has seconds reads back as another `Datetime`, with no error. It writes a
time-zone-aware `Datetime` whose local time is outside the calendar that it
formats by, and its reader refuses the file.

The other arguments of `pl.LazyFrame.sink_csv` stay at their defaults. A CSV
file holds no dtypes, so a reader of the file must be given them.

Beside `path`, `LazyFrame.sink_ipc` takes these arguments, as Python's
`LazyFrame.sink_ipc` does:

| Argument | Value in `steps.json` | Effect |
| --- | --- | --- |
| `compression` | `{ "choice": "zstd" }` | Compress the record batches with `lz4` or `zstd`. The default is `uncompressed`. |
| `record_batch_size` | `{ "integer": 100000 }` | Write record batches of this many rows. Without it, or with `0`, Polars chooses the size. |
| `maintain_order` | `{ "boolean": false }` | Let the order of the rows change. The default is `true`. |
| `mkdir` | `{ "boolean": true }` | Make the missing folders of the path. |

dageist refuses a `record_batch_size` out of `0 <= n <= 2^32 - 1`. An IPC file
holds the dtypes of the table. Polars writes an `Array` of width 0, and fails to
read back a file with rows of one. The other arguments of `pl.LazyFrame.sink_ipc`
stay at their defaults.

Beside `path`, `LazyFrame.sink_ndjson` takes these arguments, as Python's
`LazyFrame.sink_ndjson` does:

| Argument | Value in `steps.json` | Effect |
| --- | --- | --- |
| `compression` | `{ "choice": "gzip" }` | Compress the file with `gzip` or `zstd`. The default is `uncompressed`. |
| `compression_level` | `{ "integer": 9 }` | Set the level of `gzip` or `zstd`. An uncompressed file ignores it. |
| `check_extension` | `{ "boolean": false }` | Accept an ending of the path that does not fit `compression`. |
| `maintain_order` | `{ "boolean": false }` | Let the order of the rows change. The default is `true`. |
| `mkdir` | `{ "boolean": true }` | Make the missing folders of the path. |

dageist refuses these arguments and tables of `sink_ndjson`:

- an ending of the path that does not fit `compression`, unless
  `check_extension` is `false`, as for `sink_csv`;
- a `compression_level` out of `0..=9` for `gzip`, or out of the `UInt32` range;
- a table with a column that holds `Binary` at any depth, or a `Map` or an
  extension dtype.

Each line of the file is a row. The other arguments of
`pl.LazyFrame.sink_ndjson` stay at their defaults. A file of JSON lines holds no
dtypes, so a reader of the file must be given them.

Polars writes some values that do not read back as the table:

- `NaN`, `inf` and `-inf`, which it writes as `null`;
- the `Float32` of bits `0x15ae43fd` and its negation, which its reader reads as
  their neighbours, with no error;
- a time-zone-aware `Datetime` whose offset from UTC has seconds, as in most
  zones before 1900. Polars writes the offset in whole minutes, so the file holds
  another `Datetime`, with no error;
- a naive `Datetime` of `ms` or `us` before year 0000 or past year 9999, and a
  time-zone-aware one whose local time is outside the calendar that Polars
  formats by, which its reader refuses;
- a `UInt128` of 2^127 or more, which its reader refuses;
- every `Decimal`, `Duration` and `Time`, which its reader does not read.

Polars panics on a `Date` or a `Datetime` outside the calendar that it formats
by, and on the smallest `Duration` of `ms`. It also panics on a `Binary` where
the planned dtype of a column names another dtype. An example is
`list.set_union` of a `List` of `String` and a `List` of `Binary`, which Polars
plans as `List(String)`. dageist allows `sink_ndjson` of a table with such a column.

No command and no control writes a reader or a writer, and the step editor draws
neither. To give a transform a reader or a writer, do these steps:

1. Close the application, or open another workspace in it.
2. Write the `steps.json` of the transform.
3. Commit the file with git in the folder of the workspace. dageist writes each
   file that differs from the latest commit again when it opens a workspace.
4. Open the workspace.

### The History Of A Workspace

Each commit message tells what its edit did, with the names that the canvas
shows. Examples are `Rename Orders to Order rows`,
`Connect Orders as the connected table of Order lines` and
`Change the steps of Order lines`. The author of the commits is
`dageist <workspace@dageist.invalid>`.

To see the history, do this step:

1. Run `git log` in the folder of the workspace.

```sh
git -C "$HOME/Library/Application Support/io.github.bj-data-eng.dageist/samples/orders" log --oneline
```

This example shows the history of the sample workspace on macOS.

dageist reads a workspace from the latest commit of its branch. When dageist
opens a workspace, it writes each file that differs from that commit again.

### Open Another Workspace

1. Click `Open workspace…` in the side panel.
2. Choose the folder of a workspace in the dialog of the system.

The canvas shows the graph of that workspace. dageist closes the previous one.
If the folder holds no workspace, the reason shows under the button, and the
current workspace stays open.

One dageist process at a time can hold a workspace. The lock is the file
`.dageist/lock` in its folder. If another process holds the folder that you
choose, the error shows under the button. Each start of the application opens
the sample workspace. Thus, while the application runs, a second start of it
writes an error in the terminal and stops.

## The Sample Workspace

The application opens on the sample workspace. The repository holds its files
in [samples/orders](../samples/orders/). The build of the application includes
these files.

At the first start, dageist makes the sample workspace in the data folder of
the application. Each start after that opens the sample workspace as you left
it, with its edits and its history.

| Platform | Folder of the sample workspace |
| --- | --- |
| macOS | `~/Library/Application Support/io.github.bj-data-eng.dageist/samples/orders` |
| Linux | `io.github.bj-data-eng.dageist/samples/orders` in `$XDG_DATA_HOME`, or in `~/.local/share` |
| Windows | `io.github.bj-data-eng.dageist\samples\orders` in `%APPDATA%` |

A new build does not change a sample workspace that is already in the data
folder. To get the sample workspace as the build holds it, do these steps:

1. Close the application.
2. Remove the folder of the sample workspace.

   CAUTION: This removes your edits to the sample workspace and their history.

3. Open the application.

### The Data Of The Sample

The `data/` folder of the sample holds four small tables:

| File | Rows | Columns |
| --- | --- | --- |
| `orders.parquet` | 12 orders | `order_id`, `customer_id`, `product_id`, `quantity` (`Int64`), `ordered_at` (`Datetime` in microseconds) |
| `products.parquet` | 6 products | `product_id`, `product`, `category`, `unit_price` (`Float64`) |
| `customers.csv` | 4 customers | `customer_id`, `customer`, `region` |
| `categories.csv` | 3 categories | `category`, `description` |

### The Nodes Of The Sample

The sample has one source for each data file, and a parameters node named
`Parameters`. Its value `min_quantity` is an `Int64` with the literal `2`.

| Transform | Starts from | Steps |
| --- | --- | --- |
| Order lines | Orders | A left `join` to Products on `product_id`. A `with_columns` that adds `line_total`, the `quantity` multiplied by the `unit_price`. A `filter` that keeps the rows with a `quantity` of at least `min_quantity`. |
| Customer lines | Order lines | A left `join` to Customers on `customer_id`. A `sort` by `region` and `order_id`. |
| Category names | Categories | A `select` of the `category` column. |
| Region summary | Customer lines | A `pivot` of the `line_total` sums, with a row for each `region` and a column for each category. The columns come from the table of Category names. |

The output `Region summary output` reads the table of Region summary. Its file
is `data/region_summary.parquet`.

## The Sample Table

The `Sample table` page shows a generated table of documents. The table has
about two million rows and 300 columns.

The first time that the page opens, the engine writes the table as Parquet
files, about 2 GB. The engine writes these files into the folder
`documents-400000-keys-300-columns` in the cache folder of the application.
Later starts use the same files.

| Platform | Cache folder of the application |
| --- | --- |
| macOS | `~/Library/Caches/io.github.bj-data-eng.dageist` |
| Linux | `io.github.bj-data-eng.dageist` in `$XDG_CACHE_HOME`, or in `~/.cache` |
| Windows | `io.github.bj-data-eng.dageist` in `%LOCALAPPDATA%` |

To make the disk space free, do these steps:

1. Close the application.
2. Delete the folder `documents-400000-keys-300-columns`.

The next time that the page opens, the engine writes the table again.

The page has two modes:

- `In memory` holds 500 keys of `document_id` in memory, with all the rows of
  each key.
- `From Parquet` keeps the table in its Parquet files. The engine reads each
  block from disk as you scroll.

## Current Limitations

- An output node does not write its file.
- A writer of a query writes no file.
- The graph does not run as a whole. The steps of a transform run on the
  working rows of the table that they start from.
- dageist has no undo.
- The application cannot make a new workspace. `Open workspace…` opens a folder
  that holds a workspace.
- Each start of the application opens the sample workspace.
- Sources and outputs use Parquet and CSV files.
- The application has no setting for the author of the commits.
- The `Nodes` list in the side panel shows placeholders.
