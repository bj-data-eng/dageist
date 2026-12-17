# Explanation

## Rust Owns The Application

Dageist presents dataframe pipelines as graphs: source nodes read files, inner
nodes join, transform, filter and aggregate, and output nodes render tables and
charts or write files. Everything that decides what the graph is, whether it is
valid, how it runs and what each node shows belongs to Rust. The view draws the
result and reports what the user did.

This split keeps the behavior testable without a window, and it keeps the
TypeScript small enough to replace.

## Core, Host And View

The repository has three layers, each depending only on the one below it.

| Layer | Package | Owns |
| --- | --- | --- |
| Core | `dageist` | Application behavior, independent of any window system. |
| Host | `dageist-tauri` | The native window, webview configuration, permissions, IPC commands, and the bridge that serves the same commands to a browser. |
| View | `ui/` | Rendering and input inside the host's webview; see [How The View Is Divided](#how-the-view-is-divided). |

The core never depends on Tauri. The host depends on the core and translates its
values into serializable views, such as `IdentityView` for the `core_identity`
command. The view calls those commands, renders their results and forwards user
intent back through further commands. It holds no authoritative state: anything
it shows can be rebuilt by asking the host again.

Table data takes a shorter path than other values. The native adapter,
`dageist-polars`, runs Polars and offers two ways to read a table.

- A **working window** holds every row of a limited number of keys in memory.
  It is small enough to recompute in milliseconds, and because its keys are
  whole, grouped and windowed expressions give the same answer on it as on the
  full data.
- A **stored result** stays in its Parquet files, however large. The engine
  reads each requested block from disk, so memory use depends on the block and
  not on the table.

The engine builds Polars from the source of a Python Polars release, kept in
`vendor/polars`, with the same features, crate patches, dependency versions
and toolchain as that release. Polars' Rust crates are released less often
than Python Polars and from other commits, so this is the only way for a step
to behave in dageist as it does in Python Polars. A release build of dageist
also uses the optimisation settings the release builds its wheels with, and the
tables and the fuzz campaigns run Polars as the release runs it, without the
checks of a debug build; [How Dageist Is Built](#how-dageist-is-built) gives the
profiles and their reasons.

Building Polars as the release is built is not all the release does: when the
Python module loads, it also sets Polars up. [Polars Is Set Up As The Release
Sets It Up](#polars-is-set-up-as-the-release-sets-it-up) says which parts of that
the engine does.

Either way the view asks for only the rows and columns near what is on screen.
The engine writes every cell of a block as the string Polars writes for the
value, the same string the step editor's previews show, with a null as a missing
cell, in an Arrow IPC stream whose columns are all strings. The host puts the
number of each row and a report of the block in front of it, as the
[frame](reference.md#the-block-frame) the view reads. The view draws what it
reads and formats nothing, neither a cell nor a count, a size or a time: the one
figure it writes is how long it waited for a block, which only it can measure. A
column says whether its dtype is numeric, so that the view can align it, since
the dtype of a value is not in the block. It never holds the table.

As the product grows, new behavior lands in the core or in crates under
`crates/` that the core depends on. The host gains a command only when the view
needs to reach that behavior.

## The Graph

A pipeline is a graph of nodes, held by the core and drawn by the canvas.
Three crates share it:

- **`dageist-graph`** holds its structure: the nodes, the references between
  them, the layout of their boxes, the edits that change them and the checks
  those edits pass. It knows names and kinds, not dtypes or data, and does not
  depend on Polars, so its rules build and test in seconds.
- **`dageist-editor`** walks each transform's step document and assembles its report.
- **`dageist-polars`** builds lazy Polars plans through the engine contract and
  reads rows on request.
- **`dageist`**, the core, holds the session: the graph, its layout, and each
  transform's step document. It works the graph out through the engine.

### Nodes And References

A node has an id, a name it shows, and one of four kinds:

| Kind | Holds | Reads | Gives |
| --- | --- | --- | --- |
| Source | a file and its format, Parquet or CSV | nothing | its table |
| Transform | a step document | the table its steps start from, and named inputs | the table its last step gives |
| Output | a file and its format | one table | nothing |
| Parameters | named values, each a dtype and its value as a string | nothing | each value |

A node reads other nodes through references it holds itself. A transform names
the table its steps start from and, for each of its named inputs, what feeds it:
another node's table, the values of one column of a table as a list, or one
value of a Parameters node. An output names the table it writes. There is no
separate list of connections. A wire on the canvas draws a reference, and
dragging one is an edit that sets it. The names a transform's inputs have are
the names its steps already use, as `{ "input": "holidays" }` or
`{ "table": "step_sla" }`, so a step document is unchanged by being put in a
graph.

A node's id is a UUID of version 7, such as
`0197a3c2-7a44-7f02-8b3d-91c5e7f2a610`, which the host mints when the node is
asked for and the edit that adds the node carries. Making an edit is therefore
the same every time it is made, and the graph does not mint. An id stays the
same when the node is renamed and is never given to another node, so
[the workspace on disk](#the-workspace-on-disk) names a node's folder by it.
Version 7 holds
the time an id was made: ids minted by one run of the application sort in the
order their nodes were added, and across runs as far as the clock keeps time.

### Edits And Checks

The graph changes only by edits, and the core counts each one with a revision.
An edit names the revision it was made against and is refused as stale when the
graph has moved on, as step document edits are. An edit is checked as it is
made. It is refused when it:

- names a node, a slot or a value the graph lacks;
- fills a slot from an output of another kind, such as a value into a table
  input;
- would make a node read itself, directly or through other nodes;
- gives a node a name another node has, in any case.

A refused edit leaves the graph as it was. Removing a node clears the references
to it, and the nodes that read it then show an unconnected slot.

The layout, where each box stands and its size, is kept apart from the graph,
at a revision of its own. Moving a box changes nothing the pipeline does, so it
never makes an open edit of the graph or of a step document stale.

### Working The Graph Out

The core works the graph out node by node, each after the nodes it reads:

- A source scans its file, and Polars reads the file's schema.
- A Parameters node parses each value's string as its dtype: `Int64`, `Float64`,
  `Boolean`, `String` or `Date`.
- A transform binds the table its steps start from and each named input to
  what feeds them, and its steps are run as a plan, as the step editor runs
  them. The table its last step gives is what it gives.
- An output takes the columns of the table it would write.

No rows are read, with two exceptions: the column a list input takes, which is
read whole, and what a step that needs a collect reads. What keeps a node from
being worked out is a problem reported on it, not a refusal:

- an unconnected slot or a missing file;
- a file that cannot be read;
- a value that is not its dtype;
- a column a list reads that its table lacks;
- a step that is refused or still to be completed.

A node that reads a node with a problem says that the other gives no table yet.

The host reports the worked-out graph as one view. For each node it gives:

- its slots and outputs, and what fills each slot;
- which outputs could fill each slot without closing a cycle, so the canvas
  checks a wire while it is dragged;
- the columns the node gives;
- its problems;
- where its box stands.

The step editor edits the transform the canvas chose, by its id, and its
working rows are the first rows of the table that transform starts from.

## The Workspace On Disk

A graph is saved to a workspace: a folder of text files in a git repository,
which **`dageist-workspace`** keeps. Saving and committing are one act. Every
edit is saved as a commit on the branch, so nothing is saved that is not
committed, and the files on disk are a copy of the latest commit.

```text
my-workspace/
  .git/
  .gitignore          .dageist/ and data/
  .dageist/           the application's own state, never committed
  data/               data files the sources read, never committed
  workspace.json      the version of the format
  layout.json         the bounds of every node that has been given any
  nodes/
    0197a3c2-5e10-7d4b-9c1e-2b6f0a8d4e31/
      node.json       a source: its name and its file
    0197a3c2-7a44-7f02-8b3d-91c5e7f2a610/
      node.json       a transform: its name, its start and its inputs
      steps.json      its step document
```

Each node has a folder named by its id, which never changes, so renaming a node
edits its `node.json` and no path moves. A node's references name the nodes they
read by id. The layout is a file of its own, so moving a box is not a change to
what the pipeline does. The path of a data file inside the workspace is written
relative to it, with `/` between folders, so a workspace can be moved or cloned
whole; a path outside it is written whole, and a relative path is refused
when saved. Data files kept with a workspace go in its `data/` folder, which
git does not see: a workspace's history holds its graph, not its data. A
workspace can be made from its files in a plain folder that is not a
repository, such as a sample shipped with the application: its data is copied
across, and the paths written relative to the folder are read against the
copy. The files an operating system writes into a folder a person browses,
`.DS_Store`, `._` files, `Thumbs.db` and `desktop.ini`, are passed by there
and left out of the data copied. The files are JSON, laid out two
spaces deep. They are read strictly: a field the format lacks, a value left out,
a key written twice, or a file the format has no place for is refused, with the
path of the file it was found in.

Opening a workspace reads the branch's latest commit, not the files on disk.
It writes again any file of the commit that differs on disk, removes any
folder in `nodes/` that holds nothing of the commit and a node's file or steps
the commit lacks, and writes git's index again, leaving other files as they
are. A save whose commit was made but whose files were not all written is
finished by the next save. The graph is read back
by making the edits that would build it: every node is added, then each is set,
and then each reference is connected. A graph read from a workspace therefore
passes every check an edit on the canvas passes.

The core saves its session to a workspace and opens one, with each step
document written as the engine writes it. The host keeps the workspace beside
the session and saves after every edit of the graph, every box moved and every
edit of a transform's steps, before it lets the session go, so the commits come
in the order the edits were made. Each commit says what its edit did in the
names the canvas shows, such as "Rename Documents to Records" or "Connect Documents
to the start of Document timing". Until a developer signs into GitHub in the
application, the commits are made by `dageist <workspace@dageist.invalid>`; the
`.invalid` domain can never be registered, so no account is credited with them.
The host reports a save error to the editor. A graph or step edit that fails
before its commit leaves the session at its previous revision. When the latest
commit already holds the edit, the session keeps the new revision and the
original save error is still reported. Opening the workspace or saving again
repairs the checkout and index from the authoritative commit. Moving a box keeps
its new position in the session when its save fails, so a later save can include
the move.
The application starts on [the sample workspace](#the-sample-workspace). "Open
workspace…" in the side panel picks another workspace's folder in the system's
dialog: the host reads its latest commit, holds it in place of the one it held,
and closes that one, packing it whole. A folder that holds no workspace is
refused, and the one held stays.

The window packs the workspace it holds whole as it exits. The bridge is
stopped by a signal, so it packs its workspace only every 100 commits.

### The Sample Workspace

The sample the application opens on is a workspace's files in the repository,
in [samples/orders](../samples/orders/), with its data under `data/`: orders
and products as Parquet files, customers and product categories as CSV files.
The host's build embeds the folder in the application. The first start unpacks
it into the application's data folder, the one Tauri keeps for the
application's identifier, and makes it a workspace there; every later start
opens that workspace as it was left, so edits to the sample and their history
are kept. A release that ships a changed sample leaves a copy already unpacked
as it is; to see the shipped sample again, remove `samples/orders` from the
application's data folder, and the next start unpacks it anew. The application
and the bridge each run on the real data folder, so running either from a
checkout unpacks the sample there.

The workspace is made whole in a folder of its own beside its place and moved
into place by one rename, so two first starts at once leave one whole sample,
and a start that stops part way leaves nothing in its place. While a workspace
is open, it holds a lock on `.dageist/lock` in its folder, so the window and the
bridge cannot hold the sample at once: the second to start is refused, saying
the workspace is open in another dageist, until the first closes it.

The sample's data is small and written by hand: `orders.parquet` holds twelve
orders (`order_id`, `customer_id`, `product_id`, `quantity` as Int64 and
`ordered_at` as Datetime in microseconds), `products.parquet` six products
(`product_id`, `product`, `category` and `unit_price` as Float64), and the CSV
files four customers with their regions and three categories. The Parquet files
are written by [samples/write_orders_data.py](../samples/write_orders_data.py)
with Python Polars of the release in `vendor/polars`.

Its transforms are chained, each starting from the table of the one before:
*Order lines* joins each order to its product, works out the line's total and
keeps the lines of at least the Parameters node's `min_quantity`; *Customer
lines* starts from them and joins each customer's region; *Region summary*
starts from those and pivots the totals into a column for each category, named
from the table *Category names* gives. A test in the core works the sample out
and checks the totals it gives against totals worked out by hand from its rows.
The sample's files are the ones a save writes, so saving it unchanged makes no
commit.

A node's history is the commits that changed its folder, read from the branch's
one line of commits; moving its box is in the history of the layout, not of the
node. Undo inside a node will be a new commit that puts back what the last of
those commits changed.

git keeps each new object as a file of its own until it is packed, about five
for each edit: the changed file, the folders above it and the commit. Every 100
commits the workspace packs the objects written since the last pack, each file's
version as a delta against the version before it. Closing the workspace packs
everything a ref reaches into one pack, the branch's commits first so that each
file's versions chain in the order they were made, and then what a branch, tag
or stash made with git itself reaches and, as far as the repository can read
them, what git's index holds and what `ORIG_HEAD` and the other `*_HEAD` pseudo
refs or a reflog name. Any other object is removed.

## Versions Stored As Deltas

A workspace commits every edit, so its history is many small edits, which is
small only when each version is stored as a delta against the one before it.

gix, the Rust implementation of git the workspace uses, writes packs but
makes no deltas: an object that is not already in a pack is stored whole.
**`dageist-pack`** makes them. Its caller lists the objects of a pack and names,
for each, an earlier object of the same kind as its base, usually the previous
version of the same file. The crate stores an object as a delta against its base
when that is smaller than storing it whole, starts a chain again whole once it
reaches the depth its options set, and writes the pack and its index through
gix's own writer. Because the caller names the bases, no search for a similar
object is made, and each base is in the same pack, as git's packs on disk
require.

Its tests read every object back through gix and through git itself, have git
verify the pack, and compare its size with the pack `git pack-objects` makes of
the same history. A fuzz target checks that every delta rebuilds its target
from its base.

## Polars Is Set Up As The Release Sets It Up

The Python Polars release in `vendor/polars` runs a start-up function when its
module loads, `register_startup_deps` in
[on_startup.rs](../vendor/polars/crates/polars-python/src/on_startup.rs). Most of
it connects Polars to Python. Four parts do not, and without them Polars
behaves differently in dageist than in the release:

1. **Larger stacks in debug builds.** In a build with debug assertions the
   release raises the stack sizes of the `recursive` crate, which Polars uses
   to avoid overflowing the stack on deep plans, because stack frames get very
   large there. dageist's debug and test builds are debug builds; a build
   without debug assertions keeps the crate's defaults, as the release does.
2. **The SQL resolver.** A plan written in SQL is resolved when it is collected,
   by a resolver that must be registered. Polars registers it itself only when a
   SQL context is built in the process, and a plan parsed from a string or built
   elsewhere has none.
3. **Unknown extension types.** What Polars does with an extension type that
   nothing registered when it reads one. It loads a generic extension type, or,
   when the environment variable `POLARS_UNKNOWN_EXTENSION_TYPE_BEHAVIOR` is
   `load_as_storage`, the storage type. The engine reads the same variable, with
   the same default.
4. **The spill-file cleaner.** When Polars' streaming engine spills data to disk
   it hands the files to a thread that deletes them. The release starts the
   thread when it loads, which also deletes what a process that ended abnormally
   left behind, and waits for it to finish when the process exits.

The engine does these in the release's order, once for the process. Every
engine entry that runs Polars sets Polars up before it runs it, so nothing that
goes through the engine finds Polars unprepared, however the engine is used.
The set-up reads its environment variables the first time it runs.

The host also holds a `PolarsSession` from its start to its end. Starting it
sets Polars up, and dropping it waits for the cleaner to finish, which is the
flush the release does at exit; holding it in `main` keeps the two together, so
no caller has to remember a call at the end. That covers the program ending
normally and a panic unwinding out of `main`. A process that is killed, ended by
a signal, aborted or ended by `std::process::exit` runs no destructor and does
not flush. Its spill files stay in a directory named for it under Polars' spill
directory, and the next start of Polars deletes the directories of processes
that no longer exist. The bridge ends this way, as it runs until it is
stopped.

The rest of the release's start-up is left out. Most of it only connects Polars
to Python, with nothing to connect here: the registries that carry Python
values in and out of Polars and call Python functions, the warning function
that goes through Python's `warnings`, allowing extension types for `Object`
columns that hold Python objects, the name and version of the Python package
that Polars writes into Parquet files, and registering the flush with Python's
`atexit`, which the session replaces. Two parts are not about Python and are
left out for other reasons:

- **The query abort mechanism.** The release hooks `SIGINT` and aborts the
  running query with a panic that catchers around the Python binding's queries
  turn into a `KeyboardInterrupt`; the same catchers turn a spill that runs out
  of disk into an error. The engine has no catchers. Without them a spill that
  runs out of disk panics as any panic does, and leaving the hook out leaves
  `SIGINT` to end the process, which is how Ctrl-C stops the bridge. The
  release's hook would take `SIGINT` over, and with no catcher it would do
  nothing.
- **The coloured backtrace printer** behind the `backtrace_filter` feature,
  which the release's Makefile turns on for development builds of Python
  Polars and the released wheels do not have.

The engine's [start-up module](../crates/dageist-polars/src/startup.rs) lists
each part with its reason. When `vendor/polars` moves to a new release, that
module is checked against the new release's `on_startup.rs`; see
[Move Polars To A New Release](how-to.md#move-polars-to-a-new-release).

## How Dageist Is Built

The root manifest has three profiles. They were chosen by measuring each on the
same commit, on an 8-core Apple silicon machine (four performance and four
efficiency cores) that was busy with the measuring builds themselves, so the
figures are approximate and their ratios are what matters.

**A debug build** is optimised at level 1, dageist's crates and Polars alike,
with debug assertions and overflow checks on. Polars is nearly all of what a
build compiles and of the time the tests take, and the walk is most of the rest,
so an unoptimised build ran the tests several times slower than a release build.
Level 1 runs them about as fast as a release build and rebuilds a change to the
engine in a third of the time. Optimising only the dependencies left the walk
slow, and level 3 for the dependencies built twice as long and ran the grids
slower than level 1. A debugger that has to show every variable wants
`CARGO_PROFILE_DEV_OPT_LEVEL=0`.

**A release build** uses the settings Polars builds its Python wheels with
(`dist-release` in `vendor/polars/Cargo.toml`, which
`vendor/polars/.github/workflows/release-python.yml` builds with): fat link-time
optimisation, one codegen unit, no debug information, and the SQL parser
optimised for size. Its symbols are stripped. Panics still unwind: Polars'
streaming executor catches the panics of its tasks, and so does the engine worker, which answers a panic of Polars as
the typed failure "Polars panicked" with its message and where it was raised, and then finishes, since a panic can
leave what Polars shares broken. The walk refuses an expression Polars is meant to refuse before Polars is asked, also
where Polars panics on it instead, and allows an expression Polars is meant to accept even where it panics whatever
its values, which is a Polars bug the worker answers as any panic, as [what the tables are checked
against](#what-the-tables-are-checked-against) says. A value that makes an otherwise valid expression fail, such as a
date out of the range of `Date`, is not refused: the worker answers the panic, the client starts another worker and
asks again the calls that were beside it, and the grids hold the cells in a
`Known` line that names the outcome "Polars panicked".
Polars is nearly all of the binary, so these
settings decide its size. Measured on main at 6c7c5e9, timing the bridge's
`open_sample_window` of 50,000 claims from the generated 2 GB Parquet sample,
each build run in turn and the median taken:

| Build | Binary | gzip | Window | Clean build |
| --- | --- | --- | --- | --- |
| Cargo's default release settings | 187 MB | | 1.06 s | 14 min |
| The same, stripped | 133 MB | 39 MB | the same | |
| Fat LTO, one codegen unit, no debug information, stripped | 103.6 MB | 36 MB | 0.99 s | 28 min |
| The same, `opt-level = "s"` | 71.2 MB | 24 MB | about 20% slower | 15 min |
| The same, `opt-level = "z"` | 45.7 MB | 20 MB | about 70% slower | 18.5 min |

The third row is the release profile: 55% of the size at the same speed, for a
clean build twice as long. Optimising for size trades too much of Polars' speed.
On main at 1da3f0db, with the SQL parser optimised for size too, the release
profile built clean in 13 minutes on an otherwise quiet machine and gave a
stripped binary of 114 MB; a change to the host relinks the whole program in 8
minutes, and the bridge opened a working window of 50,000 keys of the
generated documents sample in 0.39 s, the median of three.

**The profile `measure`** is Polars as its release runs it, optimised and
without debug assertions or overflow checks; its link-time optimisation and
codegen units are Cargo's defaults, thin local LTO and 16 units, which change
speed and not behaviour. The tables of allowed combinations are measured in it, and the fuzz
campaigns, the fixed seed and the replay of the kept cases run in it. A debug
build of Polars runs another program than the application: it panics on an
integer overflow where the release wraps, runs Polars' `debug_assert` checks and
its `cfg(debug_assertions)` code, enlarges the stacks of the `recursive` crate,
and runs at another speed, which can show or hide what depends on timing.
Errors Polars returns, such as schema refusals and failed casts, are the same in
both. A debug build measures the same tables today, and the engine's ordinary
tests run the fuzz target there too, as a stricter pass: a finding only a debug
build makes is a candidate to report to Polars, not a fact for the tables. The
limit `an-overflow` excuses the overflows a debug build panics on, and its kept
case replays in `measure` as one the tables and Polars agree on. A case of a
campaign runs in `measure` on the stack the application gives the engine, two
megabytes, which Tauri's Tokio threads and the bridge's threads have, so an
expression that overflows it is found: it ends the process, and the case is
`current.case` among the kept evidence. The bound is the thread's, and
approximate for its frames: `measure` is optimised at level 1, the application
at level 3 with link-time optimisation, so a frame's size differs between them.

Each candidate below was built clean into a target of its own. A campaign is
seed `2409001` with 2000 cases, at the default number of Polars' threads and at
two; a review round is 24 seeds of 8000 cases at both thread counts, eight
campaigns side by side, of which 14 to 16 stop early on findings that are much
the same seeds in every profile; the grids are the engine's grid tests. The
study ran before the kept case of a debug build's overflow was settled for a
release-like build, so the kept cases of those builds were timed on a replay
that failed on that one case:

| Profile | Clean build | Rebuild of the engine | Rebuild of the fuzz target | Campaign, default threads | Campaign, two threads | Fixed seed | Kept cases | Tables | Review round | Grids | Target |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Debug, unoptimised (before) | 2.6 min | 22.5 s | 4.5 s | 11.5 s | 9.8 s | 10.7 s | 9.9 s | 74.3 s | 596 s | 113 s | 21 GB |
| Debug, level 1 (chosen) | 7.9 min | 8.2 s | 2.4 s | 2.1 s | 1.9 s | 2.7 s | 1.9 s | 17.5 s | 109 s | 15.1 s | 21 GB |
| Debug, dependencies at level 3 | 16.4 min | 11.4 s | 2.3 s | 3.7 s | 3.3 s | 3.8 s | 3.1 s | 19.7 s | 172 s | 48.6 s | 23 GB |
| Debug, dependencies at level 1 | 7.4 min | 8.7 s | 2.6 s | 3.6 s | 3.1 s | 3.7 s | 2.9 s | 18.4 s | 173 s | 32.0 s | 21 GB |
| Release behaviour, level 1 (`measure`) | 8.2 min | 9.3 s | 2.3 s | 2.1 s | 1.7 s | 2.6 s | 1.8 s | 16.3 s | 110 s | 15.7 s | 14 GB |
| Release behaviour, level 2 | 10.9 min | 9.4 s | 2.3 s | 1.9 s | 1.7 s | 2.5 s | 1.7 s | 16.1 s | | | 16 GB |
| Release behaviour, level 3 | 11.5 min | 10.1 s | 2.3 s | 1.9 s | 1.7 s | 2.6 s | 1.7 s | 16.4 s | | 13.2 s | 16 GB |
| Release behaviour, level 3, thin LTO | 53 min | 48 min | 4.3 min | 1.7 s | 1.5 s | 4.0 s | 1.6 s | 21.3 s | | | 89 GB |
| Release behaviour, dependencies only at level 3 | 8.3 min | 8.2 s | 2.1 s | 3.2 s | 2.7 s | 3.3 s | 2.6 s | 16.7 s | | | 15 GB |

The tables came out the same in every profile. A campaign's process used about
200 MB at its peak in the unoptimised build and 150 MB in the others, and about
one core, since each case is a table of three rows and Polars' pool adds little,
so eight campaigns run side by side on this machine before it is saturated.
Level 1 runs a campaign as fast as levels 2 and 3 and builds in three quarters
of their time, so `measure` is level 1; thin link-time optimisation makes every
rebuild a link of the whole, which the incremental loop of adding to the
catalogue cannot afford. A clean build of `measure` costs about five and a half
minutes more than the unoptimised debug build did, which one review round, 486
seconds faster, pays back, as do about 72,000 cases.

## The Bridge

A plain browser has no Tauri, so it has no engine to ask. The one binary,
`dageist`, therefore has a second job besides opening the application: its
`bridge` subcommand serves the view's commands over HTTP on `127.0.0.1`, opens no
window and starts no Tauri. The browser preview then shows what the application
shows, without building and opening the application.

The bridge belongs to the host and adds no behavior. Every command is a plain
function apart from its Tauri binding, and the bridge calls the same function
with the arguments it decodes from the request, so the two cannot answer
differently. What Tauri keeps with `manage`, the gate that lets one command at
a time generate the sample and the table that is open, the bridge keeps for as
long as it runs, across requests. It finds the sample in the application's own
cache folder, so the browser and the application share one sample. It serves
only the commands that reach the core; opening a window is the application's,
so a browser opens a tab for it itself.

Because the bridge is a web server on the developer's machine, it is built to
be driven only by the view it was started for. It listens on the loopback
address and refuses a peer that is not loopback. A web page on another site in
the same browser could still send it requests, so it takes a request only if
its `Host` names the bridge's own loopback address and port, which defeats a
name that another site points at `127.0.0.1`, and only if the body is declared
`application/json`, which a page on another site cannot send without a
preflight that the bridge does not answer. It sends no cross-origin header, so
no such page can read an answer either. Vite's development server forwards the
bridge's path to it, so the view calls its own origin. The forwarded request
has to carry the bridge's own `Host`, or the bridge would refuse it, so behind
the development server the bridge's `Host` check no longer tells one page from
another. Safety through the development server rests on two other things: the
server's own `Host` check, which `server.allowedHosts` limits to `localhost` and
`127.0.0.1` in [vite.config.ts](../ui/apps/desktop/vite.config.ts), as it does
for `vite preview`, and the bridge's content-type rule, together with the
server's `cors: false`, which answers no cross-origin request. The bridge has no
authentication and is a development tool, not a server to expose. A later
server that answers queries to dashboards, as
[the exploration](https://github.com/bj-data-eng/dageist/issues/64) describes,
would need a smaller set of commands and real access control.

The view holds one host for each way it is reached. `@dageist/host` has the
Tauri host and the bridge host beside each other, and the shell uses the
bridge host when Tauri is absent.

## Built For Tauri

Tauri 2 is the host, and dageist is designed to be the best application it can
be on Tauri: a choice is made for this application, not for how it would move to
another host. The core does not depend on the host because Rust owns the
application's behavior, so the host stays a thin adapter that translates the
core's contracts into commands, windows and serializable views.

## How The View Is Divided

The view is built with React, styled with Tailwind CSS and bundled by Vite. It
is an npm workspace of small packages, and what each part may depend on is
written down in its `package.json`. The view's lint gate checks those
boundaries: a package imports only what its own `package.json` declares, a
feature imports no other feature, and nothing outside the host package imports
Tauri or names its global.

| Part | Package | Responsibility |
| --- | --- | --- |
| Shell | `@dageist/desktop` | The composition root. It decides which host the view talks to and which feature is on screen, and owns the page, the window's frame, the bundler configuration and the design tokens. |
| Host door | `@dageist/host` | The contract of every IPC command and its two implementations: over Tauri, and over the [bridge](#the-bridge) in a plain browser. No other package knows Tauri or the bridge's transport. |
| Design system | `@dageist/design` | Primitive components, among them the ground and flow a row of code is written on, its `Line` and `Link` components, and the cells of a grid of parameters; the styles that draw them are its own, so a feature writes no `dg-` class name or `data-dg-` attribute. It knows nothing about dataframes, steps or tables. |
| Features | `@dageist/canvas`, `@dageist/steps`, `@dageist/table` | One package per feature, each exporting one entry component. |

Some components are copied in as source rather than installed, and changed
to fit the view's lint and its colours. The design package's
`src/shadcn/` holds components from [shadcn/ui](https://ui.shadcn.com),
built on Radix Primitives, such as the side panel. The canvas package's
`src/react-flow-ui/` holds the node and pin components of
[React Flow UI](https://reactflow.dev/ui), which draw the canvas's boxes on
[React Flow](https://reactflow.dev). A README beside each lists where its
files came from and every change made to them. The shell's stylesheet sets
shadcn/ui's colour names, such as `sidebar` and `card`, to the view's tokens.

The shell draws the window's frame. The main window's title bar is drawn over
the page, so macOS draws its window controls at the top left, where the
`trafficLightPosition` in `tauri.conf.json` puts them, and the side panel's
toggle stands beside them; a browser has no such controls and shows the
application's name there instead. The window behaves as an application, not a
page: a click selects no text, the pointer stays an arrow, and the edges do
not stretch when scrolled past. In the application's window the browser's own
menu and keys, such as reload and print, are turned off as well; in a
browser they are left on, for the page is being worked on.

Three rules keep this workable as the application grows:

- **Features never import each other.** They meet only in the shell, which
  passes each one what it needs, such as the host.
- **Features depend on the host contract, not on Tauri.** That is why the view
  can run in a plain browser against the [bridge](#the-bridge) while it is
  being worked on.
- **Rust stays the authority.** A feature holds interface state, such as what
  is selected or which menu is open. Values and validation come from the host.
  The host holds the step editor's document and the engine makes every edit of
  it; the engine runs the document and reports the columns, the dtypes and the
  refusals, the rows after a step as strings, and the short summary of each
  step, and the view shows them.

The view can be used from the keyboard, and what it draws does not announce
what it cannot do. A popover opens with focus in its search box, moves between
rows with the arrow keys and picks with Enter. It closes on Escape, on a press
outside it and when focus moves out of it, and focus goes back to what had it
when it opened, unless the press landed on something that takes focus. A list
opened from a row of another list counts as part of it. The drag-and-drop areas
take a pointer only, so they leave out dnd kit's accessibility plugin, whose
keyboard instructions and role descriptions they could not keep. The table's
grid is a table to assistive technology, with its whole row and column counts
and the index of every row and cell drawn, not a grid, because it is read and
its cells take no focus; its scroller is a tab stop that the arrow keys, Page
Up and Down, Home and End scroll. A button that cannot be pressed for a while,
such as the table viewer's modes while a table opens, says it is disabled and
stays focusable.

The view reaches Tauri through the `window.__TAURI__` global that
`app.withGlobalTauri` injects. The host package declares the global's types by
hand, covering only the members it uses, inside the module that reads it, so no
other package can name them.

What the host sends is JSON, which TypeScript can only call `unknown`, so the
host package does not trust it with a type assertion. A decoder beside the
contract reads each answer and returns it typed, or refuses it with the path and
the reason, such as `$.steps[3].outcome.status`. Its objects are closed: a
missing field, a field the contract lacks and a tag it does not name are all
refused, so a change of shape on the host's side fails where it is read. The
decoders are pure TypeScript and are tested with Vitest against snapshots that
host tests write from Rust, `ui/packages/host/fixtures/`, with expectations
written by hand; a change of shape in the host shows up in those tests as a
failing snapshot check in Rust and a refusing decoder in the view. The words
of each closed list, such as the rules and the positions of an expression, are
constants in the contract that a test compares with the host's own list of
the engine's variants, so a variant the engine adds fails a test. The same
holds for the functions that prepare decoded data for display. Drawing is React
that only consumes prepared values, and it has no tests while the design
changes. What the step editor can do with a part of an expression is not
drawing: it is decided in pure functions of the steps package's `model/`, and
the components call them and draw the answer, as
[What The Editor Cannot Express](#what-the-editor-cannot-express) says.

## The Catalogue Of Operations

The engine holds a catalogue of the Polars operations the step editor can
offer, as data, in `dageist_catalog`. Each entry is one item of the
Python Polars API, such as `Expr.shift` or `LazyFrame.filter`, under an
identifier that saved steps keep. An entry records:

- what it applies to: an expression, a frame, nothing for a function such as
  `col`, or the conditions of `when`, `then` and `otherwise`;
- the family it can be swapped within, such as the cumulative methods;
- its parameters, with Python's names and defaults, each of one kind. The engine
  parses each default from its Python source into a value, such as an integer, a
  Boolean or unset, so nothing else parses Python;
- the dtypes it accepts on the value it follows;
- whether it works on a lazy frame;
- the function that builds it in Polars from filled-in arguments.

The dtypes an entry accepts are named by groups of them, in the order the language file lists them:
every dtype, the numeric and the integer dtypes, the temporal ones and each of `Datetime`, `Date`,
`Time` and `Duration`, `String`, `Boolean`, and `List` and `Array` of any inner dtype. A group says
what Polars takes of some dtype in it, and a test that runs the method on a column of each group
holds an entry to it, with a `List` column and an `Array` column: a method that claims every dtype
must take a `List` and an `Array`, and the ordering comparisons, `pct_change`, `replace` and
`replace_strict`, which Polars refuses `List` for, name the groups they take instead. Which members
of a group, and which inner dtypes, a call takes is the tables' to say.

Those build functions are the start of the path from a saved document of steps
to a Polars plan. The arguments for an entry are checked against its
parameters, their kinds, shapes and choice words before it is built. Result
dtypes are not stored, because Polars works them out from a schema without
reading data; which combinations Polars allows is kept in
[tables](#which-combinations-polars-allows) beside it.

Every parameter is one of twelve kinds, and the view has one way of drawing
each, so a new operation needs data rather than a new look:

| Kind | Holds |
| --- | --- |
| expression | A column, a literal or a connected input, then methods. A numeric or string literal alone is an expression. |
| column | Names of input columns. |
| value | A literal of a stated type that cannot be an expression. |
| boolean | A Boolean, and unset where Polars decides by default. |
| choice | One word of a closed set. |
| dtype | A Polars dtype. |
| duration | A Polars duration such as `1mo`. |
| pattern | A regular expression, in the syntax of Rust's `regex` crate that Polars uses, given as a string; see [the pattern kind](#the-pattern-kind). |
| time zone | A name of the time zone database such as `Europe/Berlin`, or a fixed offset, given as a string, and for a method that removes the time zone, `None`; see [the time zone kind](#the-time-zone-kind). |
| table | A frame from the graph. |
| path | A file, folder or cloud location. |
| pairs | Key and value entries, each side of its own kind. |

A parameter holds one of its kind, an ordered list of them, or one for each
item of another parameter, such as sort's `descending` for each key.

Every word the editor shows comes from a language file beside the catalogue,
including Polars' own names. In English the shown names equal Polars' names,
and a test proves it unless a change is listed in the file. Renaming
something for the editor, or translating it, therefore changes no entry and
no saved step.

The catalogue is checked against the
[Python API audit](reference.md#public-api-audits).
Every item there is either an entry or on a list of items left out, with the
reason: deprecated, taking a Python function, meaningful only with a Python
object, never offered because it is not an operation a step could use (such
as running a query, printing a plan or saying what an expression is), or not
yet catalogued. When Polars moves, refreshing the audit makes that test name
every item that changed.

### The Omitted Forms

A list of items left out holds whole items. A form of a parameter that Polars deprecates is a smaller
omission: the entry stands, and the form of one parameter is refused. The list of omitted forms, in
`crates/dageist-catalog/src/omitted.rs` beside `left_out.rs`, records each with the entry and the parameter,
what the form is, the warning Polars gives and the issue that deprecates it, the bug that prompted the omission where
the form has one, and the name of the rule that refuses it. The catalogue offers the current form, which gives the
same answers, so the omission loses nothing the editor offered, and a form is omitted only where its replacement is
catalogued.

The first is the form of `is_in` that is given a collection nested as deeply as the value it follows, such as a column
of the dtype of the value. Polars 2.2.0 warns that it is ambiguous and deprecated, in
[pola-rs/polars#22149](https://github.com/pola-rs/polars/issues/22149), and asks for the collection imploded, and
`pl.lit(5).is_in(pl.lit(1))` panics: it builds a series of a dtype it does not support. A deprecated form is not a bug to report
to Polars, so the engine refuses it instead, by the rule `is-in-takes-a-list`, whose words say to give a list, or the
collection imploded with `implode`. The tables never run the form: each line of it records the rule, as it does for a
receiver that Polars panics on, and the tables of `is_in` measure only the current form, a list or an array given to
the value, which Polars meets row by row. They measure it on every class, as the methods of lists are, for a value has a
`List` of its own dtype as its inner dtype: a float of any width, a `Duration`, a `Time`, a time-zone-aware `Datetime`,
and a `List` or an `Array`. A struct fits a list of nulls. What a list is looked up in, a list of lists, and a list of
structs, are dtypes no class of the tables is: the walk cannot tell what Polars says of them, so it leaves the call to
the step's run and does not refuse it, and offers `is_in` after every class all the same. The grid of `is_in` names what
that leaves. A connected list given to `is_in` on its own is built as one list of its values, which is the current form;
an expression built on one gives values of their dtype, which is the form Polars deprecates, and is refused until it is
imploded.

A value made of literals alone, looked up with `is_in` in a list gathered from numeric literals without an explicit
dtype, as a repeat of one is, panics Polars in its in-memory and streaming engines: it makes the set to look in as a
series of the open dtype, which it cannot make (`constructing a Series with data type Unknown(Int(1))`). Polars folds
some of such values into a literal before it looks them up, a numeric literal, a cast of one and the sum of two, and
runs the rest as a column, and which it folds is its optimizer's, so the walk refuses every value made of literals alone
beside such a list, by the rule `lookup-list-is-typed`. A value that reads a column is looked up as the dtype of its own
and the numeric literals without an explicit dtype fall back to an `Int32`: a column of any integer dtype but `Int32`,
and what a call makes of it that keeps an integer dtype, as its sum, its first value and its count are, is refused by
Polars beside such a list, and where a group by or a window runs it in memory, which Polars falls back to from its
streaming engine for some plans, it panics (`cannot get ref Int64 from Int32`) in a group by that has no group and
beside a list of one value, so the walk refuses it by the same rule in every context, and takes a value of an `Int32`,
which Polars looks up as it should in its in-memory and streaming engines, and a list of numeric literals with an
explicit dtype. The walk tells a list that is open as it tells a numeric literal without an explicit dtype in a join's
key, and reads the sum of two such literals as open too, which a key does not yet read, and a cumulative sum as typed,
for Polars makes it on the dtype the number falls back to. A call that keeps the list, as the tables say of a list of
integers, leaves it open: the sort, the shift, the first value, the fills and the drops of a list panic as the list
does, and the walk carries the list through each of them. The list calls `list.reverse` and `list.unique` give a list
Polars looks the number up in as it should, and the walk refuses a numeric expression made of literals alone beside them all the same, for
which call settles the list is its evaluator's. `concat_list` is not catalogued, so that it is not part of the rule yet;
a catalogue entry for it is held to the lookup by the grid's axis of the calls after a list, which the catalogue draws,
and `explode` and `list.explode` give a count, which that axis leaves out as it does every call that counts. The grid of
the lookup holds it to Polars in every context.

A numeric literal without an explicit dtype that Polars keeps open, or one that the calls that keep it open make of it,
divided by a null that has no numeric dtype with `floordiv` or `truncdiv`, panics Polars in its in-memory and streaming
engines, in a select as in a group by: its kernel borrows the null as a series of the dtype such a literal falls back
to (`cannot get ref Int32 from Null`, or `Float64` for a float), and the null, a null literal without an explicit
dtype, one with the explicit dtype `Null` or one made of such nulls, has no numeric dtype. The walk refuses the
division by the rule `open-number-is-not-floor-divided-by-a-null`. A numeric value a call settles, as a sum of such a
literal is, a numeric literal with an explicit dtype, a column and an aggregate are divided by the same null and give a
null, and so is such a literal divided by a null of a numeric dtype, which the walk takes. The grid of the floor
division by a null crosses each of those receivers with each divisor.

A `Date`, `Datetime`, `Duration` or `Time` shifted with `shift` and filled with a numeric literal without an explicit
dtype, or one that the calls that keep it open make of it, resolves the shift's schema as the dtype of what it shifts
and builds the fill as another (`type Date is incompatible with expected type Int32`), and Polars' streaming engine
panics where it reads the values it built, whatever the values are. Whether it reads them depends on the context they
stand in and on what follows them. It panics on them as the column of a select, as a key of a group by, of a sort or
of the partitions of a window, where a test of whether they are unique follows them in a filter, and where a call that
reads them, as the maximum or the count of distinct values, follows them, with a test or a comparison after it. It
answers a filter's null test or comparison of them and the aggregates of a group by. A window that partitions and is
ordered by a shifted `Datetime` or `Duration` panics too, while one ordered by a shifted `Date` answers. A call that
reads the values makes a panic of a context that answers them otherwise, so following every context and every call was
not tractable.

The walk requires the fill of a shift of a temporal value to have an explicit dtype, in every context, by
the rule `moment-is-not-shifted-in-an-open-number`: it refuses a date shifted with a fill of `1` and allows one of
`pl.lit(1, dtype=pl.Int64)`. The same shift of a numeric value or a string, and of a temporal value given a null or a fill
with an explicit dtype, gives a column. Polars answers the shift of a temporal value with an open fill in some
contexts and for some counts, as where the count keeps none of the rows or all of them, which fills them all alike,
so the rule is stricter than Polars there, by design, as [what the tables are checked
against](#what-the-tables-are-checked-against) allows for a form that panics in some contexts. The grid of the
shift's fill crosses the five temporal columns, and an integer, a float and a string beside them, with each fill and
eight counts, in a select and in the aggregates of a group by. The grid of the shift's contexts crosses them with
every context, as the framework gives them, with six of the fills, the eight counts and what follows the shift, the
calls that read the values among them, and names the shift's cells that Polars answers with one line. A window that
both partitions and is ordered by the values is not crossed, as the framework's contexts give a window's partition
and its order one at a time.

A literal clipped by a struct, given as either bound of the clip, is refused by Polars in every case, and panics it where
the literal is a numeric value: Polars reads the struct as the bound of the number through a kernel that borrows the number's
series from it (`cannot get ref Int32 from Struct`), in its in-memory and streaming engines, whatever the fields of the
struct are, in a select as in a group by. A string, a Boolean and a null clipped the same way are refused as no dtype a
clip takes. The walk refuses the clip by the rule `struct-is-no-bound-of-a-literal`. A numeric column clipped by a
struct, and a struct clipped by a numeric value, are refused as they were, and a literal clipped by a numeric column is taken.
The grid of the clip by a struct crosses six columns, three of them structs, with nine literals, as the receiver and as
the bound.

A struct filled with a numeric literal without an explicit dtype, or one that the calls that keep it open make of it,
panics Polars' streaming engine where the filled struct is a key of a group by, on a thread of its executor, whatever
the fields are: it fills the struct as a struct of the number, and its row key encoder finds the filled struct where the
plan gives it a key of another dtype (`called Option::unwrap() on a None value`, or `assertion left == right`). Where
the struct holds a `String` field beside its numeric fields, Polars refuses the cast of the number to `String`, and the
refusal and the panic race, so that the answer is not the same twice. The walk refuses the key by the rule
`struct-key-is-not-filled-with-a-number`. A struct filled with a string or a null, a struct, or a column of another
dtype filled the same way, is a key of the groups. The grid of the filled keys crosses three structs and two columns
with five fills, as the one key and beside another, in each order
the groups keep.

Some expressions make Polars panic whatever their values, and the walk does not refuse them yet. The worker answers
each as "Polars panicked", and the grids hold the cells in a `Known` line that names that outcome:

- a struct column shifted with a numeric value as its fill: Polars resolves the fill's schema as an `Int64` and builds a
  struct of the fields (`SchemaMismatch`), as `pl.col("s").shift(1, fill_value=1)` does in its streaming engine;
- a list or an array column shifted with a numeric value as its fill: Polars resolves the fill's schema as the number's
  dtype and builds a list or an array of it (`SchemaMismatch`), as `pl.col("l").shift(1, fill_value=1)` does;
- a struct filled with a numeric literal without an explicit dtype, or one that the calls that keep it open make of
  it, under `unique`, `n_unique` and `.over(partition)`: Polars' streaming engine panics there whatever the values
  are, as it does where the filled struct is a key of a group by. The rule `struct-key-is-not-filled-with-a-number`
  covers only the key of a group by, so these three are not refused;
- `is_in` with a literal receiver and a literal argument, both numeric literals without an explicit dtype, where the
  call is an operand of a select, an aggregate or a condition: Polars tries to make a series of the scalar to look up
  and unwraps the failure to cast the two open literals (`called Result::unwrap()`), whatever the values are;
- a float floor divided, or divided with the quotient rounded toward zero (`truncdiv`), by a column of `Boolean`: the
  kernel borrows the column as a series of floats (`cannot get ref Float64 from Boolean`), as
  `pl.lit(5e-324).floordiv(pl.col("b"))` and `pl.lit(5e-324).truncdiv(pl.col("b"))` do in its in-memory and streaming
  engines;
- the product or the cumulative product of a float literal without an explicit dtype: Polars resolves its schema
  as `Int64` and executes it as `Float64`, and panics where a kernel reads the resolved dtype, as a floor
  division in a select does by anything resolved as an integer, and every group by or window that holds it, in
  its in-memory engine. A rule narrow enough to refuse only these cases would need a clause for each kernel, and
  one at the root would refuse the product in a select, which Polars answers, so the grids of the floor division
  and of the shift's fill leave the cells out with the reason.

A value that makes an otherwise valid expression panic is not one of them: a `Date` or a `Datetime` out of the range
Polars displays, as a bound, a replacement or a fill, a `Duration` at the extremes of `Int64` added to a `Date`, and a
`Datetime` at the edge of the physical range cast to `String`. The walk refuses none, and the grids of the literals
name the cells Polars panics on by their context, their column, their dtype and the values, with the outcome "Polars
panicked".

The fuzz target draws `is_in`, like `implode`, only where a focus names it, and gives it what to look up in as a list
or an array column or the operand imploded, so that no case it draws holds the omitted form.

A test holds the list to the walk: a step that holds each listed form is refused, by the rule the list names, and the
words of the refusal give the issue. The test is taught how to build a step that holds a form, so a later omission of a
deprecated form is listed here, and added to the test, in the same change as the rule that refuses it.

Python's operators are spellings of entries, not entries of their own. `Expr.__add__`
is `+`, which `Expr.add` is; the same holds for `-`, `*`, `/`, `//`, `%`, `**`, unary
`-`, `abs()`, `&`, `|`, `^`, `~` and the six comparisons, and for each reflected form,
which is the same operation with the sides swapped. Unary `+` returns the expression it is
given and is left out for that. A step puts a value on the left of an operator by starting
its expression with that value. Offering both would show one operation twice, so each
dunder method of `Expr` is left out as never offered, with the entry it spells.

`and_`, `or_`, `xor` and `not_` are logical on Booleans and bitwise on integers, so they have
a family of their own, Logic, and are not swapped for a comparison, and the editor shows
`and`, `or` and `not` without Python's trailing underscore, which the language file lists as
changed. `and_` and `or_` take any number of operands and fold them from the left as Python
does; given none they are the expression they follow, which is no use to a step, so the
catalogue marks the operands as needed and the tables, the offers and `fit` judge them with
at least one: `and` is offered after an integer or a Boolean and refused after a float. The
tables judge each operand beside what the method follows, as they do for any method with more
than one expression parameter, and not beside what the operands before it gave. The mark is
on any optional parameter of which a step always gives at least one. `clip`'s two bounds
carry it for the same reason: a clip with neither is the expression as it was, which Polars
allows after any dtype, and is no use to a step. `reinterpret`'s Boolean `signed` carries it
too, with the `dtype` given in its place, as Python refuses a call that gives neither. A
bound given on its own is judged by its own lines of the
tables.

The maths of one value are three families beside Arithmetic, so that a method's list stays
short and a method is swapped for one that takes the same arguments. Maths holds `sqrt`,
`cbrt`, `exp`, `log`, `log1p`, `erf` and `erfc`; Trigonometry the sine, cosine, tangent and
cotangent, their inverses, the hyperbolic functions and their inverses, and `degrees` and
`radians`; and Rounding `ceil`, `floor`, `round`, `round_sig_figs` and `truncate`, of which
`round` and `truncate` take the same `decimals`. `sign` and `clip` join `abs` and `neg`
in Arithmetic. Every name is Polars' own, `cbrt`, `erf`, `erfc` and `round_sig_figs` among
them; the hints, such as "cube root" and "error function", are where the plain words go.

What Polars does with each is what the tables say, and some of it is not what a name suggests:

- The maths and the trigonometric functions give a float: a `Float32`, and a `Float16`, stays
  one, and every other dtype gives a `Float64`. The maths also take a `Boolean` and a
  `Decimal`, and the trigonometric functions take neither.
- `sqrt` and `cbrt` resolve on a column of any dtype, a `Date` or a `String` among them, to a
  schema that names the dtype they were given and rows that are a `Float64`. The tables refuse
  that as they do any call whose schema and rows differ, with the reason that the schema says
  one dtype and the rows give another, and the check of what each method accepts does the same.
- The roundings keep the dtype they are given, take integers and leave them as they are, and
  refuse a `Boolean`. Rounding, flooring or ceiling a `Decimal` gives it one more digit of
  precision, which the class of its dtype does not show, and truncating it does not.
- `round`'s `mode` has the two words Python's binding takes, `half_to_even` and
  `half_away_from_zero`. Polars' documentation lists `to_zero` as a third, which the binding
  refuses and `truncate` does.
- `decimals` and `digits` are integers, which Python passes to Polars as an unsigned and a
  signed 32-bit integer, so a build refuses one outside that range, and `digits` must be given.
  Polars refuses fewer than one significant figure at execution, whatever the dtype. The
  tables, measured with two, do not say so, and the generator gives `digits` one or more.
- `log`'s `base` defaults to `math.e`, which the engine parses as the float it is, as it parses
  no other name. Python makes the default a float literal without an explicit dtype, and Polars
  leaves the logarithm of an integer to such a base an unresolved float, which a join's key or
  a sort key does not resolve, so the build makes the default a `Float64`. A base that is given
  keeps Python's reading.
- `clip` casts a bound to the dtype it clips and refuses a bound that dtype cannot hold, so a
  numeric literal without an explicit dtype does not widen the dtype as an operand's does.

The nulls, the checks and the conversions are three families beside these, and every name
is Polars' own. Nulls hold what fills, drops and counts what is missing: `fill_null`,
`fill_nan`, `forward_fill`, `backward_fill`, `drop_nulls`, `drop_nans`, `has_nulls` and
`null_count`. They are one family and not an aggregate family's `null_count` beside `len`,
because a person looking for what is empty looks for it by that word, and the hints say which
are aggregations. Checks hold the tests of what a value is or of whether it is repeated:
`is_nan`, `is_not_nan`, `is_finite`, `is_infinite`, `is_duplicated`, `is_unique`,
`is_first_distinct` and `is_last_distinct`. Conversion holds `cast`, `replace` and
`replace_strict`, and the six string conversions, `strptime`, `to_date`, `to_datetime`, `to_time`, `to_decimal` and
`to_integer`, which parse a string as a temporal value, a decimal or an integer, as described below. `is_between`
and `is_close` stay in Comparison with `is_null`, `eq_missing` and `ne_missing`, for each compares a value with
others.

`eq_missing` and `ne_missing` have no sign. A sign belongs to a comparison that Python spells
with an operator, `==` for `eq`, and the editor writes it as the summary does; Python has no
operator for these two, and a sign of the editor's own would be a name Polars does not have.
They are plain methods, listed beside the six, and a test in the editor does not offer them.

What Polars does with each is what the tables say, and some of it is not what a name suggests:

- `fill_null` takes a value or a strategy, and Python refuses both and neither, so the catalogue
  marks `value` as one of which a step gives at least one and `strategy` as given in place of it.
  The build refuses the two it refuses as Python does, in Python's words, and a `limit` with
  anything but `forward` or `backward`; `limit` is an integer Python passes on as an unsigned
  32-bit integer. The seven words of `strategy` are those of Python's binding. Which dtypes a
  strategy runs on depends on the word, `mean` refusing `String`, `Boolean`, `List` and `Array`,
  `one` `String`, `Null`, `List` and `Array`, `zero` `Null`, `List` and `Array` and `min` and
  `max` `List` and `Array`, so the option table is measured on every dtype, and Polars calls only
  a fill by `zero` or `one` elementwise, which a join's key must be, so the context table holds
  the method in the form each word gives it. The sample holds no null `Struct`, so the tables do
  not say that Polars refuses a strategy for one that does, which a limit covers. `forward_fill`
  and `backward_fill` are the strategies of those names, with a `limit` of their own.
- `fill_nan` is a condition on `is_not_nan`, so it takes numeric values and refuses a `String`, a
  `Date` and a `List`, except where its value is the expression it follows, for Polars drops
  the predicate of a condition whose two values are one expression. `is_nan`, `is_not_nan`,
  `is_finite` and `is_infinite` take integers too, for which they give `false`, and `Null`, and
  refuse a `Decimal`.
- `drop_nulls` and `drop_nans` change how many values there are: `drop_nulls` drops what is
  null, and `drop_nans` the NaN of a float. Whether a column has fewer values than the table
  has rows depends on its rows, which the tables do not measure, so they measure these two in a
  context on a column that holds no null; a column that holds one meets the rows of the table
  with a length that Polars refuses.
- `is_duplicated`, `is_unique`, `is_first_distinct` and `is_last_distinct` look at the whole
  column, and count a null as a value; `has_nulls` and `null_count` are aggregations of it. The
  first four are not elementwise, which a join's key must be, and the tables say so; the last
  two are aggregates, so a join's key may be one of them alone and not beside a column.
- `is_between` is two comparisons, of its value with each bound, so a bound that is a null
  literal with no dtype is a comparison with a null, which Polars folds into a null; a null
  that it follows is not, and a null bound of a dtype is one Polars folds for some dtypes of
  what it bounds and not for others, as is a negative integer, which Polars decides at once for what
  is unsigned, as a count is, which a limit covers. The two bounds and what the interval follows meet
  in one dtype, so where the bounds are of different dtypes the tables, which ask each bound beside a
  companion of the receiver's dtype, are not asked about either. Its `closed` has the four words of
  Python's. `is_close` takes numeric values, and a `Date`, a `Time` or a `Duration` beside a numeric value, and its
  two tolerances are numeric values `>= 0`, which Polars refuses when negative at execution. A numeric
  literal without an explicit dtype that is given to it adapts to a numeric value it follows only: beside a
  `Date`, a `Time` or a `Duration` Polars refuses it as ambiguous, where it takes a numeric literal
  with an explicit dtype, so the walk says nothing of what the test gives of them.
- `cast` is given the dtype it gives, which is the one parameter of the kind of a dtype that a
  method has, and `strict` and `wrap_numerical`, of which Python lets wrapping win. What it
  accepts depends on the dtype it follows and the one it gives, and on the two Boolean
  parameters, so the option table has a line for every dtype a method takes and every dtype a
  document can hold, alone and with each Boolean parameter that is not at its default; a cast
  that is not given a dtype gives none. A `Decimal`, a `Struct` and an `Array` are dtypes the
  document cannot hold, and so are no dtype a cast gives; one of them that a cast follows is a
  column's.
- `replace` and `replace_strict` take `old` and `new` as expressions: a literal, a column with no
  value twice, or a connected list. Python's mapping and its sequences are sugar for two such
  expressions, and the editor has no kind that draws a mapping of values to values whose dtypes
  the tables could judge: a pairs parameter holds literals, which the tables measure as columns,
  so the mapping is left out, and so is a list literal, which a connected list stands for. `new`
  is given with `old`, and a strict one is given a `default`, which Python does not need but a
  step does, for a value that is not listed is refused at execution. Polars casts `old` and `new`
  of `replace` to the dtype it follows, as `clip` casts a bound, so a numeric value out of range is
  refused there, and `replace_strict` casts `old` and gives the dtype of `new`, or `return_dtype`,
  to which it casts `new` with `strict` where no `default` is given, and with a cast that gives a
  null where a value cannot be cast where one is, so the option table consults the strict cast
  only for the first. `new` and `default` take the supertype of their dtypes, so where they
  differ the walk does not say whether Polars finds one. Polars refuses `new` of many values, or
  of a count of more than one, beside an `old` of one, and a `default` of many or of such a count
  beside a value of one, which the walk knows from the shapes and holds to a rule. A replacement
  of one value is one value to the walk, but Polars checks `old` for duplicates before it casts it
  to the dtype of what it replaces, and a column that the cast makes equal values of (a column of
  integers cast to `Boolean`, or of floats to an integer) gives a row for each, so what follows
  meets as many values as the data leave; the rule stays strict where the streaming engine, which
  a step runs on, runs it and the in-memory engine refuses it for the lengths on rows that leave
  another number. The campaign pins a case of it. The grids of `replace` and `replace_strict` in
  `crates/dageist-polars/fuzz/tests/grids/replace.rs` hold each shape of the three, each literal,
  each class, each context and each `return_dtype` to Polars, and name what is left to the issues
  that name it.

The string methods are three families beside these, and four tests stand in Comparison. Each is Polars' own
name with `str.` in front of it, as `dt.` is for dates and times, and the editor shows it so:
`str.to_lowercase`, `str.strip_chars`, `str.zfill`, and the rest. Strings holds the methods that give a
string: the case (`str.to_lowercase`, `str.to_uppercase`, `str.to_titlecase`), the trims (`str.strip_chars`,
`str.strip_chars_start`, `str.strip_chars_end`, `str.strip_prefix`, `str.strip_suffix`), the padding
(`str.pad_start`, `str.pad_end`, `str.zfill`), `str.reverse`, and, with the methods that take a pattern
[below](#the-pattern-kind), `str.replace`, `str.replace_all` and `str.escape_regex`, and `str.replace_many`,
which takes a list of literal strings. Pieces holds the methods that split a string or measure it:
`str.slice`, `str.head` and `str.tail`, the lengths `str.len_chars` and `str.len_bytes`, `str.split` and
`str.join`. The tests, `str.starts_with` and `str.ends_with`, give a `Boolean`, so they stand in Comparison
with `is_between` and `is_close`, where a person who wants a filter looks first, as do `str.contains` and
`str.contains_any`. One family of the methods that give, split or measure a string would be the longest list
the popover shows, which is how a method is found by its name; Strings of seventeen, Pieces of ten and
Search of seven keep each short, with what changes a string apart from what measures or splits it and from
what finds a pattern in it, and a method is swapped for another of its family that takes the same arguments,
as the three cases take none and the three trims take `characters`. The hints name the result in standard terms:
"length of each string in characters", "each string padded at the start with zeros to length".

What Polars does with each is what the tables say, and some of it is not what a name suggests:

- A string method takes a `String` and refuses every other dtype, a `Null` included: Polars
  resolves the schema and refuses the rows, which the tables record as a refusal at the rows.
  `str.join` is the exception: it casts what it joins to `String` and refuses only what it
  cannot cast, a `Duration`, a `List` or an `Array`, which the tables show. `str.join` gives
  one value, so it is an aggregate for what the walk holds a join's key to, as
  `sum` is, and `delimiter` and `ignore_nulls` are its options: a null is skipped unless it is
  asked to make the whole a null.
- The lengths give a `UInt32`, in characters or in bytes, and a test gives a `Boolean`. A trim
  and `str.split` take a string; `characters` not given is null, which trims whitespace.
  `str.starts_with` and `str.ends_with`, which take a prefix or a suffix, cast what they are
  given to `String` and refuse only what they cannot cast.
- A count of characters, which `str.head`, `str.tail`, `str.slice`, `str.pad_start`,
  `str.pad_end` and `str.zfill` take as an expression, has the role of the rows `shift` counts:
  an integer literal without an explicit dtype is that dtype. Polars casts it to an integer, so a
  float or a `Boolean` is taken, a string is not (the offset of a slice, which parses it as it
  does a date, is), and a value the integer cannot hold is refused at execution, which a limit
  covers. The length a string is given, the length of the two pads, of `str.zfill` and of a
  slice, is a count of a role of its own, for Polars casts it to an unsigned integer: a negative
  numeric literal without an explicit dtype is refused at schema resolution, so the walk gives
  the call no dtype, and the editor does not say what it gives. The head, the tail and the offset
  of a slice are signed: a negative count of `str.head` leaves out that many from the end, and a
  negative offset of `str.slice` counts from the end.
- `characters` of the three trims is optional and Python's default is `None`, which trims
  whitespace. The engine says what a method starts with, and a method whose first parameter a
  step need not give and Python leaves to `None` starts without it: the offers name it
  (`leftOut`), the step is complete as it starts, the document does not mention the parameter,
  and the slot shows the parameter's name, which a literal or a column is picked in. The view
  follows what the engine names, and reads nothing off the parameter itself. A first parameter
  that is needed, or that has a value of its own by default, as the rows `shift` counts, is still
  to be picked or starts with the default. `over` is the one earlier method this holds for: it
  starts without `partition_by`, and Polars refuses a window that has neither it nor an order,
  with its reason.
- Polars meets a receiver of one value with each value of an expression operand of many, so a
  string method on one value (`lit("abc").str.head(col a)`) gives many values. The catalogue holds
  that for each expression parameter, as a fact about the method that is apart from the role of the
  parameter, which says how a numeric literal without an explicit dtype adapts; the walk reads it.
  The parameters that do not meet it are the ones that take one value only (`shift`'s rows and fill)
  and the values a replacement lists, and an engine test measures every parameter against Polars.
- `fill_char` is one character, as Python's binding takes it, so the build refuses a
  string of another length with that reason, and the document keeps it as a value, not an
  expression.
- A split gives a `List` of strings for each row, and Polars joins on a list, so a split may be a
  join's key, with a `List` of strings on the other side. The tables measure a call in a join's key
  with a continuation that casts the key to the dtype of the other table's key, which a list, an
  array or a struct cannot be, so such a call is measured as the end of the expression, with the
  other key the dtype the key has.
- `str.split` splits at a literal string where `literal` is `True`, as Python's default has it, and at each
  match of a pattern where it is `False`, which Polars builds as its regex split, with the match kept by
  `inclusive`. `strict` is for a pattern: where the separator is no regex, a strict split is refused at
  execution and one that is not strict gives a null, so beside a literal string `strict` changes nothing,
  as in Python. The separator is an expression, which may be a column of patterns, so it is not a parameter
  of the pattern kind. Where it is a string literal and `literal` is `False` it is held to a pattern as one
  is: refused at the separator, with Polars' words, by the build and by the rule `pattern-is-valid`,
  whatever `strict` says. A separator that is a column is Polars' to check, row by row, at execution and
  not when the step is built, and `strict` decides there whether a row that is no regex is refused or gives
  a null. The table has no line for an option of a method that has several alone, only for each pair of
  them, so an option set alone is judged by the lines that pair its word with the others at their defaults,
  and refused when Polars refuses the pair; a step's lines are not read so, for they are measured with the
  arguments the harness gives the step.

The methods that put values in another order, and those that compare a value with its neighbours or count
what is distinct, are a family of their own and parts of three that exist. Order holds `sort`, `sort_by`,
`reverse`, `arg_sort` and `rank`, which are swapped for one another where they take the same arguments, as
`sort` and `arg_sort` take `descending` and `nulls_last`. Rows gains `diff`, `pct_change` and `rle_id`
beside `shift`, which also look at the rows around a value, and Aggregate `n_unique` and `count`. Every
name is Polars' own.

What Polars does with each is what the tables say, and some of it is not what a name suggests:

- Each of the five of Order, `diff`, `pct_change` and `rle_id` gives as many values as the value it
  follows, one value for one, which the tables measure; `n_unique` and `count` give one. `n_unique` counts
  a null as a value and `count` counts the values that are not null, and both are aggregates, so a join's
  key may hold either alone and not beside a column, which `key-is-elementwise` asks of every aggregate the
  walk knows. `sort`, `sort_by`, `reverse`, `arg_sort`, `rank`, `diff`, `pct_change` and `rle_id` look at the
  whole column, so none of them is elementwise, which a join's key must be, and the tables say so.
- `rank` gives a `Float64` for `average` and a `UInt32` for every other `method`, and `arg_sort` and `rle_id`
  a `UInt32`. A `rank` takes a `seed`, an integer `>= 0` that Python passes as an unsigned 64-bit integer
  whatever its `method` (`seed-is-unsigned` refuses a negative one), and a `rank` of `random` is another order
  each time it runs without one. `diff` of a `Date` or a `Datetime` is a `Duration`, in nanoseconds for a `Time`,
  and of an unsigned integer up to `UInt64` the signed one that holds every difference (`UInt8` gives `Int16`,
  `UInt64` gives `Int64`), where a `UInt128` stays a `UInt128`; it takes what a subtraction takes, and refuses a
  `String`, a `Boolean`, a `List` of `String` and a `Struct` that holds a `String`, and `pct_change` is the
  quotient of a value and the one `n` rows before it, less one, a float.
- `n` of `diff` and `pct_change` is a count of rows as `shift`'s is: one value, which Polars refuses many
  values of with `'n' must be a scalar value` or `n must be a single value`, and an integer literal
  without an explicit dtype is that dtype. The tables measure it as one value, as they measure
  `shift`'s, and the fuzz target draws it so.
- `sort_by` takes the keys it sorts by as `by` and `more_by`, as a sort step does, a Boolean `descending`
  and `nulls_last` for each of them or one for all. In a lazy plan, which is how a step runs, Polars
  meets a receiver of one value with each value of the keys of many (a `DataFrame.select` run at once
  refuses it), so the sum of a column sorted by a column is as many values as the column; a column sorted
  by a key of one value is the column.
- `diff` has a `null_behavior`, whose `drop` leaves out the first `n` values and so gives as many values as the
  rows less `n`, a count the data decide. The catalogue holds both of Python's words, `ignore` by default, and the
  option table measures `drop` as counted.
- The methods of an expression that give as many values as the data or the arguments decide, `filter`,
  `unique`, `head`, `tail`, `slice`, `limit`, `top_k`, `bottom_k`, `gather_every`, `gather`, `arg_unique`, `mode`
  and `unique_counts`, are catalogued with the shape of [a count](#a-count-of-values), and so is `diff` that is told
  to drop the first values, `null_behavior` of `drop`. The steps of a table that share some of their names are
  [below](#the-steps-that-slice-and-number-a-table). `search_sorted` gives an index for each value of `element`, so its
  count is the argument's, and so is `gather`'s of its `indices`. `is_in` looks the values it follows up in a list or an
  array, which is met row by row, as the operand of a method is, so it gives as many values as the two meet, and one
  list that holds every value to look in, a collection imploded or a connected list, is one value met by each. A
  collection nested as deeply as the values it follows, a column of their own dtype, is the form Polars deprecates, so
  it is [omitted](#the-omitted-forms); a list given as `other` is a [list
  literal](#list-literals-and-the-business-day-calls). A join may key on `is_in` of a list or an array, which Polars
  meets row by row, and the context table measures it so. `interpolate` waits, `Expr.item` and the functions that give a
  list of ranges are left out, and `left_out.rs` gives the reason of each; the range and repeat functions are
  [below](#ranges-and-repeats), and the functions that select a column by its index or give the row index are [after the
  names](#the-functions-that-select-a-column-or-read-the-table-by-index).

### A Count Of Values

An expression gives one value, as many values as the table has rows, or another number of them. The tables measure the
three, and the walk follows them as the result length of a value: `one`, `many` and `counted`. The first values of a column, the
rows that pass a filter, the values that differ and the values of a range are counted: the data or the arguments decide
how many, which is neither one nor the rows. A top-level function may give one too: the [ranges and
repeats](#ranges-and-repeats), whose count is the arguments' own. A method that takes some of the values it follows says
so in the catalogue, as [`Counting`](../crates/dageist-catalog/src/counting.rs) names what decides: the count a
parameter holds, an offset and a length, every nth value, the data, the runs of equal values, a condition, an argument's
values, the values a sample draws, or the elements of the lists or arrays it follows. Three rows decide the count of
such a method by chance, so the dtype and option tables write `counted` for it whatever the sample gives, and the
context table measures it going on to one value, which every context takes, and ends it as the table of counts says.

The table of counts, `counts.txt`, measures an expression of each shape ending in each context, of the values
of a column, one value of it, or its first two. Polars takes one value or the rows in a filter's predicate, a
sort key, the key of a window and a join's key, and refuses another count there with a message about lengths;
a select takes a count beside no column; a condition's value takes a count where the condition's predicate and
values are as many. An expression of a count that ends where the table of counts refuses it is refused, in the
words of the count and Polars'. The table cannot say when the count is by chance the rows, as a filter that
passes every row is, so a count is taken for not the rows, which is how a step of a table of many rows runs.

What the walk says of a count, where the arguments fix it, is a `Count`: the first values of a column,
`head(2)`, are at most two; the first five taken every second are at most three; the values that differ of a
column are not known, of the first five at most five. A method that gives a value for each of the values it
follows keeps the count, and an aggregate of a count is one value. What a method takes of one value is worked
out from that one value: `sum().head(2)` is the one value, and so are `tail(5)`, `slice(0)`, `unique` and
`mode`, but `head(0)`, `slice(1)`, `top_k(0)`, `gather_every(1, 1)` and a difference that drops the first value
give none, which is a count of no values and not one value, and a select refuses it beside a column. The runs
that `rle` gives of one value are one run, a count of exactly one and not one value, as they are a column of one row to
Polars. The one
value that such a method took is the value of no row of a group, so a window refuses it, where `sum()` and
`sum().first()` are the value of every row of theirs. The value stays taken wherever a call reads it: as
an operand, a bound, a fill, a power, a part of a `Datetime` or of a `Duration`, the share of an approximate quantile,
the default of a strict replacement, or the value or the predicate of a condition. It is not taken again once an
aggregate of it is, and the call of a method that takes some of the values is taken whatever it is given. A few
parameters do not carry it, for the call only looks up in it or by it: the keys of a sort, which order the values and
are no part of them; what a replacement lists, a table of values it looks up; and the share of the exact quantile, which
Polars reads once, before the groups. What a parameter that must be a scalar refuses is a second state of the same
value, carried differently: Polars asks only whether what a call is made of is a scalar, so the value stays taken for it
through every parameter, the keys of a sort and what a replacement lists included, and only the share of the exact
quantile leaves a call that is given one a scalar. A test asks Polars and the walk of every expression parameter of the
methods and of the top-level functions, apart from those of `over`, of the methods that take some of the values, whose
call is a count and is refused whatever it is given, and of `when`, `then` and `otherwise`, which tests of their own
ask, with such a value given to it, in a window and as the fill of a `shift`, so a parameter is not left to a case that
came to mind. The parameters that Polars reads as one value are asked as well in a
select, with the rows, a count and such a value, and refuse what `parameter-takes-one-value` says. A
`filter` of one value is a count, for its condition meets the one value with each of its own.

The values a call meets must be as many as one another, or one, which is met by each of the others: the rows are
no count, and two counts that are fixed and differ are not the same. The rule `values-meet-in-count` says so,
and the walk applies it to the operands of a method, to the predicates and values of a condition, and to the items
of a select, where a step that adds columns, `with_columns`, meets them with the rows. A window takes a value as long
as its group, so `window-input-is-not-counted` refuses a count unless the window joins the values of a group into a
list or explodes them, and a call that ranks the rows by one value that a method took of one value, as `arg_sort_by` does and `sort_by` does of its keys, whatever the window joins. A join's key that holds a method that takes some of the values, or that gives the elements of what it follows, as
`explode` and `list.explode` do, is not elementwise, unless it goes on to an aggregate: the key `a.head(2).sum()` is one
value.

A connected list is a count of values of its own. It is the values of another table, or a list the graph holds,
so how many it has is not how many rows the table a step reads has: the walk gives it the shape `counted`, whose
count is not known, and not `many`. An expression built on one that gives a value for each of its values stays
`counted`, and a method that takes an aggregate of it, such as `len` or `sum`, gives one value. The rules of a
count therefore apply to it. A step that adds it as a column, `with_columns(day = holidays)`, is refused by
`values-meet-in-count`, and a filter's predicate, a sort key, a window's key and a join's key that end in one are
refused by the table of counts, each before Polars is asked: Polars fails the same step at execution, with a
length that does not match. A select takes it beside no column, as it takes any count. What takes a count of
values stays allowed: `is_in(holidays)` looks up in the values and gives one value for each row, and
`holidays.len()` is one value. An operation of a column and a connected list is refused for the same rule, though
the two may have as many values by chance: the editor is strict, and a list that is as long as the rows is not told
apart from one that is not.

The words of such a refusal begin by saying that a connected list is a column of another table, of a length of its
own and not the height of the step's table. They are said where the refusal is about counts: the count a context
refuses, and the rules `values-meet-in-count`, `pivot-aggregate-gives-one-value` and `window-input-is-not-counted`.
They are said where the list is the expression that is refused and where it is met with the rows, as an
operand (`a + holidays`, `holidays.add(a)`), a bound (`a.clip(lower_bound = holidays)`), the value of a condition or
an item of a select. A refusal that is about something else is worded as it is for any expression: a list of
integers is no predicate, and that is all a filter says of it. Two connected lists that meet each other are not told
apart from two that are as many.

The statistics of a column, the indices of its largest and smallest values, the tests of truth, the
approximations and the bitwise methods are more of three families that exist. Aggregate gains `mean`, `median`,
`std`, `var`, `quantile`, `product`, `skew`, `kurtosis`, `entropy`, `arg_max`, `arg_min`, `nan_max`, `nan_min`,
`all`, `any`, `approx_n_unique` and `approx_quantile`, and the folds `bitwise_and`, `bitwise_or` and
`bitwise_xor`; Cumulative gains `cum_min` and `cum_prod`; and Logic the six counts of bits,
`bitwise_count_ones`, `bitwise_count_zeros`, `bitwise_leading_ones`, `bitwise_leading_zeros`,
`bitwise_trailing_ones` and `bitwise_trailing_zeros`. Every name is Polars' own.

The twenty rolling methods of an expression, and the six exponentially weighted methods beside them, are a family of
their own, Rolling, which follows Cumulative: the statistics of the last `window_size` values, `rolling_sum`, `rolling_min`, `rolling_max`, `rolling_mean`,
`rolling_median`, `rolling_std`, `rolling_var`, `rolling_quantile`, `rolling_rank`, `rolling_skew` and
`rolling_kurtosis`, and, for each but the skew and the kurtosis, the statistic of the values that lie within a
`Duration` of the row's own key, its `_by` method. `weights` stays in the signature of the first and is not offered,
since a step has no kind for a list of numeric values; `rolling_map` takes a Python function, and
`rolling`, which groups by a window, is its own matter.

What Polars does with them, and what the grids hold of it:

- `min_samples` is the `window_size` unless it is given, as Python writes it, for the methods of a count of
  values; the methods of a key give a window with one sample, and the sum none. The window of a method of `_by` is
  read with the key, which must be an integer of 32 or 64 bits, a `Date` or a `Datetime`, and is as long as the
  values the window follows, which `rolling-key-matches-the-values` holds.
- Polars checks the dtype of the key of a rolling method of `_by` only where it reads a value of it, so that it takes
  a key of `Time` or of `Duration` that holds only nulls, which it refuses on rows that hold values; the walk
  refuses it by the tables either way, stricter by design, where Polars skips a part.
- The mean, the median, a quantile, the standard deviation and the variance of a narrow float, of nulls and of
  strings that hold numeric values, and the standard deviation and the variance of a `Date`, a `Datetime` and a `Time`,
  resolve in Polars 2.2.0 to the dtype of what they follow and execute as `Float64`, so that the walk refuses them
  where the tables measure the two disagreeing; its main branch has fixed all but the nulls. The share
  of a quantile outside 0 to 1 is refused by Polars and not by the walk, which reads no value ([#224](https://github.com/bj-data-eng/dageist/issues/224)).
- The rank of a window of no values panics in Polars' kernel for values that hold a null, and the ranks of the
  groups of a pivot's aggregate, or of the groups of a window or an aggregate whose key holds a null, are another
  dtype for a group in which no window is filled, which Polars cannot gather into lists. The rows decide each, so the
  walk refuses none by a rule, and the grids name them.

The six exponentially weighted methods weigh the values before each row by how long before the row they came:
`ewm_mean`, `ewm_sum`, `ewm_std` and `ewm_var` by the number of rows, and `ewm_mean_by` and `ewm_sum_by` by the time
between the rows of a key. What Polars does with them, and what the grids hold of it:

- The four methods of the rows are told how fast the weights fall by one of four numbers, `com`, `span`, `half_life` and
  `alpha`, which the catalogue holds as four parameters of one kind, a decay, so that the ranges and the formulas are
  written once, in Python's words, and read by the build and by the walk alike. Python turns the one it is given into
  the smoothing factor Polars is asked with (`1 / (1 + com)`, `2 / (span + 1)`, `1 - exp(-ln 2 / half_life)`, or
  `alpha` itself) and refuses none given, more than one and a numeric value outside the range of its way before Polars is
  asked, whatever the values: `ewm-decay-is-valid` holds each, where a document gives the numbers, and an offer, which
  is given none yet, is not refused. The centre of mass is the one a step is given where it names none.
- The two methods of a key take a half-life that is a `Duration`, parsed as a window's length is, with the key beside
  it and not the values (`duration-is-valid`), and a key as long as the values they follow, which
  `ewm-key-matches-the-values` holds: Polars refuses a key of another count in its in-memory and streaming engines,
  on a table with rows or none, where the rolling methods of a key take a key of any count when the values they
  follow hold none.
- `min_samples` is one unless it is given, as Python writes it, for the four methods of the rows; the two methods of a
  key have none. The mean, the sum, the standard deviation and the variance of the rows take numeric values and Booleans and
  refuse a `Date`, a `Datetime`, a `Time`, a `String`, a `List`, an `Array` and a `Struct`; the mean and the sum of a
  `Date`, a `Datetime`, a `Time`, a `String` and nulls resolve in Polars 2.2.0 to the dtype of what they follow and
  execute as `Float64`, which the walk refuses where the tables measure the two disagreeing, as it does the rolling
  methods, and a sort key or a join key that follows the standard deviation or the variance of a `Duration` is not
  resolved by Polars, which the walk refuses by the tables.

The six string conversions are a part of the family Conversion. Six methods of `Expr.str` parse a string as another
dtype: `to_date`, `to_datetime`, `to_time` and `strptime` as a `Date`, a `Datetime` or a `Time` by a `strftime`
format string, `to_decimal` as a decimal and `to_integer` as an integer. They take Python's parameters, with its
defaults, and the grids hold them to Polars 2.2.0 both ways. What Polars does with them, and what the walk holds of
it:

- `strptime` is no method of its own: Python reads its dtype and calls `to_date`, `to_datetime` or `to_time` with the
  format and the Boolean parameters it was given, and refuses a dtype that is none of the three in its own words (``
  `dtype` must be of type {Date, Datetime, Time} ``), before Polars is asked: `strptime-dtype-is-a-time`. The catalogue
  holds that dispatch once, as a `Reading` that the build of the four methods and the walk read alike, so that the
  dtype a call makes, and the dtypes `strptime` refuses, are the same for both. The time unit of a `Datetime` is the
  one it is given, and where it is given none the one its format sets (a fraction of nine digits, nanoseconds; of
  three, milliseconds; otherwise microseconds), and its time zone is the one it is given, or UTC where its format holds
  an offset and none otherwise. Python's `to_time` takes no `exact`, and `strptime` of a `Time` ignores it.
- Polars compiles the format of an exact `to_date` or `to_datetime`, and of `strptime` of a `Date` or a `Datetime`,
  before it reads a row, and refuses hours without minutes, minutes without hours, seconds without hours, and a 12-hour
  clock or a meridiem without the other, in its in-memory and streaming engines, on a table with rows or none and
  whether or not the call is strict: `time-format-is-readable` holds each. A format that is not exact and the format of
  a `Time` are not compiled so. What Polars parses of the strings of the rows, and so a string that no format parses,
  is the rows' to decide and is no rule's: the tables measure the methods with `strict` unset, as they measure the
  strings of the sample, which parse as none of them.
- `to_decimal` makes a decimal of 38 digits whose scale is the digits after the point. Python cannot make the unsigned
  integer it passes to Polars of a negative scale, and Polars refuses a scale above 38 where it builds the decimal, on
  a table with rows or none, in its in-memory and streaming engines: `decimal-scale-is-in-range`.
- `to_integer` parses in a base, an expression whose default is 10, as the dtype it is given, an `Int64` unless it
  is told. Polars resolves its result's schema as that dtype whatever it is, and refuses a dtype that is no integer
  at execution, which the option table holds. It casts a base to an unsigned 32-bit integer with `strict`, so that a
  negative base literal or one above that is refused whatever the string is (`integer-base-fits-thirty-two-bits`); a
  base of 0, of 1 or above 36 is no base of a numeric value, which Polars refuses only where it parses a string, so the
  rows decide it and the grids name it.
- The selector `*` is no time zone a `Datetime` of `to_datetime` is made in; the rule `time-zone-is-valid` refuses
  it where the format holds no offset (the time zone's [own section](#the-time-zone-kind)). Polars refuses it there
  always where a format is given, on a table with rows or none, in its in-memory and streaming engines. Where it
  infers the format it refuses it at execution, unless the call is not strict: then every `Datetime` is
  null, in the in-memory and the streaming engine for the words `earliest` and `latest` of `ambiguous`, and in the
  in-memory engine only for `raise` and `null`, whose streaming engine refuses, and a table with no rows gives an
  empty column in both. The walk keeps the refusal there, as a `Datetime` of no valid time zone gives nothing a
  later step can read, so the grids name those cells.
- A format that holds no year, parsed in nanoseconds, is refused by the rule `nanosecond-moment-has-a-year`. Polars
  parses a format made of the directives of the year, the month, the day and the clock, and of a fraction of 3, 6 or 9
  digits, with a parser of its own that starts at the first of January of the year 1 and sets another year only for
  `%Y` and `%y`, so that `%H:%M:%S`, `%m-%d`, `%d` and `%H:%M:%S%9f` give a `Datetime` of the year 1, which 64 bits of
  nanoseconds do not hold: a build of Polars with overflow checks panics where it parses a string, and one without
  wraps it into another `Datetime`, `10:00:00` into one of 1754. The time unit is the one given, an inferred one for
  `%9f`, or the one of the dtype of `strptime`. A format that Polars hands to chrono, as one with a fraction after a
  point or a day of the year, and a call that is not exact, give a null in every time unit, and a `Datetime` in
  microseconds or milliseconds holds the year 1, so that the rule leaves them to the other rules. It is the format and
  the unit that decide it, and not the rows.

Ten methods that give a value of their own are in the families that fit them: `str.normalize` (Strings),
`str.encode` and `str.from_code_point` (Conversion), `str.json_path_match` (Pieces), `log10` and `x_log_y`
(Maths), `truncdiv` (Arithmetic), `peak_max` and `peak_min` (Checks) and `hash` (Conversion). Each has Python's
parameters and defaults, and the grids of `value_methods.rs` hold them to Polars and to Python's own checks.
What they do:

- `str.normalize` takes a `form` that is a choice of `NFC`, `NFKC`, `NFD` and `NFKD`, `NFC` unless it is told, and
  `str.encode` an `encoding` that is a choice of `hex` and `base64`. Python refuses any other word before it asks
  Polars, and the catalogue reads a choice in no other spelling. `str.decode` waits, since `Binary` has no class
  ([#237](https://github.com/bj-data-eng/dageist/issues/237)). `from_code_point` takes integers and gives a string,
  and a numeric value that is no code point of Unicode is the rows' to decide.
- `str.json_path_match` takes its path as a string literal, of the value kind and not the pattern kind, as the path
  is no regular expression. Polars compiles the path with a parser of its own when the method runs, a row or none, so
  it refuses a path it cannot read (`a`, an empty string, `$.`) in its in-memory and streaming engines, on a table
  with rows or none. The walk asks the engine, through a question of its own, and refuses such a path by the rule
  `json-path-is-valid`. A string that is no JSON, and a path that finds nothing, give a null, which the rows decide.
- `x_log_y` is `x * log(y, base)`: `y` is an expression that adapts as an operand's does, and `base` is a float,
  `math.e` unless it is given, a literal and no expression. No base is refused whatever the values. `log10` is
  `log(10.0)`. Both take numeric values, a `Boolean` and a `Decimal` and give a float. As `log` does, `log10` settles an
  integer literal without an explicit dtype and keeps a float literal without one open.
- `truncdiv` divides with the quotient rounded toward zero, where `floordiv` rounds down. Its `other` has the role of
  `floordiv`'s, so that a numeric literal without an explicit dtype adapts as an operand's does, and Polars panics on it
  where it panics on `floordiv`: such a literal divided by a null of no numeric dtype, which
  `open-number-is-not-floor-divided-by-a-null` refuses for both. A division by zero is the rows' to decide.
- `peak_max` and `peak_min` give a `Boolean` for each value, whether it is higher or lower than the values beside
  it, and take what the rolling extremes take.
- `hash` takes a `seed`, an integer `>= 0`, which Python passes on as an unsigned 64-bit integer and refuses when
  negative before it asks Polars, and gives a `UInt64` for every dtype. The same holds of the seed of `rank`,
  `rolling_rank`, `rolling_rank_by`, `sample`, `list.sample` and `shuffle`, which Python converts before it asks Polars,
  so one rule, `seed-is-unsigned`, refuses a negative seed wherever a catalogued method takes one, and a `rolling_rank`
  given both such a seed and a `min_samples` above its `window_size` is refused for the seed. A document writes a signed
  64-bit integer, so the seed it holds reaches `9223372036854775807` and no further, though Python and Polars take one
  up to `18446744073709551615`; the grid of the seeds, `seeds.rs`, built from every entry of the
  catalogue that has a parameter named `seed`, leaves those seeds out. `sample` and `list.sample` take a seed too and the
  rule holds it for them as for the others.
- `set_sorted` marks the values it follows as in order, in the order and with the nulls where `descending` and
  `nulls_last` say, which Python takes as a `bool` and refuses `None` for. It keeps the values, the dtype and the count,
  takes every dtype in every context, and Polars does not check the claim: a claim that is false of the rows is the
  data's, and the walk offers it as Polars does. A claim, true or false, changes no dtype Polars resolves and no
  refusal the tables record; what it changes is what the later call does with the rows, as `sort`, `unique` and `max`
  of rows in no order, which the grids, comparing dtypes and refusals, do not see. A few calls panic on a claim that is
  false of the rows, under conditions the grids' `Known` lines state, each the data's:
  - In the in-memory engine of Polars 2.2.0 `rolling_sum_by`, `rolling_mean_by`, `rolling_std_by` and `rolling_var_by`
    panic on a key claimed in order that makes the window of a row start after its end, `3 1 2` claimed ascending
    and `2 1 3` claimed descending, and only where the values beside the key hold no null: `1 3 2` and `3 2 1` claimed
    ascending do not panic, nor does a key beside values that hold a null. The streaming engine, which the one Polars
    picks may be, panics on `3 1 2` claimed ascending with one thread or two and on `2 1 3` claimed descending with one
    thread, and with three or four on neither; the other five rolling methods of a key, and `ewm_mean_by` and
    `ewm_sum_by`, panic on none of them in a release build.
  - `unique_counts` of a Boolean that holds a true, a false and a null panics in the in-memory engine where its first
    row is no null and the first value that is no null contradicts the claim, as a true, a null and a false do claimed
    ascending, and a false, a null and a true claimed descending; Polars reads the position of the first true or false
    from the flag, finds none and unwraps it. A debug build of Polars also asserts what a claim says of the nulls, where
    `max`, `min`, `arg_max`, `arg_min` and `backward_fill` take the first or the last row that is no null of a column
    claimed in order, that the row they take is no null, and where `unique_counts` of a Boolean and `max_by` find where
    the nulls begin, that the row after the values that are no null is a null: each takes the nulls to stand together at
    one end of the rows, so that a null between two values breaks it, which no claim of an order is true of. Its
    streaming engine, which the one Polars picks may be, panics on `max`, `min`, `arg_max`, `arg_min` and `max_by` with
    one thread, and on `backward_fill`, at a select, as a key of `sort` or of a group, as the value of a condition and
    as the key that partitions a window, with one thread, and with two, three or four on none of them; `backward_fill`
    as the key that orders a window it runs in memory, so that it panics there as the in-memory engine does, at every
    number of threads from one to four. In the same build the rank of `rolling_rank_by` asserts that the window of a
    rank moves forward along its key, which `3 1 2` claimed ascending and `2 1 3` claimed descending break: the
    in-memory engine panics at every number of threads from one to four, and the streaming engine on `3 1 2` with one
    thread or two and on `2 1 3` with one thread, and with three or four on neither.

  The grids of `sorted_and_shuffled.rs` cross each such call on rows the claim is true of, on rows it is false of and on
  rows of nulls alone, and name each cell that panics in a `Known` line, as the data's. `LazyFrame.set_sorted`, the step
  that marks columns of a table, is not catalogued yet: it takes names and lists of Booleans, and what Polars refuses of
  it is the optimizer's.
- `shuffle` keeps the dtype, the values and the count in another order, and takes every dtype in every context but
  where the tables refuse it: a join's key, which Polars refuses where it resolves the join's schema, "all join key
  expressions must be elementwise"; the key that orders or partitions a window in an aggregate of a group, a `having`
  and a pivot's aggregate, which Polars refuses as a window expression that is not elementwise in an aggregation
  context; and the end of a `having` over a Boolean, where the list it gives for each group is refused as a cast of a
  list to a Boolean. A `shuffle` that goes on to an aggregate, as `shuffle(1).max()`, or that follows one value of a
  column, as `first().shuffle(1)`, is one value, which Polars evaluates and takes as a join's left key and as the key
  that orders a window in an aggregate of a group, where the walk refuses it as it refuses a `shuffle` that is not
  elementwise ([#426](https://github.com/bj-data-eng/dageist/issues/426)); as the key that partitions such a window it
  is refused by both. With a seed the order is the same in each run and in each engine; without one it differs from run
  to run, which the grids do not see.
- `sample` takes some of the values it follows, `n` of them or a `fraction` of them, at random, with or without
  replacement; `list.sample` does the same for the values of each sub-list. Python refuses a call that gives both `n` and a
  `fraction` before it asks Polars, whatever the values, the receiver, the table and the engine, so the rule
  `sample-takes-n-or-a-fraction` refuses it at the `fraction` in either method, a null literal counting as given; a call
  that gives neither takes one value. The catalogue marks `fraction` as given in place of `n`, so a grid that gives a
  call its parameters one at a time never gives both. `sample` reads `n` and `fraction` as one value, which the rule
  `parameter-takes-one-value` holds, and `list.sample` may be given a column, a count for each sub-list. The count of
  `sample` is its own way of counting, `Sampled`: as many values as `n` says, from an expression of at least one value
  (with replacement an empty one gives none), where `n` is an integer literal without an explicit dtype or of an integer
  dtype, one where neither is given, and not known for a fraction, a numeric value of another dtype (2 cast to `Boolean` is
  `true`, which Polars casts to a count of 1) or any other `n`. Without replacement Polars refuses a sample of more
  values than it follows, which the rows decide, and on a table of no rows the default of one value too, so the tables
  measure a sample with replacement, as they measure a gather that gives a null for an out-of-bounds index, and the walk
  allows the rest; the grids name the cells the rows decide, and those where the arguments fix the count, in lines of
  their own. With a seed the draw is the same in each run and in each engine; without one it differs from run to run,
  which the grids do not see, and the corpus gives every sample it makes a seed.
- `reinterpret` gives the bits of a numeric value as another number of the same width. It takes `signed` or a `dtype`, one of
  the two: Python refuses a call that gives neither and one that gives both, ``reinterpret requires exactly one of
  `signed` or `dtype` to be specified``, before it asks Polars, and a `signed` written as `None` is not given. The
  rule `reinterpret-takes-signed-or-a-dtype` refuses neither at the call and both at the `dtype`, and the build
  refuses them in the same words. A step always gives `signed`, as it always gives the `value` of `fill_null`, and
  gives the `dtype` in its place, so a call the editor adds starts with neither and is refused until one is given.
  Polars takes an integer, a float or a decimal and refuses every other dtype at schema resolution, "cannot
  reinterpret non-numeric input dtype". `signed=true` gives an unsigned integer as the signed one of its width and
  `signed=false` a signed one as the unsigned one, and each leaves every other number as it is, a float and a decimal
  among them: `signed=false` of a `Float32` gives a `Float32`, as the code of Polars does where its documentation says
  an unsigned integer. A `dtype` takes the dtypes of the width of what it follows, `Int8` and `UInt8` at 8 bits;
  `Int16`, `UInt16` and `Float16` at 16; `Int32`, `UInt32` and `Float32` at 32; `Int64`, `UInt64` and `Float64` at 64;
  `Int128` and `UInt128` at 128; and of a decimal `Int128` only. Polars refuses every other dtype a document writes at
  schema resolution, "cannot reinterpret from ... to ...". A document holds no `Decimal` dtype, so a 128-bit integer
  is never reinterpreted as one. The call keeps the count of values and is allowed in every context an elementwise call is,
  `signed` and `dtype` alike. The tables measure it with `signed=true`, which every number takes, and the option table
  has a line of its own for `signed=true`, `signed=false` and each dtype, which are not paired with one another. A
  numeric literal without an explicit dtype is refused by `open-number-is-not-reinterpreted`: Polars keeps it in an
  open dtype, refuses a `dtype` for it at schema resolution, and `signed` at execution, in a select, a filter, the key
  and the aggregate of a group, a window and a condition, in the in-memory and the streaming engine. Polars does not
  evaluate such a numeric value as the key of a sort or as the key that orders a window, and takes it there, where the walk
  refuses it as it refuses it everywhere: stricter by design. A numeric literal with an explicit dtype, a cast, a
  running sum and an aggregate that directly follows the number are taken; an aggregate after a call that keeps the
  number open keeps it open. A `dtype` that is a `List` of an inner dtype the tables do not measure has a class and no
  line of the option table, which the walk allows where Polars refuses it
  ([#456](https://github.com/bj-data-eng/dageist/issues/456)); the grid of the forms names those cells. After a
  Binary, a Categorical or an Enum column, which the tables have no class of, the walk does not tell whether the call
  is taken, and Polars refuses it ([#237](https://github.com/bj-data-eng/dageist/issues/237)). Polars keeps a numeric
  literal without an explicit dtype open through a `clip` given a bound with an explicit dtype and through a `pow`
  given an exponent that does not make an integer a float, where the walk treats it as typed and does not refuse the
  call by the rule ([#459](https://github.com/bj-data-eng/dageist/issues/459)). A numeric literal that a running sum
  follows is one value, which Polars takes as a join's left key and as the key that orders a window in an aggregate of
  a group, where the walk refuses the running sum ([#426](https://github.com/bj-data-eng/dageist/issues/426)).

Nine methods that follow another column or ask what a dtype holds are in the families that fit them: `min_by`,
`max_by`, `dot`, `index_of`, `lower_bound` and `upper_bound` (Aggregate), `top_k_by` and `bottom_k_by` (Rows) and
`is_empty` (Checks). Each has Python's parameters and defaults, and the grids of `by_and_bounds.rs` hold them to Polars.
What they do:

- `min_by` and `max_by` give the value of what they follow where `by`, another column of the same rows, is least or
  greatest: one value, an aggregate that a join's key may hold alone and not beside a column. `top_k_by` and
  `bottom_k_by` give the `k` values that the keys rank highest or lowest, a count of at most `k`, which the data and the
  arguments decide. `by` is a list of keys and `reverse` one Boolean for every key, or a list with one Boolean for each
  key, as `sort_by`'s `descending` is, so the keys rank the rows as the first decides and each next breaks a tie of the
  keys before it; `key-flags-are-one-for-each-key` refuses a list of Booleans that is not one for each key. A list of no
  key is one Polars is meant to accept, as `sort_by` and the steps `top_k` and `bottom_k` take it and the typing of `by`
  says, so the walk allows it, though `top_k_by` and `bottom_k_by` read the first key without a check and panic on it:
  in memory on an out-of-bounds index where the table has rows and while streaming on a key that is not there, whatever
  the rows, and Polars picks the streaming engine for the plan. The in-memory engine gives no value for a table of no
  rows. The grid `keys-empty` names the panic, as a Polars bug candidate
  ([#292](https://github.com/bj-data-eng/dageist/issues/292)). `bottom_k_by` ranks as `top_k_by` with `reverse`
  inverted. `k` is a count that Polars reads as one value, as `top_k`'s is, so `parameter-takes-one-value` refuses the
  rows for it, and a value of it that is no index of 32 bits is the rows' to refuse
  ([#229](https://github.com/bj-data-eng/dageist/issues/229)). Both give the dtype of what they follow. The tables
  measured a `Datetime` in microseconds and in UTC, so the walk claims the dtype in full only where it knows the time
  unit and, for a time-zone-aware `Datetime`, the time zone of what it follows (`Datetime(us, Asia/Tokyo)` of a column
  in Tokyo), and the class alone where it does not, as for a `Duration`, a decimal and a `List` or an `Array` of them.
- `dot` is the sum of the products of the values with the values of `other`, one value of the dtype the product has,
  so an 8-bit integer wraps in 8 bits as `mul` does; it takes what `mul` takes and refuses what it refuses.
- `index_of` gives, as a `UInt32` of one value, the index of the first row that holds `element`, a null where none does.
  `element` is one value that Polars casts to the dtype of what it follows without a loss, so a value of another dtype
  is refused at schema resolution, as `search_sorted`'s is, and a list or an array is measured on the classes of
  `SENSITIVE`. Polars panics on a decimal looked up in a column of `UInt128`, which the tables record as a refusal of
  the rows.
- `is_empty` says whether what it follows holds no rows, a `Boolean` of one value; `ignore_nulls` makes a column of nulls
  alone empty too.
- `lower_bound` and `upper_bound` give the least and the greatest value of the dtype of what they follow, for the
  numeric dtypes and `Datetime`, `Date`, `Time` and `Duration`. Polars resolves each to a literal of that dtype and
  drops what it follows, so they are no aggregate in a join's key and the value before them is not evaluated there. A
  numeric literal without an explicit dtype has no bound to say, which `bound-needs-a-dtype` refuses.
- The walk reads `min_by`, `max_by`, `dot`, `index_of`, `is_empty`, `lower_bound` and `upper_bound` as calls that give one
  value, which is broadcast to each of the values beside it as an aggregate's is; `top_k_by` and `bottom_k_by` give a count of
  values, as `top_k` does.

Five methods that ask whether the values are in order, read one, shorten them to runs, give them as they are stored
or reverse each sub-array are in the families that fit them: `is_sorted` (Checks), `get` and `rle` (Rows), `to_physical`
(Conversion) and `arr.reverse` (Order). Each has Python's parameters and defaults, and the grids of
`value_reads.rs` hold them to Polars. What they do:

- `is_sorted` gives a `Boolean` of one value for every dtype, a list, an array and a struct included. Its
  Boolean parameters `descending` and `nulls_last` are false unless told, as in Python, and are offered true or
  false; Python also takes `None` for either, which asks whether the values are in order under either setting,
  so a document that holds one as `None` builds Python's `None`, as the text form writes it. Whether the values
  are in order is the rows'.
- `get` gives one value of the dtype of what it follows. Its `index` is one integer, counted from the end where it
  is negative: a numeric literal, or an expression that is one value before execution, as `first()` and `len() - 1`
  are, which Polars checks at schema resolution. A column, and one value that a counted method takes from values, as
  `head(1)` gives, are refused by `parameter-takes-one-value`. An index of a dtype that is no integer passes schema
  resolution and is refused at execution, which the tables record as they do the `indices` of `gather`, and a null
  of an integer dtype gives a null. An out-of-bounds index is refused at execution, as an index of `gather` is,
  unless `null_on_oob` is true, which gives a null there: the data decide it, and the grid names the cells with a
  `Known` line and holds the same cells with `null_on_oob` set as its control.
- `rle` gives a struct of two fields, `len`, a `UInt32`, and `value`, of the dtype of what it follows, one for each
  run of equal values, a null equal to a null. How many runs there are is the data's, at most as many as the values
  it follows (`Counting::TheRuns`), and so the rules of a counted value apply to it. The runs of one value are one
  run, which the walk counts as exactly one and not as one value, for Polars 2.2.0 takes that run, in the in-memory
  engine, for a column of one row: it refuses it beside a column and as the input of a window, and takes it as the value of a condition and
  as the partition of a window. The walk names the fields and gives the dtype of `value` in full where it knows the
  unit and the zone of what it follows, and as none, written `?`, where it does not. On Polars 2.2.0 the streaming
  engine gives the fields in the other order, `value` before `len`, on a table of no rows, and a call after `rle`
  that reads the struct as a whole fails or answers wrong there: `first`, `last` and `shift` panic, `min`, `max`,
  `arg_max` and `sort` are refused with "struct field names differ", and `unique` and `mode` give wrong values.
  The in-memory engine and Polars' main branch answer all of them. The grids compare the dtypes and the refusals
  of these cells, so their `Known` lines name the panics, the refusals and the order of the fields; the wrong values
  are in no cell, and [#292](https://github.com/bj-data-eng/dageist/issues/292) records them.
- `to_physical` keeps the count of values and gives the dtype Polars stores them as: `Int32` for a `Date`, `Int64` for
  a `Datetime`, a `Duration` and a `Time`, `Int128` for a decimal, the same inside a list, an array and the fields of
  a struct, and every other dtype as it is. The walk writes the fields of a struct it follows as they are stored. A
  `Categorical` gives `UInt32` and an `Enum` gives `UInt8`, or `UInt16` from 256 categories, which the tables have no
  class for, so the walk does not tell what either gives ([#237](https://github.com/bj-data-eng/dageist/issues/237)).
  What it gives of a list or an array depends on the inner dtype, which `SENSITIVE` names: the tables measure it on
  the lists and arrays of the integers and `Float64`, `String`, `Boolean`, `Date` and naive `Datetime`, and
  `element-dtype-is-measured` refuses the others, which Polars takes, giving the list or the array of the dtype it
  stores the elements as ([#429](https://github.com/bj-data-eng/dageist/issues/429)).
- `arr.reverse` is Python's evaluation of `element().reverse()` over each sub-array, which gives an array of the same
  elements in the other order and of the same width, for every inner dtype, in either engine. `Expr.reverse` of an
  array whose inner dtype is neither an integer nor a float is another method, which panics in memory and which
  `element-dtype-is-implemented` refuses.
- The walk reads `is_sorted` and `get` as aggregations, which are broadcast to each of the values beside them as an
  aggregate's are, and `rle` as a count of values.

Three methods that give each element of a list or an array as a value of its own, `explode`, `list.explode` and
`arr.explode`, are in the family Rows. Each has Python's two Boolean keyword parameters, `empty_as_null`, false
unless told, and `keep_nulls`, true unless told, and the grids of `explode_elements.rs` hold them to Polars. What
they do:

- `explode` and `list.explode` are one native call of Polars, the explode of the expression, which Python builds the
  same way for both, and `arr.explode` is the native explode of an array. Each gives the inner dtype, one level down, a
  list of lists gives lists, and keeps the unit, the zone and the precision of the elements; where the walk gives the
  unit, the zone or the precision of the class's example and not the column's own, as it does after every call
  that keeps the dtype of what it follows, the grid names the cells
  ([#425](https://github.com/bj-data-eng/dageist/issues/425)). The tables have no class for a list or an array that
  holds lists, arrays or structs, so the walk cannot tell what a call gives of one
  ([#237](https://github.com/bj-data-eng/dageist/issues/237)).
- After a list or an array, how many values they give is the data's, and may be more than the values they follow: a list
  or an array gives its elements; an empty list, and an array of width 0, gives no value or, with `empty_as_null`, one
  null; a null list or array of any width gives one null or, without `keep_nulls`, none. The catalogue says so as
  `Counting::TheElements`, and the walk gives it as a count not known, never exactly, not even of arrays, so the rules of
  a counted value apply to it: it is refused beside a column of the table, in a step that adds columns, as a window's
  input unless the window joins or explodes, and where the table of counts refuses a count, and it is taken where an
  aggregate of it goes on, as `explode().sum()` is one value. Three rows decide the count by chance, so the tables write
  `counted` for it. After a column that is no list or array, Polars gives the column as it is, whatever `empty_as_null`
  and `keep_nulls` say, so where the walk knows the dtype of what `explode` and `list.explode` follow, it gives what it
  follows: as many values, and in the shape it has, so that a column stays the table's rows and one value of it, or a
  numeric literal, stays one value. The offers say the same. Where the walk knows no class for what it follows, a column
  of no class, it goes blind before the call and keeps the shape and the count the receiver has, and says it cannot tell
  ([#237](https://github.com/bj-data-eng/dageist/issues/237)).
- A join's key that holds one is refused at schema resolution, "all join key expressions must be elementwise", whatever
  the rows: by the tables where they have a line for a list or an array the key is built on, and by the rule
  `key-is-elementwise` where they have none, as for a list of lists and an array of lists, and where the key is built on
  a column that is no list or array, which the walk gives as it is. An explode that goes on to an aggregate is one
  value, which Polars takes where the aggregate holds for the elements' dtype; the walk, which has no
  class for the elements of a list of lists, takes it as it takes every call of a dtype it cannot tell.
- Polars takes `explode` and `list.explode` after a list, after an array, where they give what `arr.explode` gives, and
  after a column that is neither, which they give as it is, so the tables measure them on every class, `explode` by
  `is_of_nested_dtypes` of the tables as the methods of the `list` and `arr` namespaces are, since its answer is the
  inner dtype and a class that stands for another would give the wrong one, and the walk follows the tables, as it
  follows `struct.json_encode` after a column that is no struct, and the editor offers them after a column of any class
  the tables hold, and not after a column of no class. The catalogue's `accepts` for `explode` is any dtype and for
  `list.explode` the narrower claim, lists, which the test of what Polars refuses names. The step `explode` of a table
  is stricter by design than the expression, `explode-takes-lists-and-arrays`. `arr.explode` is refused by Polars after
  every other dtype, with rows and with none, at schema resolution; as the key of `sort` or `sort_by` Polars refuses it
  only at execution.
- What the rows decide is a `Known` line of the grids. Where the values an explode gives are as many as the rows, or one
  value, by chance of the sample, Polars takes them where the walk refuses a count
  ([#232](https://github.com/bj-data-eng/dageist/issues/232)). Where the two engines of Polars 2.2.0, and its main
  branch, part is where the count is not the rows beside it, and the grids hold each context in each
  engine:
  - one value beside more rows: the streaming engine takes it by repeating it, and the in-memory engine refuses it, in a
    select beside a column, in `with_columns`, as the key of `sort_by` and of `top_k_by`, as the key of `min_by` and
    `max_by`, and as a key of the `sort` step; as the key that orders a window every engine refuses it. The walk takes
    one value, as it takes `unique` of one; the first value of a table of null lists or arrays, or of empty ones with
    `empty_as_null`, gives one null, which the walk refuses beside the rows as a count the data decide;
  - the key of a group: the in-memory engine refuses a count that is neither the rows nor one value, and the streaming
    engine takes the values as keys of their own when no aggregate reads a column (`len`, a literal, or none), and
    refuses them beside more rows when one does, a column of the key's own included. Where one value of a column is
    the key and `len` is the only aggregate, the in-memory engine counts every row for it and the streaming engine, and
    the one Polars picks, count one; with an aggregate that reads a column both give every row. A numeric literal as
    the key is every row in each engine, but one value made of it (`lit(1).list.explode()`, `lit(1).explode()`,
    `lit(1).unique()`) gives 1 in the in-memory engine of Polars 2.2.0, where its streaming engine, and the one it
    picks, panic, and its main branch counts every row in each engine. The grids compare no values, so they do not see
    the count of one value;
  - a key of `top_k_by` that holds no value, as the elements of lists or arrays that are empty or null are without
    `keep_nulls`, or as `drop_nulls` leaves of them: the in-memory engine takes it beside the table's rows and the
    streaming engine, and the one Polars picks, refuse it.

  [#430](https://github.com/bj-data-eng/dageist/issues/430) tracks the same parting for a method that takes values of
  one value. The walk meets no count with the key of `min_by` and `max_by`
  ([#434](https://github.com/bj-data-eng/dageist/issues/434) tracks it) and takes a key of any count. In a select,
  each engine of Polars 2.2.0 takes a key of as many values as the rows, and a key of one value that is a numeric
  literal or an aggregate; each refuses a key of no value, and one of more or fewer values than the rows that is not
  one; and they part on a key of one value of a column, such as an explode or `unique` of one value, which the
  in-memory engine refuses and the streaming engine, and the one Polars picks, take. In a group by or a window the
  key is met with the rows of each group, not the table's: `head(2)` as the key is taken where every group has two
  rows, which a select of more rows refuses, and `head(1)` is refused there
  ([#434](https://github.com/bj-data-eng/dageist/issues/434) gives the cases).
- What is left of the `Known` lines after a column that is no list or array is of what follows the explode or stands
  beside it, not of the explode, which is the column as it is: `drop_nulls` takes out the nulls the sample holds, which
  the walk, reading it as keeping what it follows, does not say
  ([#129](https://github.com/bj-data-eng/dageist/issues/129)); a call that takes some of the values gives the rows, or
  one value, on the three rows of the sample ([#232](https://github.com/bj-data-eng/dageist/issues/232)); one value in
  the aggregates of a group is a list for each group to Polars, where the walk keeps the dtype of the value, and one
  value of a struct as the value of a condition there is refused by `zip_with`
  ([#244](https://github.com/bj-data-eng/dageist/issues/244)); one value beside more rows, as a key of the `sort`
  step, where the engines part, and as the key that orders a window, which every engine refuses
  ([#430](https://github.com/bj-data-eng/dageist/issues/430)); the pivot's aggregate, which Polars takes where the
  rule `pivot-aggregate-gives-one-value` refuses it, stricter by design; a key that is wholly one value, an aggregate
  of the elements, which Polars takes whole, and does not evaluate, as the key of `sort`, as the order key of a window
  inside it and as the key of `sort_by` in a select, where the walk's refusal of a call a dtype does not take is
  stricter by design; a condition as the predicate of a filter, which the rule `filter-predicate-is-boolean` refuses
  where Polars takes it as a Boolean; and `implode` of a struct, a list of structs the tables have no class for
  ([#237](https://github.com/bj-data-eng/dageist/issues/237)).

`implode` is an aggregate unlike the others: it gathers the values into one list of their dtype, and gives that
one value for every dtype, a list and a struct included, whose own dtype has no class of its own, so the value that
follows one of lists has no class. A join's key may hold it alone and not beside a column, unless it gathers the values
of a literal, which Polars folds into a literal: the key `a.is_in(lit(1).implode())` is elementwise, and
`a.is_in(a.implode())` is not. `maintain_order` is true unless it is told, as in Python, and keeps the order of the
values. It is what `is_in` is given where the values to look up in are a column's own: the column imploded.

What Polars does with each is what the tables say, and some of it is not what a name suggests:

- Each aggregate gives one value, so a join's key may hold one alone and not beside a column, which
  `key-is-elementwise` asks of every aggregate the walk knows. The walk holds them in its list of the aggregations,
  and a test holds that list to the tables in both directions. The six counts of bits are elementwise,
  so a join may key on one.
- `mean` and `median` give a `Float64` for integers, a `Boolean` (the share of the true) and a `Decimal`, keep a
  `Float16`, a `Float32`, a `Datetime`, a `Time` and a `Duration` as they are, and give a `Datetime` for a
  `Date`. `std` and `var` give a `Float64`, or the narrow float they follow, take numeric values, Booleans and a
  `Decimal` and refuse every temporal dtype. `ddof` is an integer that Python passes on as an unsigned byte, so
  the build refuses one below 0 or above 255, and a count of values that `ddof` leaves nothing to divide by
  gives a null.
- `skew` and `kurtosis` cast what they follow to a `Float64`, so they also take a `Date`, a `Datetime`, a
  `Time` and a `Duration`, and refuse `String`, `List`, `Array` and `Struct`. `bias` and `fisher` are Boolean
  parameters that default to true: an unbiased skew or kurtosis is corrected for few values, and `fisher`
  subtracts 3 so that a bell curve is 0. `entropy` takes numeric values and Booleans and gives a float: `base` is a
  float, `math.e` unless it is given, and `normalize`, true unless it is not, takes each value as a share of the
  total. An entropy of values that include a zero is NaN, as `0 * log(0)` is.
- `product` gives an `Int64` for the integers narrower than 64 bits and for a `Boolean`, a `UInt64`, an `Int128`
  and a `UInt128` as they are, and the dtype of a float. A `UInt128`'s product has the schema `Int64`
  where it runs as a `UInt128`, which the tables refuse as they do any call whose schema and rows differ, and
  `cum_prod` does the same. `cum_min` takes what `cum_max` takes, and `cum_prod` numeric values and Booleans.
- `quantile` takes a share and an `interpolation`, `nearest` unless it is given one of its six words. The share
  is an expression of one value: Polars refuses many values with "polars does not support varying quantiles yet",
  and a value outside 0 to 1 or a null at execution, so the tables measure it as the number 1 of the dtype it has,
  as they do `shift`'s rows, and the fuzz target draws it so. A numeric literal as the share is the number it is,
  whatever the value the method follows is, so the share has a role of its own. The share takes the numeric dtypes
  only: Polars takes a string or a `Datetime` as the share it writes in a select, and refuses it where a window or
  a pivot's aggregate evaluates the values of a group, which the tables do not measure, so the editor offers a
  number and the fuzz target draws one. The value the quantile follows takes numeric values and the temporal dtypes, and
  the quantile gives a `Float64` or the narrow float it follows, and a `Datetime`, a `Time` or a `Duration` for one
  of those; it refuses a `Boolean` and a `String`. A quantile of a `Date` panics in Polars when the table has no
  rows, which the tables run too, so they refuse it. Python also takes a list of shares, for which the quantile is
  a list of values: a list literal is a parameter kind that waits, and a share that is a list is refused by the
  tables, which measured it as a numeric value.
- `approx_quantile` takes the same share, with `method` of five words, `error`, which Polars refuses unless it is
  from 2^-32 up to but not including 1, and `error_tightness`. It keeps the dtype of the value it follows,
  integers, Booleans, strings and `Datetime` included, and refuses a `Null`, lists, arrays and structs. As for
  the exact quantile, Polars 2.2.0 reads the share as one value that it can tell is one, and refuses the rows, a
  count of values and the value that `head` took of one value with "must be a scalar value", so it broadcasts
  nothing. The tables measure the share as the number 1, as they do the exact one's.
- `arg_max` and `arg_min` give the row of a largest or smallest value as a `UInt32` and take every
  dtype; where several rows hold it Polars does not say which it gives, and gives another one at another number of
  threads and for a `String` in memory; a null is neither. `nan_max` and `nan_min` give what `max` and `min` give,
  except that a NaN is the largest or the smallest where the values hold one. `any` and `all` give a `Boolean`
  and take numeric values, which are true where they are not zero, and Booleans; `ignore_nulls`, true unless it is not,
  skips the nulls, and without it a null is unknown, so an `all` of values that are true and null is null.
  `approx_n_unique` gives a `UInt32` of the distinct values, a null counted, and takes every dtype but a list, an
  array and a struct.
- `bitwise_and`, `bitwise_or` and `bitwise_xor` fold the values bitwise into one of the dtype they follow,
  integers and Booleans, and the counts give a `UInt32` for each value, of the bits that are set or not, and of
  those before the first, or after the last, that is not. A float is refused by all nine.
- `item` is not catalogued: it gives the single value and Polars refuses a column of more than one, or none. The shapes say it
  is accepted after one value, which it gives again, and after a count of exactly one, and refused after a count of more; what
  it is for, to find that a table holds one row, is no shape, and the editor, which is strict where the data decide,
  would refuse it there, so what it would accept is a call that gives back what it is given. `left_out.rs` says so.

### List Literals, And The Business-Day Calls

`polars.lit` takes a list literal, as Python's `pl.lit([1, 2, 3])` does: the parameter `value` is of the value type
`any-or-list`, a numeric value, a string, a Boolean, or a list of them, and a document holds the list as the list of its
arguments, written in the text form as the list Python takes. The list is one value of the dtype
`List(T)`, a one-value shape, whatever it holds. Python types it as the constructor of a series does, and the engine
holds that to the released Python, element by element:

- Without an explicit dtype the first element that is not null types the list. An integer or a Boolean after a
  float is cast to a float, and a Boolean after an integer to an integer; a string beside numeric values or Booleans, a
  float after an integer, any element after a Boolean but a Boolean, and elements of different dtypes beside a
  null are refused, by the rule `typed-list-meets-one-dtype`. An empty list, or a list of nulls, is a list of
  nulls.
- The dtype given is a `List` dtype, `List(Int8)`, and the elements are cast to its inner dtype. A dtype that is no
  `List` is refused before the elements are cast, by `typed-list-is-given-a-list-dtype`; an element of a dtype the inner
  dtype does not take, a float given to an integer dtype, a string given to a numeric or Boolean dtype, an integer or a
  Boolean given to `String`, or a string beside integers given to `Date`, `Datetime` or `Time`, is refused by
  `typed-list-elements-fit-their-dtype`. What is left is the values': an integer out of the range of the dtype, `128` as
  `Int8`, or a string that is no date. The engine's builder refuses them as it builds the list, as Python does, and the
  walk does not read the values, which the grids name with a `Known` line
  ([#259](https://github.com/bj-data-eng/dageist/issues/259)). A Boolean is cast to the integer it counts, an integer to
  the number of days, of the time unit or of nanoseconds, and a numeric value too wide for `Float32` or `Float16` is infinite,
  each as Python makes it.
- Python casts a string given to `Duration` to null, silently, where the engine refuses it by the same rule: it is
  stricter by design. No cell of a grid names the difference, since the walk and the engine both refuse; a test in
  `list_literals.rs` holds those cells as cells both refuse. The words of that refusal are the engine's own, as are those
  for a float or a mix of strings and numeric values given to `Date`, `Datetime`, `Time` or `Duration`, where Python's
  differ. A document holds no `Array` dtype, so none is given to a list; the grids leave it out of the axis and say so.

The three rules are held by the grids of `list_literals.rs` over every sequence of inner dtypes, every value at the
edges of the classes, the strings a `Datetime` is parsed from, every context and every parameter that takes an
expression, and the editor's own tests hold the walk's answers to the document. What a list is made of is the walk's to
tell, for the rules ask the dtypes of the elements and never their values, and so never need the rows.

`is_in` takes a list literal as `other`, as the values to look up in; it is one value met by each row, as a list
imploded is. A plain collection a Python caller gives, `is_in([1, 2])`, is the form Polars deprecates, so it stays
[omitted](#the-omitted-forms). A list literal given where a method reads values, the quantiles of `approx_quantile`, the
values `replace` replaces and the values `replace_strict` gives, is taken by Polars as those values and not as a column
of lists, which the tables measure, so the walk refuses it where the tables refuse a list there and the grid names each
cell ([#258](https://github.com/bj-data-eng/dageist/issues/258)). Two behaviours of Polars the grids found are
candidates to report to it, recorded on [#292](https://github.com/bj-data-eng/dageist/issues/292): a `shift` filled with
a list that the in-memory engine ignores and the streaming engine panics on, and a quotient of a Boolean or a null by a
list of Booleans, whose resolved schema differs from its rows. The walk refuses both.

`Expr.dt.add_business_days`, `Expr.dt.is_business_day` and `polars.business_day_count` are the calls that count days
a week allows. `week_mask` is seven Booleans, Monday first, Python's default the working week; a mask of another length,
or with a Boolean left unset, is refused by `week-mask-is-seven-flags`, and one with every day off by
`week-mask-has-a-business-day`, both whatever the dates are, which `week_mask_refused` in `call.rs` reads from the
call's own arguments. Polars resolves the schema of a step with a mask of no day on without a word of it and refuses it
at execution, in the in-memory and the streaming engine, on a table with rows or none. `holidays` is a list of dates, a
list literal of `polars.lit` with the dtype `List(Date)`, or an expression of that dtype: Polars takes exactly a list of
dates and refuses an expression of any other dtype, whatever the rows, at schema resolution, which
`holidays-are-a-list-of-dates` holds for each class of dtype, a numeric literal without an explicit dtype and a nested
dtype the tables do not read, beside a receiver of any dtype. The receiver is a `Date` or a `Datetime`, `n` is an
integer of 32 or 64 bits, signed or not, and the two ends of a count are dates. A `start` that is no business day
under `roll` as `raise`, and a null among the holidays, are refused at execution, which the data decide, so the grids
hold them as `Known` lines of the rows; the line of the start is one the grids of every method share. The count is an
`Int32` for each row, whatever it is given, so a key made of one is judged as the number it is.

### Functions Of Several Expressions

Nine functions take expressions as Python's `*exprs` do, and give one value for each row of what they are given:
`polars.all_horizontal` and `any_horizontal` (a `Boolean`), `min_horizontal`, `max_horizontal`, `sum_horizontal` and
`mean_horizontal` (the numeric values or `Datetime` values they meet), `coalesce` (the first value that is not null),
`concat_str` (a `String`) and `cum_sum_horizontal` (the running sum along each row, a struct). The grids of
`horizontal.rs` hold each to Polars. A call gives at least one expression, as `polars.struct` does: Polars refuses a
call of none whatever the function, with a compute error that it raises at no fixed point, and the catalogue refuses it
where the step is built (`exprs` is needed). `coalesce` and `concat_str` take a first expression of their own and the
others after it; the other seven take them all as one starred parameter. `ignore_nulls` is a Boolean, true unless it is
not, for `sum_horizontal` and `mean_horizontal`, and false unless it is not for `concat_str`, which also takes a
`separator`, a string that is empty unless one is given. `coalesce` has an `eager` parameter in Python that the
catalogue does not offer.

What the expressions give together is not what each gives alone, so the tables hold a function that meets them as a
pair: a line for each dtype of the first expression with none beside it, and a line for each dtype of the first with
each dtype of the second, where the first is the receiver and the second the argument of the parameter that holds the
others. Polars casts every expression to the supertype of them all (to `Boolean` for `all_horizontal` and
`any_horizontal`, to `String` for `concat_str`), which it finds by folding the supertype of two at a time. A call of
more than two expressions is judged by the pair only where they are of one class; of more than one class Polars' fold is
not what the pairs say (`[Date, Duration, Float64]` is taken and `[Boolean, Int8, Decimal]` is refused), so the walk
says it does not know their supertype, and the grid leaves the call to Polars with a `Known` line that cites
[#384](https://github.com/bj-data-eng/dageist/issues/384). The same holds for an expression whose class the tables do
not hold (a numeric literal without an explicit dtype, a binary, a categorical, an enum), for arrays of widths that
differ, which `coalesce` gives a list of and `sum_horizontal` refuses, and for structs of fields that differ, which
Polars refuses. `Datetime` values in two time zones are refused for the five functions that meet them in a supertype and
for the two expressions of `rolling_corr` and `rolling_cov`, by `moments-share-a-zone`; `concat_str` casts them to
`String`, whatever the time zones are, and the tables say what `all_horizontal` and `any_horizontal` do of a `Datetime`.

The value of each is named as its first expression is, and `cum_sum_horizontal` is named `cum_sum`; a select that
holds two items named alike is refused by `written-names-are-distinct` where one of them reads a field, which the grid
of the names crosses for every function. Its dtype is the one the pair gives, in full where the walk follows what the
tables measured on one dtype of a class: the supertype of two `Datetime` dtypes or of two `Duration` dtypes has the coarser of the time units
they are counted in, in the time zone they share, and the supertype of decimals has the scale of the one that has the most, with as
many digits before the point as the one that has the most, to 38 (a sum has 38 digits). The grid of the units crosses
every unit, zone and precision beside each other and holds the dtype of the call, whose schema the harness resolves, to
Polars in full. A decimal beside another class, whose precision Polars finds by rules of its own, is said as a decimal
and no more.

`cum_sum_horizontal` gives a struct with a field for each expression, named as the expression is, and Polars refuses a
name given twice: the walk names the fields as it names those of `polars.struct`, refuses a name that two expressions
write by `field-names-fit-the-struct`, and does not follow the dtype of each field, which is the dtype of their sum, taken at the supertype of the dtypes of the expressions. Where the values of a pivot's group make the struct the walk does not know what they are named,
and the grid names the call there as one it cannot tell.

`sum_horizontal` of a list, an array or a struct fills the nulls it skips where it ignores them, which Polars refuses
("fill null strategy not yet supported") only where the values hold a null: the tables measure a column of rows that do,
and the grid names the one value and the first row of a column on a table whose rows hold none
([#258](https://github.com/bj-data-eng/dageist/issues/258)). A sum that does not ignore nulls fills none and takes them,
which the walk allows where the call sets `ignore_nulls` to false, as the tables measured the default only. Polars
resolves the mean of one decimal to a float and gives the decimal in its rows, a disagreement of its own that the tables
record as a refusal of the rows. In the predicate of a filter Polars reads the dtype of an `all_horizontal` or an
`any_horizontal` of numeric values before it casts them, and refuses it, where it takes the same call under a condition: the
walk allows the call in every context, and the grid names the disagreement
([#292](https://github.com/bj-data-eng/dageist/issues/292)).

### Statistics Of Two Expressions, And The Methods That Change The Length

`polars.corr` and `polars.cov` read two expressions together and give one `Float64`; `rolling_corr` and `rolling_cov` give
a `Float64` for each row of a window over them, `arctan2` the angle of a point from its `y` and its `x`, a `Float64` for each
row. Each meets its two expressions in a count, which are as many as one another or one of them is one value, by
`values-meet-in-count`, and `rolling_corr` and `rolling_cov` refuse `Datetime` values of two time zones as the five
functions that meet a supertype do. The value of each is named as the first expression is, which is `a`, or `y` for the
angle, whatever order a document writes its arguments in: the walk meets them in the order the entry declares its
parameters. `eager` is not offered. The correlation takes a `method` word and a Boolean `propagate_nans`; the
covariances take `ddof`, an integer of a byte; the rolling ones take a required `window_size` and an optional
`min_samples`, and the correlation has no `ddof`. Polars' streaming engine refuses a Boolean beside a Boolean, a
`String` and the temporal dtypes for `corr` and `cov`, which the tables hold. The angle of a struct is refused by
`angle-is-not-of-a-struct`: as the `y` it overflows Polars' stack in the in-memory and the streaming engine and ends the
process, and as the `x` it panics where the cast of the struct is unwrapped. The grids of
[two_expressions.rs](../crates/dageist-polars/fuzz/tests/grids/two_expressions.rs)
hold each both ways.

`Expr.append`, `Expr.extend_constant` and `Expr.arg_true` give a column of another length than the one they follow: the
values and then the values of another expression, the values and then a value repeated, and the indices of the true
values. Each gives a count the data decide, which a context that takes one value or the rows refuses, and the grids of
`lengths.rs` hold them. `append` meets the dtypes of its two expressions in their supertype, unless `upcast` is set to
false, which joins two columns of one dtype: the rule `append-without-upcast-meets-one-dtype` refuses a class, a unit, a
width, a precision and a numeric literal without an explicit dtype that differ, and the time zones of two `Datetime`
values are refused by `moments-share-a-zone` before it is asked. `extend_constant` casts its value to the dtype of the
receiver, as a filler is, and takes its count as an unsigned integer: a null, a numeric value below `-1` and a string that is
no integer are refused by `range-is-valid` where they are literals, and where a column gives them the builder reads the
first value as the streaming engine does and refuses it in the in-memory engine's words, which the streaming engine
would panic on. A float is truncated toward zero, and a string of a float is parsed by the streaming engine and refused
by the in-memory one, so the walk follows the stricter. `arg_true` takes a `Boolean` and gives `UInt32`.

### Gathering Expressions, Counting Rows, Writing Strings, And Indices

Six functions count the rows of a table, gather expressions, write a string or give indices. `polars.len` is the number
of rows of the table the step reads, one `UInt32` whatever the table, named `len`. `concat_list` gathers the values of
its expressions of each row into a list of their supertype, as `coalesce` meets them, and `concat_arr` into an array, as
wide as all of them together: an array adds its width and any other value one. An array holds one dtype, so `concat_arr`
refuses two that differ, as an integer beside a float, a time unit beside another, a precision beside another, or a
numeric literal without an explicit dtype beside a value of another dtype, by `concat-arr-meets-one-dtype`; the time
unit counts inside the arrays it gathers as well, as an array of `Datetime` in milliseconds beside one in microseconds,
and a list of `Datetime` in one beside a list of `Datetime` in the other, which the classes of the tables do not tell
apart. `concat_list` meets two units in the coarser, at any depth of the lists and the arrays it gathers, and a `Date`
beside a `Datetime` in that `Datetime`'s time unit, which the walk gives in full. The tables measured one width of the
arrays they gather, so the walk gives the width itself; a list of arrays of two widths is one the walk says it does not
know. Both take a first expression and the others after it, as `coalesce` does, and are named as the first is.

`polars.format` writes a string from a template and its expressions, in which each `{}` takes the next expression and
`{{` and `}}` are one brace of the string: Polars parses the template as it builds the call, and refuses a brace it
cannot read and a number of placeholders that is not the number of expressions, whatever the table, which
`format-places-are-the-arguments` says before the table is asked. Polars also parses a placeholder that holds a numeric value,
a name or a specification, as `{0}`, `{name}`, `{:.2f}` or `{:}`, and runs it, and refuses a placeholder that holds
other characters, as `{ }` or `{a b}`; the catalogue offers no placeholder with anything between its braces, and the
walk refuses each as not offered, by the same rule and in words that say so, whether Polars runs it or refuses it too,
where a brace that opens or closes nothing and a count of placeholders that is not the count of expressions are refused
in the words that name them. The value is a `String` for each row, named as the first expression is and `literal` where
there is none. Polars writes each expression as a string, so the dtypes that cannot be written as a string are refused
by the tables, and a column of the dtype `Null` makes the whole call null before the others are cast, which the rows
decide and a `Known` line of the grid names.

`polars.arg_where` gives the indices of the rows of its condition that are true, a count of `UInt32` as many as the
values of the condition at most, which a context that takes a count may stand in and one that takes the rows refuses. It
takes a `Boolean` and refuses `eager`, which makes a series where a step makes a plan. `polars.arg_sort_by` gives, for
each position in the order the rows would take if sorted by its expressions, the first first and the others where it
ties, the row that takes it, a `UInt32` for each row of the table; `descending` and `nulls_last` are one Boolean for
every expression, or a list with one Boolean for each expression, as `key-flags-are-one-for-each-key` holds, and
`maintain_order` is a Boolean. A key that is a count of values is not as many as the rows, so the walk refuses it where
the expressions are met in a count. The grids of [gathering.rs](../crates/dageist-polars/fuzz/tests/grids/gathering.rs)
hold each both ways.

Nineteen other functions of Python's top level are left out as never offered or kept not yet catalogued, and the notes of
[left_out.rs](../crates/dageist-catalog/src/left_out.rs) say which and why: `polars.sum`, `mean`, `min`, `max`, `median`,
`std`, `var`, `quantile`, `n_unique`, `approx_n_unique`, `head`, `tail`, `cum_sum`, `cum_count`, `count`, `implode` and `any`
are spellings of `polars.col` followed by the method of the same name, so offering both would show one operation twice.
`polars.all` and `exclude` are not spellings, for with no name each reads the columns of the table as a whole, and stay not yet
catalogued; `first` and `last` are [entries](#the-functions-that-select-a-column-or-read-the-table-by-index), for with
no name each is the selector of one column.

### Ranges And Repeats

`polars.int_range`, `date_range`, `datetime_range`, `time_range`, `linear_space` and `repeat` are top-level functions
that give a count of values their arguments decide, under Polars' own names, in the Start family. Each is built as
Python Polars 2.2.0 builds it: `int_range` given one bound takes it as the end, counted from 0; `time_range` makes the
bounds it is not given of the day, from midnight to the last microsecond; `datetime_range` counts in nanoseconds where
its interval says them and it is given no unit; `repeat` casts its value to the dtype it is given with a cast that is
not `strict`; and `closed` says whether each end is in. Python's `eager`, which makes a series where a step makes a
plan, is in the signature and is never offered, and a step that sets it is refused where it is built. The interval is a
[duration string](#the-duration-string), a string literal Polars parses.

Every bound, the number of samples, the value and the number of times are taken by Polars as one value that it can tell
is one before execution: the rows, a count of values and the one value that `head` took of one value are all refused
with "non-scalar start passed" or "must be a scalar value", which the rule `parameter-takes-one-value` says. The tables
measure each with the number 1 of its dtype, as they do `shift`'s count. A range takes the numeric values and, where Polars
does, `Date`, `Datetime` and `Time`; `repeat` takes a value of any dtype, a list, an array and a struct included, which
the tables measure with the first value of a column of that dtype where no number casts to it.

How many values the call gives is worked out where the arguments that decide it are literals: an integer literal, or
a `Date`, a `Datetime` or a `Time` made of numeric literals with `polars.date`, `datetime` and `time`. A column, an
aggregate or any other expression is not, and the count is then not known.

- `int_range` counts from the bounds and the step with integers wider than an `i64`: from `start` up to but not
  including `end`, by `step`, so `0` to `10` by 2 is five, a step down counts down, a range that goes the other way from
  its step is empty, and a step longer than the range gives one. A step of zero is refused, and so is a bound that
  the dtype does not hold: 300 is no `UInt8`, and Polars refuses it of a range that is empty too.
- `linear_space` and `repeat` give as many values as the number of samples and the number of times: none for 0, and a
  negative number is refused.
- No value is taken by `head`, `tail`, `limit` or the length of a slice given a negative number: Polars casts the length
  to an unsigned integer and refuses it with "unable to extract length", whether what it slices is a column, a range or
  a repeat, or a value of literals alone, as `lit(5).head(-2)` is. The offsets counted from the end, such as
  `slice(-2)`, run. The rule `range-is-valid` says it, whose statement covers ranges, `repeat` and `length >= 0`.
- The `Date`, `Datetime` and `Time` values of `date_range`, `datetime_range` and `time_range` are counted by Polars, which
  the engine asks with the literal arguments, as it asks of a duration: how many months fit between two dates, the last day
  of a month, a clock put back or forward in a time zone and a range counted in nanoseconds are Polars' to say. A range of
  more than a million values is not asked, and its count is not known. An interval whose amounts add up to more than an
  `i64` of nanoseconds is refused before Polars is asked, in every build, as [an entered duration
  is](#how-an-entered-string-is-read). A build of Polars with debug assertions asserts on a range of days in a zone that
  crosses the clocks going forward, which the release builds. The engine does not catch that panic itself, and it cannot
  tell such a range from another without asking Polars, so a worker built with debug assertions answers it as "Polars
  panicked" and one built as the release is does not; the grid of range counts names it for the builds that assert.

  Polars panics, in every build, on more ranges before it makes a value, which the engine refuses, from
  what its source does with them, each in its own words: a range of intervals that need the calendar, the
  months, and the days and weeks in a zone other than UTC, that starts at a `Datetime` no calendar reads, or
  ends at one, which chrono `expect`s to read where Polars steps the range from its start; the same range whose
  ends are wider than an `i64` of its unit, as five centuries are in nanoseconds, which Polars sizes by a
  subtraction that wraps, so that it asks a vector for a capacity larger than it can hold; and a range cast to
  a zone other than UTC whose bounds no calendar reads, of whatever interval. The width and the calendar are
  worked out from the bounds the probe reads, in the time unit the range is made in, and of a range of more
  than a million values the engine is not asked to make any, as it never is.

  A range of those intervals in a zone other than UTC panics on two more things, which the same source gives.
  Polars steps the zone's local time, which it reads from the instant and the offset of the zone through a
  conversion that `expect`s the result to be a `Datetime` chrono reads, and it works out the step after the last
  value too, so that an `end` within the longest step of the interval of the last `Datetime` of the calendar,
  from -262143-01-01 to 262142-12-31, panics, though the range itself would end earlier. A bound within the
  offset of the zone, up to a day, of either edge of the calendar panics as well, as a bound cast to a zone does,
  for its local time is then outside the calendar although its instant is not. The engine refuses a range of such
  intervals whose start is within a day of the first `Datetime` of the calendar, or whose end plus the longest
  step the interval can take (a month of 31 days and an hour, a week of 6 days and 25 hours, a day of 25 hours,
  with the hours of the offset and a day to spare) passes the last `Datetime`, and a range of an interval of
  hours or less is not refused for it, for Polars steps it in the instant, and neither is a range that starts
  after it ends, which has no value and takes no step. A refusal of a range it makes is stricter than Polars
  where the clocks would have given a shorter step, which is by design: the margin is worked out from the longest
  step and not from the zone, so that a range is made when its end is clear of the edge by the longest step of
  its interval and a day: more than 2 days and an hour for `1d`, 8 days and an hour for `1w` and 32 days and an
  hour for `1mo`. It is the end that is compared, not the last value: `1w` from 12-01 to 12-28 is refused, though
  its last value, 12-22, is more than 8 days clear of the edge.

  A `Datetime` made in nanoseconds that nanoseconds cannot hold, from 1677-09-21 00:12:43.145224192 to 2262-04-11
  23:47:16.854775807, is refused before Polars is asked, by the rule `nanosecond-moment-is-held`, as a bound of a
  range and as a call of `polars.datetime`, for Polars unwraps its conversion and panics on it in every build. The
  walk, the question of a range and the builder of the call all give that rule as the cause, so that the editor
  says the same where it offers, where it judges and where it builds. The engine does the arithmetic Polars does:
  it casts each part to its width, which gives a null for a part that does not fit and truncates a float towards
  zero, multiplies the microseconds by 1000 in an `i32` that wraps, and reads a second of 59 with a second or more
  of nanoseconds as a leap second. A part that is no numeric literal, a column or a string, is refused with it
  where the call is in nanoseconds, for the rows may hold a `Datetime` nanoseconds cannot, and the walk says so;
  the table of options holds the refusal the builder gives for such a call and not what Polars did, for the engine
  is not asked what it would panic on. The grid of constants leaves a zone with an offset out of its axis, and
  says why: a `Datetime` made in nanoseconds in such a time zone is made naive and then moved by the offset, which
  wraps without a word, and without a panic, where the `Datetime` is at an edge of what nanoseconds hold, so that
  2262-04-11 23:47:16 in New York comes out as a `Datetime` of 1677. That is a difference in what Polars gives
  that the walk does not judge. A debug build of Polars panics on the multiplication that
  wraps, which the release wraps around, so that the grid names that difference for the builds that panic.

  What the engine cannot refuse is a panic the rows decide. A value of a row near the limits of chrono, from
  -262143 to 262142 as a year, can still panic Polars where it is given to `dt.offset_by`, `dt.truncate` or
  `dt.round` with an interval of the calendar in a zone other than UTC, for Polars reads the local time of the
  value and steps it, as it does a range, and the same conversion `expect`s a `Datetime` chrono reads. No check of
  the document can close it, for the value is data and the document holds none, so a column read from a source with
  such a `Datetime` makes Polars panic, which the worker answers as "Polars panicked" and the view reports as that
  failure. The grids hold what is told apart before the rows: the amounts, the intervals and the literal bounds.
- No column of Polars holds more than 4294967295 values in the build the engine is, so a range of more is refused.

What no arguments make a range of is refused by the rule `range-is-valid`, with Polars' words where Polars says it: a
step of zero, a bound that the dtype does not hold, an interval that is no duration, is not whole days for a `Date`, has
a unit of days, weeks, months or years for a `Time`, or is shorter than the time unit it is counted in, bounds that are
no `Date`, `Datetime` or `Time`, a date that is no day of a calendar, a local time that is non-existent or ambiguous in
its time zone, a negative number of samples or times, a number of values `extend_constant` adds that is no integer `>=
0` (a null, a numeric value below `-1`, a string that is no integer), and, for a linear space, bounds of dtypes that have no
supertype. Two `Datetime` values in different time zones are refused by `moments-share-a-zone`.

Some of what the editor refuses Polars takes, on purpose:

- A repeat of a struct that is cast to another dtype is refused, though Polars casts a struct of one field to the dtype of
  its field: the tables measure a struct of two.
- An interval of zero or a negative interval is refused whatever the bounds are, though Polars gives no values where the
  end is before the start and refuses it only where it is not: the editor is strict where the data decide.
- A count of exactly one beside the rows, an operand, a fill, an exponent or a share is refused, as `values-meet-in-count`
  and `parameter-takes-one-value` say of every count. The streaming engine, which a step runs on, broadcasts it where
  Python's in-memory engine refuses it. A test pins one case of each.

What the rows hold is not known to the editor: a bound that holds a null, a string that is no number given as the number
of samples, and a negative number that a `Time` is made of are refused at execution.

A condition whose two values are the same one value may have its predicate dropped by Polars, so it is not judged; where they
are the same rows or the same count, as a range is, the predicate is met by them as by any two values, and a condition
whose predicate is not as many is refused.

A range is a count and not one value: the rule `window-input-is-not-counted` refuses it in a window, and a join's key or a
sort key takes it only where the table of counts says so. Python's `*_ranges` functions, which give a list for each row,
wait for a list kind, and `Expr.item` is not catalogued; `left_out.rs` gives the reasons.

### What Polars Panics On Of A Size Or A Count

A panic of Polars is answered by the worker as the failure "Polars panicked" and the worker is replaced, and the handles it
held go stale. An expression Polars is meant to refuse is refused by a rule, also where Polars panics on it instead.
Three calls panic on a size or a count that a document can give, which is a value and no expression, and the engine
refuses each before Polars is asked, so that the refusal names the part the view can name and no worker is replaced for
it:

- **`str.zfill` wider than 65,535 characters.** Polars writes the zeros of a padding through a formatting width of 16 bits,
  and panics where the padding, the width less the characters of the string, is wider than that, in every build. The engine
  refuses the width and not the padding: the walk cannot tell the strings the rows hold, so a width past 65,535 is refused
  whatever the string is, which is stricter than Polars where every string has the characters to make the padding fit. A
  literal width is refused by the walk, with the rule `zfill-width-fits`, and again where the builder makes the call, with a
  typed build error that names `length`. A width the rows decide, and any width made of literals that is not one numeric
  literal, is wrapped where the builder makes the call in a check that reads the widths before the call pads, and ends the
  run with the limit `ZfillCharacters` and the width it passed. The check gives each value on unchanged, so that what Polars
  gives of a table of no rows, of no group and of a group by is what it gives without it. Every collect of a plan the
  builders made reads the check's error back as the typed limit, so a preview, the counted rows of a step, the working rows
  and a column another node makes all answer with the limit and not with Polars' words.
- **A `repeat` count the rows decide that is null or negative.** Polars' streaming engine reads the count as the first
  value of a column and unwraps its conversion to a size, so it panics where Python's in-memory engine refuses the count
  with an error. The builder wraps a count that is no literal in a check that reads the first value as the streaming
  engine does, and refuses what it cannot read in the in-memory engine's words: `could not parse value '-1' as a size.`
  for an integer, and the integer dtype the in-memory engine expects for a count of another dtype that is no size. A
  count the streaming engine reads, a float that is a size among them, is given on unchanged, so nothing Polars takes is
  refused. A literal count is left to Polars, which reads a literal before it resolves the repeat's schema, and to the
  rule `range-is-valid`.
- **An `extend_constant` count the rows decide that is null, negative or no number.** Polars' streaming engine unwraps
  the conversion of the count to a size, so it panics (`crates/polars-stream/src/nodes/repeat.rs`) where the in-memory
  engine refuses with an error. The builder wraps a count that is no literal in a check that reads its first value as an
  unsigned 64-bit integer and refuses what it cannot read, a null as `n can not be None for extend_constant.` and a
  number below `-1` or a string that is no integer as the failed conversion; a float above `-1` is truncated toward
  zero, as in the in-memory and the streaming engine. A literal count is left to the rule `range-is-valid`.
- **A group by that counts its groups, where no key depends on the table and one is not one value.** The streaming
  engine sizes the groups from a column of the table, and where every key is independent of the input and every aggregate
  reads no column, as `len` does, the table has been pruned to no column and the plan panics. The engine does not guess
  which keys those are from the shape of the document, which no walk's count reckons as Polars does. Where it builds a
  group by finished with `len` it asks what Polars' lowering of the groups asks of each built key. A key depends on the
  table where it reads a column, selects columns, takes the table's length, stands in a window over the table's rows
  (`over`, with any mapping or order) or in a rolling window, or takes the field of a struct that no expression of its own
  makes; the body of an `eval` is not looked into, and that of a struct evaluation only for a column or the length. A key
  that does not is Polars' to plan apart only where it is one value, which is what `Expr::meta().is_scalar` says of its
  height against the schema of the table the step reads, so a key that unnests a struct, which Polars cannot resolve without
  that table, is resolved against it, and a key it still cannot resolve is not one value. If no key depends on the table
  and one is not one value, the step is refused by the rule `group-keys-depend-on-the-table` before Polars is asked, as a refused
  step of the run: the refusal travels as the cause `NotAllowed`, with the rule as its source and the key that makes it
  as its location, from the engine through the worker's report to the view, as the refusal of a walk does. A range, a
  repeat or a linear space, a connected list, a literal's head or tail or slice or unique values, a literal clipped or tested
  between bounds of which a range is one, a condition of a range, the value counts of a literal or of a call that are unnested,
  and what is made of them value by value are not one value; a literal, the sum or the largest of values, a literal's elementwise
  methods, casts and string methods, and a condition of literals are, whatever is made of them. A literal in a window over a
  literal, depends on the table, as Polars takes it, and is Polars' to take. A key that reads a column, and a group by that
  aggregates a column, a literal or nothing, give the plan something to read or a plan that is not made so, and are Polars' to
  take. A window in a key or an aggregate, where no column is read, is the next rule's.
- **A window in a group by that reads no column of the table.** Where no key, condition of `having` or aggregate reads a
  column and one key is not one value, Polars plans the groups from a table it has pruned to no column, and sizes the
  rows of a window from no column. A window in an aggregate or in a condition, where the keys make more groups than the
  table has rows, reads past what it holds and ends Polars' process with a segmentation fault in its in-memory and
  streaming engines (the engine's own process aborts), so `group_by(pl.int_range(0,
  3)).agg(x=pl.lit(1).sum().over(pl.lit(2)))` of a table of no rows ends it. A key that is a window which gives one
  value of values that are not one value, as the sum, the first or the largest of a range over a literal partition does,
  is given that value once and the bytes of memory that held nothing for the rest:
  `group_by(pl.int_range(3).sum().over(pl.lit(2))).len()` makes keys that change from one run to the next, and no error.
  The window of a literal, a running sum of values, a window that explodes its groups and a window that reads a column
  are sized from their own height and written whole. A call that finishes the group by and aggregates every column, as
  the sum, the first values, the head and `all` do, reads the table, so no window stands without a column in a group by
  they finish; `len` and `agg` are the finishes that may read none, and the rule reads only their aggregates.
  `polars.len` is not catalogued, and Polars' own analysis reads `pl.len()` as a read of the table's rows; once it is
  catalogued, `group_by(pl.int_range(0, 3)).agg(pl.len(), x=pl.lit(1).sum().over(pl.lit(2)))` ends Polars' process the
  same way, so the rule must be revisited then. The engine asks Polars' own analysis of the keys, the conditions and the
  aggregates, against the table the step reads, where it builds the group by, and refuses it by the rule
  `group-window-reads-the-table`, located at the key, the condition or the aggregate that holds the window, before
  Polars is asked. The rows the table has are not known where the group by is built, so the refusal does not wait for a
  count that is more than the rows: it is stricter by design where the keys make no more groups than there are rows,
  which the grid names. The grids `group_window` and `window_keys` hold it to Polars, each cell asked in a process of
  its own, for a call that ends its process cannot be asked in the test's; the keys of a window are those of the
  catalogue's calls that make a count of values, its functions those the catalogue's calls that keep or take one value
  of a numeric literal, and every call that finishes a group by follows the window of its condition or its keys. The
  second grid of the first module holds the window in the condition of `having`; `window_keys` holds the keys Polars
  gives to the values of the same keys made a column by a select, which is how it shows that a key's values are ones
  Polars never wrote.

What each of these refuses is held to Polars by a grid in
[`crates/dageist-polars/fuzz/tests/grids/`](../crates/dageist-polars/fuzz/tests/grids/main.rs): the width and the count, at
and past the edge, as literals and from the rows, in every context and over a table of no rows and of three; and the
keys beside every finish of a group by. Polars is asked of each cell by a plan written by hand, for the engine's own
plan holds the checks, and where a cell is refused by the engine and taken by Polars a line says why. The worker's tests send
each through the real process and hold that the refusal is typed and the worker still runs.

These refusals are about what Polars panics on, not about how much a call may make. The memory a query may take, and the
threads it may use, are settings the worker is started with (issue #343) and are Polars' own to bound, so the engine
estimates no memory of a call and refuses no range, repeat, padding, split or sample with replacement for its size, `str.zfill`
alone holding its width to the 65,535 characters Polars writes the zeros of, as it panics past them. What follows from that
for a probe is in [the how-to](how-to.md#ask-polars-only-a-size-you-have-counted).

### The Names An Expression Is Written Under

`alias` and the methods of `name` change what an expression is called, and so the name of the column a step writes: `alias`
gives it the name it is given, `name.prefix` and `name.suffix` add to it, `name.strip_prefix` and `name.strip_suffix` remove the
prefix or the suffix once where the name has it, `name.to_lowercase` and `name.to_uppercase` change its case, `name.replace`
replaces every match of a pattern in it, and `name.keep` gives it back the name of the first column the expression reads. They
are built as Python Polars 2.2.0 builds them: the entries of `name` are the native methods of the same names, and `strip_prefix`
and `strip_suffix` are Python's `name.map` of a function that calls `removeprefix` or `removesuffix` on the name, which the
builder writes as the same function in Rust, for a document holds no Python function. `name.map` and `name.map_fields` stay left
out, as they take one. `prefix_fields` and `suffix_fields` do not change the name of the column but the names of the fields of
the struct it holds, and are in the family of structs.

What each does to a name, as the walk follows it along an expression, where the method that came last
decides:

| Call | The name after it |
| --- | --- |
| `alias(name)` | `name`, whatever came before, `col("a").alias("b").name.prefix("p_")` is `p_b` and `col("a").name.prefix("p_").alias("b")` is `b` |
| `name.prefix(p)`, `name.suffix(s)` | the name with `p` before it or `s` after it, an empty name unchanged |
| `name.strip_prefix(p)`, `name.strip_suffix(s)` | the name without `p` at its start or `s` at its end, once, where it has one |
| `name.to_lowercase()`, `name.to_uppercase()` | the name in the case Rust gives its characters, `ß` is `SS` in upper case |
| `name.replace(pattern, value, literal)` | the name with every match replaced; a `$` in the value is a group where the pattern is a regular expression and a literal string where `literal` is set |
| `name.keep()` | the name of the first column the expression reads, in the order of its root's arguments and then each later call's |
| `name.prefix_fields(p)`, `name.suffix_fields(s)` | the name is the column's own; the fields of the struct, at its top, are named with `p` before them or `s` after them, a struct inside a field keeping its own fields |

The walk carries the names the expression writes, one for each column, and one root, the column `name.keep` goes back
to. A selection of several columns, `col` of several names or of `more_names` and the unnest of a struct of several
fields, gives each its own name, and a method of `name` is applied to each: `prefix` adds to every name, `keep` gives
the list of the columns read, and `alias` of several columns writes its name for each, which Polars refuses as an output
name repeated. Polars drops a name it has met, so `col("a", "b", "a")` is the two columns `a` and `b`. A call given the
several columns of a `col` as an input writes one column or as many as the columns: the horizontal functions,
`coalesce`, `concat_str`, `concat_list`, `concat_arr`, `struct`, `cum_sum_horizontal` and the concatenation of lists
make one function of every column their inputs expand into, so they write one column, named for the first of them, and
the root is that column, where an operator, `corr`, `arctan2`, `format` and the rest are made again for each column, so
they write each. Polars decides which a call is in `function_input_wildcard_expansion` of its `polars-plan`. The root is
the first column Polars finds in the expression, in the order it reads it, which is the order of its arguments as the
catalogue declares them, not as a document gives them: `col("a")` before its arguments, a `duration` or a `datetime` by
its weeks, days and hours or its year, month and day, `over` by the function, then `partition_by`, then `order_by`, a
`filter` by its predicates and then its constraints, and a `when` by the values of its `then` and its `otherwise`, in
the order written, then its predicates from the last to the first, where the key of a constraint is a column read before
its value. It is one of four things, a column that is named, several columns that are named, each kept under its own
name, columns the walk cannot name the first of (a pattern, a connected list, a root not chosen yet) and none,
which is an expression that reads no column. The walk says no names where it cannot tell: a `col` that picks columns by
a pattern, for it reads no pattern against a table's columns
([#419](https://github.com/bj-data-eng/dageist/issues/419)), a `name.replace` whose pattern is a regular expression the
walk does not read, which holds a character a pattern gives a meaning to or a value that holds a `$`
([#420](https://github.com/bj-data-eng/dageist/issues/420)), and a `keep` that follows one of those. The grid counts the
cells where the walk gives no name, with a `Known` line. What the walk does know is held to the names Polars resolves,
at the expression's root and after each later call, in the grid `output_names`, in each of the engines, on a table
with rows, one with none and one of nulls, and where the walk gives no dtype, as after a selection of several columns,
the names are still compared. Where the expression is in the aggregates or the predicates of a group by, the names
are those Polars resolves of the expression under a prefix that its keys cannot repeat, as its dtype is.

The walk's names are what it uses to pair a join's keys, to name the fields of `polars.struct` and the columns a group by gives, and to
ask whether two items write one name, which for items that name no field waits for
[#161](https://github.com/bj-data-eng/dageist/issues/161). A struct's fields that `prefix_fields` or `suffix_fields` name
are what a field read after them is looked up in: `col("s").name.prefix_fields("p_").struct.field("x")` is refused by
`field-is-of-the-struct`, and `field("p_x")` is the field.

What Polars refuses of them whatever the rows has two rules:

- `alias-is-no-join-key`: Polars refuses `alias` anywhere in a join's key, whatever the rows, and says of an `alias` `'alias' is not
  allowed in a join key, use 'with_columns' first`; so it refuses `row_index`, `ones` and `zeros`, which Python makes with an alias.
  The methods of `name` are no alias, and a key may hold them after a column it reads.
- `name-keep-needs-a-column`: Polars refuses `name.keep` of an expression that reads no column, one made of numeric or
  string literals, the count of rows, or a range of numeric literals, with ``name.keep_name` expected at least one
  column name`.

A pattern of `name.replace` that Polars cannot read is refused by `pattern-is-valid`, as the patterns of the string
methods are, and `literal` makes it a literal string. `prefix_fields` and `suffix_fields` of anything but a struct are
refused by the tables, as Polars refuses them, and so is a list of structs.

What each of them is in a select, with the dtype of the column it names: every call keeps the dtype of what it follows, so the
walk's dtype is the one of the expression before the call, and the name is the one the table above gives.

### The Functions That Select A Column Or Read The Table By Index

`polars.row_index`, `ones`, `zeros`, `first`, `last` and `nth` are top-level functions in the Start family, each built
as Python Polars 2.2.0 builds it. `row_index(name)` is `int_range(len(), dtype=<the index dtype>)` under the name it is
given, `index` where there is none: a `UInt32` of the index of each row from 0, as many values as the table has.
`ones(n, dtype)` and `zeros(n, dtype)` are `repeat` of the one or the zero that Python makes for the dtype, named `ones`
and `zeros`: the number for an integer, a float and a decimal, whether it is non-zero for `Boolean`, its digit for
`String`, and a list or an array of the value of its elements, once or as wide as the array is, a null where the
elements have none. A `Float64` is the dtype where none is given. The count is taken as `repeat`'s is: `n` is one value,
an integer literal without an explicit dtype is known to the walk and its count of values is worked out as a repeat's
is, and a negative count is refused by `range-is-valid`. Python's `eager` is in the signature and is never offered, as
`repeat`'s is. A document holds no word for a decimal or an array, so no step gives one as
the dtype yet, and the builder follows Python for them all the same.

Since the first three are made with an alias, what Polars refuses of an alias holds for them: `alias-is-no-join-key` refuses them
in a join's key, and `name.keep` after them is refused by `name-keep-needs-a-column`, for they read no column. In a pivot's
aggregate Polars reads `len()`, and so the count `row_index` makes, as a read of the values of the group, so the rule finds a name
to keep there and does not refuse it.

`first()` and `last()` are the selectors of the first and the last column of the table, and `nth(*indices, strict)` the
selector of the columns at the indices, in the order written, counted from the end where an index is negative. Given
names, `first` and `last` are `col(*names).first()` and `.last()`, which the catalogue offers already as two entries, so
the parameter `columns` is in the signature, is built as Python builds it and is not offered. Polars resolves the
indices against the schema of the table the expression is resolved on, which is the table a step starts from, and the
other table for a join's `right_on`: the walk reads them against the schema it is given, and gives the name and the
dtype in full of the column at an index, as a `col` of the column would, where the index picks one. Where it picks
several columns it gives each its name, in the order written, and no dtype, as `col` of several names does, and it says
so where it cannot go on, as it does for those (see [#419](https://github.com/bj-data-eng/dageist/issues/419)); where it
picks none, as `nth()` and an index the table lacks that `strict` set to false leaves out do, Polars makes no expression
of it and the walk says it gives none. A call given what gives no expression gives none as well, and so does what
follows it, unless Polars takes the columns of all the call's inputs as its inputs: the walk leaves such an input out of
the arguments of a function of several expressions that flattens its inputs, where an argument, or the receiver of
`list.concat`, gives an expression, and out of the predicates and the constraints of a condition or a filter where they
are more than one, which Python joins with `all_horizontal`; one predicate alone that gives no expression makes the
condition give none. Polars flattens the keys of a window's order where they are more than one, and the receiver of
`list.concat`, as well, and the walk gives none there, as it does for a function that flattens its inputs and is given
only inputs that give none (see [#419](https://github.com/bj-data-eng/dageist/issues/419)). Two indices that are one
column, as `1` and `1` or `0` and `-3` of three columns, are refused by Polars where it expands the indices, with
"duplicate column name", and the walk, which gives the two columns no dtype, leaves it to Polars with the other outputs
of one name ([#161](https://github.com/bj-data-eng/dageist/issues/161)).

What Polars refuses of them whatever the rows has three rules:

- `column-place-is-in-the-table`: `first` and `last` need a column, and `nth` is given indices from `-n` to `n - 1` of a
  table of `n` columns, unless `strict` is false, which leaves out the indices the table does not hold. Polars refuses
  any other with "cannot get the n-th column when schema has m columns", whatever the rows, and it refuses `first()` of
  a table of no column.
- `one-or-zero-fits-the-dtype`: `ones` and `zeros` are given a dtype Python has a one or a zero for: an integer, a
  float, `Boolean`, `String`, a decimal that holds the value, or a list or an array of them. Python has none for `Date`,
  `Datetime`, `Time`, `Duration`, `Null`, `Binary`, `Categorical`, `Enum` or a struct, and refuses it with "invalid
  dtype for `ones`" for `ones` before it asks Polars, whatever the rows. A list or an array of a dtype that has none is
  taken by Python, which fills it with nulls.
- `pivot-aggregate-reads-no-column`: a `pivot` aggregate reads its values with `pl.element()`, `first()` or `nth(0)` only.
  Polars takes `first()` and `nth(0)`, `strict` set or not, there as it takes `element()`, and refuses every other form
  of `first`, `last` and `nth`, a name given to `first` or `last`, `last()`, and `nth` of another index, of several
  indices or of none among them, whatever the rows; the walk gives the first two the dtype of the column the pivot takes
  its values from, as it gives `element()`.

The grids [named_and_indexed.rs](../crates/dageist-polars/fuzz/tests/grids/named_and_indexed.rs) hold each function to the
names and dtypes Polars resolves and to what it refuses, in each of its engines, on a table with rows, with none, with
every column all null and, where a cell can be built on it, with no column: the index with the strings it is named by,
`ones` and `zeros` with every dtype a document writes, the forms of the count, the integer literals without an explicit
dtype among them, and a call or a name method after them, the columns of every class and every time unit at each index
of the table, with a call after them and with `polars.col` as a control, `first` and `last` given names and patterns,
the indices of `nth` counted from the table's width, with `strict` unset, true and false on tables of five, two and one
columns, every function in every context with a call that keeps the dtype, one that folds to one value and a name method
after it, beside other items of a select and a `with_columns`, in a pivot's aggregate, and in each parameter of a step
of the list that takes an expression, alone or in pairs under a name, which the catalogue says, and what gives no
expression, held by a holder of predicates and constraints, a function that flattens its inputs and a control, each
given such an input, a call given one and an unnest of a struct of no field. The grid of the count of a repeat crosses
each entry the catalogue counts as a repeat. What the walk and Polars part on is a `Known` line, and each is told by the
cells it names: the several columns and none, the duplicate names of a select, a count that is the table's rows, a
window over a count of values and the pivot's aggregate that gives many values, which the rules
`window-input-is-not-counted`, `values-meet-in-count` and `pivot-aggregate-gives-one-value` refuse whatever the table,
what a table of no rows has no row to evaluate for, a name that `first` or `last` is given that the table lacks, which
the walk does not look up for any function that takes one, the dtype in full after a call that keeps a dtype
([#425](https://github.com/bj-data-eng/dageist/issues/425)), a literal count with an explicit dtype that the walk does
not read ([#254](https://github.com/bj-data-eng/dageist/issues/254)), a null with an explicit dtype as a count
([#228](https://github.com/bj-data-eng/dageist/issues/228)), the indices of the steps that Python resolves on a table
one column wider, and the streaming engine's panic on a group by whose key is a repeat or on a join whose key a method
of `name` renames (a Polars bug candidate, [#292](https://github.com/bj-data-eng/dageist/issues/292)).

### The Steps That Slice And Number A Table

Thirty-seven more steps of a lazy frame are in the family Steps beside `filter`, `sort` and `rename`, each under
Polars' own name: `reverse`, `head`, `limit`, `tail`, `slice`, `first`, `last` and `gather_every` keep some of the
rows, `top_k` and `bottom_k` keep the rows whose keys rank highest or lowest, `unique` keeps each different row once,
`clear` keeps the schema and holds no row or rows of nulls, `drop` removes columns, `drop_nulls` and `drop_nans` drop
the rows that hold a null or a NaN, `fill_nan` fills the NaN of the floating-point columns, `fill_null` fills the
nulls of the columns it picks, `shift` moves every column down or up, `cast` casts columns to other dtypes, `explode`
turns the elements of a list or an array into rows, `unnest` turns the fields of a struct into columns, `unpivot`
turns columns into rows of a name and a value, `remove` removes the rows that every predicate is true of, `gather`
takes the rows at indices, `select_seq` and `with_columns_seq` are `select` and `with_columns` that run their
expressions one after another, and `with_row_index` puts a count of the rows first, and the ten frame aggregates
`max`, `min`, `mean`, `median`, `sum`, `std`, `var`, `quantile`, `null_count` and `count` reduce every column to one
value. They are built as Python Polars 2.2.0 builds them, and the hints are where the plain words go.

A step's result is a table, so the number of its rows is not stated before execution, as it is for
the methods of an expression that give as many values as the data decide: the engine reads the
schema from Polars and counts the rows a step kept of those it was given when it runs the working
window, and the next step is given the table that one gave. A `tail` of three rows then a `head` of two
is two rows, as the report counts them.

What Polars does with each is what the document tests say, and some of it is not what a name suggests:

- `head`, `limit` and `tail` take `n`. `head` is the slice of the first `n` rows and Python gives a slice
  its length as an integer of the platform, so a count above 32 bits keeps every row and a negative one is
  refused as `ValueError`; `tail` takes an index, an unsigned 32-bit integer, so a build refuses a negative
  one and one above it, as Python refuses it as `OverflowError`. `limit` is `head` under another name, and
  both are offered because both are Polars' names. `slice` takes a signed `offset`, counted from the end
  where it is negative, and a `length` that is an integer of the platform and is not given is the end of
  the table, whatever the `offset` is; a negative length is refused. `first` is the slice of the first row
  and `last` the tail of one, so a table with no rows has none.
- `gather_every` takes `n` and `offset` as unsigned integers and gathers the rows `offset`, `offset + n`,
  and so on, of every column. Polars refuses an `n` of zero at execution. Python runs it, as it runs every
  step that selects over every column, beside a column of its own that holds an empty struct for each
  row and is dropped after, so that a table of no columns keeps the height it gathers, and the build does
  the same. It runs `reverse` that way too, so a reverse of no columns keeps its rows.
- `top_k` and `bottom_k` take `k`, an unsigned 32-bit integer in the binding, which Python refuses when negative or
  above its range as `OverflowError`, and `by`, a list of expressions, with `reverse`, one Boolean for every key, or a
  list with one Boolean for each key, as `key-flags-are-one-for-each-key` holds. They keep the `k` rows whose keys rank
  highest for `top_k` and lowest for `bottom_k`, or every row where the table has fewer, preferring a key that is not
  null to one that is whatever `reverse` is. The rows kept are the table's, every column in its dtype, so the step keeps
  the schema of the table; which of the rows that tie are kept, and the order of the rows kept, are not promised. An
  empty `by` is accepted: Polars, probed in the in-memory and the streaming engine, keeps the first `k` rows of a table
  in its order and none of a table with no rows, where `top_k_by` and `bottom_k_by` of an expression given no key panic.
- `drop` takes its columns by name, as Python's `*columns` does, each name taken as a pattern where it
  is one, and refuses a name the table lacks only where `strict` is true. Dropping every column leaves a
  table with no column and the rows it had.
- `drop_nulls` looks at every column unless it is given a `subset`, and `drop_nans` at the floating-point
  columns; a name the table lacks is refused. Given a `subset`, `drop_nans` takes a column Polars can test
  for a NaN, and refuses another at execution, with the words of `is_nan`: an integer holds no NaN and
  is no reason to drop a row, a `String` is refused. The walk says so beforehand, by asking the tables
  of `is_nan` for each column the `subset` names. It and `quantile`, among the frame aggregates below, are
  the steps the tables judge by the method that Polars makes of them. A `subset` that is empty looks at no
  column.
- `fill_nan` takes `value` as Python makes it of a numeric value, a string, a Boolean or `None`: a literal
  without an explicit dtype, which Polars fills the NaN of each floating-point column with, and where
  it is a string the column becomes a `String`. An integer or a `String` column holds no NaN and keeps
  its dtype. Python also takes an expression, which the step does not: the tables hold no
  context for it.
- `with_row_index` gives a `UInt32` column named `name`, which is `index` unless it is told, first, counting
  from `offset`, which Python's binding passes on as an unsigned 32-bit integer, so it refuses a
  negative one or one above it. Polars refuses a name that a column of the table has already, with
  `duplicate column name`.

`polars.concat` takes several tables, which no step takes, and is not catalogued yet, with its reason in
`left_out.rs`.

#### The Frame Aggregates

Python builds each of `LazyFrame.max`, `min`, `mean`, `median`, `sum`, `std`, `var`, `quantile`, `null_count`
and `count` from the native frame method, and not from `pl.all().<method>()`, so the table has one row and the
columns it had. It runs the native method beside a column of its own, as it does `gather_every` and `reverse`,
so a table of no column gives the one row of no column, in the in-memory and the streaming engine, where the
native method alone gives it as many rows as it had, or none; the build does the same. Polars resolves a
column whose dtype the method does not compute to a null of that dtype, where the method of an expression of
that name refuses the dtype: the sum of a `String`, of a `Date`, of a nested column and the mean of a `String`
are nulls here and refused by `Expr.sum` and `Expr.mean`. So no step refuses a column by its dtype, and the
dtype a column gets is the one Polars resolves, which the engine reports and the walk does not claim, because
a step holds no expression for it to give a class to. What each gives, as Polars 2.2.0 resolves it in the
in-memory and the streaming engine, on a table with rows, with none and with every value null:

| Step | Gives | In the method of an expression |
| --- | --- | --- |
| `max`, `min` | the dtype of the column, whatever it is, a list, an array, a struct and a `Null` included | the same |
| `mean`, `median` | a `Float64` for integers, a decimal and a Boolean; a float as itself; a `Date` as a `Datetime` in microseconds; a `Time`, a `Datetime` and a `Duration` as themselves; any other dtype as itself, with a null for its value | the same where it takes the dtype; a `String`, a binary, a categorical, an enum and the nested dtypes are refused |
| `sum` | what `Expr.sum` gives: an `Int64` for the integers of 8 and 16 bits, signed or not; a `UInt32` for `Boolean`; a decimal of 38 digits and the scale it had; the integers of 32 and 64 bits (`Int32`, `Int64`, `UInt32` and `UInt64`), the floats and a `Duration` as themselves; any other dtype as itself, with a null for its value | the same where it takes the dtype; a `String`, a `Date`, a `Time`, a `Datetime` and the nested dtypes are refused |
| `std`, `var` | a `Float64` for integers, a decimal and a Boolean; a float as itself; any other dtype as itself, a `Date`, a `Time`, a `Datetime` and a `Duration` included, with a null for its value | the same where it takes the dtype; the rest are refused |
| `quantile` | a `Float64` for integers and decimals; a float as itself; a `Date` as a `Datetime` in microseconds; a `Time`, a `Datetime` and a `Duration` as themselves; a Boolean and any other dtype as itself, with a null for its value | the same, but that a Boolean is a `Float64`; a `String` and the rest are refused |
| `null_count`, `count` | a `UInt32` for every dtype | the same |

`std` and `var` take `ddof` as the methods of an expression do, a byte, which Python refuses outside 0 to
255 as it turns the number into one; the catalogue refuses it when it builds the step, as it does for the
methods of an expression (issue [259](https://github.com/bj-data-eng/dageist/issues/259)). `quantile` takes its share as the method
of an expression does, a numeric value or one value of an expression, and one of the six interpolations.

Polars reads the share once for each column it computes a quantile of, which are numeric values, decimals and the
temporal dtypes, and refuses it with the words of `Expr.quantile`: a share that is no number, or the rows of a
column where one value is wanted. It reads it for none where the table holds only `Boolean`, `String`, null and
nested columns, and then allows whatever the share is. The walk asks the table of `Expr.quantile` for each
column that Polars computes, with the share it is given and the interpolation, and asks one value of the share
as it does a parameter of a method that reads one. A share outside 0 to 1 is refused by Polars as the method of
an expression refuses it, and the walk reads no value of a share (issue
[224](https://github.com/bj-data-eng/dageist/issues/224)).

#### The Steps That Fill, Shift, Clear And Unique

`shift`, `fill_null`, `clear` and `unique` are built as Python builds them, and no new kind of parameter or role is
needed: their parameters are the counts, fillers, strategies and keys of the methods of an expression of the same names.

- `shift` takes `n`, one value, `1` unless it is given, and `fill_value`, one value, for the positions the shift
  vacates. Python builds it as `_height_preserving_select(lambda e: e.shift(n, fill_value=fill_value))`: the method of
  the expression over every column but a column of its own that holds an empty struct for each row and is dropped after,
  so a table of no columns keeps its rows, as `gather_every` and the frame aggregates do. Both parameters stand where
  they stand in a select, so the walk asks the table of `Expr.shift` for each column, with the count and the fill the
  step is given, through a select of those methods that it walks as a document would: a refusal of a column is the
  step's. The dtype shifted and the dtype of the fill have none in common where a list, an array, a struct, a binary, a
  categorical or an enum is shifted with a numeric literal without an explicit dtype; where a binary, a categorical or
  an enum is shifted with anything but no fill, a string, a null of the dtype Null or a value of its own dtype, that is
  with a numeric value, a Boolean, a decimal, a `Date`, a `Time`, a `Datetime`, a `Duration`, a `List`, an `Array` or a
  `Struct`, as a literal without or with an explicit dtype, or a null of such a dtype; and where a value of a binary, a
  categorical or an enum fills any column but a `String`, a column of the dtype Null and one of its own dtype. The rule
  `shift-fill-meets-the-shifted-dtype` refuses these, whatever the count and the rows. The release that follows Polars
  2.2.0 refuses all of them at schema resolution, except a struct shifted with a numeric literal without an explicit
  dtype, which it resolves to the dtype of the number, an upcast it marks to raise an error in 3.0; Polars 2.2.0 does
  not refuse any of them at schema resolution, and at execution it refuses some, panics on some and gives a column for
  others. A list, an array or a struct shifted with a value of a class of the tables is left to the tables, which refuse
  a string as the fill of a list or an array, as Polars does.
- `fill_null` takes `value`, or `strategy` in its place with the `limit` of how many in a row it fills, and the Boolean
  `matches_supertype`, true unless it is given as `False`. Python refuses a value and a strategy given together, neither
  of them, and a `limit` beside anything but the strategy `forward` or `backward`, before it asks Polars, in the step
  and in the method of an expression alike; the rules `fill-null-takes-a-value-or-a-strategy` and
  `fill-null-limit-needs-a-direction` say so, and the catalogue refuses a negative `limit` or one past an index of 32
  bits when it builds the step, as it does the other counts the binding bounds (issue
  [259](https://github.com/bj-data-eng/dageist/issues/259)). Python picks the columns it fills by the Python type of
  `value`: where it is a numeric value or a Boolean written alone, as the document writes a `polars.lit` of a numeric value or a
  Boolean without an explicit dtype, it fills the columns of the dtypes of that type and the dtype Null and keeps the
  rest as they are: the integers of 8 to 128 bits, signed and unsigned, the floats and the decimals for a numeric value where
  `matches_supertype` is true, `Int64` for an integer and `Float64` for a float where it is `False`, and `Boolean` for a
  Boolean. Any other `value`, an expression, a literal with an explicit dtype among them, and every strategy fill every
  column by the method of an expression, in a select with the column of height. The document tells the two apart as
  Python's source does, by whether the number or the Boolean has an explicit dtype; once the expression is built it
  cannot, so the step is given what the document wrote beside it. The walk and the build pick the columns from one
  place, `dageist_catalog::fill`, and the grids of the dtypes hold the pick to the methods of Polars that Python's
  source would call, for each way of giving `value` and each setting of `matches_supertype`. Python reads
  `matches_supertype` only for a numeric value or a Boolean written alone, and ignores it for an expression, so a value with an
  explicit dtype is one step under every setting: the grid of the dtypes asks it under each as the control, and the
  grids that run a select after the step ask it once. The document cannot write a string, a `Date`, a `Datetime`, a
  `Duration` or a `Time` alone as the value of `fill_null`, which Python picks the columns of that dtype by, and its
  text form reads `pl.lit(n)` of a numeric value or a Boolean as the bare number, as it does for the key of `unique`, so
  Python's `lf.fill_null(pl.lit(0))` and `lf.unique(pl.lit(5))` are not written; the grids name what they leave out,
  which issue [408](https://github.com/bj-data-eng/dageist/issues/408) tracks.
- `clear` takes `n`, `0` unless it is given: for none Python takes `limit(0)`, and for another count a table of the
  same schema whose `n` rows are all null, each column an empty one of its dtype extended by `n` nulls. It refuses a
  negative count as `ValueError`; the build refuses it as it refuses the other counts that Python's binding bounds
  (issue [259](https://github.com/bj-data-eng/dageist/issues/259)). The step makes the `n` rows at once, as Python
  does, and no count a grid asks is more than a hundred. A table of no column has no height to give them, so it
  keeps none whatever the count is.
- `unique` is the native step: `subset` is a list of expressions, each a column or a value Polars adds to the table as
  a column of its own for the rows to be compared by, and which therefore stands in a select; `keep` is one of
  `first`, `last`, `any`, the default, and `none`; and `maintain_order` is a Boolean. A table of no column gives one
  row where it has rows and none where it has none, so `unique` is the one of the four that does not keep the height
  of such a table, as Polars does not. A `subset` that is a list of no key is refused by the rule
  `unique-keys-are-not-empty`, and a key that is a numeric value or a Boolean written alone is none of the column names,
  selectors and expressions Python takes a key as, so the rule `unique-key-is-not-a-bare-value` refuses it as Python
  does, `cannot turn 'int' into selector`; a literal with an explicit dtype is an expression and is taken.

What Polars resolves as the dtype of each column of a table, as the grid of the dtypes holds it to the methods Python's
source picks. The two rows of a numeric value hold where `matches_supertype` is true, as it is where it is not given; where it
is `False`, an integer fills the columns of `Int64` alone and a float those of `Float64` alone, and the rest are as they
are. A value with an explicit dtype ignores the setting.

| Step | Gives |
| --- | --- |
| `shift`, `clear`, `unique` | the schema of the table, every column in its own dtype |
| `fill_null` by a strategy | the schema of the table, every column in its own dtype |
| `fill_null` of a numeric value | the columns it fills keep their dtype, a decimal becomes a decimal of 38 digits and the scale it had and a column of `Null` an `Int32`; the rest are as they are |
| `fill_null` of a float | a column of integers, or a decimal, or of `Null`, becomes a `Float64`; a float is as it is; the rest are as they are |
| `fill_null` of a Boolean | a column of `Null` becomes a `Boolean`; the rest are as they are |

#### The Steps That Cast, Explode, Unnest And Unpivot

`cast`, `explode`, `unnest` and `unpivot` are built as Python builds them, from the native methods of the frame, and each
changes the dtypes of the table as Polars resolves them.

- `cast` takes `dtypes`, which Python takes as a mapping of a column to its dtype, and calls the native `cast` of each
  pair, or as one dtype, and calls `cast_all`, which is the same for every column. It also takes `strict`, true unless
  it is given as `False`. Each pair is the method of an expression, `col(name).cast(dtype, strict=strict)`, so the walk
  asks the tables of `Expr.cast` of that column to that dtype, through a select it walks as a document would, and a
  refusal of a pair is the step's, at the pair that holds it, or at `dtypes` where one dtype is given. Its case is the
  column that is cast, with its dtype in the table the step receives, in either form of `dtypes`. Python collects the
  pairs in one mapping, so a column that is given two pairs is cast by the last of them, and the walk judges that
  one. The parameter is a kind of its own, `Kind::ColumnDtypes`, because the one parameter takes two shapes: pairs of a
  column and a dtype, as `rename`'s `mapping` takes pairs of a column and a name, or one dtype for every column, which
  no `Kind::Pairs` holds, and a second parameter `dtype` would not be Python's signature, which the inventory test holds
  the entry to. The host shows the kind to the view as pairs of a column and a dtype that also take one dtype, so the
  view draws a cast in the form its document holds: as its pairs, after the word `each column`, or as `every column →
  Float64`. The word opens a list that turns one form into the other, by the edit that sets the whole argument, which
  the engine makes like any other: a cast of pairs becomes a cast of the dtype of its first entry that has one, or else
  of `String`, which every dtype casts to, and a cast of one dtype becomes pairs with no entry, since one dtype for
  every column names no column. A dtype key, a `Schema` and a dtype expression as `dtypes` wait: the step names its
  columns, as `drop` does. The dtypes a pair is cast to are those a document has a word for, among them a `Datetime` and
  a `Duration` in each time unit and a time-zone-aware `Datetime`, and a `List`: a decimal, a binary, a categorical, an
  enum, an array and a struct have none, so no document casts to one.
- `explode` takes `columns`, one column, and `more_columns`, any number of others, that are exploded together, and the
  Booleans `empty_as_null`, false unless it is given, and `keep_nulls`, true unless it is given as `False`. A column is
  a list or an array, and Polars gives its elements as rows: the column then has its inner dtype. A column of any other
  dtype is refused by Polars with `explode operation not supported for dtype` when the table has a row, and where it has
  none Polars takes it and gives the column as it was, so the rule `explode-takes-lists-and-arrays` refuses it for both,
  as stricter than Polars where there are no rows, by design. `columns` and `more_columns` are one union of names, so a
  name written twice is one column, and a list of no column, with none in `more_columns`, is refused by Polars at schema
  resolution with `no columns provided in explode`, whatever the rows, which the rule `explode-takes-a-column` refuses.
  That the columns exploded together hold lists of one length on each row is what the rows decide, and the grid names it
  with a `Known` line.
- `unnest` takes `columns`, `more_columns` and the `separator`. A column of the step is a struct, which Polars refuses
  otherwise at schema resolution (`unnest-takes-structs`), and its fields become columns at its position, named by the field,
  or by the name of the struct, the separator and the field where a separator is given. A name that is made twice, as a field
  named as another column the step keeps or as a field of another struct, passes schema resolution as it is and is refused at
  execution, whatever the rows, so the rule `unnest-fields-meet-no-column` refuses it. Where `columns` is left out every struct
  of the table is unnested, and where it is a list of no column, with none in `more_columns`, none is. As for `explode`, the
  names of `columns` and `more_columns` are one union.
- `unpivot` takes `on`, `index`, `variable_name`, `value_name`. The two names it gives are `variable` and `value` where it
  is given none, and are two names that no column of the table has, whether the step reads it as `on`, as `index` or leaves it
  out, which Polars refuses with `duplicate column name` at schema resolution (`unpivot-names-meet-no-column`). The
  columns it turns into rows are given as one `value`, whose dtype Polars resolves by taking the supertype of their
  dtypes one after another in the order of `on`, from the dtype Null, whatever their number, so that three columns of
  which every two have a supertype may have none all three, as the supertype of integers of each signedness is one of 128 bits,
  which has none with a `Date`, and the order decides some. The walk takes the dtypes in that order and does the same:
  it takes the supertype of the dtype it has found and the next column's as the tables say of `polars.coalesce` of two columns of them,
  whose refusals are the same, and which refuse two `Datetime` values of different time zones, whose supertype Polars
  does not find. Where the tables do not say the supertype of two columns, as of arrays of other widths, of structs of other
  fields and of an integer beside a decimal, the walk marks the step not known, in the words the coalesce of the two
  gives, and judges no column after them: the supertype Polars takes of arrays of other widths is a `List` and of an integer beside a decimal
  a decimal, and it panics where it resolves the schema of structs whose fields have no dtype in common, or a column
  after them that has no supertype with theirs. The grids cross an integer beside a decimal, in either order, alone
  and among three columns, and show the cells where the walk cannot tell and Polars allows with a `Known` line that
  cites the issue that tracks giving the supertype of a decimal (issue
  [413](https://github.com/bj-data-eng/dageist/issues/413)); where Polars refuses, the walk's not knowing is not
  allowing, and the cell counts as agreed. A struct of one field beside a numeric value has the struct as its supertype in Polars and is
  refused by the walk, as is a struct of two fields, which Polars resolves to the struct too and refuses only at
  execution, and for which the tables hold a refusal at rows. A binary, a categorical and an enum have no class (issue
  [237](https://github.com/bj-data-eng/dageist/issues/237)), so the rule `unpivot-values-share-a-dtype` reads them: they
  have a supertype only with a `String`, the dtype Null and their own dtype, a binary beside a `String` being a binary and a categorical
  or an enum beside a `String` a `String`, whichever comes first and whatever came before. Where the columns have no
  supertype Polars unwraps the failure at schema resolution and panics, where it is meant to refuse it, so the walk
  refuses the step, and the grids show those cells as refused by the walk and panicked on by Polars, a Polars bug
  candidate (issue [292](https://github.com/bj-data-eng/dageist/issues/292)). Two enums, and two categoricals, are left
  to Polars, which tells them apart by categories the walk does not read (issue
  [237](https://github.com/bj-data-eng/dageist/issues/237)). A `String` beside a binary resolves to a binary, and where
  the table has a value of a `Date`, a `Time`, a `Datetime`, a `Duration`, a decimal, a categorical, an enum, a list or
  an array beside them Polars cannot cast it to a binary at execution, which the walk, which models schema resolution,
  does not read (a Polars bug candidate, issue [292](https://github.com/bj-data-eng/dageist/issues/292)). A list or an
  array beside a `String` meets the same error at execution, and the walk refuses that pair, as it reads one through the
  tables, which hold no measurement of how Polars runs one, where it reads a binary, a categorical and an enum by a
  rule.
- A name written as a pattern, `^...$`, in the columns of these steps is taken by Polars as the columns it matches. The
  walk does not read which they are (issue [412](https://github.com/bj-data-eng/dageist/issues/412)), so it judges
  nothing of the columns of a pattern, and leaves them to Polars, which refuses an `explode` of a pattern that picks
  none or a column that is no list, an `unnest` of one that picks a column that is no struct, and panics where it
  resolves an `unpivot` whose pattern picks columns that have no supertype.

What Polars resolves as the dtype of each column:

| Step | Gives |
| --- | --- |
| `cast` of pairs | the column of each pair in the dtype asked, every other column as it is |
| `cast` of one dtype | every column in the dtype asked |
| `explode` | a list column is a column of its inner dtype, an array column the same, the others as they are |
| `unnest` | a column for each field of each struct, in the dtype of the field and at the position of the struct, the others as they are |
| `unpivot` | the columns of `index` as they are, `variable` a `String`, and `value` the supertype of the columns of `on` |

#### The Steps That Remove And Gather Rows, And Run In Order

`remove`, `gather`, `select_seq` and `with_columns_seq` are built as Python builds them, from the native methods of the frame.
None of them changes the dtype of a column: `remove` and `gather` give the table's own columns, and the two steps that run in
order give what `select` and `with_columns` give.

- `remove` takes the same `predicates` and `constraints` as `filter`, and removes the rows that they are true of together: Python
  builds it as the filter of `predicate.neq_missing(lit(True))`, so a row where a predicate is false or null stays, where a filter
  keeps only the rows where it is true. Several predicates are met with `and` first, a constraint is the equality of its column
  with its value, and a `remove` that is given none removes every row, as Python does, and is built as `clear` is. The walk judges
  the predicates in the context of a filter's, and a predicate that is no `Boolean` by the rule `filter-predicate-is-boolean`,
  though Polars' `remove` takes one, since it compares the predicate with `True` and so takes an integer or a string,
  which its documentation does not give; the grid names the cells as stricter by design, and the behaviour is a Polars finding
  (issue [292](https://github.com/bj-data-eng/dageist/issues/292)). The value of a keyword constraint is walked in no context, as
  a filter's is (issue [179](https://github.com/bj-data-eng/dageist/issues/179)). A predicate that is a count the data decide, as
  the first row of a column is, is refused as a filter's is (issue [232](https://github.com/bj-data-eng/dageist/issues/232)).
- `gather` takes `indices` and the Boolean `null_on_oob`, false unless it is given. Python takes the indices as an
  integer, as a list of integers, which it makes a series of `Int64`, or as an expression, which it selects from the
  table. The catalogue holds one parameter that is an expression of integers and takes a list literal of integers as
  well, a mark on the parameter and no parameter kind of its own, for the list is still an expression: a `polars.lit` of
  a list would give a column of lists, which is not what Python builds, and a kind of its own would be a new case in
  every function that reads a parameter's kind for the one parameter. The view does not draw the list, so the step is
  among the gaps it declares. Polars takes indices of any integer dtype, `UInt8` to `UInt128` and `Int8` to `Int128`
  among them, and refuses any other with `gather` indices must have integer dtype, at schema resolution: the rule
  `gather-indices-are-whole-numbers` holds it for the classes the tables have. An index may be negative, counting from
  the last row, a null index gives a row of nulls, and an out-of-bounds index is an error, `gather indices are out of
  bounds`, unless `null_on_oob` is set, in which case it gives a row of nulls. Whether an index is out of bounds is what
  the rows decide, so the walk allows it and the grid names the cells with a `Known` line. The dtypes and the names of
  the columns are the table's. A `LazyFrame` of indices is left out.
- `select_seq` and `with_columns_seq` take what `select` and `with_columns` take, and the walk reads them as it reads
  those, in the same contexts, with the same rules for the count of values and the dtypes of what is written. Two items of one
  name are refused by Polars where no field names them, and the walk allows them as it does for the steps they follow (issue
  [161](https://github.com/bj-data-eng/dageist/issues/161)).

What Polars resolves as the dtype of each column:

| Step | Gives |
| --- | --- |
| `remove` | every column as it is, with every row but those that every predicate is true of |
| `gather` | every column as it is, with the rows at the indices |
| `select_seq` | the columns of the expressions, in the dtypes `select` gives |
| `with_columns_seq` | the columns of the table and of the expressions, in the dtypes `with_columns` gives |

### The Pattern Kind

The string methods that look for or replace what matches a regular expression take their pattern as a
parameter of a kind of its own, so that the editor knows which parameters hold one, as the designer of
patterns will ([issue 96](https://github.com/bj-data-eng/dageist/issues/96)). Polars takes a pattern as an
expression, which may be a column of them, and the catalogue holds one given as a string literal: a column of
patterns is not offered. The pattern is Polars' own regex: Rust's `regex` crate, compiled with the settings
Polars compiles it with, which the engine does not repeat.

How the engine knows a pattern is valid is to ask Polars. `str.extract_groups` is the one method
that compiles its pattern when it is built, and not at execution, for the groups of the pattern name
the fields of the struct it gives. `check_pattern` builds that call on the string and gives Polars'
reason where it refuses, in Polars' words, which locate the error in the pattern: an unclosed group, an
unclosed class, a repetition whose end comes before its start, a group named twice, a flag or a property
that does not exist, an escape with nothing after it, or a regex that compiles to more than Polars' size
limit. The same compile is what a string method that takes a pattern runs at execution, so what it
refuses is, nearly always, what each would refuse, and the dtypes and the rows are not asked. Not always:
`contains` takes a fast path for a pattern that is a literal sequence, which it never compiles, so a very
large literal sequence written with a flag such as `(?s)` that Polars accepts there is refused here for
the size limit of the compile it does not make. A dependency on `regex` or `regex-syntax` was not needed.

- A pattern is refused where it is built, at the parameter that holds it, with Polars' reason, and
  where the walk asks, by the named rule `pattern-is-valid`, which says it in its own words followed by
  Polars': a step that holds a half-typed pattern is a document, and is reported as refused at the
  pattern, whatever follows it. A pattern is refused whatever `strict` says: that parameter is for a column of patterns,
  where a row's may be no pattern, and a literal one is held to what Polars accepts. The `strict` of `str.contains` and
  `str.find` is therefore kept in the catalogue for Python's signature and not offered, which a parameter's `offered`
  says, and the editor does not list it; that of `str.split` is offered, for a separator that is a column.
- The Boolean `literal`, where Polars has one (`str.contains`, `str.count_matches`, `str.find`,
  `str.replace` and `str.replace_all`), makes the pattern a literal string. The catalogue names it
  as the pattern parameter's `literal_parameter`, the build parses the pattern as a regular
  expression only where `literal` is not true, and the walk tells `offer` a pattern only where it
  is one. A pattern that no parameter makes a literal string, as that of `str.extract`, is always a
  regular expression.
- The kind is read from an entered string as the string entered, with no dtype. Whether it is
  a regular expression depends on `literal`, which the step knows and the slot does not, so
  the step says it, with its reason, where it is built.
- `str.split` takes its separator as an expression, which may be a column of patterns, so the
  separator is not of the pattern kind. A string literal as the separator is held to a pattern
  where `literal` is false, as one is; a column of them is Polars' to check at execution.

What the methods are, and the families that hold them. Each is Polars' own name with `str.` in front of it.
`str.contains` and `str.contains_any`, tests that give a `Boolean`, stand in Comparison with `str.starts_with`,
where a person who wants a filter looks first. `str.find`, `str.find_many`, `str.count_matches`, `str.extract`,
`str.extract_all`, `str.extract_many` and `str.extract_groups` are a family of their own, Search, since each takes
the pattern and gives what it found, an index, the indices, a count, a substring, the substrings or the groups, and
a method is swapped for another of its family that takes the same arguments, so the pattern stays when what is
wanted of it changes. `str.replace`, `str.replace_all`, `str.replace_many` and `str.escape_regex` give a string, so
they are in Strings, which has seventeen methods, two more than Trigonometry, and fewer than the longest list one
family of all the string methods would be.

What Polars does with each is what the tables say, and some of it is not what a name suggests:

- `str.find` gives the index in characters from the start of the string, as
  Polars does, and a null where there is no match. `str.count_matches` gives a
  `UInt32`, and every string method refuses what is no `String`, a `Null` among
  them, at the stage the tables show.
- `str.extract` takes a group number, `group_index`, whose default is 1, 0 the whole match and a group
  the pattern lacks a null. Python's binding takes it as an unsigned integer, so a negative one is refused by the build.
- `str.replace` replaces the first `n` matches and `str.replace_all` every one. Where the pattern is a regular
  expression, `$1` and `${name}` in what replaces stand for the substring a group of the match matched and `$$`
  for a dollar sign; given as a literal string, by `literal`, the string means what it says. `n` is an integer;
  where it is negative Polars replaces them all. Polars refuses a count above one of a pattern that has an ASCII
  punctuation mark, which it takes for a regular expression (one with none is taken as a literal string, as
  `literal` makes it), or of a value that is many values, and the tables measured the first match, so a limit
  holds it.
- What replaces is an expression, and Polars meets a string of one value that is an aggregate with each of the many
  values of it in a select, as it does the operand of any other string method, but not in the order key of a window or a
  key inside it, where its streaming engine refuses the lengths at every thread count, which a limit holds. A string
  literal beside many is refused by Polars for a table with no rows, and for the rows where a morsel of them has more
  rows than the literal's one (see the limit below), which the tables count as refused where they measure a column
  beside a literal, so the broadcast test measures the value with an aggregate of the column as the receiver.
  `str.replace_all` refuses a value that is null where Polars takes the value as one value, a literal, and in a morsel
  of one row where the streaming engine splits the rows into morsels, which depends on how many threads share them and
  how many rows there are; a limit holds it.
- `str.extract_groups` gives a struct whose fields are named by the groups of the pattern, the name a group has or its
  number where it has none, each a `String`. What it gives depends on the pattern and not on the dtype it follows alone,
  so the dtype table, measured with one pattern, does not say it: `offer` gives no dtype until it is told the pattern,
  and then the dtype Polars resolves from the schema of the call with that pattern, such as `Struct(year: String, 2:
  String)`, so the report, the walk and the offers name the fields. A pattern with no
  groups gives a struct with no fields, which Polars 2.2.0 takes in a test for a value that is unique or
  duplicated and in the first and the last, as it takes a struct of two. The fields are
  read with `struct.field`: the walk carries them, as [the explanation of structs](#structs) says.
- `str.escape_regex` puts a backslash before each character that has a meaning in a pattern. Python's
  `polars.escape_regex` gives a Python string, and not an expression, so it is no function the catalogue has,
  and is left out as never offered: `literal` and the method give a step what it needs.
- `str.contains_any`, `str.extract_many`, `str.find_many` and `str.replace_many` match a list of literal strings
  all at once, which [the next section](#the-methods-that-match-many-patterns) describes.

#### The Methods That Match Many Patterns

`str.contains_any(patterns, *, ascii_case_insensitive)`, `str.extract_many(patterns, *, ascii_case_insensitive,
overlapping, leftmost)`, `str.find_many(...)` with the same parameters and `str.replace_many(patterns, replace_with,
*, ascii_case_insensitive, leftmost)` are built as Python Polars 2.2.0 builds them. `contains_any` is in Comparison
with `str.contains`, `extract_many` and `find_many` in Search and `replace_many` in Strings. The patterns are literal
strings: no pattern is parsed as a regular expression, so none is held to the pattern kind. `ascii_case_insensitive`
makes the letters of the ASCII range match either case, `leftmost` takes the match that starts first and not the one
that ends first (`["ab", "a"]` finds `"a"` in `"abc"`, and `"ab"` where `leftmost` is set), and `overlapping` keeps
the matches that overlap. Python takes a mapping of patterns to what replaces them as the first argument of
`replace_many`, as sugar for the two lists; a step holds no mapping, so it gives the two lists and Python's
`NO_DEFAULT` of `replace_with` is a parameter a call is refused without. `extract_many` and `find_many` are marked
unstable in Python, which the catalogue does not model. `Expr.bin.find_many` waits for the binary dtype
([#237](https://github.com/bj-data-eng/dageist/issues/237)).

What Polars does with each, as the grids of `str_many.rs` hold it:

- Only a `String` is a receiver. Polars refuses every other class at schema resolution, a categorical, an enum, a
  binary, a `List` of `String`, an array and a struct among them; the tables have no class for the first three, so
  the walk cannot tell and does not offer the call there (issue
  [237](https://github.com/bj-data-eng/dageist/issues/237)).
- The patterns are a list of strings: a list literal with `lit`, a list with a null among its elements, `lit(None,
  dtype=List(String))`, or a column imploded once. An empty list, `lit([])`, is a `List(Null)`, which Polars
  refuses, as it does a list of another dtype, and a string given in place of a list, which it asks to be wrapped by
  `implode`; `lit([], dtype=List(String))` is an empty list of `String`, which it takes. `contains_any` and
  `replace_many` read the patterns, and `replace_many` what replaces them, as one list for the whole column: a list
  for each row, made by `concat_list`, is refused at schema resolution with "must be a scalar value", which is
  `parameter-takes-one-value`. `extract_many` and `find_many` take a list for each row as well, and refuse one of as
  many rows as the table does not hold at execution, which the data decide.
- What each gives: `contains_any` a `Boolean`, `find_many` a list of `UInt32`, the indices in characters,
  `extract_many` a list of strings and `replace_many` a string. A null receiver gives a null, and
  `contains_any` of a receiver with no pattern in it gives false.
- `overlapping` and `leftmost` together are refused by Python before it asks Polars, with "can not match overlapping
  patterns when leftmost == True", whatever the strings: the rule `overlapping-is-not-leftmost`, for `extract_many`
  and `find_many`. The other methods take no such parameter.
- `replace_many` meets its two lists in an order of its own. A null list literal, `lit(None, dtype=List(String))`,
  as either list gives nulls whatever the other holds, and is read no further. Otherwise what replaces is one
  string or as many as the patterns, which Polars refuses otherwise at execution, with "can't broadcast", on a
  table with rows or none, in its in-memory and streaming engines: the rule `replacement-list-meets-the-patterns`.
  Then no null is among them, refused with "should not have nulls": the rule `replacement-lists-hold-no-null`,
  except that the one null of a list of replacements beside a list of no patterns is broadcast to no value, and
  Polars takes it. Both rules judge a pair of list literals and no other. Where one is an expression of the table's
  columns, the rows decide what it gives: it may be empty, a null list, of any length, and hold a null, and Polars
  takes the pair for some rows whatever the other list holds, as it takes an empty list of patterns beside `[null]`
  and a null list beside anything. Where one is an expression that gives the same list on every table, a list
  literal taken as its first value or a column filtered to no rows and imploded, the rows decide nothing, and
  Polars refuses or takes the pair on every table that has rows as it does the same pair of list literals; the
  rules could judge those and do not, a gap of the walk
  ([#258](https://github.com/bj-data-eng/dageist/issues/258)). So the walk refuses nothing of a pair of which one
  is an expression, and leaves it to Polars, which refuses it at execution where the list does not fit or holds a
  null. A replacement of a string, or of a dtype that is no `List` of `String`, is refused at schema resolution.
- What the data decide is left to Polars, with a control that runs it: an imploded column holds a null in the rows
  of the world, which `replace_many` refuses, the length of what a column of lists or an implode gives is the rows',
  which `replace_many` refuses when it is neither one nor the number of patterns, and where it differs on a table
  of no rows the in-memory engine refuses and the streaming engine does not. A column filtered to no rows and
  imploded is an empty list of `String` on any table, and a list literal taken as the first value of an expression
  is that list on any table: the rows decide neither, and the walk does not read them, for it reads only a list
  literal ([#258](https://github.com/bj-data-eng/dageist/issues/258)). The grids cross them with every list
  literal on both sides, and name what Polars refuses of them for that gap. On a table of no rows the in-memory
  engine refuses such a pair and the streaming engine does not run it.
- Polars panics in `extract_many` with an empty string among the patterns over a string of characters of more than
  one byte, cutting inside one ("start byte index 1 is not a char boundary"). The call is meant to be accepted, so
  the walk allows it, and the grid names the cells as a Polars bug candidate (issue
  [292](https://github.com/bj-data-eng/dageist/issues/292)); the worker reports "Polars panicked".

The catalogue holds the 45 steps, the expression methods the storyboard
uses, the aggregates `sum`, `min`, `max` and `len`, the six comparisons and the six
others that compare, the arithmetic of `add`, `sub`, `mul`, `truediv`, `floordiv`, `mod`,
`pow`, `neg`, `abs`, `sign` and `clip`, the maths, trigonometry and rounding above, the nulls,
checks and conversions above, the string methods above, `alias` and the methods of `name`, the logic of `and_`, `or_`,
`xor` and `not_`, `col`, `lit`, `element`, and `when`, `then` and `otherwise`.

The host serves the catalogue with its English words to the view through the
`operation_catalogue` command. The step editor takes its method lists,
families, hints, step heads and the words `when`, `then` and `otherwise` from
it, and draws every parameter by its kind. A method's first expression
parameter is written inline. Any other parameter of a method or step is an
option: the list its name opens offers the rest by name. The editor writes
every option that is set into the document; the engine decides which are at
their default. A parameter that a step must give and Polars gives no default, beyond that first one, is not
left to be found in that list: the engine names it as a slot the method starts with (`unsetParameters` in the
offers, from `unset_parameters_at_root`), and the editor starts the method with an option for each, set to what is
still to be given. They are the pattern of the methods that take one, what `str.replace` puts in place of
a match, the dtype a `cast` gives and `is_between`'s upper bound. A slot that takes an expression is a hole
until it is picked, so the engine walks the step up to it; one that takes a literal has nothing to stand for
it in the document, so the step waits, with the reason, until it is given. A parameter that has a default, or that
Python leaves to `None`, stays an option to add. A step's own parameters are drawn by kind too: sort's keys and
their per-item `descending`, select's expressions, join's table, keys and
`how`, a rename's pairs, and a pivot's aggregate, which is an expression on
`pl.element()`. A new column's name and expression and a filter's conditions
keep the lines the storyboard settled, which lay out an expression list one item to a line. A pivot takes its
output columns from a connected table, its `on_columns`.

The host holds the node's step document and its revision, and the editor draws it and changes it
only by sending the engine's edits through the host, in
[ui/packages/steps/src/](../ui/packages/steps/src/editor.tsx). A window asks for the document,
which comes with the report of running it, and says what the person did as one or more edits
made against the revision it drew. One command takes a list of edits, each tagged by its kind,
so that the check of the revision, the run of the edited document and the answer are written
once and not for each of the engine's nineteen edits. The host refuses an edit made against
another revision, so a location taken from an earlier document never lands on a step that has
since taken its identifier; the window then asks for the document again and the person does it
again against what is there. An edit the engine refuses is an answer, not a failure: the
location, a kind of problem from a closed list the editor can decide on, and the engine's words.
The editor never builds or changes a document, and keeps no copy of the rules for one; a new
step, method, option or test starts as the engine starts it. What the engine says the document
is arrives as a tree of calls whose numbers are the words the engine shows them as, which
`ui/packages/host` decodes and refuses where it has the wrong shape.

What the steps run on is what the graph binds to them, so the state of the document, as
loaded and as answered to an edit, carries the revision of the graph its report was made
at. An edit is made and reported on a snapshot of the session, so the canvas may change the
transform's inputs while it is in flight. The editor keeps the newest graph revision it has
seen, from the graph it is given and from the reports it has drawn, and an answer made at an
older one is not drawn over a newer report: the edit stands, the other windows are told,
and the editor asks for the document again. The view fetches the operation catalogue once
for a host, since it never changes while the host runs, and the transform's inputs again at
each revision of the graph.

An edit is made against the revision of the document the person saw when they did it, not
the newest one the window holds, because the locations in it are built from what was drawn:
against a newer document they would land on a step the person never saw, and the host
answers it as stale. An action that is several edits, such as a join's table and then its
right keys, is one request: the list is sent together, and the host makes the edits in
order on a copy of the document, each on the document the one before gave, and keeps the
copy only if every one is made, so the revision moves once. The edit that is refused is
answered with its location, its problem and its index in the list, and nothing of the list
is kept, so a document is never left with half of what the person did. The queue, the
revisions and the loading of the document are plain TypeScript in
[ui/packages/steps/src/editSession.ts](../ui/packages/steps/src/editSession.ts), tested
with a stand-in for the host. The document the host gives on being asked is the window's
whatever its revision, since a host that has been restarted is at a lower one; only an
answer that a later request has overtaken is dropped. Another window learns of an edit from
a message on the `document` topic that names the revision, and asks for the document again;
which step is chosen travels on a topic of its own. What is not yet an edit stays in the
window as a draft: an option, an item of a list or an entry of a pair that has no value is
not in the document until it has one, and the document never holds a part that is only half
made. A draft belongs to the parameter it would give a value to, and stays through changes
elsewhere in the document until that step or call is gone, the document gives the
parameter, or the person gives it its value.

A revision belongs to one lifetime of a host. It goes up by one with each edit, and a
host starts at the milliseconds since the Unix epoch when it started, so a page that
outlives its host, as one open across a restart does, holds a revision a later host is not
at as long as edits are slower than a millisecond and the clock does not step back, and its
next edit is stale, not made on a document it never saw. The window asks for the
document when it gains focus or becomes visible, and after an action fails, so it draws the
new host's document before the person acts, and takes it whatever its revision is.

The functions that remain in
[ui/packages/steps/src/model/](../ui/packages/steps/src/model/doc.ts) read the
document's shapes, such as which step is a sort, which expression is a test or a
`when`, and prepare the report for display; they are plain TypeScript with no React,
tested against the snapshots the host writes.
What the editor shows of a run it reads off the report and works out none of it:
the columns a step added or replaced, the rows a filter keeps of those it was
given, the first values of a column a step added, and for each connected input
what supplies it and the value or values it holds. The view only lays the
engine's strings out as a line, with a dash for a null and an ellipsis where
more values follow.

Where an expression is still to be picked, a literal, the column or input an
expression starts with, a method's argument or a comparison's column, the
document holds a hole, which it reads as an empty expression. The engine walks
the step up to the hole, so it reports the locations before it, and does not
build it: the step is incomplete at the hole's location, and the steps after it
are not run, naming it. The steps after an incomplete step have no walk, so
their expressions have no lists of methods until the step before is finished. A
new add-column step holds a hole, so its expression is empty and has no methods
to list until a column is picked. What the engine cannot hold yet is not
offered: a comparison with `is_in`, a condition of which any line is enough,
nested groups of conditions, a literal `None` and a `when` of more than one
case have no place in the editor until the catalogue has them.

The report is the host's of the very document, so a location in it is a location
in the document the editor draws, and a report is never shown for a document
that is not the one drawn. A window asks for the rows after a step with the
revision it drew, and the answer to a request that a newer document has replaced
is dropped. A request that failed because the host was not there, as a bridge
that is not yet running, is asked again after two seconds while it is still the
newest; an answer of the engine's, such as a refusal, is the same each time and
is not. A refusal carries the location it is at, which the editor maps back to
the word it marks.

The editor's lists offer what the engine allows and nothing of their own. A list
asks the engine only while it is open, through a scheduler of its own that sends
the newest request after a short wait, drops the answer to one that a newer
request replaced and asks again only a failure that may pass, as the runs do. A
list says that it is waiting, or that the engine has not reported on the
location, and never shows what was answered for another location. Five commands
answer:

- `offers_at` says which calls may stand where an expression has what it has so
  far, each with the engine's verdict, whether the expression may end there and
  the argument a method starts with. A method's location is the one the engine's
  walk reported for it, which an expression's prepared dtypes carry; the
  location of an expression's root is the positions that hold it and
  nothing yet.
- `candidate_fits` says which columns and connected inputs fit a slot, as an
  expression's `rootContextPositions`, as a method's `argument` or both. A root is offered a
  connected input where the engine allows a literal of its dtype, which is what
  a run makes of an input.
- `read_literal` says how a string entered into a slot reads, which is the
  engine's to say and not the view's; see [How an entered string is
  read](#how-an-entered-string-is-read).
- `option_offers` says what the Boolean and choice parameters of an entry may be
  set to beside those already chosen, and the word each starts with when it is
  added, so that an option is added with a word Polars allows, or not at all.
- `step_entries` says which steps of the list can be added to a table: the
  list of steps asks it while it is open, so a step cannot be picked until the
  engine has said. What a new step holds, a filter's comparison for equality of
  a column and a literal still to be given among it, is the engine's to say when
  the step is added as an edit.

What a parameter holds when it is not given, what it is first set to and
whether an option is at its default are rules about Polars, so the engine
decides them and the editor shows what it says. The catalogue carries each
parameter's default, and a step report names the
arguments of the step, and of the calls inside its expressions, that are what
their parameter holds when it is not given, which the editor shows as "same as
the default". Polars calls a method the same with a parameter left out or
given its default. A list for each item, such as sort's `descending`, is at its
default only when it holds one value for each key; Polars refuses a list of
another length, so it is not at its default. An option that cannot be added
says why, with the refusal of the first word it could be set to, or that there
is no other word. The catalogue also records which parameters Python takes only
by name and which it takes as starred, and an engine test holds those marks to
the signatures in `api/polars/python.txt`.

The catalogue gives each expression parameter the position the tables name for
it, so the editor says where a slot stands and the engine works out the context.
The offers are prepared for display by plain functions in
[model/offers.ts](../ui/packages/steps/src/model/offers.ts), tested against
snapshots written from Rust: calls grouped by family, the shortest group first,
with hints, reasons and where an expression may end.

A method that is swapped keeps its argument, and the engine refuses it when the
steps run if the new method does not take it, with its reason. A Boolean or a
choice parameter that is already set shows a word Polars refuses beside the
other options as a refusal when the steps run, not in its list; only the list
that adds an option asks. The values of `is_in` are connected lists the engine
has no entry to judge yet, so that list offers them unjudged.

### The Time Zone Kind

`dt.replace_time_zone` and `dt.convert_time_zone` take a time zone, which is a parameter of a kind
of its own: a name of the time zone database, such as `Europe/Berlin` or `UTC`, or a fixed offset
such as `+01:00`, which Polars takes as the time zone of the database that has it. It is a string
literal, and the engine does not know the database: it asks Polars, which parses a time zone
before it builds a method of a `Datetime`, and `check_time_zone` gives the time zone or Polars'
reason, up to the first blank line, where the string is no time zone: the name, how to look the
names up, and nothing of the hint at what was meant, which is not about the string.

- A string that is no time zone is refused where the step is built, at the parameter, with
  Polars' reason, and where the walk asks, by the named rule `time-zone-is-valid`, whatever
  follows it.
- The selector `*` is a spelling of a dtype that stands for every zone, which the resolver keeps apart and a
  dtype may hold, and no time zone a `Datetime` is made in: `dt.replace_time_zone` and `str.to_datetime` given
  it are refused by Polars at execution. The walk refuses it for `str.to_datetime`, where the format holds no
  offset, by the same rule, `time-zone-is-valid`; `dt.convert_time_zone` takes it, as Polars does.
- Python's `replace_time_zone` takes `None` for the zone, which makes a `Datetime` naive and keeps its
  local time. The parameter says so, `takes_no_time_zone`, and the document writes it as a time zone that
  is null, which the editor draws as the word `None` below the entered time zones. `convert_time_zone`
  takes a zone only, and a document that gives it none is refused at the parameter. Polars takes the
  empty string as no time zone, so `replace_time_zone` given it makes the `Datetime` naive, and
  `convert_time_zone` given it gives the zone UTC, which the walk says.
- A `Datetime` is time-zone-aware or naive, so what the method gives depends on the time zone it is
  given: a `Datetime` in the time zone, and a naive one where it is given none. The tables, which
  were measured with the time zone `UTC`, say only that a `Datetime` is given, so the walk says the
  rest: the dtype of the call is not known until the zone is, for a method that takes none, and is
  then a `Datetime` with the zone as Polars reads it, or without one.
- Polars finds no supertype of a `Datetime` in one time zone and a `Datetime` in another, so it refuses to compare them
  (`eq`, `ne`, `lt`, `le`, `gt`, `ge`, `eq_missing`, `ne_missing`), to subtract them, to fill one with the other
  (`fill_null`), to bound one by the other (`is_between`), to give both as the values of a condition, `then` and
  `otherwise` and each `then` of several `when`/`then` cases, and to give a replacement new values and a default of two
  zones. A shift filled with a `Datetime` of another time zone it cannot place either: Polars accepts it eagerly and, on
  the streaming engine, panics at execution for a `Datetime` column, and shifts a `Datetime` of one value, which the
  fuzz target excuses by a [limit](#what-the-tables-are-checked-against). It refuses a time-zone-aware `Datetime` and a
  naive one too, which the tables, measured on `UTC` and on no zone, say for the methods they measure. They measure no
  condition, so the values of a condition with one of each are not refused yet (#121). The tables cannot say the rest,
  so the walk follows the time zone of a `Datetime` along its expression, from the column or the literal to each call
  that gives one or keeps it, and of each value of a condition, and refuses an operand that is in another zone than what
  it is met with, by the named rule `moments-share-a-zone`, with the two zones. What an operand is met with is the value
  the method follows for a comparison, a difference, a fill and the bounds of an interval, the expression beside it for
  `min_horizontal`, `max_horizontal`, `sum_horizontal`, `mean_horizontal` and `coalesce`, and the new values for the
  default of a replacement, whose own receiver is no matter: its zone is the new values'. `clip`, `replace`, `is_in` and
  a fill by a strategy are not refused it: Polars keeps the zone of what they follow.
- `base_utc_offset` and `dst_offset` read the offsets of the time zone a `Datetime` has, so
  Polars refuses a naive `Datetime` at execution.
- `ambiguous` of `replace_time_zone` says which of the two instants an ambiguous local time stands
  for, where the clocks go back, or that it is refused or null, and `non_existent` what a
  non-existent local time, where they go forward, gives. Both are choices of Polars' words. The
  tables measured them with a zone that has neither gap nor repeat, so what they say of the words is
  that Polars takes them; a step that meets a local time Polars refuses is refused at execution.

### The Parts Of A Temporal Value

The `dt` namespace is a family of its own, Temporal, under Polars' own names, which the tables
say what each takes and gives.

- **Taking a temporal value apart.** `year`, `iso_year`, `quarter`, `month`, `week`, `weekday`, `day`,
  `ordinal_day`, `century`, `millennium`, `days_in_month`, `is_leap_year` and `month_end` take a `Date`
  or a `Datetime`, and `hour`, `minute`, `second`, `millisecond`, `microsecond` and `nanosecond` a
  `Datetime` or a `Time`. `weekday` is Monday 1, `week` the ISO week, and `second` has the fraction of
  the second where `fractional` is set, as Python writes it, which is the nanoseconds over a billion
  added to the second.
- **Counting a `Duration`.** `total_days`, `total_hours`, `total_minutes`, `total_seconds`,
  `total_milliseconds`, `total_microseconds` and `total_nanoseconds` take a `Duration` and give
  integers, or floats where `fractional` is set.
- **Counting a `Datetime`.** `timestamp` gives the count since the Unix epoch in a time unit and
  `epoch` also in seconds and in days, which Python works out of the others, so the catalogue does.
  Polars counts a numeric value or a `Boolean` as the `Datetime` it stands for, so the tables allow
  `timestamp` of them; a `Time`, a `Duration` and a `String` it refuses. `cast_time_unit` holds a
  `Datetime` or a `Duration` in another time unit.
- **Combining, truncating and moving.** `combine` puts a `Time` on a `Date` or a `Datetime`, `truncate` and
  `round` truncate and round to a period, `offset_by` moves, and `replace` sets the parts it is given and
  keeps the rest. A part not given is left as it was, so the method starts with all of them left out.
  Polars meets a value of one row, a literal, with each of the many values of a part where it is selected,
  but not where a window follows: the window maps what it is given to as many values as it has rows, and
  the value a part widened is refused for the length of its output. The catalogue says so of each part,
  `broadcasts_in_a_window`, and the walk follows whether the value an expression has was widened by one,
  through the calls that keep it many, and refuses a window that is given it, by the named rule
  `window-input-is-not-widened`.
- **Writing.** `strftime` and `to_string` write a `Datetime` as a string by a format string, or, for
  `to_string` given none, by ISO, which separates the date and the time by a space and by `T` where the
  format is `iso:strict`. A format is a string literal, and Polars says when it can write it: a year of
  a `Time`, an hour of a `Date`, a directive that does not exist and anything but `iso` and `polars`
  for a `Duration` are refused at execution, and the tables, which measured `iso`, do not say so, so a
  limit holds it. `strftime` takes a format, which Python's `to_string` takes optionally.

### Making A Temporal Value

`polars.date`, `time`, `datetime`, `duration` and `from_epoch` are top-level functions that make a
temporal value of parts or of a count, under Polars' own names, in the Start family beside `col`
and `lit`. Python builds each of them out of other calls, and the catalogue builds them as it
does:

- `date` and `time` make a `Datetime` of their parts and keep its date or its time, named `date` and
  `time`; a part not given is the number 0, and a time is of the first of January 1970.
- `datetime` makes a `Datetime` in the `time_unit` and the `time_zone` it is given, none by
  default, and `ambiguous` says which of the two instants of an ambiguous local time it stands
  for.
- `duration` makes a `Duration` of weeks, days, hours and the rest, in microseconds, or in
  nanoseconds where `nanoseconds` is given and no `time_unit` is, as Python infers it.
- `from_epoch` turns a count since the Unix epoch into a `Date` for `d`, a `Datetime` in microseconds
  for seconds and milliseconds, which it scales by an `Int64`, and a `Datetime` in the time unit for
  the others.

The tables hold them with no receiver, as [above](#which-combinations-polars-allows) says. The
walk judges each argument by its own line, and such a function gives one value where each argument is one
value and a value for each row where one is not, so a date made of numeric literals is one value that a
select puts beside a column, and a date of a column has a date for each row. A `from_epoch` reads what it
is given by the `time_unit`, so its options are measured on each dtype of its column: a count of days reads
a date that a count of seconds, which multiplies it, refuses. What Polars says of a part that is no part of
a calendar, a month of 13 or a day of 0, it says at execution, so the tables, which measured the values of
one column, do not say it, and a limit holds it; a Boolean is a part, for true is one, and a row of false
is the rows' to say. Polars names a `Datetime` and a `Duration` by the first of their parts, so they are
named so for the keys of a join, and not known where every part is a numeric literal, which Polars folds
into a literal where the values fit.

### The Duration String

The methods of the `dt` namespace that move, truncate and round a `Datetime` by a duration,
`dt.offset_by`, `dt.truncate` and `dt.round`, take it as an expression that holds a duration string such
as `1mo`, `2d12h` or `-3h`, which may be a column of them, so it is not a parameter of a kind of its
own. The catalogue names the parameter as one that holds a duration string, and the method that reads
it: the move, the truncation or the round.

Where the expression is a string literal and nothing more, the engine asks Polars whether it parses
it, and does not parse one itself. `check_duration` runs the method on one `Datetime` with the
string and gives Polars' reason where it refuses, in Polars' words, up to the first blank line: a
string with no amount or no unit, a unit that does not exist, a second sign, or, of the truncation
and the round, a negative length. Polars refuses some of them only for the dtype of what it is given
to, so the value asked is of the dtype that the value before the method has: a `Date` cannot be
truncated by a length of days and hours together, nor by a length of zero, where a `Datetime` can,
and a length of a nanosecond is zero to a `Datetime` counted in microseconds, which Polars' rounding
divides by and panics on, as it divides by every length it is given that is zero in the time unit of
a naive `Datetime` or one in UTC.

A round by such a length is refused before Polars is asked, in the words Polars gives of a range that rounds
down to zero, for Polars panics on it. A round by a length that is no string literal, a column or a string made of
another, is refused of such a `Datetime` as well, for the rows may hold a length of zero and the document cannot tell. A
truncation or a move by a length of zero runs and is not refused, for Polars runs it: a truncation returns the
`Datetime` as it is where the length is zero, and a move adds nothing, and neither divides by the length. A
time-zone-aware `Datetime` is asked, for Polars refuses a length of zero in its own words. The build works the dtype out
from the schema, unit and zone included, where it traces the dtypes, and asks on a `Datetime` counted in nanoseconds
otherwise; the walk follows the time unit of a `Datetime` along its expression, from the column or the literal to each
call that keeps it or gives it, so that what the tables, which were measured on microseconds, name `Datetime(us)` is
named by the time unit the expression has after a method of the `dt` namespace that keeps it. A time unit that no such
method gives is not followed past the method that does not keep it, and a method outside the namespace is named as the
tables name it. An amount whose units add up to more than an `i64` of nanoseconds is refused before Polars is asked, in
every build, as [an entered duration is](#how-an-entered-string-is-read).

- A duration string literal that Polars refuses is refused where the step is built, at the
  parameter that holds it, and where the walk asks, by the named rule `duration-is-valid`, whatever
  follows it.
- A duration that is a column is Polars' to parse, row by row, at execution, and the tables measured
  the strings of the sample's rows, which is `1d` and `2d`. The target gives a duration that is a
  column only that column, for the strings of the others are no duration, which is the person's to
  give and not a mistake of the tables.
- The parameter of the move is `by`; that of the truncation and the round is
  `every`.

The window of the rolling methods of `_by`, such as `rolling_mean_by`, is a duration string too, and the
parameter that holds it is a duration in the catalogue. It is read with the key it follows, which decides what the
string may be, and so the key's dtype and not the dtype of the values the window holds: for a key that is an integer of
32 or 64 bits the window is a count of rows written with `i`, as `2i`, and for a `Date` or a `Datetime` it is a duration
of the other units, as `2d`. The engine asks Polars whether it parses the string on a key of that dtype with
`rolling_sum_by`, which reads the length of a window as every method of `_by` does, and the walk refuses the string that
Polars does not parse by the rule `duration-is-valid`. A key of another dtype is refused by the tables, whatever the
string is, and the length is not asked of Polars for it. The half-life of `ewm_mean_by` and `ewm_sum_by` is read the
same way, with the key it follows, and is asked of Polars
with `ewm_mean_by`.

### How An Entered String Is Read

The view sends the string it was given with what it is entered into, which is
the parameter kind as the catalogue writes it (an expression, a literal of a
type, a duration, a pattern or a path) and, for an expression, the slot it
stands in. It holds no pattern of a numeric value, a date or a duration and no word for
a dtype. The engine's `read_literal` answers with each way the slot reads the
string, in the order the slot offers them: the literal the document would hold,
the dtype Polars gives it and, where a slot was named, what the tables say of it
there; or, for a string the slot does not take, why not. An empty string has no
readings.

- **A numeric value** is read as the document's own JSON reader reads one, so what is
  read is what a document holds once it is written: `12` is an integer, `1.5`,
  `1.0` and `1e3` are floats, and `01`, `.5` and `+1` are no number. An integer
  is the narrowest integer dtype it fits, and a float a `Float64`. An integer
  past `2^53 - 1` becomes the float nearest to it, because the host sends it as
  JSON and the document must read back the number that was read; a slot that
  takes an integer refuses it. A slot that takes a float takes an integer as
  one. A slot that takes a numeric value or a string, and an expression, reads a numeric value
  first and the string as entered after it.
- **A Boolean** is read as Python writes one, `True` or `False`, with white
  space around it left out; the text form of a document reads no other case of
  the words, so `true` is a string. It is a `Boolean`, and a slot that takes a
  number or a string, a value of any type or an expression reads it before the
  string as entered.
- **A list** is read as Python writes a list of numeric values, strings and Booleans,
  one deep: square brackets around items apart by commas, each a numeric value as
  above, a string between double or single quotation marks, or a Boolean, and a
  comma may end the list. It is the literal `polars.lit` holds as a list, with
  the dtype Python gives its items, `List(Int64)` for integers. Python gives a
  list one dtype, so items it cannot cast to one are refused with its words, in
  a row of their own before the string. A string that is no such list is only a
  string. Only an expression and the value of `lit` read a list; where a
  parameter takes a list of integers itself, as the indices of a gather do, the
  edit that gives it a list literal holds the list and not the literal.
- **A duration** is read as Polars parses a duration string, such as `1mo` or
  `2d12h`, by the parser that `dt.offset_by` uses. Given to an expression, as
  `dt.offset_by`'s `by`, `"1d"` is a `String` literal like any other, which the
  tables allow there and Polars parses at execution, and which the step holds to
  a duration Polars reads, [as below](#the-duration-string); only a parameter
  that takes a duration itself reads the string as one, and the reading has no
  dtype. An amount whose units add up to more than an `i64` of nanoseconds (a
  day is 24 hours and a week 7 days) or of months is refused, in every build:
  Polars adds the amounts without checking, so a build with overflow checks
  would panic and one without would wrap around to another duration.
- **A date** is read as Polars parses a string given no format, by the patterns
  `str.to_date` infers from: year, month and day, or day, month and year, with
  `-`, `/` or `.`. Polars refuses to compare a date or a datetime with a string,
  so an entered date that is to be compared would have to be a date literal, and
  the document holds none: the reading carries the ISO string of the day, with
  the dtype `Date`, for a parameter that takes one. No entry of the catalogue
  has a parameter of that type yet. Where a slot is named, the tables judge the
  literal the document holds, so a date reading has the dtype `Date` and its
  `fit` is that of the `String` that carries it; this changes when the document
  holds a date.
- **A pattern** is read as entered, with no dtype, whatever it holds: whether it is a regular expression
  depends on a Boolean parameter the slot does not know, and a pattern partly entered is the person's to
  finish. The step says, with Polars' reason and at the pattern, where one is no pattern.
- **A string** is read as entered, with the dtype `String`, or with none for a
  path.

Where a slot is both an expression's `rootContextPositions` and a method's `argument`, as a
window's key is, a reading is refused where either side refuses it. Where both
allow it, the result and the shape are the argument's, for they say what the
call it is given to gives, and whether an expression may end there is the
the root's, for the mark on a reading is about the expression the reading begins
and not about whether the call's result may end the expression the call is
in.

The reading of a string is made by plain functions in the engine's
[allowed/literal_reading.rs](../crates/dageist-editor/src/allowed/literal_reading.rs), served by the
Tauri command and by the bridge through one function in the host's
[offers.rs](../crates/dageist-tauri/src/offers.rs). The view asks it with the
scheduler of the other lists and prepares the answer in
[model/offers.ts](../ui/packages/steps/src/model/offers.ts); an answer that has
not arrived shows the string as entered, waiting. A numeric value the engine reads as a
float is held with that mark in the value or setting, so that it is written as a
float and has the dtype that was shown.

The engine also words each literal it reads, as `shown` beside its value, and the
view puts that string in a block and words no number or string of its own: the
reading of an entered string, the argument a method is added with and the
settings of the catalogue and of a new step's start carry it, and a value or
setting the editor holds keeps it beside the value, which is what the offer rows,
the blocks and the parameter drawings show. The words are those the engine writes
elsewhere ([Literal::shown](../crates/dageist-editor/src/allowed/literal.rs)):

- An integer is its digits.
- A float is written as Python's `repr` writes it, which is also how a summary
  writes it, so an integral one keeps its fraction (`1.0`, not `1`), the
  shortest digits that read back are used, and an exponent, with a sign and two
  digits at least, is written only below 1e-4 and from 1e16 on (`1e+20`,
  `1e-05`).
- A string is written as it is, with no quotation marks and nothing escaped. The
  editor draws a block that holds a string between quotation marks of its own,
  so adding them to the words would show them twice, and escaping is for a
  Python string. A summary has no such drawing, and writes a string as a Python
  string.
- A Boolean is `True` or `False`, as Python writes one.
- A list is its items in square brackets apart by commas, each written as a summary
  writes it, so a string in a list is quoted and escaped. That is the reading of
  a typed list. A list a document holds reaches the view item by item, as any
  value does, and the view lays it out: the first five items and a count of
  those that follow, `[1, 2, 3, 4, 5, … 2 more]`, drawn in the colour of a
  value. A numeric value keeps the engine's words, and a Boolean is `True`, `False` or,
  where it holds a null, `None`. A string is its characters as they are, between
  quotation marks the view writes into the line and with nothing escaped, as a
  string block holds them; one longer than 24 characters is truncated with an
  ellipsis so that the line keeps its room.

The comparisons a test makes are the catalogue's entries `Expr.eq`, `Expr.ne`,
`Expr.gt`, `Expr.ge`, `Expr.lt` and `Expr.le`, which the engine lists in the order
they are offered in the catalogue's `comparisons`, each with the sign the
language file gives it, the same sign a summary is written with. A test in the
editor holds the entry that compares, one the catalogue lists as a comparison and
checked as one wherever it is received, and a new test starts from the first the
engine lists. A comparison's sign and what it means, which is the
entry's hint, are the engine's. Membership in a list, `is_in`, has no entry yet,
so the editor shows it as its own name.

A list that closes when a row is picked keeps its rows in the order the list is
given them, and a row that arrives later, as an answer of the engine does, takes
its place among the rest, so a list can be reordered while it waits. A list that
stays open keeps each row where it stood when the list opened or was last
searched, so that the row under the pointer does not move when a row is ticked.

### What The Editor Cannot Express

The step editor splits what it can do from how it draws it. These decisions
about a part of an expression are pure functions in
[ui/packages/steps/src/model/](../ui/packages/steps/src/model/words.ts), and the
components in `ui/packages/steps/src/`, `Expression.tsx`, `Values.tsx`,
`Parameters.tsx`, `StepRow.tsx` and `StepList.tsx`, call them and draw the
result:

| Decision | Function the components call |
| --- | --- |
| Which groups of offers a word's list holds, and the connected inputs it offers; the word an expression begins with lists the literals too where it begins with a numeric or string literal, so that the literal is entered again where it stands and its methods stay | `listsOf`, `listsExpressionRow`, `rootWordOf`, `OFFERED_INPUTS` in [model/words.ts](../ui/packages/steps/src/model/words.ts), through `listedGroups`, which takes one function for each group a kind of word may list, so a group a drawing does not make fails to compile; `listsOf` takes its groups from `GROUPS_OF_WORD`, the table `listedGroups` is made from, and leaves out only the options of a name with none and the functions of a value outside the document |
| Whether a method can be added after a part, or the part taken away | `actionsOf`, `noAddition` in `model/words.ts`; a component that draws no adding for a part stops compiling when the model gives that part one |
| How a value is drawn: as one word, as one word that a method can follow, as an expression, or as the lines of a condition; a connected input or a numeric or string literal is drawn as a word a method can follow where it stands in the document, and as a word with its methods after it where it has some | `valueDrawing`, `expressionBodyOf`, `lineDrawing` in `model/words.ts` |
| Which control a parameter gets, and which parameters of a method are options | `controlOf`, `oneControlOf`, `startsWithEngineWord`, `methodOptionParameters` in [model/controls.ts](../ui/packages/steps/src/model/controls.ts); the name of a field of a struct gets the control `field`, which offers the fields the walk reports for the location the method stands at (`fields` of each walked expression, one for each of its locations), each with its dtype, and none where the walk does not know them |
| Which parameters a step's head draws, and so which are options | `HEAD`, which the head reads for the names of its parameters, in [model/catalogue.ts](../ui/packages/steps/src/model/catalogue.ts); `HeadName` is the type of those names, a step parameter is drawn by one, and `CONDITION_PREDICATES`, which a `when` reads for its predicates, is the name `HEAD` gives a filter's |
| Which functions an expression begins with besides a column and a literal, and their order: every top-level function the catalogue gives and `when`, as the engine allows or refuses each at the location, `when` first and then by the catalogue's words; the view keeps no list of which | `rootOffers`, `orderedRoots` in [model/offers.ts](../ui/packages/steps/src/model/offers.ts), which the list of roots reads through `rootFunctions` |
| How a top-level function is laid out: which of its parameters are a list of values, one expression to a line, which are named parts that wait to be picked, which are options that follow its name or stand on a line of their own once given, and what opens when it is picked; a parameter the catalogue does not offer is never drawn | `rootFunctionLayoutOf`, `parameterLayoutOf`, `valuesOf`, `valueLabels`, `openingOf` in [model/rootFunctions.ts](../ui/packages/steps/src/model/rootFunctions.ts), drawn by [RootFunction.tsx](../ui/packages/steps/src/RootFunction.tsx) |
| What a step's report and its rows say, beside its row and at its end | `sayingOf`, `rowEndOf`, `rowsFailure` in [model/report.ts](../ui/packages/steps/src/model/report.ts) |

What stays in the components is the arrangement: placement, folding to the room
on a line and the look of a word.

Some of what the grid test asks is a statement that no component calls, and the
documentation says so rather than pretend otherwise. It is kept with the test, in
`ui/packages/steps/test-support/insertionPoints.ts`, built from the functions above:

- Which words stand at a location. The components compose their words by their
  structure, so the test states what that structure puts at each location: a
  value slot where a step's head or an option draws a parameter that holds an
  expression, the first word of the expression with it, the argument of a method
  where the position that holds the expression is held by an argument, which the
  catalogue's parameter settings say, and after a value a list that adds a
  method and the name of a method. A component that moves a word is not caught.
- Which group of a list an entry is picked from. A method comes from the methods,
  `when` and every other top-level function from the functions, a column from
  the columns and a literal from the literals, and `then` and `otherwise` come
  with `when`. The column, the literal, `then` and `otherwise` are named by the
  constants the reading of a document uses; that `col` is picked as a column and
  `lit` as a literal is not checked. Every other function is picked from the
  functions, which `rootOffers` lists from the catalogue and not from a list
  of the view's.
- Which parameters of the column, the literal and `when` the editor sets,
  `SET_BY_THE_ENTRY` in `model/controls.ts`: the drawings of those three entries
  are not checked against it.

What the editor has no way to draw is written once, in
[model/limits.ts](../ui/packages/steps/src/model/limits.ts), as declared
gaps. Each gap names what it covers, an entry the editor cannot pick or make, a
location no word of the editor stands at, a kind of root after which it
cannot add a method, a parameter it does not set, a kind of parameter that has
no drawing, a step no list adds, a parameter of a step that is neither drawn in
its head nor offered as an option, an expression the walk gives no context, or a
kind of literal a document holds that the host cannot read, and it says why. A
list shows an entry that is declared as disabled with the reason, where it lists
the entry.

Four view tests hold the editor against what the engine and the host allow, and three of them hold the list of
gaps. The
host writes the grid of every call the engine allows at every location of every
kind, `ui/packages/host/fixtures/offers-grid.json`: 45 contexts, each with
nothing, 67 classes of dtype in 3 shapes and 4 states of a condition. The grid
test, `model/grid.test.ts`, runs the functions above over every cell of it and
checks three things. For each cell, that each root that leads to it can
have a method added after it. A root is a column, a connected value, a
connected list, an integer, float, string or Boolean literal, or a top-level
function; a column leads to the locations of many values, a connected list to
those of a count of values, which are a list's own, a connected value and a
literal to those of one, a literal to the classes of dtype the host's readings
give it, and a function to every location of a value, because what a function
gives is the engine's to say. For each cell, that each entry the engine allows
there can be picked or made, and has a row in the list the editor builds from
the engine's answer. And for each entry, that each of its parameters and options
gets a control. The same test asks of each position of a context whether some
word draws it. It does not check a root and an entry together: a
root that cannot have a method added is one gap, however many entries the engine
allows after it. What the test finds is compared with the declared gaps, and the comparison fails both ways: on a gap
that is found and not declared, and on a gap that is declared and no longer one, so a gap that is drawn is taken off
the list with the change that draws it. A second test, `model/states.test.ts`, takes every outcome of a step, every
cause of a refusal and every state of its rows that the host can report, built from the reports the host writes, and
asks that each says something. It compares nothing with the declared gaps, for no state of a report is one. A step
after one that failed on the rows is one of them: the host reports it as not reached, with the step that failed, and
the editor says beside its row that it was not run on the sample rows and which step failed there.

The third test, `model/census.test.ts`, holds the variants the grid cannot list.
The host writes the census, `ui/packages/host/fixtures/census.json`, from the Rust
types, so that a variant added to a type reaches it without a hand edit. A type
that has a list of its own variants, such as the rules of the tables or the
classes of dtype, is read through that list. Any other is listed by `every_variant!`
in `crates/dageist-tauri/src/report/census.rs`, which takes one arm for each
variant by name and expands a `match` with no wildcard arm and the list the arms
give, so a variant added to the type does not compile until it has an arm, and no
arm can stand for two variants. Where the host serializes a view type, a word in
the census is the word it serializes for the variant; the few words that are
written by a `match` are held against the host's snapshots by the host's tests.
The census holds:

- 50 roots: a column, a connected value, a connected list, nothing picked
  yet, a numeric, string or Boolean literal, and each top-level function, `when`
  and `element` among them; and the 5 kinds of literal a document holds as the
  value of `lit`, each with its class of dtype and whether the host reads an
  entered string as one, and the 20 ways a slot reads a string entered into it.
- The 13 kinds of parameter, among them the name of a field, the 6 types of literal, the 3 shapes, the 25 forms
  of kind and shape the catalogue's parameters have, and the 2 kinds that are set
  as options, a Boolean and a choice.
- The 67 classes of dtype, the 3 shapes of a value, the 3 kinds of location and
  the 4 states of a condition.
- The 5 causes of a refusal, the 3 sources it comes from, its 3 stages and the
  94 rules the engine holds that Polars does not, each with what it says.
- The 4 outcomes of a step, the 4 states of its rows, which are not counted, not
  reached, counted and failed, and the 19 states a step can be reported in: its
  outcome, the cause where it was refused, its rows, and what came before it,
  nothing, a refused step, an incomplete one, one that failed on the rows or one
  that was not run. A step Polars accepts is not reached only after a step that
  failed on the rows.
- The 3 kinds of input a node is connected to, the 3 origins they come from and
  the 2 kinds of cell the rows show, a string and a null.
- The families the view decodes and decides on: the 2 changes of a column, the 5
  resolutions of an expression, the 8 defaults and 11 settings of a parameter, the
  2 answers to an edit, the 13 kinds of refusal of an edit and the 10 things, 16
  kinds of value and 11 needs a location can name.

The test decodes the census with the host package's decoders, and for each variant
asks the model's functions whether the editor has a plan for it. Each root
must be one the grid test runs. Each kind and form of parameter, and each kind
of option, must get a control from `model/controls.ts`. Each class, shape and kind
of location must be a location of the grid. Each cause, source, stage, rule,
outcome and state must have words from `model/report.ts`, built into a report the
host's decoders read, so that a word the decoders do not know fails there. Each
kind of input and cell must have a way to be shown. Each change, resolution,
default, setting, answer and kind of refusal is built into a value the host's
decoders read and put through the model's function that decides on it:
`isChanged`, `pairsJoiner`, `defaultWordOf` and `handlingOf`. A literal a document
holds is put through `shownOf`, which says how it is shown. A variant with no plan
fails the test, with its words, until the editor draws it or `limits.ts` declares
it with its reason, and a gap declared and no longer shown fails it too. A change
that adds a variant to the host or the engine therefore changes the census, and
the view's tests tell what is left to draw.

The fourth test, `model/corpus.test.ts`, rebuilds whole documents, which the other
three do not: see [the corpus of step documents](#the-corpus-of-step-documents).

Today the declared gaps are these:

- A further case of a condition, which the editor draws as a `when` after
  `otherwise`, in the 38 contexts where the engine allows one.
- The parameters of a root or a condition that it does not set: `col`'s
  further names, `lit`'s dtype and its `allow_object`, and the keyword
  constraints of a condition.
- The thirty-seven steps no list adds: the list holds the eight the editor has heads
  for, `with_columns`, `filter`, `sort`, `group_by`, `select`, `rename`, `join` and `pivot`,
  and `bottom_k`, `cast`, `clear`, `count`, `drop`, `drop_nans`, `drop_nulls`, `explode`, `fill_nan`, `fill_null`, `first`,
  `gather`, `gather_every`, `head`, `last`, `limit`, `max`, `mean`, `median`, `min`, `null_count`, `quantile`,
  `remove`, `reverse`, `select_seq`, `shift`, `slice`, `std`, `sum`, `tail`, `top_k`, `unique`, `unnest`, `unpivot`, `var`,
  `with_columns_seq` and `with_row_index` are drawn
  by their parameters alone, so a document may hold one and nothing adds it
  ([#137](https://github.com/bj-data-eng/dageist/issues/137)).
- The parameters of a step that its head does not draw and its options do not
  offer: a sort's `more_by`, because the columns to order by are one list, and a
  join's `on`, because the keys of the two tables are one list each
  ([#137](https://github.com/bj-data-eng/dageist/issues/137)).
- The value of a keyword constraint of a filter, which the engine walks and names no position
  for, so the editor cannot ask what may stand there
  ([#179](https://github.com/bj-data-eng/dageist/issues/179)).
- The dtypes of an expression that gives several columns, which the editor does not show:
  it shows the dtype after an expression only where it is one column, and waits for the
  engine to report them ([#419](https://github.com/bj-data-eng/dageist/issues/419)).

A document holds a numeric value, a string, a Boolean or a list of them as the value of
`lit` and no other literal: a `Date`, a `Time`, a `Datetime` or a `Duration` is
not a literal a document holds, and the engine allows none as a root. A
date is read from an entered string as the string of the day, with the class
`Date`, and a duration as a string with no class, each in a slot that takes one
as an argument, not as the root of an expression; the census lists those
readings, and each gets the control of its slot.

### The Corpus Of Step Documents

The grid test takes a part at a time: an entry at a location, a root, a
parameter. A document is those parts put together, and what the engine puts
together is what a person has built, so the host also writes a corpus of
documents, each with the report it gives of it, and the view rebuilds every part
of every one.

**What it holds.** The corpus is five files of
`ui/packages/host/fixtures/`, `corpus-methods.json`, `corpus-roots.json`,
`corpus-parameters.json`, `corpus-steps.json` and `corpus-refused.json`, 1048
documents in all and about 3.3 MB, written one document to a line and left alone by
the formatter. Each document has a name that says what it is for, the document as
the host sends it and the report of running it, which the view decodes with the
decoders it reads the host with. The files also name what the node is connected to, with every column of the table a join
brings in, while a document runs on the columns it reads.

- *Methods.* Each method of an expression after each shape of value the engine allows
  it after, one value, many values and a count of values, in the first context where
  the walk of the document allows it and, where it can, where an expression may end at
  it. An expression goes on for up to eight methods after the one it is made for, each one
  that needs nothing given and that no expression held yet, so 604 expressions hold all 368
  methods at every shape they stand after, but the seven pairs of a method and a shape that
  the tests declare, and 39 more expressions hold a method in each of the other 38 contexts
  where the engine allows one: all but the keys of a window in a join's key and in a pivot's
  aggregate, which allow none.
- *Starts.* Each top-level function, `when` and `element` among them, a column, a
  connected value, a connected list, a numeric, string and Boolean literal, and nothing
  picked yet, each alone and where the engine allows one with a method after it; a
  condition with every part of one and one that is followed by a method; and an
  expression in each of the 45 contexts, which are the nine positions of a step alone
  and with each of the four positions inside an expression.
- *Parameters.* Each method, function and part of a condition given every parameter the
  engine offers, where an expression did not.
- *Steps.* Each of the 45 steps of the catalogue as the editor adds it, with what it
  must be given, and with each parameter the engine offers given in turn, a parameter of columns and
  dtypes also as one dtype for every column; and each call of a
  group by, in the step that groups, with what it must be given and with each parameter given.
- *Refusals.* Each cause the engine gives for a step: a table that is not connected, an
  input that is a table, a step with something still to be picked, one that Polars
  accepts and cannot run on the rows, the step after one that was refused and after one
  that failed on the rows; one document for each source of a refusal that the
  tables give a call at a location: each rule they apply there and each stage of Polars; and
  one for each rule of the walk that a document holds by being edited from an allowed one: a
  pattern, a duration and a time zone that are not valid, a range with a step of zero, a
  join's key that holds an aggregate beside a column, two pairs of keys named alike, a
  window given a count of values, a replacement of one value by many, two `Datetime` values
  of different time zones, a unique given no key or a numeric value as its key, a fill given a
  value and a strategy, neither, or a limit beside a value, and a struct shifted with a
  number.

**How it is made.** Every document is made by the engine's own edits, as the editor
makes them: a step is added with `add_step`, an expression begins with `set_root_function` or
`set_root`, a method is added with `insert_method` at the location the engine reports,
and each argument still to be picked is given a column or a numeric value the walk allows the
call with. A condition is built from the engine's constructors, for its parts come in
orders that no single edit makes. The host asks the engine's offers at every location
once for the whole test run, a context to a thread, which takes about half a minute,
and plans from them: in each context, the locations an expression can be brought to are
a graph from a column of each class of dtype, or `element` in a pivot's aggregate,
where each method the engine allows after one class and shape and says gives another is an
edge. Nothing is drawn at random, and every list is taken in the order of the catalogue, of
the contexts and of the classes, so the files are the same each time they are written. One
thing in a report depends on the process: Polars numbers the temporary columns it makes by
how many it has made, and a reason that quotes one, as the plan of a failure on the rows
does, would differ with what else the process has run, so the writer sets that number to 0.

The documents run on one node, which is not the timing corpus's, whose five
columns reach few of the locations the engine allows an entry at: a table with a column
of each of the 67 classes of dtype, named for its class, of three rows of nulls; a second
table of the same for a join's right keys; the table that gives a pivot its columns; a
connected value, `limit`, and a connected list, `names`. A report lists the columns of the
table it ran on, so each document runs on the columns it reads and the reports stay short.
The host's tests build these tables with Polars directly, as a dev-dependency of the
host, because the engine's public API hands none out; it adds no feature to the build.

**What makes sure it holds everything.** The planning is not the guarantee. The tests in
`crates/dageist-tauri/src/corpus/tests.rs` read the documents and their reports back and
hold them against the engine's tables, the catalogue and the census, which the planning
does not read:

- every method the engine allows after a shape of value at some location is held after
  that shape, where the walk allows it; one pair is declared as not held, `is_in` after a count of values, whose
  one argument that meets a count is a collection imploded, which the corpus does not give;
- every top-level function and every part of a condition is held where the engine
  allows it;
- every context the tables cover holds an expression, and every context in which the engine
  allows a method holds one, which is 24 of the 30; every step of the catalogue is held, and
  every parameter the engine offers is given in a document that calls its entry;
- every kind of root, outcome, state of the rows and cause that the census lists is
  held;
- every source of a refusal the tables give a call at a location is held, and every rule is
  held or declared as not held with its reason: 40 are not held, each with its reason in the
  test, as that the corpus's arrays are of one width, that the one date tried in a join's key is
  refused by Polars first, as the tables record it, that no document it plans gives a window a
  value that a part widens, which was not tried, or that no document it plans takes the form the
  rule refuses, which a grid holds to Polars;
- what the walk says of each call is what the tables say at the location it
  reports.

The view's test reads the committed files alone and repeats the check of what they hold, so
that a file that has lost a document fails, naming the entry, the step, the parameter, the
context or the root that is missing. A change to the catalogue or the tables that
adds such a thing fails the host's snapshot test first, until the files are written again.

**What the rebuild holds.** The view's test, `model/corpus.test.ts`, with
`test-support/corpus-gaps.ts`, decodes each document and its report, prepares the report with
`prepareRun`, and at every part asks the functions the components call whether the editor
has the action that made it:

- *a step*: it says something, `sayingOf` gives rows or a problem; it is one of the
  list of steps, `listsOf` and the grid's route for it; and each parameter it is given is
  drawn in its head or offered as an option, and gets a control, `controlOf`, of the kind the
  argument holds;
- *a root*: it is picked from the list at its location, which is the location the
  walk reports for the expression, by the words that stand there, `listsOf`, the group of
  the entry and, for a function, the row `rootOffers` makes of the engine's verdict for
  it; an input is one of those a list offers, a value or a list;
- *a method*: it is added after the part before it, `actionsOf` and `valueDrawing` say that
  a method can be added there, and it is picked from the list at its location with a row
  that is stopped by the engine where the walk refused it, and by no one where it allowed
  it;
- *an argument or an option*: it gets a control, its kind is the kind the control draws, and
  each expression inside it is rebuilt in the context the walk reports for it; a test of a
  condition, which is drawn as a line, is a column, a comparison the engine lists and a
  literal.

A part the editor cannot build is a declared gap, or the test fails naming the document, the step, the way down to the
part and what is wrong. A gap is accepted if it is declared, of whatever kind: the corpus finds the entries the grid
declares, the roots after which no method is added and the parameters the entries do not set again where a
document holds them, and it finds three gaps of its own, a step no list adds, a parameter of a step that is not offered
and an expression the walk gives no context. The declared gaps of a kind the corpus finds are held both ways, so one
that the editor has come to draw fails as stale. The test finds nothing else today. The one expression of a step that
was run that has no context is the value of a keyword constraint of a filter, which the walk walks and names no position
for, so no list can be asked what may stand there; it is a declared gap
([#179](https://github.com/bj-data-eng/dageist/issues/179)). The test counts about 5,000 parts and takes under half a
second.

The test has its own checks that it can fail: a corpus without the documents of a function, a
step, a parameter or a kind of root is missing it by name; an entry whose family the
catalogue lacks has no row, and the documents that hold it are named; a parameter of pairs inside
pairs has no control, and the document that holds it is named; an argument of a kind its control
does not draw and a step that says nothing fail with the part named; and a gap declared for a
step the editor adds is stale.

**How the three tests fit.** The grid test is the breadth of locations: every entry at every
one of 45 contexts and 206 kinds of what comes before, and every root that leads there,
with no document. The census is the breadth of kinds: every variant of a type the host or the
engine has, with the words each is shown with. The corpus is the depth: the parts together,
in documents the engine made and reports it gave, so that a part the grid and the census
cannot see, such as a step outside the list or a parameter of a step that is not offered, or
an expression in which a root, a method and its arguments each fail on their own,
shows. A gap can show in more than one: a step no list adds is found by the corpus in each
document that holds one. Each declared gap is held both ways by the test that
finds its kind, `FOUND_BY` in `limits.ts` says which, and the others accept it.

## The Step Document

A node's steps are saved as a step document, the source of truth that the
configuration repository will keep, in `dageist_editor::document`. It is JSON
with a version, and a version the reader does not know is refused: dageist is
before 1.0, so an older document is not upgraded. A step is a call of a frame
entry of the catalogue, with its arguments by Python parameter name, and a
parameter left out takes its default. An expression is its `root`, a function
such as `polars.col` or `polars.lit`, `polars.when`, a connected input, or a hole,
`{ "hole": null }`, where nothing is picked yet,
followed by its `methods`, a list of calls, one for each method or part of a
condition, so columns, literals and conditions are written the same way. A step
that groups holds the calls after `group_by` in the same way, as `methods`: see
[the step that groups](#the-step-that-groups). Dtypes are written
as Python prints them, such as `Datetime(time_unit='us', time_zone=None)`.

Reading is strict. A field, entry or argument the catalogue does not know,
and a call where it cannot stand, such as a method as the root of an expression
or a `then` without its `when`, is refused with its location: the
step, the path through the parameter's lists and pairs, and the method. A
repeated key is a syntax error, reported by line and column. Writing a document
gives text that reads back as the same document, and text the writer produced is
written back exactly, each float to the bit. Nesting is limited to a fixed
depth, which reading and constructing a document both enforce.

The engine also makes every edit of a document. An edit takes a document and
gives the edited document or an `EditError` that says why not, so a host or a view
sends what the user did and does not build or change the JSON itself. Each edit is
made on the model: the calls, expressions and steps on the way to what is changed
are made again with their constructors, so the model checks an edit as it is made
and the document an edit gives reads back as the same document. An edit names where
it is made as offers and reports name locations, a step by its number and its
identifier, then the way through the step's arguments. The check of the identifier
refuses a location whose step has changed, but not one whose identifier a later step
reused or one made with none, so a host also keeps a revision of the document with each
edit and refuses an edit made against an older one. One action of a view can be several
edits one after another, such as a join's table and then its right keys. What the engine
decides a new part starts with, a step, a method of an expression, an option or a test
of a condition, comes from the catalogue's initial settings and the tables of allowed
combinations, so no host or view repeats it. An edit may leave a step incomplete,
with a hole, or refused, with an argument left out that Polars needs; running the
document says so, as it does for a document written by hand. The edits are listed
in the documentation of `Document` in the engine.

The engine runs a document on a source table and the graph's inputs. It
builds each step through the catalogue and reports whether it is valid, with
the location and reason when it is not, its result schema, and the dtype after
each call of every expression, all without reading data. For each expression it
also gives the context it is in and the location of each call, as the
[walk](#which-combinations-polars-allows) of the tables finds them, so that a
caller can ask for offers at any call. Steps after a refused one are reported
as not run.

A step the walk refuses is not run. The tables record what Polars does with a call,
and Polars resolves the schema of a part of a step that it never evaluates, and panics,
in a thread of its own that cannot be recovered from, on some of what the tables
refuse. So the step is reported refused at the location of the walk's first refusal,
with its words, and `run`, `run_on` and `rows` neither resolve its schema nor collect
it, whether or not Polars would accept it. Its report holds no dtype for an expression,
as a dtype comes only from resolving the expression's schema; the walk's account of the expression
stands in the report. A hole is reported before a refusal, since a step with one is not
built. The words are those of the tables: for a call the tables record Polars refusing,
Polars' own first line without what names the measuring frame, as
[which combinations Polars allows](#which-combinations-polars-allows) says, and for a rule, the rule's. A rule's
reason is its statement and then a clause, joined with no punctuation of their own as the statement ends in a full
stop, that says what the case line does not show: the parameter, the value or the dtype that was given. It names the
dtype as `dtype_name` writes it where the walk holds it with all its parts, such as
`Datetime(ns, Asia/Tokyo)`, and the class alone where it holds only that, such as `Datetime`,
`Duration`, `Decimal`, `Struct` or `List(Datetime)`, as `Representative::class_name` writes it. A clause
that dageist writes never names the dtype that the tables were measured on in place of the one given,
never restates the dtype of the expression the method is applied to, and never holds an entry id; where
the case line shows all there is to say the rule is raised alone, as for a receiver that Polars
panics on or a method that takes no `Struct` applied to one. A clause that quotes Polars' or Python's
own error, as the one of `explode` of a column that is no list does, says it as that error does.
A clause may name a field of a `Struct` and the dtype of that field, as those of
`filter-predicate-is-boolean` and of a `Struct` with a field that is no number do, to say which field
is the matter. The clauses of `range-is-valid` of `gather_every` and `extend_constant` name the method
and the value of `n`. A clause that is read from a
line of the tables names the class alone, as `Array(Datetime)` with no width and no time zone,
because the line stands for every dtype of the class: a naive and a zoned `Datetime` are alike in it,
and so are arrays of any width. The tables record a receiver that Polars panics on as the rule's name.
The target that checks the tables
against Polars asks Polars about such a step itself, as [what the tables are checked
against](#what-the-tables-are-checked-against) says. The rows of any step come from
running it on an in-memory working window, and a preview gives them as strings, every
cell written as Polars writes it and each dtype by the engine's short name,
such as `Datetime(us)`, so the view formats no value. Polars' own message is
the reason when Polars refuses a step the walk let stand; where the walk refuses a call by the tables, the reason
is the tables' error without the measuring frame's names, counts and values.
A valid step also says which columns it added and which it replaced: a column
the table before it lacked is added, and one it had is replaced when the step
writes it, as `with_columns` and `select` do for an expression that is not a bare
column, or gives it another dtype; the catalogue says which parameters write.
Run on the working window, the report also counts for each step the rows it was
given and the rows it kept, with the first values of each column it changed
written as strings. Each step is collected once and its table is the next step's
input, so the window is run through the steps once and not again for every step;
the first values are those of the rows the preview gives, except after a join that is
not told to keep the order of its rows, which Polars does not promise;
the window is the only table that is counted, because it is held in memory
and bounded. A step Polars accepts but cannot collect on those rows is reported
as failed, and each step after it that Polars accepts is reported as not reached,
naming the step that failed: it was not run on the rows, which is not the same as
no rows read. A connected input is
reported with what supplies it, and a value or the first values of a list as
Polars writes them. Some mistakes, such as `dt.date` on a String
column, are only found at execution, not at schema resolution; the editor
learns them in advance from the
[tables of allowed combinations](#which-combinations-polars-allows).
An expression that begins with a connected input is walked as the run makes it, a
literal of the input's dtype, so the tables' lines for a literal judge it, and a
list gives [a count of values](#a-count-of-values) of its own where a value gives one. A name that is not connected
leaves what follows it not known.
A numeric literal without an explicit dtype is walked as the dtype Polars gives it
alone, an integer an `Int32` and a float a `Float64`, which `fit`
reads the same way, and among the numeric values of a condition it takes their
dtype, so `when(f).then(a).otherwise(0)` gives what `a` holds.
Nothing is asked of an expression that begins with a hole. The tables are measured
with typed columns, and a numeric literal without an explicit dtype is a dyn
literal that adapts to the operand it is used with, so `u8 - 1` is a `UInt8`.
Where such a literal is an operand of arithmetic or a comparison, the value `shift`
fills with, or the receiver of arithmetic or a comparison, the walk and `fit` read it
as the dtype of the column beside it where it fits that dtype, as Polars does: an
integer fits an integer dtype that holds it and any float dtype, and a float fits a
float dtype and beside integers is the `Float64` it is alone. Where it
does not fit, or the other side is not numeric, Polars widens the column to a dtype that
depends on the literal's value, as `u8 - 300` is a `UInt16`, or refuses the call, and the dtype
of what the call gives is not known; the call still gives what the tables say it gives
for every dtype the literal could take, where that is the same for all of them, as a
comparison always gives a `Boolean`. Two operands are not met so. The base of a power
does not adapt to its exponent, which adapts to the base: `2 ** u8` is an `Int32`, as the
literal is alone, and the walk says so. A float literal that is divided by a float column is
a `Float64` beside it, where an integer literal adapts to the float: `1.5 / f32` is a
`Float64` and `2 / f32` a `Float32`. An integer raised to a float literal is the unresolved
float the literal is, which a select resolves to a `Float64` where it ends and
a sort key or a join's key does not, and which an operand it meets adapts as it does the
literal, so its dtype is not known. A float literal beside a Boolean that is floor
divided is a Boolean, which Polars cannot floor divide, though it floor divides a Boolean
by a float with an explicit dtype, so `f // 1.5` is refused and `f // 1` and `f * 1.5` are
not. The catalogue gives `pow`'s `exponent`, `truediv`'s `other` and `floordiv`'s `other`
roles of their own for these. A logarithm of an integer, a `Boolean` or a `Decimal` to a
float base is the unresolved float the base is, as a power is, and `log`'s `base` has a
role of its own for it. A bound of `clip` is cast to the dtype it clips, so a numeric
literal beside it takes that dtype where it fits, a float literal is truncated to an
integer beside integers, and a literal the dtype cannot hold is refused at execution, so
the walk does not say what the call gives; what is clipped does not adapt to the bound.
Where it is an operand of another method, such as a key to group by, what the call gives
is not known. The walk and `fit` know it where it stands alone, counts rows as `shift`
does, or is a value of a condition beside values with a dtype that it fits: an integer
literal adapts to the integers and floats it fits, a float literal only to floats, and
numeric literals alone have no class. A condition with no `otherwise` that holds one is
not known to end, as Polars refuses it. The fuzz target draws such literals, some that fit
a narrow column and some that do not, outside the values of a condition, so that its
campaigns hold these answers to Polars. The runner asks the named rules beside those
tables, and not the tables, for the root function an expression may have: `element`
begins an expression only in a pivot's aggregate. A row of the context table was measured
with the expression ending at one entry, with one argument, such as a bare `element()` or
a `lit(1)` without an explicit dtype, so it cannot judge a root that other arguments
or more methods follow. Polars decides the rest as the step is built, and when it refuses
a pivot because of a column in its aggregate, it refuses the step, not the expression. The
contexts the tables are measured in also say which table a join's `right_on` is read
against.

Each step is also said as a short summary by the engine; the view composes none.
A summary is what the step works on, such as `by document_id, timestamp` or
`step_sla on step_to`; its words are in the language file's `summary` table, and
what is worked out is `…`. A name is written as the document holds it, and a
literal as Python writes it, as above. The report of each step carries its summary,
and the step list and the editor's step menu show it. The blocks, the summaries and
the previews are what the editor shows of a step; the [text form](#the-text-form) is a
second form of the whole document, for people and agents that read and write steps
as text.

The document-timing steps, the seven document rows they run on and the tables
connected to them are test data, not code: the engine's tests read them from
the timing corpus in `crates/dageist-test-support/corpus/timing`, one copy that
the adapter's, the harness's, the editor's and the host's tests all read. It is
a workspace's files, and the host's snapshots for the view are written from it. The application opens on
[the sample workspace](#the-sample-workspace).

### The Text Form

A step document also has a form as text, shaped like Python Polars calls
chained on `lf`, the table the steps run on:

```python
(
    lf
    .with_columns(
        previous_order=pl.col("ordered_at").shift(1).over(pl.col("customer_id")),
    )
    # step: latest
    .sort(pl.col("ordered_at"), descending=True)
)
```

People and agents can read and write steps in a notation they already know, and a
Polars pipeline can be pasted in to become a document. No Python runs: two crates
read and write the notation in Rust.

- **`dageist-syntax`** reads the notation into a tree whose every node knows its
  line and column, and prints a tree back, a step to a line and a long call an
  argument to a line. It knows nothing of what the names mean and does not depend
  on Polars, so it builds and tests in seconds and is fuzzed on its own: every
  refusal lies within the text, and printing what printed text reads gives the same
  text. The notation is a subset of Python's expressions: names, decimal numbers,
  strings, `True`, `False`, `None`, `...`, lists, dicts, attributes and calls with
  arguments by position, by name, `*` and `**`, and comments. Everything else is
  refused by what it is: an assignment, a loop, an import, a lambda, a
  comprehension, an operator, a subscript.
- **`dageist-text`** reads the tree as a document against the catalogue, and
  writes a document as a tree. It depends on the engine, and the engine knows
  nothing of it.

Reading resolves each name to an entry by Python Polars' qualified name, which is
the entry's identifier: a step is a method of `LazyFrame`, `pl.col` is
`polars.col`, `.str.contains` after an expression is `Expr.str.contains`, and
`.then` after `pl.when(…)` is `When.then`, the class the expression has come to
deciding which entry a method is. dageist's own functions are written as a Polars
plugin writes its own: `dg.<name>(…)` for `dageist.<name>`, and `.dg.<name>(…)` for
a method in their namespace. Arguments bind to parameters as Python binds them,
and each value is read as its parameter's kind takes it, so `"a"` is a column's
name for `pl.col` and a choice for `rank`'s `method`. A numeric value, `True` or
`False` alone where an expression goes is `pl.lit` of it; a string alone is
refused there, because Python Polars reads it as a column in some methods and as
a literal in others, so the text says which with `pl.col` or `pl.lit`, and
`None` alone is refused, because Python Polars reads it as the argument left out
where its parameter defaults to `None`. A bare name is a connected input or
table, and `...` is a hole the editor has not filled, so an incomplete document
has a text too. The calls, expressions, steps and the document are then made
with the constructors the step editor's edits use, so the text is refused for
what an edit is refused for: an unknown name, a call that cannot stand where it
is, an argument the catalogue does not take, a part of a condition out of order.
A name the catalogue leaves out is refused with the reason it records, such as
`Expr.map_elements`, which takes a Python function. Every refusal carries the
line and columns of the part of the text it refuses.

A step read without a name is named as the step editor names a step it adds: the
entry's name, then `_2`, `_3` and on. Writing leaves a step's name out where reading
gives it back, and writes `# step: <name>` on the line before the step's dot where it
does not, so that a step keeps its name, and with it its history and the locations
edits name, when the text is read back. Arguments keep the order the document holds
them in, which the editor's edits do not always make the parameters' order; the one exception is a starred
parameter's items held after pairs that must be written as a dict after `**`, which
Python reads no `*` after, so they are written, and read back, before the pairs. The
host's tests write every document of the [corpus](#the-corpus-of-step-documents) as
text and read it back as the same document.

A step that groups is written as Polars writes it, `.group_by(…)` and then the calls on
the group by: `lf.group_by(pl.col("k")).having(pl.col("x").sum().gt(1)).agg(total=pl.col("x").sum())`.
Those calls belong to the step, in its `methods`, and reading takes the calls that
follow a group by and are calls on one, `LazyGroupBy.<name>`, as far as the call that finishes
the grouping: Python gives a table again there, so a call after it is a step of its own, as
`.sort(…)` is in `lf.group_by(…).agg(…).sort(…)`. A group by that the calls do not finish,
because none follows or what follows is no call on a group by, is refused at the `group_by` as
the document refuses it, with the reason it records, and a call out of order, a second `having`,
at that call; a call on a group by that stands on the table, as `lf.agg(…)`, is refused for
where it stands. A `# step:` comment names the step by its `group_by`, and is refused before a
call on the group by.

The text is a notation of dageist's steps, not a promise that Python runs it the
same. Dageist adds functions of its own beside Polars', and the writer leaves
nothing out that a step holds, so pasted into Python a text may not run as written,
or give slightly different results.

An input named `lf`, `pl`, `dg`, by a word of Python's own or by what is no Python
name cannot be written bare, and writing a document that holds one is refused with
its location. The graph's input names are Python names already, but it does not
yet refuse `lf`, `pl`, `dg` or Python's own words as one.

### The Step That Groups

`LazyFrame.group_by` gives a `LazyGroupBy`, not a table, so a step that groups is a sequence
of calls, as Python Polars writes it: `group_by(*by, maintain_order=False, **named_by)`,
then optionally `having(*predicates)`, then exactly one call that finishes the grouping and
gives the table: `agg(*aggs, **named_aggs)`, one of the shortcuts (`len(name)`, `sum`,
`mean`, `median`, `min`, `max`, `n_unique`, `first(ignore_nulls)`, `last(ignore_nulls)`,
`quantile(quantile, interpolation)` and `all`), or `head(n)` and `tail(n)`, which give rows
of each group and not one value. `map_groups` stays left out, as the catalogue says: it
takes a Python function. The calls keep Polars' names and parameters, and `maintain_order`
keeps Polars' default of false, so the order of the groups is Polars' to choose until
it is set.

The step document holds the calls in order, as an expression holds its `root` and its `methods`: the
step's `call` is `group_by`, and its `methods` are the calls after it, written as the calls of an
expression's `methods` are. A step that does not group has no `methods`, and the writer leaves it out. The
model, `Step`, is the call that begins the step and the calls after it, and `Step::with_methods` makes one,
as `checked_expression` makes an expression, so that calls that do not follow one another as Python
writes them cannot be held: a call that is not a method of a group by, any call after a step that
does not group, a second `having`, a call after the one that finishes the grouping, and a grouping
that stops before one finishes it are each refused with the reason, at the call, before Polars is
asked. A location in a step that groups is a step, then a `Method` segment for the call, then the way
into its arguments, as a location in an expression is. Its edits are the ones of any call's
arguments, at the location of the call, and three of its own: `insert_group_call` puts a `having` in
before the call that finishes the grouping, `swap_group_call` changes the call that finishes it for
another and keeps what the new call has of the same name, kind and shape, and `remove_group_call`
takes a call out. A new step that groups starts with a key still to be picked and an `agg` of one
new column still to be picked.

The keys are drawn as the keys of a sort are, a list of columns or expressions, and a named key as the
columns a step adds are: a name and an expression. The aggregates of `agg` are named expressions drawn
the same way. Each stands in a context of the tables of allowed combinations: `group_key`, `aggregate`
and `having`.

#### The Aggregation Context

An aggregate and a predicate of a `having` are evaluated on the rows of each group, so an
expression stands there as Polars evaluates it in a group by, and not as it does in a select. An
expression that aggregates, such as `col("a").sum()` or `len()`, gives one value for each group. One that
does not, such as `col("a")` or `col("a") + 1`, gives the values of the group, a list for each group,
as Polars does: the step's report gives its dtype as a `List` of what it gives in a select, and the
hint of `agg` says that an expression that is not an aggregation gives a `List` for each group. The shape the walk follows through the expression
is the one it follows in a select, one value or as many as the rows, so the tables' lines for the
contexts say what Polars accepts there and what each method gives for one value or for many, and
an expression that ends in many values ends as a list. The report of an expression in these contexts is
resolved by Polars in a group by of the step's own keys, so what it says of every call is what the
group gives.

A predicate of a `having` needs one value for each group, which Polars casts to a `Boolean` to keep
the group or not: the rule `having-gives-one-value` refuses the values of the group, which it cannot cast
at execution, and `having-casts-to-boolean` refuses a dtype that it cannot cast, such as `String`, `Date`,
`List` or `Struct`. A numeric value or null is cast where it is the only predicate, as Polars does, and beside
another predicate it must be a `Boolean`, for Polars combines the predicates as a filter's are. A null
literal is cast whatever dtype it is given, as every value of it is null. A condition that is the
predicate gives the value of its branches as the predicate, so each branch is judged as a predicate is,
and a condition whose predicates and values are each one value is one value for each group, with an
`otherwise` or without one. Whether
a predicate may end is what the rules say and not what the table recorded for a column, which gives the
values of a group. The columns a group by gives, its keys
and its aggregates, are named differently, whether by the name a pair gives them or by the column the
expression reads, and `grouped-names-are-distinct` refuses two of one name, as Polars does at schema
resolution.

The keys of a group by are met as the items of a `select` are: a key that takes some of the values, as
`head` and `filter` do, and a key that drops the nulls or the NaNs it reads, as `drop_nulls` does, give a count the
arguments or the data decide, so Polars refuses them beside a key of another length. Where `maintain_order` keeps
the order of the groups, `kept-order-needs-keys-of-the-rows` refuses such a key alone too, for Polars fails it
at execution unless by chance its count is one or the rows': the rule is stricter by design where a sample
makes it so, as the counts of a select are. A step with no key, and one with no aggregate, are what Polars says:
a table of one row for `len`, and the keys alone for an empty `agg`.

A call on a group by says what it is in the catalogue view, `having` or one that finishes the grouping, so the
editor does not key on the identifier of an entry.

A focused campaign draws the step where `DAGEIST_FUZZ_FOCUS` names `LazyFrame.group_by`, and no campaign
without a focus does. What it finds is settled, by a fix or by a limit that names why, in these ways:

- An expression of a group by that disagrees as it does alone in a `select`, at the same stage and for the
  same reason, is excused by the limits that excuse it there.
- What Polars does with the values of each group, where it runs a pivot's aggregate and the aggregate and
  the `having` of a group by with kernels of its own, is held to Polars in the grids first, and what the form of a
  call decides is the walk's: the key of a window in `agg` and `having` is elementwise, as a join's is, and a literal
  that a method maps or whose values it replaces is given no values beside it. A finding of a campaign becomes a cell
  of a grid before it is anything else, and is settled by a fix of the walk or by a line of the grid with its reason.
  What stays is one limit, `a-group-aggregate`, whose causes each have a control or are the empty table's: the empty
  table has no groups and an operation on the values of no group is refused for a dtype, which no grid can hold for it has
  no rows to say (#245, as is what Polars refuses of a null literal or a column of `Null` there, the kernels' dtypes against
  the plan, whose cause is where the expression is evaluated and not the typing of a null literal that #228 tracks);
  a replacement that is given a pattern for each row that Polars does not yet implement in the kernels of a group, a count
  or an index that a call takes of the values of a group and casts for each group, and a string replacement given the
  values of a group as its value, which Polars refuses for the lengths it meets, are excused where Polars does not refuse
  the same aggregates and predicates as the items of a `select` of the same table for that objection, which the limit asks
  of Polars; and what the tables refuse of the aggregate or the predicate of a group where Polars allows it, in a call
  after the group by (the keys are evaluated as the items of a `select` are), where Polars refuses the same expression as
  the item of a `select` for that objection, which the limit asks of it. A group by with no key is one group that Polars
  evaluates as a select does, which accepts a window key that is not elementwise and a literal beside the values of the
  group, so the rules for them hold only where there is a key; what is refused of its aggregates by the tables alone is a
  null literal, which the limit for a literal holds, or a part Polars does not evaluate, which a probe settles. A strict
  replacement that lists the values of a group is the limit for a strict replacement given no default, which the calls
  after the group by now reach, and a window of one value that expects a scalar of a replacement of columns is a reason of the limit for a replacement of columns in a window.
- A share of `quantile` outside 0 to 1 is `a-share-outside-zero-to-one`, which no table holds (#224).
- A method of the tables' measure of many values, applied to one value inside a condition that is in the
  predicate of another or beside a comparison, was one value that the walk gave a list (#244): what the walk has
  no dtype for is no longer taken for many in a condition, which settles the cases a campaign found.
- A key that holds two refusals of the rows, which Polars names in either order and with the values of either row
  it meets first, is said to give the smallest in words that the engine and the asker name when each is run
  again, and a case that a limit excuses of a refusal it names when observed again is excused (#234). The
  settlement samples: a step is run again up to eight times, so a refusal that Polars names in none of the runs is
  not seen, and what it settles is statistical, not exact.
- A key that drops values, and the keys a count of which is the data's, are stricter by design, as counts are.
- A having predicate that the rule of the cast refuses and Polars casts, because it is null in every group, is
  `a-having-predicate-of-nulls` where the group by run with the predicate, tested for being no null, finds none that
  is. The walk itself follows the nulls it can see: a null literal, a `Date`, `Datetime` or `Time` made with a null part, the
  difference of one value and a condition whose values are nulls, through the calls that keep a null.

Focused campaigns of 8000 cases end with no disagreement at the seeds 11, 99991, 3141592, 777777, 1618033,
2024061 and 8675309, run at the head that holds the last change of the walk. The seeds 777777 and 1618033 each found
a case on the way, which became a cell of the grids of the keys of a window and of the methods that are given values
beside what they follow before it was a fix, and the other seeds are those that ended with none.

A shortcut aggregates every column that is not a key, as Python's does with `all()`, which Polars expands to
the columns the keys do not name. The walk asks the tables of the method it stands for, such as `sum`, in the
aggregation context for each such column, with the options the shortcut was given, and refuses the shortcut with the
method's words where Polars refuses the method for one of them, as it refuses the sum of a `String` column.
Where it cannot tell which columns are aggregated, because a key's name is not known, it says it cannot tell.

A grouping over keys that do not include a working window's key is not exact on a window; the step
says nothing about windows until they exist, which [#118](https://github.com/bj-data-eng/dageist/issues/118) records. The time-based groupings, `group_by_dynamic` and `rolling`, are
their own steps and begin the same sequence of calls.

## Which Combinations Polars Allows

Polars' schema resolution does not refuse every invalid combination. The
schema of `dt.date` on a `String` column is a `Date`, and the call fails only
at execution. `cum_sum` on a `String`, `dt.total_days` on something that is
not a `Duration`, and a comparison of a string with an integer are the same.
So the step editor cannot learn what it may offer from a schema.

The engine instead runs every combination of the catalogue in Polars, once,
and keeps what it found as four text artifacts in
[api/catalogue/](../api/catalogue/dtypes.txt), one combination to a line,
sorted, so that a Polars upgrade shows as a readable diff. A combination counts
as allowed only when Polars resolved its schema, ran it on three rows that
include a null, and ran it on a table with no rows. Where Polars refuses, the
line records where it did and its own message, truncated at the first blank
line, with no plan, address or timing in it. The stage is `schema`, `rows`
(schema resolution accepted it and execution refused it: a mistake only
execution shows) or `empty`. An allowed line records the dtype of the result and
whether it is `one` value for the three rows, `many` or `counted`.

| Table | One line for |
| --- | --- |
| `counts.txt` | An expression that ends in each context and gives one value, as many values as the table has rows, or another number of them, the first two of the three rows: [a count of values](#a-count-of-values). One line for each context and each of the three. |
| `dtypes.txt` | A method of an expression on a receiver of each of the representative dtypes, and for each of its expression parameters, with an argument of each of them. Parameters are varied one at a time, the others at a fitting default. A top-level function that takes expressions has no receiver: its lines write a dash for it, one for each argument of each of its expression parameters. |
| `contexts.txt` | An entry in each context: a position that holds an expression, or such a position inside an expression that stands in one. Two lines for each, one for the expression going on from the entry and one for the expression ending at it. |
| `options.txt` | A method that has options, on a receiver of each of the representative dtypes, or a step, or a top-level function, on each dtype of its first expression, with each pair of values of its options, the Booleans, the words of a choice and the dtype a call gives; with one value of its option when it has only one. A call that needs a dtype, as a cast needs the one it gives, has a line for each dtype alone and with each value of another option that is not its default. |

A refusal the walk reads from a line shows Polars' own error as the refusal of the person's step, and
Polars gave that error on the measuring frame: a column `a` of the receiver, a column `b` of the argument and
three rows, with the strings `1d` and `2d`. The error is read through `without_the_measuring_frame` in
`dageist-catalog`, for the refusal of a line of any of the four tables and for the refusal of a count, and it
loses what names that frame: the names of its columns and series, the counts of its values and its sample values.
Each shape of error that names the frame has a rewrite of its own. Where the frame's words are a tail, as the
column, the count of values and the values of a failed conversion are, the error ends before them, as
``conversion from `str` to `f64` failed`` does; where they stand inside, as the two series of a comparison do, only
they are removed, and the dtypes and the operator stay. Nothing else of Polars' text changes, and an error that names
nothing of the frame is read as the table records it. The tables are not edited, the refusal keeps its stage, and the
dtypes of the frame inside Polars' words, such as the fields of a struct, stay as Polars spells them. A test
holds the refusals of every refused line of the four tables against a list of the frame's names, and of the forms in
which Polars writes a name, a count of values and sample values, written by hand and apart from the rewrites, so a
shape of error that a refresh of the tables adds fails the test until it has a rewrite. The campaign target reads
Polars' own words of a probe through the same function before it compares them with the tables' reason, as Polars
gives them on a frame of the same names.

The representative dtypes are every integer and float width, `String`,
`Boolean`, `Date`, `Time`, `Datetime` with and without a zone, `Duration`,
`Null`, `Decimal` and `Struct`, and a `List` and an `Array` of each of those that is not a
`Struct`: 22 scalar dtypes, so 67 classes. A `List` or an `Array` of a `List`, an `Array` or a
`Struct` is no class, and the walk says nothing of what follows one, as it says nothing of a dtype
the tables do not cover. Where the walk loses a dtype so, the run asks the tables of the dtype Polars resolves
for each call that follows, as the walk would have: a method that depends on the inner dtype, or a
`list` or `arr` method, is refused after a `List` or an `Array` of a `List`, an `Array` or a
`Struct`, after a class the tables do not measure it on, and after one whose lines record a panic
or rows that contradict the schema. A method that depends on the inner dtype is refused given an
expression of such a dtype, or of a class it is not measured on, as an argument, whether it is a
column, a value taken of one or a connected input, and whether the walk lost the dtype or not. A
`list` or `arr` method that the tables refuse, as `list.max` of an `Array` is, and any call that
the tables refuse after a `List` or an `Array`, whatever it is given, is refused like any call the
tables refuse, and the step is not run: Polars may put one that both branches of a condition share
in its plan, and its optimizer then panics on the plan, as it does of the sum of an `Array` of
`Date` and a `Boolean`. Where the walk lost the dtype before the call, the run asks the tables of
the dtype Polars gives and of the dtypes of what the call is given, and refuses the same calls. A
dtype of a class is any member of it: an array of any width is its class, and the tables measure
arrays at width 2, which the walk carries as it carries the time unit and the time zone of a
`Datetime`. [Lists and arrays](#lists-and-arrays) says which of the classes each method is
measured on.

The contexts are a `select` item, a filter's predicate, a sort key, a join key
on each side, a pivot's aggregate, a key of `group_by`, an aggregate of `agg`
and a predicate of `having`, each also with, inside the expression
that stands there, `over`'s `partition_by` or `order_by` or a condition's
predicate or value. That is two levels deep, and a location deeper than that is
judged by its outer position and the innermost nested one: an `over` key inside
a condition's value is a key, and a predicate inside one is a predicate.
A join's `right_on` is evaluated against the other table, whose columns are
named differently from the left table's, so a column of the wrong table is
found missing. A join's `on` is the keys of both tables, so Polars evaluates it
against each, and the walk judges it in both contexts. A pivot's aggregate begins
with `element()`. An aggregate of `agg` and a predicate of `having` are evaluated on
the rows of each group: [the aggregation context](#the-aggregation-context) says what
that makes of an expression.

Whether an entry may stand at a location is not whether it may end an expression
there, so the context table measures each entry in each context twice. On the
line of `continues`, the expression goes on from the entry with a neutral
continuation that the context needs, and the line says whether the entry may
stand there at all: `.is_not_null()` where a `Boolean` is required (a filter's
predicate, what a condition gives in a filter, a condition's predicate), a cast
to the dtype of the other table's key for the whole expression in a join key,
`.first()` for the whole expression in a pivot's aggregate, and
`.is_not_null().all()` for the whole expression in a `having`; nothing where
the context needs nothing. A window in a join key, or in a pivot's aggregate,
is refused however it goes on. On the line of `ends`, the expression ends at the
entry as it is, and the line says whether the entry may end an expression
there: a sum may stand in a filter's predicate, followed by a comparison, though
it may not end it.

A method that takes an option in place of a parameter, as `fill_null` takes a
`strategy` in place of a `value`, has a line of the context table for each word of it as
well as for the method as it is, under its name with the form after it, such as
`Expr.fill_null[strategy=forward]`: Polars calls a fill by `zero` or by `one` elementwise, as a
join's key must be, and a fill by any other word not, so one line would say a wrong thing of
one of them. A parameter that a step always gives and another is given in place of, as `reinterpret`'s `signed` is, is
measured with the companion `signed=true`, which every number takes, and the `dtype` given in its place has no cell
of its own, for `reinterpret` is elementwise whatever it is given: the grid of the contexts holds `signed` and
the dtypes alike wherever they stand. `is_in` is measured with a `List` column as the values it tests membership
in: Polars meets a `List` row by row, so a join may key on it, where the same call given a column of its own
dtype, which Polars deprecates, is [omitted](#the-omitted-forms) and was a set met whole, no key. `drop_nulls`
and `drop_nans` are measured on a column that holds no null: how many values a column has once the nulls are
dropped is for the rows to say, and a column that holds one has fewer than the table has rows, which Polars
refuses to meet them.

Every call is built through the catalogue's own build functions and run on
fixed sample tables, by an engine test that checks the committed files are
current and, with `DAGEIST_REFRESH_TABLES=1` in the profile `measure`, which runs
Polars as its release runs ([How Dageist Is Built](#how-dageist-is-built)),
rewrites them. The test runs
Polars on one thread in a process of its own, because Polars runs two sides of
some operations in parallel and reports whichever fails first, which would
give a different reason from run to run. The
[refresh procedure](how-to.md#refresh-the-tables-of-allowed-combinations)
says how to read the diff.

Some rules are not Polars' to hold, and are named in `dageist_engine_contract::Rule`
and referenced from the lines of the context table they govern:

| Rule | Says |
| --- | --- |
| `pivot-aggregate-gives-one-value` | A `pivot` aggregate must be one value per group. Polars lets a running sum stand there. |
| `condition-predicate-is-boolean` | The predicate of `when` must be `Boolean`. Polars finds an integer there only at execution. |
| `filter-predicate-is-boolean` | A `filter` predicate must be `Boolean`. Polars refuses an expression that ends in anything else, but a method whose result is not a `Boolean` may stand partway through one. |
| `gather-indices-are-whole-numbers` | The indices of `gather` must be of an integer dtype. Polars refuses indices of any other dtype with "`gather` indices must have integer dtype" at schema resolution, whatever the rows, and takes a list literal of integers as a series of `Int64`. |
| `arrays-meet-at-one-width` | The `Array` operands of a method that gives an `Array`, of `is_in`, `list.concat` and `arr.dot`, and the `Array` values of `then` and `otherwise` must have one known width; an `Array(Null)` given to `list.concat` may have any. Polars refuses to add an `Array` of width 2 to one of width 3 or to look one up in the other, and gives a `List` where it fills one with the other or takes one for a value of a condition and the other for another, where the tables, which write one width, give an `Array`. `arr.dot` of two widths is refused at schema resolution; `list.concat` of two widths is refused only at execution, and it takes them on a table with no rows. An `Array` of `Null` given to `list.concat` as an operand is a null at each index, whatever its width, and is allowed; as the `Array` that `concat` follows it is the width it is, and Polars refuses it beside an `Array` of another width. The walk carries the width of each array. |
| `flat-number-is-no-list` | `indices` of `list.gather`, `other` of `arr.dot` and `list.concat` beside an `Array` take no integer or float literal without an explicit dtype, nor an expression of such literals. Polars refuses `list.gather` and `arr.dot` of it at schema resolution, as a flat value where a `List` of integers or an `Array` is wanted, so a table with no rows refuses it too. It takes `list.concat` of it at schema resolution, as a `List` of an unknown dtype, and refuses it at execution, as a value of no supertype with the `Array`, even on a table with no rows. The in-memory and the streaming engine refuse it, whatever the values. Give the indices as a list literal, the other array with `to_array`, or take a column. |
| `overlapping-is-not-leftmost` | `str.extract_many` and `str.find_many` take not both `overlapping=True` and `leftmost=True`. Python refuses both set to `True` before it asks Polars, with "can not match overlapping patterns when leftmost == True", whatever the strings and the rows. |
| `replacement-list-meets-the-patterns` | Where `patterns` and `replace_with` of `str.replace_many` are list literals, `replace_with` must be one string or as long as `patterns`. Polars refuses any other length at execution, with "can't broadcast Series", on a table with or without rows, in the in-memory and the streaming engine, and meets the lengths before it looks for a null. A null list literal as either gives nulls before that, whatever the other holds, which the rule does not refuse. The rule reads only list literals: where either list is an expression, whether the lengths fit is what the list it gives decides, which the rows decide for an expression of the table's columns and is the same on every table for one such as a list literal taken as its first value, so the walk refuses no such pair and leaves it to Polars, which refuses it at execution if the lists do not fit. |
| `replacement-lists-hold-no-null` | Where `patterns` and `replace_with` of `str.replace_many` are list literals, they must hold no null. Polars refuses a null among the strings it replaces, and one among what replaces them, with "'patterns'/'replace_with' should not have nulls", whatever the strings and the rows, in the in-memory and the streaming engine. It takes the one null of a list of replacements beside a list literal of no strings to replace, which is broadcast to length 0, and it gives nulls where either list is a null list literal, whatever the other holds, which the rule does not refuse. The rule reads only list literals: where either list is an expression, whether it is a null list or a null stands in it is what the list it gives decides, which the rows decide for an expression of the table's columns and is the same on every table for one such as a list literal taken as its first value, so the walk refuses no such pair and leaves it to Polars, which refuses it at execution if a null stands among the strings. |
| `element-dtype-is-measured` | A method whose result depends on the inner dtype, which `SENSITIVE` names, takes `List` or `Array` of integers, floats, `String`, `Boolean`, `Date` or `Datetime` only. For another `List` or `Array` Polars is not asked, since it panics on some, as on `diff` of an `Array` of `Null` and on arithmetic of a `List` of `Null` with a null. A document that holds such a call is refused before it runs. |
| `array-cut-is-of-a-constant` | `n`, `offset` and `length` of `arr.head`, `arr.tail` and `arr.slice` with `as_array=True` must be integer constants: an integer literal, a literal with an integer dtype, a cast of one to an integer dtype, or a difference of them. Polars reads them from the expressions as they are written, refuses a column, a float literal without an integer dtype, a string or a null when it builds the expression, saying that the offset or the length must be a constant integer, and panics on a calculation by any other operator, a sum or a product of numeric literals, or on a difference beyond the integer range; given an integer dtype, a float or a Boolean is the number the dtype holds of it, except for `UInt128`. The width of the array it makes is the one the constants give, which the walk carries as it carries that of `to_array`. |
| `array-place-is-in-the-width` | `index` of `arr.get` must be within the width of the `Array`. Polars refuses `get(3)` and `get(-4)` of arrays of width 3 at schema resolution, and refuses the index of any other form, a column or a numeric literal with an explicit dtype, at execution, which the data decide. |
| `array-cut-keeps-its-dtype` | `arr.head`, `arr.tail` and `arr.slice` with `as_array=True` do not take an `Array` of `Date`, `Datetime`, `Duration`, `Time` or `Decimal`. Polars gives the `Array` it makes that inner dtype at schema resolution, and at execution the integers the values are stored as, so that a sort or a join of the slice refuses it. |
| `rolling-min-samples-fits-the-window` | `min_samples` of `rolling_sum`, `rolling_min`, `rolling_max`, `rolling_mean`, `rolling_median`, `rolling_std`, `rolling_var`, `rolling_quantile`, `rolling_rank`, `rolling_corr` and `rolling_cov` must be `<= window_size`. Polars refuses a `min_samples` above the `window_size` of the sum, the smallest, the largest, the mean, the median, the standard deviation, the variance, a quantile and a rank, whatever the values, in its in-memory engine, and in its streaming engine where the values the window follows hold any, as one value or the rows of a table with rows do; where they hold none, as on a table with no rows or after a condition that keeps no row, its streaming engine gives an empty result. It gives null for the skew and the kurtosis, which are not refused. A quantile's window is 2 where it is not given. |
| `rolling-values-are-not-a-struct` | `rolling_mean`, `rolling_median`, `rolling_quantile`, `rolling_std` and `rolling_var`, and their `_by` forms, do not take a `Struct`. Polars casts the `Struct` field by field to a numeric dtype and panics at execution, whatever the window, the key and the fields. |
| `rolling-key-matches-the-values` | `by` of a `rolling_*_by` method must be as long as the expression it follows. Where the values the window follows hold any, Polars refuses a key of one value beside many values, of many beside one, and of zero beside any, as of another length, in the in-memory and the streaming engine, on a table with or without rows; where they hold none, as on a table with no rows or after a condition that keeps no row, it takes a key of any number of values, which it does not read. A count the data or the arguments decide is not known to be the values'. |
| `ewm-decay-is-valid` | `ewm_mean`, `ewm_std`, `ewm_sum` and `ewm_var` take exactly one of `com >= 0`, `span >= 1`, `half_life > 0` and `0 < alpha <= 1`. Python refuses none given, more than one and a numeric value outside its range before Polars is asked, whatever the values, in the words the walk gives, and turns the one given into the smoothing factor Polars is asked with. |
| `ewm-key-matches-the-values` | `by` of `ewm_mean_by` and `ewm_sum_by` must be as long as the expression it follows. Polars refuses a key of one value beside many values, of many beside one, and of zero beside any, as of another length, in the in-memory and the streaming engine, on a table with or without rows, and takes a key of the count the values have; a count the data or the arguments decide is not known to be the values'. |
| `strptime-dtype-is-a-time` | `dtype` of `str.strptime` must be `Date`, `Datetime` or `Time`. Python reads the dtype to choose the method it calls, and refuses any other before Polars is asked, whatever the values, in the words `dtype` must be of type {Date, Datetime, Time}. |
| `time-format-is-readable` | A `format` for a `Date` or `Datetime` with `exact=True` must hold an hour and a minute directive together or neither, `%S` only with an hour, and `%I` or `%l` and `%p` or `%P` together or neither. Polars compiles no such format for a `Time`, nor for a method that is not exact, which parses the strings the rows hold. |
| `decimal-scale-is-in-range` | `scale` of `str.to_decimal` must be `0 <= scale <= 38`. Python cannot pass a negative scale to Polars as the unsigned integer it takes, and Polars refuses one above the 38 digits of the decimal it makes, whatever the string, in the in-memory and the streaming engine, on a table with or without rows. |
| `integer-base-fits-thirty-two-bits` | `base` of `str.to_integer`, given as a literal, must be `0 <= base <= 2^32 - 1`. Polars casts it to `UInt32` with `strict`, and refuses a negative base or one above that, whatever the string, in the in-memory and the streaming engine, on a table with or without rows; a base that is no base of a numeric value, as 0, 1 and one above 36 are, it refuses only where it parses a string, which the rows decide. |
| `sample-takes-n-or-a-fraction` | `sample` and `list.sample` take not both `n` and `fraction`. Python refuses both with `cannot specify both `n` and `fraction`` before it asks Polars, whatever the values, the receiver, the table and the engine, on a table with or without rows, even where both are 0, in the method of an expression and in the method of a list alike; a call given neither takes one value, as `n` is 1 unless it is given; and a null literal is given, as it is no `None` of Python's. |
| `seed-is-unsigned` | `seed` must be an integer `>= 0`. Python passes it to Polars as an unsigned 64-bit integer and refuses a negative seed before it asks Polars, whatever the values, the method of a rank and the engine, on a table with or without rows. |
| `json-path-is-valid` | `json_path` of `str.json_path_match` must be a valid JSON path, such as `$.a` or `$[0]`. Polars compiles the path before it reads a row and refuses one it cannot, whatever the values, on a table with or without rows, in the in-memory and the streaming engine; a string that is no JSON, or holds no value at a path that compiles, gives a null at execution. |
| `place-is-not-a-struct` | `list.get` and `arr.get` do not take a `Struct` as `index`. Polars casts what it is given, and panics at execution on a `Struct`, by an unwrap of the cast that failed. |
| `element-only-in-pivot-aggregate` | `pl.element()` is allowed only in a `pivot` aggregate. Polars refuses it elsewhere, but as a panic when the table is sorted. |
| `join-key-names-are-not-repeated` | A join must not pair the same two key names twice. Polars names a key by the column its expression begins with, whatever methods follow it, `literal` for a literal and by its first value for a condition, and refuses a join in which the key of one side and the key it is paired with repeat the names of an earlier pair: `left_on=[k, k.sum()]` with `right_on=[rk, rk.sum()]` is refused, and with `right_on=[rk, ra]` is not, for the pairs differ. A name repeated on one side only is allowed. `on` pairs each key with itself. An alias is refused in a join's key by `alias-is-no-join-key`. The rule is asked by the walk, which finds the names of the whole join and reports the refusal at the later left key that makes the pair again. Polars pairs the keys after expanding each side, so a key that may expand to several columns (a `col` of several names or a pattern), a key that begins with an input or is not picked yet (a hole), and an item that is no expression shift every pair after them. The rule judges only the pairs before the first such key on either side, and none after it. |
| `key-flags-are-one-for-each-key` | `descending`, `nulls_last` and `reverse` must each be one Boolean, or a list of one Boolean per key with no null. They are `reverse` of `top_k_by`, `bottom_k_by` and the steps `top_k` and `bottom_k`, and `descending` and `nulls_last` of `arg_sort_by`, `sort_by` and the step `sort`. Python's `extend_bool` refuses a list of another length, "the length of `reverse` (1) does not match the length of `by` (2)", and its binding a Boolean of the list that is not set, "'None' is not an instance of 'bool'", before it asks Polars, whatever the rows. `per_key_booleans_refused` in `call.rs` reads it from the call's own arguments, counting the keys of a starred parameter with the one before it. |
| `unique-keys-are-not-empty` | `subset` of `unique`, given as a list, must name at least one column. Polars refuses an empty list, `at least one key is required in a group_by operation`, at execution, whatever the rows, in the in-memory and the streaming engine, and its streaming engine panics on it where `keep` is `any`, its default, or `first`, in either order of the rows (a Polars bug candidate, [#292](https://github.com/bj-data-eng/dageist/issues/292)), where `last` and `none` give it the error the in-memory engine does; a step given no list compares the rows by every column. |
| `unique-key-is-not-a-bare-value` | An integer, float or Boolean literal given as a key in `subset` of `unique` must have an explicit dtype. Python reads each key as a column name, a selector or an expression and refuses one that is none, `cannot turn 'int' into selector`, before it asks Polars, whatever the rows; a literal with an explicit dtype is an expression and is taken. |
| `fill-null-takes-a-value-or-a-strategy` | `fill_null` takes exactly one of `value` and `strategy`. Python refuses both, `cannot specify both `value` and `strategy``, and neither, `must specify either a fill `value` or `strategy``, before it asks Polars, in the method of an expression and in the step alike; a `limit` given alone is neither. |
| `fill-null-limit-needs-a-direction` | `limit` of `fill_null` requires `strategy` `forward` or `backward`. Python refuses it beside any other strategy, and beside a value, `can only specify `limit` when strategy is set to 'backward' or 'forward'`, before it asks Polars, in the method of an expression and in the step alike. |
| `shift-fill-meets-the-shifted-dtype` | `fill_value` of `shift` must have a supertype with the shifted dtype, which an integer or float literal without an explicit dtype lacks with a nested, `Binary`, `Categorical` or `Enum` dtype. A `Binary`, a `Categorical` or an `Enum` is shifted with no fill, a string, a null of the dtype `Null` or a value of its own dtype, and not with a numeric value, a Boolean, a `Decimal`, a `Date`, a `Time`, a `Datetime`, a `Duration`, a `List`, an `Array` or a `Struct`, as a literal with or without an explicit dtype, nor a null of such a dtype; and a value of a `Binary`, a `Categorical` or an `Enum` fills no column but a `String` column, a column of the dtype `Null` and one of its own dtype. Polars' development branch refuses all of these at schema resolution of the shift, with `failed to determine supertype` or `got invalid or ambiguous dtypes`, except a `Struct` shifted with a numeric literal without an explicit dtype, which it resolves as the dtype of the literal, an upcast it marks to raise an error in 3.0; Polars 2.2.0 does not refuse any of them at schema resolution, and at execution it refuses some, panics on some and gives a column for others. A `List`, an `Array` or a `Struct` shifted with a value of a class of the tables is left to the tables, which refuse a string as the fill of a `List` or an `Array`, as Polars does. |
| `key-is-elementwise` | A join key, or the key of `over` in `agg` or `having`, must be elementwise, compare no column with null or a literal its dtype cannot hold, and `replace` with no column. A join's own key holds no aggregate beside a column (`lower_bound` and `upper_bound` are none, as Polars turns each into a literal in its plan and drops what it follows), no method that takes some of the values, as `head` and `filter` do, and none that gives the elements of what it follows, as `explode` and `list.explode` do, unless it goes on to an aggregate, which makes the key one value; such a method is not elementwise even of a literal, so a key that holds one of a literal is refused, no `eq_missing` or `ne_missing` of an integer column with a float literal, or an integer that the dtype of the column cannot hold, which Polars 2.2.0 decides while it coerces the types, for no value of the column is the number, and leaves a constant repeated to the length of the column, which it refuses as not elementwise, for `repeat` is no elementwise call and the length is an aggregate, and no column compared with a null literal, `is_between` being two comparisons of its value with each bound, so a bound that is a null literal without an explicit dtype is one and a null it follows, or a bound with an explicit dtype, is not. Polars refuses such a key as not elementwise: it decides a comparison with a null literal while it coerces the types, and leaves a null repeated to the length of what is compared, or a plain null where that is one value, at any depth, in an operand, before a method or in a condition's predicate, and a key whose column has gone is not elementwise. A key holds no replacement whose old or new values read a column, which Polars calls elementwise only where they are literals, except where a fold drops it as it drops an aggregate: `a.replace_strict(old=b, new=1).sum() < null` in a condition's predicate is taken, for Polars never evaluates the replacement, and the same replacement given a numeric value to compare with is refused. A subtraction with a null does not drop an aggregate it follows or is given: `k != f.len() - null` is refused. Nor does a fold drop a side that is more than one value or literals alone: `(k - a.sum()) > (b.first() == null)` is refused, for Polars evaluates the side that holds a column beside the aggregate. It allows a key that is wholly an aggregate, a null alone, a comparison of literals, a null beside a column that is not compared, an aggregate compared with a null, a column compared with a null inside the one value that a comparison of a null is given (`null != (f != null).min()` is a null whatever it is given, and `null != f` leaves a null where a column was), a column compared with a null that a later comparison with a null drops with the one value it follows (`(null > h).last() >= null` drops `null > h`, which `(null > h) >= null` does not), and in the key of a window in a select, a filter or a sort an aggregate beside a column. `and_` and `or_` given no operand are the expression they follow, so a null followed by one is still the null a comparison is given, and a comparison that follows it is the first Polars meets. A comparison of missing values, `eq_missing` or `ne_missing`, with an integer that some dtype cannot hold, negative or above 127, is one Polars decides where the dtype of what it compares cannot hold the number. Where what is compared is one value, as a count is, it gives a plain constant, so what it follows is a literal and an aggregate in it is not met: `len() ne_missing -1` less a column is taken, for an unsigned count cannot hold a negative number, and a numeric value from 0 to 127, or any other comparison, is not decided, so the key is refused. A float is decided for a count as it is for any integers, which leaves a constant, and kept where the dtype is a float dtype. Where it is a value for each row, the walk knows the dtype of the column and says which of the two: it refuses the number the dtype cannot hold, whether the number follows the column or leads it, takes the one it holds, as a cast that widens the dtype does, and says that it cannot tell where the dtype is not known. Polars decides no comparison with an integer that a document can write as an integer literal against a column of `Int128`, which holds them all, nor against one of `UInt128`, not even with a negative number; a float with a fractional part is decided for either, as is a negative float for `UInt128`, and an integer above what `Int128` holds, which only a literal of `UInt128` made of a string or a float can be, is decided for the unsigned columns of 8 to 64 bits and kept for the others. The literal is what the step engine makes of its value and dtype, which is the value cast to the dtype, so a float or a string given an integer dtype is an integer and a string given a float dtype is a float. Polars reads it so: a literal of an integer dtype, or without an explicit dtype, is decided where the column cannot hold it; one of `Float32` or `Float64`, or a float literal without an explicit dtype, is the number it is where that number casts to the float exactly (below 2^24 for `Float32` beside the 8 and 16 bit integers, below 2^53 otherwise), and is decided where it has a fractional part or the column cannot hold it, a negative float being decided even for `UInt128`. The comparison is kept for a literal of `Float16`, of `Boolean` or of any dtype that is not numeric, and for a float that does not cast exactly. What the dtype of an aggregate decides, whether Polars keeps the comparison, the document does not decide, so a limit covers it. A column of the dtype `Null` holds a null in every row, so comparing it with a null or a column leaves no value of it to replace, though it is a column to an aggregate beside it. The rule holds what the evidence settles. What Polars does with a comparison with what an earlier one folded depends on dtypes that the document does not decide, so a limit covers it, and so does an interval with a null bound with an explicit dtype or a negative integer as a bound. The context table measured an entry as the whole key, and what a key holds is a matter of the whole expression, so the caller that walks it asks `rule_forbids_a_key_known_not_elementwise`. The key of a window in what a group by evaluates, in `agg` or in `having`, is held to the same: Polars refuses a window that groups or orders by what is not elementwise where a group evaluates it, and accepts one in a select, a filter or a sort key. |
| `literal-beside-values-in-a-group` | In `agg`, `having` or a `pivot` aggregate, `old` and `new` of `replace` and `replace_strict` of a literal never take values read from the group or an aggregation; other parameters take them where an aggregation follows. `dt.replace`, `str.splitn` and `str.split_exact` refuse the values of the group as a map of one value beside many (in a `having` where the call stands beside another value), and in a `having` one value of an aggregate, and `sort_by` refuses them where it stands alone; `replace` and `replace_strict` refuse both, as a replacement of a literal by values for each row that Polars does not yet implement, and `str.replace`, `str.replace_all` and the default of `replace_strict` refuse both in `agg` and one value of an aggregate in a `having`. The grid in `grids/kernels.rs` holds each cell of it to Polars. |
| `folded-function-is-no-join-key` | A join key must not hold `pl.datetime` or `pl.duration` of literals only. Polars makes a literal of a `polars.datetime` of no zone, or a `polars.duration`, whose every part is a numeric literal or not given, and names it by an alias, which a join's key may not hold anywhere, in a condition of it as well: it refuses the key with `'alias' is not allowed in a join key`. A column among the parts, or a zone, leaves the call a call. The values may stop the folding, as a month of 13 does, and Polars then refuses the call at execution, which the in-memory and the streaming engine both refuse. The walk asks the rule of each such function in a key; `polars.date` and `polars.time` are always named by an alias, so the tables refuse them in a key. |
| `alias-is-no-join-key` | A join key must not hold `alias`, nor `pl.row_index`, `pl.ones` or `pl.zeros`, which add one. Polars refuses it in any part of the key, whatever the rows, and says of an `alias` `'alias' is not allowed in a join key, use 'with_columns' first`; add the column in a step before the join, or name a column the key reads with a method of `name`, which a key may hold. |
| `name-keep-needs-a-column` | `name.keep` must follow an expression that reads a column. Polars keeps the name of the first column an expression reads and refuses one that reads none, a numeric or string literal, the count of rows or a range of numeric literals, with ``name.keep_name` expected at least one column name`. The walk finds the first column an expression reads; the rule is said where it finds none. |
| `column-place-is-in-the-table` | `nth` takes indices `-n <= i < n` for a table of `n` columns, and `first` and `last` need a column. Polars refuses any other with `cannot get the n-th column when schema has m columns`, whatever the rows. |
| `one-or-zero-fits-the-dtype` | `dtype` of `ones` and `zeros` must be an integer, float, `Boolean`, `String`, `Decimal`, `List` or `Array` dtype. Python has no one or zero for `Date`, `Datetime`, `Time`, `Duration`, `Null`, `Binary`, `Categorical`, `Enum` or `Struct`, and refuses it with `invalid dtype` before it asks Polars, whatever the rows; a `List` or an `Array` of a dtype that has none is taken by Python, which fills it with nulls. |
| `pivot-aggregate-reads-no-column` | A `pivot` aggregate reads its values with `pl.element()`, `first()` or `nth(0)` only. Polars takes `first()` and `nth(0)`, `strict` set or not, there as it takes `element()`, and refuses every other form of `first`, `last` and `nth`, a name given to `first` or `last`, `last()`, and `nth` of another index, of several indices or of none among them, whatever the rows. |
| `pattern-is-valid` | A pattern must be a valid regular expression, such as `[0-9]+`. The rule is not a combination of dtypes the tables measure but a value, so it asks Polars: the walk gives `offer` the patterns a call is given, and `offer` refuses one that `check_pattern` refuses, in the rule's words followed by Polars', before the tables are read and whatever the receiver is. Polars refuses the same pattern with the words `regex error` where a method that takes it runs, which the target holds the rule to. |
| `replacement-values-match-in-number` | `new` of `replace` and `replace_strict` must be one value or as long as `old`, and `default` one value or as long as the expression. One value given an operand of many values, or put over a window that does not explode, is as many values, for the window gives each row of its group what it gives the group, while a window that explodes gives one row for each group; what a replacement lists is a table it looks values up in, so it gives as many values as what it follows. A condition whose predicates and values are each one value gives one value, whether or not Polars drops its predicates, so what follows it is counted; where only its values are one, the number depends on what Polars drops, and is not counted. Polars refuses `new` of many values beside an `old` of one, and a `default` of many beside a value of one, at execution. The walk finds how many values an expression gives from its shape, and does not judge one that is not walked to its end or whose count Polars's plan decides, as a condition with one expression for all its values. |
| `parameter-takes-one-value` | The parameter must be one value, and not one selected by a method such as `head`, `filter` or `unique`. `shift`'s count of rows and fill and `diff`'s count refuse the rows, a count of values and the one value that a method took of one value, which Polars cannot tell is one before execution, with "must be a scalar value", in a select and in a window; a percentage change, a quantile and `top_k` and `bottom_k` refuse the rows and a count, and take that value. A numeric literal and an aggregate are one value for all of them. |
| `values-meet-in-count` | Operands must be one value or as long as one another, and `new` and `default` of `replace` and `replace_strict` one value where the expression is one. They are the operands of a method, the predicates and values of a condition, and the items of a select. The rows are no count of values that the data or the arguments decide, and two such counts that are fixed and differ are not the same; a step that adds columns meets its items with the rows. A replacement's new values and default are not a count of more than one value beside the one value they are met by: Polars' in-memory engine broadcasts the one value to them and not they to it, and refuses them as of another length, where its streaming engine, which a step runs on, runs a default of the rows beside one value, which the rule refuses for both. Polars refuses a count with "zip node received non-equal length inputs" at execution, except where the count is by chance the rows. |
| `element-dtype-is-implemented` | On an `Array`, `arr.min`, `arr.max` and `reverse` need an integer or float inner dtype; `list.mean` takes no `List(Float16)`; and `list.set_union` and the other set methods take no inner dtypes with a `Struct` supertype, nor `Null` beside `Null`, `List` or `Array`. Polars panics at execution, on a thread of its own that its streaming executor may not recover from, on `arr.min` and `arr.max` of an `Array` of anything but integers and floats, on `reverse` of one, and on `list.mean` of a list of `Float16`. The tables never run such a combination, a call is refused by the rule's statement alone, with no clause, before the tables are read, and a document that holds one is refused by the walk, at the call, before Polars is asked: the step is not run, as any step the walk refuses is not, a pivot's aggregate included. A test runs each combination Polars panics on in a process of its own, and holds the rule to what it asks and no more: the grids' cells of structs fall under `CannotTellPolarsRefuses`, which does not tell a panic from a refusal, so that test is the evidence of the rule for them. The `set_*` methods panic where Polars makes the elements of both lists a struct, which it has no kernel for, and where it meets a `Null` element with an element that has none for it. A struct beside a struct panics when the field names are the same, in any order and with any dtypes (Polars merges them by name); a numeric value beside a struct of one field, either way round, panics; a null beside any struct, a `List` of `Null` or a column of the dtype `Null` beside a `List`, an `Array`, a `Struct` or another `Null` panic as well. A numeric value beside a struct of two fields or more (which Polars refuses on the rows with an error), a `List` of `String` beside a `Struct`, a `List`, a `Boolean` or a `Datetime` beside a `Struct`, structs of other names, and a `Null` beside numeric values, strings or Booleans are no panic of this rule, and are left to Polars. The rule names the combinations that panic and none of the others. |
| `window-input-is-not-counted` | The expression before `over` must be as long as its group. Polars refuses it with "expressions must have matching group lengths", unless the window joins the values of a group into a list or explodes them. A call that ranks the rows of the group by such a value, as `arg_sort_by` does and `sort_by` does of its keys, is refused whatever the window joins, for the ranking needs a key as long as the group. |
| `zfill-width-fits` | `length` of `str.zfill` must be `<= 65535`. Polars writes the zeros through a formatting width of 16 bits and panics on a padding that is wider, in every build; a width given as a literal is refused by the walk and one the rows decide where the call is built, with a typed limit. |
| `group-keys-depend-on-the-table` | A `group_by` finished by `len` needs a key that reads the table, or keys of one value each. Where no key depends on the table and one is not one value, as a range is, or what is made of it value by value, and the count reads no column either, Polars' streaming engine has pruned the table to no column and panics on the plan of the groups. An aggregate of a column or of a literal, or none, gives the plan a plan that works. |
| `group-window-reads-the-table` | A `group_by` whose keys, `having` predicates and aggregations read no column takes a window function (`over`) only where every key is one value. Polars plans it from a table pruned to no column and sizes the window's rows from that table. In an aggregate or a condition it reads out of bounds where the keys make more groups than the table has rows, and ends the process with a segmentation fault; as a key that gives one value of values that are not one value it makes keys of unwritten memory. The engine refuses it where it builds the group by, by Polars' own analysis against the table the step reads. Add an aggregate of a column beside the window, or read a column in a key. |
| `lookup-list-is-typed` | A list of integer or float literals without an explicit dtype given to `is_in` must have one where the expression is a literal or an integer other than `Int32`. Polars makes the set to look a value of literals in as a series of the dynamic dtype, which it cannot make, and panics in the in-memory and the streaming engine; it folds some of such values into a literal first and the walk cannot tell which, so it refuses every one. The literals fall back to `Int32`, which an integer of another dtype is refused beside, or panics beside where a group by or a window function evaluates it in the in-memory engine. Give the literals a dtype, or cast the column to an `Int32`. |
| `open-number-is-not-floor-divided-by-a-null` | An integer or float literal, or an expression of such literals, divided by a `Null` with `floordiv` or `truncdiv` must have an explicit dtype. The null is a null literal without an explicit dtype, one given the dtype `Null`, or one made of such nulls. Polars divides it through a kernel that borrows the null as a series of the dtype the literal falls back to, and panics where that is `Null`, in the in-memory and the streaming engine. Give the literal a dtype, divide a column or an aggregate, or give the null a dtype. |
| `bound-needs-a-dtype` | An integer or float literal, or an expression of such literals, followed by `lower_bound` or `upper_bound` must have an explicit dtype. Polars cannot say the bound of the dynamic dtype it keeps such a literal as, and refuses it at schema resolution, whatever the values, in the in-memory and the streaming engine, on a table with or without rows. Give the literal a dtype, or ask a column. |
| `reinterpret-takes-signed-or-a-dtype` | `reinterpret` takes exactly one of `signed` and `dtype`. Python refuses both and neither, ``reinterpret requires exactly one of `signed` or `dtype` to be specified``, before it asks Polars, whatever the rows, in the in-memory and the streaming engine, on a table with or without rows. A `signed` written as `None` is not given, so `signed=None` beside a `dtype` is a call of the `dtype` alone. |
| `open-number-is-not-reinterpreted` | An integer or float literal, or an expression of such literals, followed by `reinterpret` must have an explicit dtype. Polars keeps such a literal in a dtype that is dynamic, and refuses a `dtype` for it at schema resolution and `signed` at execution, in the in-memory and the streaming engine. Give the literal a dtype, as `pl.lit(1, dtype=pl.Int64)` does, cast it, or reinterpret a column or an aggregate. |
| `angle-is-not-of-a-struct` | `arctan2` does not take a `Struct` as `y` or `x`. Polars casts the `y` to a numeric dtype and overflows its stack where a row of a `Struct` holds a value, which ends the process in the in-memory and the streaming engine whatever the fields, and panics where it unwraps the cast of a `Struct` given as the `x`, in the in-memory and the streaming engine. A table with no row, and a `Struct` that is null in every row, give no error, which the rule refuses as well. Take the angle of a field of the struct, or of a column. |
| `append-without-upcast-meets-one-dtype` | The expression and `other` of `append` with `upcast=False` must have one dtype. Polars joins two columns of one dtype and refuses two that differ, as an integer beside a float, a `Datetime` in a time unit beside another, or a numeric literal without an explicit dtype beside any, whatever the values, in the in-memory and the streaming engine, on a table with or without rows; with `upcast=True` it meets the two in their supertype. |
| `concat-arr-meets-one-dtype` | The expressions of `concat_arr` must have one inner dtype, time unit and `Decimal` precision, and a literal without an explicit dtype stands only beside such literals, all integers or all floats. Polars refuses an integer beside a float, a `Datetime` in a time unit beside another, a `Decimal` of one precision beside another, or a numeric literal without an explicit dtype beside any, whatever the values, in the in-memory and the streaming engine, on a table with or without rows. Give them one dtype, cast the others, or gather them into a list, which meets them in a supertype. |
| `format-places-are-the-arguments` | `f_string` of `pl.format` must hold only `{}` placeholders, one per expression in `args`, and write a literal brace as `{{` or `}}`. Polars reads it as the call is built and refuses a brace it cannot read, too few expressions for its placeholders and more expressions than placeholders, whatever the table, in the in-memory and the streaming engine. Give an expression for each placeholder, or write the brace twice. |
| `moment-is-not-shifted-in-an-open-number` | An integer or float literal, or an expression of such literals, given as `fill_value` of `shift` on a `Date`, `Datetime`, `Duration` or `Time` expression must have an explicit dtype. Polars resolves the shift as the dtype of what it shifts and builds the fill as another, and its streaming engine panics where it reads the values it built, in some contexts and not in others, so the fill is required to have a dtype wherever the shift stands. Give the fill a dtype, as `pl.lit(1, dtype=pl.Int64)` does, or leave it out. |
| `struct-is-no-bound-of-a-literal` | `clip` of a literal does not take a `Struct` as `lower_bound` or `upper_bound`. Polars reads the `Struct` as the bound of the numeric literal it clips through a kernel that borrows the literal's series from it, and panics, in the in-memory and the streaming engine, where the literal is numeric, and refuses the clip of a string, a Boolean or a null. Clip a field of the struct, or clip a column. |
| `struct-key-is-not-filled-with-a-number` | An integer or float literal without an explicit dtype, or an expression of such literals, given as `value` of `fill_null` on a `Struct` `group_by` key must have an explicit dtype. Polars fills it with a struct of the number, and its streaming engine panics where the filled struct is a key of the groups, or refuses the cast of the number to a `String` field of the struct. Fill the struct with a struct, or fill its fields. |

`dageist_editor::allowed::offers` answers which entries may stand at a location,
given the context and what the expression has so far: nothing, a value of a
representative dtype and a shape, or a condition that is not finished. `offer`
answers for one entry, with what has been chosen for it, `Chosen`: the dtypes of
the arguments chosen for its expression parameters, and the dtype of the value
a root or a condition gives where the call decides it, which the tables
cannot (`Chosen::giving`: the column `col` reads, a literal with an explicit
dtype, the values of a condition that ends in `otherwise`), and the options set
on the call (`Chosen::with_options`). `options` answers for a set of options
alone. They read the committed files, embedded in the engine, and the rules, and
never run Polars. Each refusal says who refused it, Polars at a stage or a rule
or the shape of an expression, and gives the reason. A rule that forbids an
entry here is applied first, so that its words explain the refusal. An entry may
stand at a location when the line of `continues` allows it, and a refusal of that
line is a refusal to stand. A rule about how an expression ends, and the line of
`ends`, do not refuse an entry, which may be continued, but are reported by
`Allowance::can_end`, which answers yes, no with the reason, or not known: the
rule first, so that its words explain the refusal, then Polars' reason. An end
rule that is about a dtype refuses a dtype known not to fit. The line of `ends`
for a root was measured with one argument, a literal without an explicit
dtype that cannot end a join key's condition value where one with an explicit
dtype can, and a column that ends a filter's predicate only if it is a
`Boolean`. So where a root's arguments decide whether it may end, it is
not known to end until the call is told the dtype it gives, and the rules then
judge it. A method whose result an argument decides is likewise not known to end
a context that needs a `Boolean` until the argument is chosen.

An option given in place of another option, as `reinterpret`'s `dtype` is in place of its `signed`, has a line of its
own for each of its values and is not paired with it, as Python takes one of the two, and a Boolean option that
another option is given in place of has no `unset` word.

What the options chosen give, `offer` reads from the option table: a window whose
`mapping_strategy` is `join` gives a `List` of what it follows, and `dt.total_days`
with `fractional` true a `Float64`. An option set to its default is not a choice.
One option chosen is read from the lines that set it with the others at their
defaults, and more from the line of each pair of them; where those lines give
different results the result is not known. The option table was measured on one
dtype, on a column, and for a window given a `partition_by` and an `order_by`, so
what an option gives is read as a change of what the method gives at its defaults:
the dtype it was measured on, and a `List` of what the method gives elsewhere.
Polars gives a window the same result with either of the two alone, so the table is
read for a window given one, and the dtype table measures `order_by` alone. A window
given neither is refused by Polars, bare or with options, so no dtype is known after
it. After a single value, an option that changes the result leaves it not known.

`Step::walk` finds where every call of a step stands without building it in
Polars. It follows the document as running it does: the arguments of a call
first, each expression from its root, method by method, in the named
positions that hold it. At each call it asks `offer` for the location the
expression has come to, giving it the dtypes of the arguments, the options, and
for a root the dtype of its column in the table the expression is read
against (a join's `right_on` is read against the other table), of a literal with
an explicit dtype, of what a pivot's group holds, and for a condition that ends
the dtype its values have. It asks whether an expression that a position holds
may end there, whether a join's key holds an aggregate beside a column, and
whether a join's keys pair the same two output names twice. A join's `on` is
read against both tables, the other's after the left's, at the same locations,
so the report holds two walked expressions at the location of each key of `on`,
the left then the right, and the view reads the first, the left. A column it
names that one of the tables lacks leaves what follows it not known, which is
Polars' to refuse as not found. A value of a condition in a filter is asked to
be a `Boolean` only where the condition is all the predicate is, and not where a
method or an operand goes on from it. For each expression it reports the
context, the location of each call and where a method added at the end would
stand, the verdict on each call, and whether it may end; for the step the first
refusal, and why the tables could not be asked past a point, where they could
not: it does not ask where the dtype before a call is not known. The report of a
run carries the walk, and gives each expression it built the context and the
locations of its calls.

The tables hold what they were measured on. A method's context was measured on
the receiver that fits it best, so a table cannot say that a predicate must be
`Boolean` for a receiver it was not measured on; the rule does. Arguments are
varied one parameter at a time, so a method with two expression parameters has
each judged apart, and what the arguments given decide is what the method gives:
a `String` `fill_value` makes a `shift` give a `String`, and where two arguments
give different results the result is not known. A `Struct` is two fields and a
`Decimal` of ten digits: the tables say nothing of other sizes of them, and an
`Array` is of width 2, though the walk writes the width of the one it follows.

Where a method is given an argument, the line of the call that has it says what Polars does of the call, and
that is the refusal told when the argument is refused, before the line of the method with none of its
arguments, which is told when none is given. The two can refuse for different reasons: `dt.replace`
casts a part it is given before it meets the value it follows, so a string given a string as the
month is refused for the failed cast, and the call with no part is refused for the string being no
temporal value.

### Lists And Arrays

A `List` and an `Array` are classes of their own for each scalar inner dtype, so a step can follow
a `List(Date)` column as it follows a `Date` column, and every call carries the inner
dtype through: what `first` gives of a list of `Date` is a `Date`. The tables do not hold a line
for each of the 67 classes of every method, which would be 67 receivers by 67 arguments for a
method that takes an operand. They hold lines for the 26 classes of
`Representative::MEASURED`, which are the scalar dtypes, `Struct`, the list of `Int64`, the list of
`String` and the array of `Int64`, and read the others by the class that stands for them:

| A call follows or is given | The tables read | Because |
| --- | --- | --- |
| a list of `String` | the list of `String` | Polars judges every method that is not named below alike for two inner dtypes. |
| any other list | the list of `Int64` | The same. |
| any array | the array of `Int64` | The same. |
| a list or an array, of a method that depends on the inner dtype | the line of its own, for the classes it is measured on | Polars finds the supertype of the elements and the operand, compares elements that may have none, or fills, searches, orders, replaces and casts by them: `add`, `sub`, `mul`, `truediv`, `floordiv`, `truncdiv`, `mod`, `eq`, `ne`, `eq_missing`, `ne_missing`, `and_`, `or_`, `xor`, `fill_null`, `fill_nan`, `is_close`, `diff`, `replace`, `replace_strict`, `search_sorted`, `index_of`, `cast`, `reverse` and `to_physical`, which `SENSITIVE` names. |
| any other list or array, of those | none | The call is refused by the rule `element-dtype-is-measured` and a document that holds it is not run: Polars is not asked of what the tables do not measure, and panics on some of it. |

A method that is not named is held to the claim by a test that runs every combination of every
class that is read as another, in Polars, on one thread, in the dtype table and in the option table: it finds the methods Polars judges
differently for the inner dtype than for the class that stands for it, and fails unless they are
the ones `SENSITIVE` names, which are measured on the lists and the arrays of an integer, a float,
a `String`, a `Boolean`, a `Date` and a `Datetime` as well. A result that is the class that was
read is written for the class that was asked: the first of a list of `Float64` is a list of
`Float64` where the table says it is a list of `Int64`.

A method of the `list` or the `arr` namespace is measured on every class, for what it gives is
the element's: the sum of a list of `Int8` is an `Int64`, of a list of `Boolean` a `UInt32`, the
mean of a list of `Date` a `Datetime`, and a list of `String` has no sum. The catalogue holds the 40 of them
that take no expression argument, as Python Polars 2.2.0 builds them, with the groups `List` and `Array` for
what they accept: `len`, `sum`, `mean`, `median`, `std`, `var`, `min`, `max`, `first`, `last`, `n_unique`,
`arg_max`, `arg_min`, `any`, `all`, `sort` and `unique` of each, `list.reverse` and `arr.reverse`,
`list.explode` and `arr.explode`, and `list.drop_nulls` and `arr.to_list`. The 19 methods that take a value,
an index, a count or a separator are catalogued as well, on every class of list and array: `contains`,
`count_matches`, `get`, `head`, `join`, `shift`, `slice` and `tail` of each, and `list.diff`,
`list.gather_every` and `list.to_array`. What `contains` and `count_matches` look for is judged by the inner
dtype of the list, not by that of the column that holds it, and the two differ in what a numeric literal is.
`count_matches` gives it the role `Element`: a numeric literal beside a list of `Int8` adapts to an `Int8`, as
an operand does, so `count_matches(1.5)` is allowed there, and one that does not fit the inner dtype is
refused at execution. `contains` gives it the role `Member`: a numeric value keeps its own dtype, so `contains(1)` of
a list of `Float64` and `contains(1.5)` of a list of `Int8` are refused, and `contains(300)` of a list of
`Int8` is allowed. Seven methods take another list beside the one they are called on: `list.concat`,
`list.gather`, the four `list.set_*` methods (`set_union`, `set_difference`, `set_intersection` and
`set_symmetric_difference`) and `arr.dot`. The other list is a column, an expression or a list literal with
`lit`. Its parameter has the role `Peer`, which is not `Plain`: a numeric literal without an explicit dtype is
not read as a count, and it keeps its dynamic dtype beside the list, as the walk does not say what dtype it takes beside
the list's inner dtype. `list.concat` takes several (`Shape::Many`), as Python does, and joins them in the
order given; a value that is no list is a list of one. The widths of arrays that it joins and that `arr.dot`
multiplies are held by `arrays-meet-at-one-width`, and the `set_*` methods that panic, which are those where
Polars has no kernel for the elements that meet (a `Null` beside a `Null`, a list, an array or a struct, and
structs and a numeric value beside a struct as above), by `element-dtype-is-implemented`: the kernel names one
element it lacks, a list of `Boolean`, and refuses it with an error ("not yet supported in list 'set'
operations"), and the structs and nulls reach the same gap as a panic of the macro that picks the code, so the
walk refuses them as it would the error. No grid tells that part of the rule apart, since the tables have no
class for a list of structs and the walk cannot tell one; the tables' test that asks Polars each pair of
elements in a process of its own holds it. A `set_*` method beside a null is another matter. Polars means to
accept it, and the walk allows it in every context and whatever follows, save what the grid names otherwise:
the stricter refusals (a pivot's aggregate, whose tables record the panic, a method after a condition left at
its `then`, a condition that gives a filter's predicate, and `diff` and `implode` as the key of a window in an
aggregate or of a join, which are not elementwise), and the cells whose dtype the walk cannot tell: a call
followed by `implode` and `implode` of a null with an explicit dtype added to the first of a column (#237),
and a null cast to a list (#228). Where the null is one value that the kernel meets beside the lists of many
rows or groups it reads the validity of the one beside the validity of the many and panics, in contexts that
depend on the engine (a group by, a window, a pivot's aggregate, a call that is imploded, the in-memory engine
in a select), which is a Polars bug (#292). The worker reports it as "Polars panicked" and is replaced, the
user avoids the step, and the grid `list-set-nulls` names the cells with a `Known` line as a Polars bug
candidate, as it does the values that panic beside a set with no null in them (the first of a `List` column
divided by one with `floordiv` or `truncdiv`, its `diff` by 0, and a count made by `is_empty` of a null with
an explicit dtype). Polars runs the first two alone in every context, and the count alone in a select but not
in a group by or a window. A numeric literal without an explicit dtype as the indices of `list.gather`, as the
other array of `arr.dot`, or beside an array that `list.concat` joins is refused by `flat-number-is-no-list`:
Polars refuses `gather` and `dot` of it at schema resolution, and `concat` of it only at execution, even on a
table with no rows. What the data decide is a `Known` line of the grid, with a control that runs Polars: an
index of `list.gather` out of bounds of a list (`null_on_oob` turns it into a null, and the tables leave
`null_on_oob` unmeasured). The `set_*` methods give the receiver's dtype at schema resolution and the
supertype of the two at execution, which Polars should settle (the walk keeps what the schema says, and the
grid names the rows' difference); the walk does not claim a time unit, a time zone, a precision or the width
of an array of what these methods and `list.concat` give, only its class, and it gives no dtype of a
`list.concat` of three lists or more of more than one class, which Polars meets by the supertype of one after
another (#384).

An index, a count, an offset, a length, a step and a width that is a numeric literal is a count as a
count of `shift` is. A failure the data decide, as an index out of bounds of the lists of a column, a
step of zero or a width that the lists do not have, is not a rule: it is a `Known` line of the grid with
a control that runs Polars, as the failure of `gather` is. `list.to_array` gives an array of the width
it is given, which the walk carries as it carries the width of an array any call gives. `as_array` of
`arr.head`, `arr.tail` and `arr.slice` is allowed where the offset and the length are constant integers,
the width of the array it makes is carried as that of `to_array` is, and a column or a calculation there
is refused by `array-cut-is-of-a-constant`; an `Array` of `Date` and of the other dtypes it stores as
another is refused by `array-cut-keeps-its-dtype`; an integer literal index beyond the width of the
array `arr.get` reads is refused by `array-place-is-in-the-width`, and a `Struct` as the index of `get`
by `place-is-not-a-struct`. `list.__getitem__` is never offered: it is `get`. `first` and `last` are the
value at the first and the last index, which is a null where a list is empty, and `n_unique`, `any`,
`all`, `reverse` and `unique` are built as Python builds them, as an evaluation over the elements of one
list, and so is `arr.reverse`, the evaluation of `element().reverse()` over each sub-array. A call that the
walk refuses for what the tables recorded of a `list` or `arr` method or of a method that follows one,
that its schema and its rows differ in dtype or that Polars panicked, is refused as the other calls the
tables refuse are, and the step is not run: an aggregate or a slice that follows a call whose schema and
rows differ trusts the schema and panics. A method gives a value for each sub-list, except `explode`,
which gives one for each element, so a `List` column stays as many values as it had rows, and none of
them is an aggregate for the rules that hold a join's key. An array that a call gives is written at the
width the array it follows has: `sort` of an `Array` of width 3 is an `Array` of width 3, which the
tables, measured at width 2, write only as the class.

A window that joins the values of a group into a list gives a list of what it follows for every scalar
inner dtype, and a method that follows a list of one dtype gives lists of that dtype, so what comes of
a `List` column is carried through each call, in each position that holds an expression.

### Structs

A struct is one class, `Struct`, for the tables, measured as `Struct(x: Int64, y: String)`, a struct of two
fields. Every ordinary method (`eq`, `is_null`, `first`, `sort`, `fill_null`) is judged by that one class whatever
fields a struct has, and the tables keep it so. What depends on the fields is not the tables': the walk
carries a struct's fields, as it carries an array's width and a `Datetime`'s time zone, and the calls that read,
name and make them say what they give of the fields they were given. The fields are the names in order and the
dtype of each: its class where the tables cover one, none where they cover none (a list of lists), and what it
holds where it is a struct itself. The walk holds each set of fields once, by its index in a list, as it holds a
time zone by its name, so that an operand and a method carry a handle that can be copied. Where the walk lost
the fields, as it does after a condition whose values are structs, it carries none and says `Struct` and no
fields, and a call that needs the fields is not judged: it gives no dtype and the walk says it cannot tell.

| What the fields come from | The fields |
| --- | --- |
| a struct column of the table, or the column a pivot takes values from | its schema's, each with the dtype Polars gives, written as Polars names it |
| a method that keeps the struct (`first`, `last`, `sort`, `reverse`, `shift`, `fill_null`, `replace`) | those of the struct it follows |
| `name.prefix_fields` and `name.suffix_fields` | those of the struct it follows, each named with the prefix before it or the suffix after it, a struct inside a field keeping its own fields |
| `str.extract_groups` | the groups of its pattern, as Polars resolves the schema of the call, each a `String` |
| `polars.struct` | its values, each named as the value is, which is the column an expression begins with, `literal` for a literal, the field a field read gives, and the name a pair gives a value; the listed values come before the named ones |
| `str.split_exact` and `str.splitn` | `field_0` and on, each a `String`: one more than the number of splits for the first, as many as the number for the second |
| `list.to_struct` | the names it is given, each of the inner dtype of the list |
| `arr.to_struct` | the names it is given, which are as many as the width of the array, or `field_0` and on for each index, which the width of the array says |
| `value_counts` | the column's own name with its dtype, and `count`, or `proportion` of a `Float64` where it is told to normalize, or the name it is given |
| `rle` | `len`, a `UInt32`, and `value`, of the dtype of what it follows, one for each run of equal values |
| `to_physical` of a struct | the fields of the struct it follows, each as it is stored: the dtype Polars keeps its values as, which a `Date`, a `Datetime`, a `Duration`, a `Time` and a `Decimal` change, inside a list, an array and a struct too |

The calls that read and change fields are the methods of the `struct` namespace:

- `struct.field` gives the class of the field it is given, written as the field is. Polars reads a name that is `*` or a
  pattern as several fields, which the editor does not take as a name: the name must be a field of the struct, and
  `more_names` is not offered, for the columns of several fields stand where no location of the editor holds one.
- `struct.rename_fields` gives the same fields under new names, as many names as fields and none twice.
- `struct.drop` drops the fields it names, and refuses a name that is no field where it is strict, which is the
  default; Polars drops nothing of a name that is no field where `strict` is false, and a struct with no field is one.
- `struct.json_encode` gives a `String`. Polars encodes a value of any dtype as it does a struct, so the
  catalogue's `accepts` for it is the narrower claim, which the test of what Polars refuses names.
- `struct.unnest` writes a column for each field, named as the field is, so it gives no dtype of one value: the
  walk carries the columns, not the fields, and the call is judged where several columns may stand. A struct of one
  field is one column, which the call gives as the field it holds, and is judged as the field read is; a `Struct` with no fields
  writes no column. The tables measured an unnest on a struct of two: they allow it as an item of a select and as a key of a sort,
  and refuse it in a filter and in a pivot's aggregate. A join's key that is an unnest is not judged: the walk says it cannot
  tell whether it may end there, for Polars accepts it where the other side's keys expand to as many columns, which the tables
  measured as one, and a key that repeats a name is refused by what the fields are named, which the keys' names do not read.

Seven named rules hold what Polars does of fields and the tables cannot say:

| Rule | What it holds |
| --- | --- |
| `field-is-of-the-struct` | `struct.field` and `struct.drop` must name a field of the `Struct`. A field that was renamed or dropped before is not one. |
| `field-names-fit-the-struct` | `struct.rename_fields` and `arr.to_struct` take one name per field, and the fields of a `Struct` must have distinct names, as `polars.struct`, `value_counts` and `to_struct` make them. |
| `one-column-is-needed` | The only predicate of a `filter` must give one column, which `struct.unnest` of a `Struct` of zero or several fields, and `struct.field` of several names, do not. Beside another predicate each expression it expands to is a predicate of its own, which Polars takes, and a field that is not a `Boolean` is refused as any other predicate that is not one. |
| `struct-arithmetic-needs-numbers` | `abs`, `neg`, `sign`, `clip` and `pow` take no `Struct`, and `+`, `-`, `*`, `/`, `//`, `%` and `truncdiv` take no `List` after a `Struct`, nor a numeric or `Boolean` operand beside a `Struct` with a `String`, `Date`, `Datetime` or `Time` field. Polars always refuses `abs`, `neg`, `sign`, `clip` and `pow` of a struct, and the operators of one that has a `String`, `Date`, `Datetime` or `Time` field, met by a numeric value on either side, which the rule refuses in Polars' words from the fields the walk carries. Arithmetic Polars does irregularly, a sum with a string and a struct against a struct, is one the walk says it cannot tell. |
| `to-struct-names-are-distinct` | `fields` of `list.to_struct` and `arr.to_struct` must hold distinct names. The rule is stricter than Polars by design: Polars 2.2.0 accepts the names and builds a struct that disagrees with itself, as its dtype and series hold two fields of one name, `struct.field` reads the first and a row's value holds both, `struct.unnest` is refused after the plan accepted it (the Python binding keeps the first), and `clear`, `pl.concat` and a streaming query panic, while `polars.struct` and `struct.rename_fields` refuse the same names. The open pull request pola-rs/polars#30725, "Make struct dtypes valid by construction", makes the dtype refuse duplicate names, after which the rule can go. A test runs the vendored Polars to show it. |
| `struct-is-filled-forward-or-backward` | `strategy` of `fill_null` on a `Struct` must be `forward` or `backward`. Polars refuses `min`, `max`, `mean`, `zero` and `one` where the struct holds a null, which a pivot's missing cells make, and does nothing with them where it holds none, so the editor refuses them whatever the rows hold; the rule is stricter than Polars by design. |
| `written-names-are-distinct` | The output columns of `select` and `with_columns` must have distinct names, the fields that `struct.unnest` and `struct.field` write included. A column the table already has is replaced by `with_columns`, and two items that write one name are refused. The outputs of one name that no field names wait for [#161](https://github.com/bj-data-eng/dageist/issues/161). |

Where Polars does what the editor refuses, on purpose: `list.to_struct` of a name given twice, which `to-struct-names-are-distinct` refuses for the reasons it holds. A separator that is a column is
refused beside a string of one value, where Polars refuses it only for a table with no rows. The rule that
`written-names-are-distinct` asks of the items of a step is asked of those that read or unnest a field, and of
the others they are written beside.

`Expr.struct.with_fields`, `Expr.struct.eval` and `polars.field` take a body whose `field(...)` reads the struct's own
fields, which is the body shape that `list.eval` is of lists. The walk carries the fields now, but no table is measured
in a body, so they stay left out until the body shape exists.

### What The Tables Are Checked Against

The tables are measured one combination at a time, so whether they predict what
Polars does with the combinations they were not measured as is itself checked.
A property target built on [dageist-fuzz](../crates/dageist-fuzz/README.md) makes
random step documents of one step from the catalogue: expressions up to six
methods deep that begin with a column of any representative dtype or with a
literal, in each position that holds an expression (a select item, a filter's
predicate, a sort key, either side of a join key, a pivot's aggregate), with
conditions nested two deep and `over`'s keys inside them, a second key beside a join's
key (a copy of it, its column taken as one value or tested for a null, or an expression of
its own, paired with the same column of the other table or another), a join's `on`,
which reads the one column `u` that both tables hold, sets of the options of
each call, the number of decimals that a rounding keeps, and one bound or both for a `clip`; or one of the
[steps that slice and number a table](#the-steps-that-slice-and-number-a-table), which holds no expression and is
drawn with the arguments Polars takes of it (counts and offsets, names of the columns of the sample table, a
name the table lacks only where `drop` is not strict, the value `fill_nan` fills with, the `ddof` of a spread and
the share of a quantile), whatever the dtypes of
`a` and `b` are. For each it takes the engine's
[walk](#which-combinations-polars-allows) of the case, which asks `offer` at the
location each call stands in whether the call may stand and what it gives, whether
each expression a position holds may end there, and `options` of the options a
step is given. From that it predicts whether Polars allows the case and the dtype
after each call. A case whose answer is not known, as whether a root may end
where it was not told its dtype, is not predicted past that point.
It then asks Polars. It runs the case through the step document, as the editor does, on three rows
with a null and on a table with no rows, and compares: a case is allowed only
when the schema and both runs succeed, as the tables count it, and the dtype
after every call that the tables gave is the class Polars gives. The step document does not
run a step the walk refuses, so Polars is asked about that step apart from it: the target builds
the step through the catalogue's own build functions, with the same checks of a pattern and
a duration string and of where `element` stands, and runs its schema and its rows the same way,
under `catch_unwind`. That is how a table that is stricter than Polars is found, as a refusal of
the step document would otherwise be the tables' own words. It does not ask Polars about a method
that depends on the inner dtype, of an inner dtype the tables do not measure or Polars has no
implementation of, which Polars panics on, and which the walk refuses by a rule for that reason.

That asking is a copy of what the step document builds, whose builder is private, so the copy is
checked against it: a case whose step the walk allows, and which the step document does not refuse
by what it holds of its own, is asked of both, and the property `asker-agrees-with-engine` holds
that they say the same. It compares whether Polars refuses the step, at which stage and location and in
what words, and the dtype of every expression at its root and after each method. The words of a
refusal at schema resolution are compared exactly; those of a refusal at execution are compared with the
values they name left out and every digit alike, for which row fails first is not the same from run
to run. A difference is the finding `asker-differs-from-the-engine`. The case is the
document's own text, so a kept case replays exactly. A campaign draws its methods
evenly, or focused on chosen methods so that every case holds one of them, which keeps
a batch of new methods checked against the rest as deeply however many the catalogue
holds. The [how-to](how-to.md#check-the-tables-against-polars) says how to run it for
longer, to focus it and to replay a case.

Each case of a campaign is timed, in the campaign's own process, because a case that Polars
never returns from cannot be ended from inside: nothing unwinds a thread that waits for
ever. A panic of one of Polars' own tasks inside a streaming query leaves its executor
broken for every query after it, which is how the cases after the panic stall (#102), and
the `catch_unwind` of the target does not see a panic on a thread of Polars', so a hook notes
the case in which any thread panicked. A timer thread looks at the case in progress and, when
it is late, keeps it, keeps the last case that a panic was seen in as its likely cause, says
what the campaign found, and ends the process with a status of its own, which no case ends
with. The campaign then goes on from the case after it in a new process: the cases are those
of the seed, so a run that starts there makes the ones an uninterrupted run would, and the
process the panic broke is not the one they run in. A campaign that is run in a loop
therefore always ends: each case has its deadline, and a campaign can end early at most once
for each case.

A disagreement is either a defect of dageist, a combination the tables were not
measured on, or a part of an expression that Polars does not evaluate. The first
found while building the target was `offer` giving a `shift` the dtype of what it
shifts when a `fill_value` of another dtype was chosen; it is corrected, and its case
is kept. Others were found where a limit had excused a gap of `offer`, and are
corrected: a location deeper than two positions judged by its first two, a root judged
on the dtype it was measured on, the options chosen not told, and a single value
beside a column in a key offered. Their cases are kept, as replays that check.

**Where Polars panics.** The walk models what Polars is meant to accept, not its
bugs. An expression Polars is meant to accept is allowed even where it panics whatever its
values: the worker answers "Polars panicked", the step is avoided, and a grid names
the cells with a `Known` line as a Polars bug candidate. An expression Polars is meant to
refuse but panics on instead is refused by a rule. What Polars is meant to accept is
read from its documentation and typing, from the same expression in another context or
engine, and from upstream's answer. A second, narrow kind of strictness is allowed:
where Polars panics in some contexts on a form it is meant to refuse, the walk may
require the safe form with an explicit dtype everywhere, and a grid names the cells Polars answers
with a `Known` line, so that the walk need not follow the form to each context and
call that reads it; the shift of a temporal value filled with a numeric literal without an
explicit dtype is one.

**Where Polars does not evaluate a part.** The editor holds every part of an
expression to its dtypes, whether or not Polars evaluates it. Polars skips parts: it
folds a comparison with a null into a null, decides a condition by a constant,
drops a sort key that is one value, never reads what a `len` counts in a `select`
of one values, and runs a window's keys on groups where no row may reach a
predicate. The target does not model what Polars skips. Where the tables refuse a
part and Polars allows the step, it asks Polars about the part alone, with a
probe, a document in which the part must be evaluated:

- for a method, the expression through that method selected on its own, in the same input;
- for a condition's predicate, a condition with that predicate and literal values
  selected on its own, and for a filter's predicate the predicate as a filter;
- for a part of a pivot's aggregate, the same pivot with the probe as its
  aggregate, since `element` stands nowhere else.

Polars folds some of these as they are written, so that the expression alone is folded
the same way and allowed: the length of a literal over a window is a constant, and
a comparison with a null is a column of nulls whatever the rows are, so what follows
is not evaluated. What is not settled by the part as written is asked apart from
what surrounds it, after the limits, in these ways:

- for a method, the refused call, with its arguments as written, selected on a column of
  the dtype that Polars gave what reaches it, which Polars cannot fold as it does a
  literal. The dtype is Polars' as well as the tables', and a case where they differ is
  a disagreement about the dtype, found first. Where the call is given a literal, which
  Polars folds or broadcasts however the rest is, the call is asked again with each such
  literal a column of its dtype too, so that a part Polars skips for another cause, as
  a branch no row takes or a sort key of one value, is not hidden by the literal in it. A
  literal that a call inside an argument is given counts too. The call is asked a last time
  with its receiver and every argument a column of the dtype that reaches it, which Polars
  and the tables both gave, or that Polars gave an argument where the tables made no claim of
  it, as of a condition with no `otherwise`, so that nothing an argument holds, as a comparison the tables
  allow without knowing the dtype of a numeric value, is refused before the call is. Where an argument
  has no dtype that Polars gave, as a part Polars refuses first, no column can stand for it, and
  the call is asked a last time with each such argument left out, at its default, where it has
  one. A pivot's aggregate
  reads no column to stand in, but its `element` holds the values of the column `a` that the
  pivot takes the values of, so the call stands on `element` in the same pivot where the dtype
  the tables say reaches it is the dtype of `a`; Polars is not asked of the dtype there, for what
  it says of a prefix is said in a select, where `element` stands nowhere, and a literal in the
  call stays as it is;
- for a refusal that a join's key is not elementwise, the part that holds the refused
  call as the whole key of the same join, the only one where the join has several, for the refusal is of the position and
  Polars skips it where the key is folded away; and, where that part is one value, as
  an aggregate and a running value of it are, which Polars allows as a key whatever it
  holds, the refused call on a column as the key;
- for a refusal of a top-level function that takes expressions, such as one that
  makes a temporal value, the function again with each literal it is given a column of its dtype, which
  Polars folds where the call is asked alone, and then with every argument a column of the dtype
  that reaches it, which a condition that no row takes, or a part that a length of the call hides,
  is not. It counts when Polars refuses the call so for the tables' reason, at the call. A
  refusal by a rule, one of a method, and one in a pivot's aggregate, which reads no column to stand in,
  are settled by no such probe; and the rule that `Datetime` values share a time zone has its own probe,
  the expression through the call alone, which counts when Polars refuses it for the supertype that two
  time zones lack;
- for a refusal that is the target's own comparison of a schema (the call's plan says
  one dtype and its rows give another), which is no refusal of Polars and which no
  probe of the call alone can be refused for, the refused call on a column in the
  position the case holds it. It counts only on the evidence of the mismatch,
  together: Polars' own plan and rows for the call on that column, selected on its
  own, differ exactly as the tables' reason says; Polars refuses the call on that
  column in the position (a sort key of one value is dropped, and the call on a column
  as the key panics); and the call on a column whose plan and rows agree is allowed
  there, and so is the column alone. A refusal that the control meets too, as a
  filter's predicate that is not a `Boolean`, or a panic that has no part in the
  mismatch, shows nothing;
- for a refusal by the rule that a predicate be a `Boolean`, where Polars refuses the predicate
  as written for another call it holds, one the tables allow without knowing the dtype of an
  argument, or does not evaluate it at all, as under the length of a condition, a column of the
  dtype that Polars gave the end of the predicate, as the predicate of the same kind. Polars
  refuses a column of that dtype as a predicate for the reason the rule gives wherever it
  evaluates it;
- for a refusal by the rule that a condition's predicate be a `Boolean`, where no column of the
  dtype can be asked, as the dtype is not one Polars gives (it refuses the predicate on its own
  for another call it holds first) or the predicate is in a pivot's aggregate, which reads no
  column: Polars does not evaluate a predicate when a call after the condition makes it one value
  that Polars drops, as a sort key of one value, or folds, as `or_(true)` does what it follows.
  The condition that holds the predicate, standing alone in the context of the expression that
  holds it (the aggregate of the same pivot, a `select` otherwise), with what follows it removed
  and the last value of its `otherwise` made a fill forward of what it was so that Polars does not
  drop its predicates either. It counts when Polars refuses it in the predicate, or in the rows
  that evaluate it, and allows the same condition with the predicate made `false` every time it
  runs, which drops the branch the predicate guards and leaves the other predicates evaluated, as a
  `true` would not where Polars takes its branch and never evaluates those after it. The same
  condition with it made `true`, which keeps the value the branch guards, is allowed too, so the
  value is no cause, and it shows that it is the predicate Polars refuses once nothing hides it.
  The refusal may be in the rule's words or in other words, for what the predicate holds is met
  before its dtype is judged, and the outcome says which; both are a refusal of the predicate where
  it is evaluated, which the editor keeps refusing where Polars does not evaluate it, as it holds
  every part to its dtypes;
- for a refusal of Polars' own words at a call inside a predicate of a condition that has an
  `otherwise`, which Polars allows: it takes a condition whose values are one expression for
  that expression and drops its predicates, so it never evaluates the part, and the part
  alone may be refused first for an argument it holds. The case itself, with the last value
  of each condition made a fill forward of what it was so that the values differ and the
  predicates are evaluated. It counts when Polars refuses that case for the tables' reason,
  which shows the dropping is why Polars allowed the original; a case with no `otherwise`
  has no value to make differ, and Polars allowing the control or refusing it for another
  reason settles nothing;
- for a call the tables refused without knowing the dtype of an argument (a window
  whose options the tables were not measured with, or a numeric literal without an explicit dtype), the
  part as written, alone. The tables refuse such a call only when no dtype the
  argument might have lets it stand, with the reason Polars gave for one of them, so
  the reason of the probe, which has the argument's own dtype, is not the tables' in
  words and is not compared. It counts when Polars refuses the probe for itself at the
  refused call, and the part before the call, alone, is allowed. It shows that Polars
  refuses the part at that call, not why: a refusal there for another argument or
  option would count too, and the reason the editor shows for such a call is the
  tables' for a stand-in dtype, not Polars' for the argument's own. A window that
  joins after a single value, which gives that value again where the table says a
  list, has no known dtype, and is one thing that makes a call blind in this way.

The first two count when Polars refuses the probe for the reason the tables gave, and
the case then counts as **refused where Polars does not evaluate the part**: the
tables are stricter by design, and the tally names it. The replay and the outcome say
what the probe showed: that the probe was refused for the tables' reason, that the
call's plan and rows differ as the tables say, the call is refused in the position
and a call whose plan and rows agree is allowed, or that Polars refuses the call that
the tables refused for every dtype of an argument they did not know. The reasons are matched by what
Polars objected to and the call it names (the symbol of a comparison, a name in
backticks), without the dtypes and column names it quotes, and for a rule that a
predicate be a `Boolean` by Polars' words for it, and for the rule that a replacement take as many
values as it is given by its words about the lengths. A call that the tables judge by each of its
values beside a companion, a replacement, an interval or a test of closeness, counts when Polars
refuses the part at the call or in what it is given, whatever it names: the value the tables
refused first is not always the one Polars meets. A refusal that Polars gives a location must
lie at the refused call or predicate. One it gives none, as a refusal at execution,
counts only when the part before the refused call, alone (for a key, as the key), is
not refused for the same reason; for a call in an argument of a key's call, the part
before it in the argument counts too, in the key with the argument truncated there. So a probe is not settled by an objection to another
call. What the target says of a schema is neither the tables' reason nor a probe's
for these two, and is settled only by the evidence above. That evidence ties the
refusal to the mismatch by what goes with it, not by what Polars says: the mismatch,
the refusal in the position and the control allowed there are all observed, and the
words of the refusal are not read. Which of two failures of a probe Polars names depends
on which of its threads gets there first, so a probe refused for another reason is
run again, up to sixteen times, before it counts as one that is not. When Polars
allows the probe, refuses it for another reason or at another call, or the evidence
of the mismatch is missing, the disagreement stays, for nothing shows the tables
right. The probe is a document of the same kind as a case, so a kept case replays
it. A kept case of this kind is filed as `regressions/stricter-<what it shows>.case`,
and the normal run replays it and expects the outcome to say so.

What a probe shows is that the tables are right about the part or the call when it
is evaluated, and the target takes that for a part Polars skips. The part as written
shows it, for Polars refuses what it was asked to evaluate. The probes apart from the
case, those that match the tables' reason, do not tell a part Polars skips from one
it evaluates on a value that hides the refusal, as a literal it broadcasts or the
nulls that the sample's rows leave. The
limits say what Polars evaluates and accepts, so they are asked before those probes
and after the part as written: in that order the part as written, then the limits,
then the probes apart from the case.

One pair of reasons is matched though their words differ. The tables are measured on
one thread, where Polars refuses a bitwise call between an integer and a string by
failing to unpack the string as the integer. On many threads its streaming engine does not
fail: it gives the integer column where its schema says `String`, which the target
counts as a refusal in words of its own. A failure to unpack a series, as the tables'
reason, and that mismatch, as a probe's, are the same refusal of the same call. So is a
failure to unpack a list, or an array, as an integer and a failure to cast it to that integer
dtype, which is how the streaming engine refuses a bitwise call between an integer and a list or
an array.

The second kind is a limit, for what Polars evaluates and accepts, which no probe
of the part shows, and for where the tables allow and Polars refuses. A limit is
never for a part Polars skips: the editor holds that to its dtypes, and a probe
settles it. The one exception is a part Polars folds away, which a control run in Polars
settles, as the table says of a part Polars folds to a null. The table below lists the
limits. Each is named in the target, counted when it excuses a
case, and has a kept case that the normal tests replay, which only that limit
excuses, named `uncovered-<limit>.case`, with others
`uncovered-<limit>--<what it shows>.case` (a case that another limit explains too says so,
`--also-<limit>`); each has a test that the same feature elsewhere in the case excuses
nothing. A named rule's refusal is excused by no
limit: a probe settles it or it is a disagreement.

A limit excuses a disagreement only when it is the cause of it. The tables always
say where they refused, and that location must lie in the expression that holds what
the limit is about. Polars says where only when it refused while it built the
step, at schema resolution, and then a refusal of the whole step, as a join's
keys are refused, has the step for its location, so the key that holds the cause is
found by what each key holds. A refusal at execution, the empty
table's too, and a panic, have no location. For those the reason and the feature in the
case are what there is, and the limits that can only be gated so (the lengths of
the rows, an overflow, a value beyond a decimal, a panic, a window over a window, an explode, the empty table
of a pivot) say so below. Where a refusal at execution has more than one possible cause
in the case, the target asks Polars which: the case is run again with the suspected
cause undone, as for an `explode`, and the sample's rows are followed through an expression
for what a shift leaves null. Where the tables refuse and Polars allows, a literal at
the location is asked the same way: the case is run again with the literal a column of
its dtype, and the literal is why only where Polars then refuses it for the tables'
reason. A part that Polars skips and a part it refuses are told
apart the same way, by what Polars does with the part alone or without its cause, and
each has a case that holds the cause and one that differs from it in that alone. Two limits may both explain one case, and it is then
excused by both.

A named rule is dageist's, and may be stricter than Polars only where it is so by design,
which the target names: `pivot-aggregate-gives-one-value`, since Polars lets a running
value stand in a pivot's aggregate, `struct-is-filled-forward-or-backward`, since Polars does nothing with the
strategies it refuses for a struct where the struct holds no null, and the rule that a predicate be a `Boolean` or a
rule a probe shows right where Polars does not evaluate the part. Any other rule that
refuses what Polars allows is a disagreement. The target compares nothing
more of a case that the rule by design refuses and Polars allows: the dtypes before the
refusal are compared, but whether Polars allows the rest is not. That rule is stricter
wherever it refuses, which is more than a quarter of the pivot cases (39 of the 146 of
the fixed seed, and a similar share in longer campaigns), so those pivot aggregates are checked
little; the tally counts the pivot cases and those the rule refuses apart. A kept case where a rule that is stricter by design refuses what Polars allows is filed as
`regressions/by-rule-<what it shows>.case`.

A refusal of a [count of values](#a-count-of-values) that Polars allows is of two kinds, and neither is
a disagreement. Where Polars drops the part, as a sort key that is one value, the probe asks about the part
alone: the expression through the refused call, or, for a count that may not end a value or a predicate of a
condition, the expression of the call that takes it, is refused by Polars for lengths that do not match, in the
words of either engine, where it stands in a `select`, and the part before it is not. Where Polars evaluates
the part and allows it because its count is the table's rows, or one value, by chance, as `head(10)` of three
rows is, the tables are stricter by design: a count is no number the editor can know. What shows it is the
case run again with the count made another and nothing else changed, which Polars refuses for lengths: on
twelve rows, which are the sample's three four times over; on four rows that tie, the second and the third
twice, where the values that occur most and the values that differ are two, as the sample leaves them one or
all; on the three rows with a null in the middle one of every column that holds none, where a test of a column,
a comparison and a length, which the sample leaves as one value, are two; and with the number that decides each first, last, nth, placed, sampled or repeated count made 2 (`head`, `tail`,
`limit`, `top_k`, `bottom_k`, `gather_every`, `slice`, `sample`, `repeat`, `ones` and `zeros`), which is neither one value, which Polars
broadcasts, nor the three rows. A part that Polars drops and whose count is by chance is asked
apart from the case, where it is allowed on the sample. A refusal that stays when the count differs is
not this: a count that is the rows whatever they are, as the values that occur most of the indices that sort a
column are, which Polars allows with any rows, is the limit of a count no rows change where no probe settles
it first, and a count met by a part Polars folds to a null stays a finding. Only the rules for counts and the table of counts are asked. A control changes every count the case
holds, so it is asked of the item of the step that holds the refused location, and of nothing where that item
holds a count in more than one location, a count in an expression and one in an expression a call of it is given, as
another count's refusal for lengths says nothing of the first; such a case stays a finding. Such a case is kept as `regressions/by-design-<what it shows>.case`, counted as refused
where a count is the rows by chance, and is an expected rejection.

A case that the tables and Polars both refuse is evidence of agreement about the
refusal only where Polars refuses it for the reason the tables gave: the objection
and the call it names, as for a probe, or, for a named rule, what Polars says of what
the rule is about (that a predicate be a `Boolean`, that a join's key be elementwise,
that `element` stand only in a pivot's aggregate, in the engine's words or in
Polars' that it is not allowed in this context, that a join pair no key names
twice). A key that the tables refuse as not elementwise, which Polars refuses for a
column the other table lacks or for the key names it pairs twice, is a case where
Polars never judged what the tables did, and a rule that Polars does not hold has no
reason of Polars' to be refused for. Such a case is not a disagreement: both refuse,
and the allowance is right. It is counted apart, as refused by both for another
reason, with what each said, and is not counted among the agreeing; its outcome is
an expected rejection that names both reasons.

The tally ends with the totals of the cases that agreed, that both refused for another
reason, that a limit excused, that were refused where Polars does not evaluate the
part, that a rule stricter by design refused, that were refused where a count is the rows by chance, and that disagreed. The fixed seed's
1000 cases give none disagreeing; 7 of those that agree are refused by the rule against a
repeated pair of key names. Its 146 pivot cases, the 39 refused by the rule that is stricter by design,
the 19 refused where Polars does not evaluate the part and the 5 that a limit excused are the same at one thread,
at two and at the machine's own; the 850 that agree and the 86 refused by both for another reason are 851 and 85 at one thread,
where Polars gives, for one case, the reason the tables gave. Another seed's counts may differ between thread counts: Polars' thread count changes which reason it
gives where the tables and Polars both refuse, and a case in which Polars panics at some counts and
not at others moves a case between them. The test
asserts none of those.

The methods of the `list` and the `arr` namespace are drawn only where `DAGEIST_FUZZ_FOCUS` names one of them,
and the column under test is then a list or an array of any inner dtype.

`explode` is measured and drawn as those methods are, and `set_sorted` is drawn only where the focus names it: Polars
checks no claim of an order, so a campaign's random rows make a claim false and some calls after it panic, where a debug
build asserts the claim and where the key of `rolling_sum_by`, `rolling_mean_by`, `rolling_std_by` and `rolling_var_by`
slices out of bounds of its window, which is the data's and no disagreement a control could settle. `shuffle` is drawn in every
campaign, with the seeds it draws for every method that takes one.

The calls that read, name or make a [struct](#structs), which are the methods of the `struct` namespace,
`value_counts`, `str.split_exact` and `str.splitn`, `list.to_struct` and `arr.to_struct`, and the function
`polars.struct`, are drawn only where the focus names one of them too, and the struct columns are then
drawn with fields of their own. Without a focus the one struct the tables measured is the only one, and a case
that names no fields has it. A focused campaign draws the struct for `a`, most often where it names a method of
the `struct` namespace, and for `b`, as a struct of zero to five fields: each a scalar of any of the dtypes a list
holds, a list of one, or a struct of fields of its own up to two deep, under names of the columns of the sample
(`a`, `b`, `k`), of a count and of a literal, so that a field and a column, a count or a literal meet. The case
writes the fields in the line above its document, under `a_struct` and `b_struct`, and the sample tables are made with
them, so that the walk reads from the schema what Polars is given and a case replays as it was drawn; a column that
is not a struct, or is a struct whose fields the case does not name, has no such key. The campaign draws a name that is a field and one that
is not, new names of the number the fields have and of others, two fields given one name, `strict` set both ways, the
options of `value_counts` (its name among them, equal to the column's and to its count), the number of parts of a split
from zero, names for an array of the width the sample's arrays have and of others, and a struct made of columns,
literals, the fields of structs and values given names. It does not draw a name given twice to `list.to_struct` or
`arr.to_struct`, for Polars' plan then holds one field of that name and its rows two, of which no column can be made
and which the editor refuses by `field-names-fit-the-struct`, nor `*` or a pattern as the field a call reads, which
Polars reads as several and the editor does not take as one name, nor `eager`, which makes a series of `polars.struct`,
which a step always refuses. What it compares of a struct is what it does of any value: whether Polars allows the case,
the class after each call, which for a field read is the class of the field, and the reason of a refusal, which for a
name that is no field is Polars' `field not found`. A join key made of a struct is the dtype Polars gives it, and a
dtype that no column can have, a struct with two fields of one name, is no case for the tables.

A campaign focused on these calls, at the machine's own thread count and at two, finds nothing unsettled
in the seeds it was run on. What depends on the fields is the walk's to judge, and what the tables and the walk
cannot know is a limit, which is named and tight. The walk carries the fields of a struct, the width of an array a
field holds, whether a field was made of a numeric literal without an explicit dtype, the fields of each argument and
the name an expression is written under, and judges from them what a call reads, drops, renames, makes and calculates
with. Where what Polars does depends on more than that, the walk says it cannot tell, and says why, in a reason of
its own that the host passes to the view as `because` and the census lists. Nothing is predicted of the call or of
what it holds:

| Reason | When |
| --- | --- |
| `the-starts-dtype` | A root whose dtype its arguments decide was not told. |
| `the-results-dtype` | The argument that decides what a method gives is not chosen. |
| `the-fields-of-a-struct` | A field read, a drop or a rename follows a struct whose fields the expression lost, as a condition of structs or the values of a pivot's group are, so whether the names are fields cannot be said. |
| `an-unnest-as-a-key` | It writes a column for each field, and how many keys the other table expands to is not known. An unnest anywhere in a join's key, inside the value of a condition too, leaves the key not told. |
| `an-unnest-of-no-field` | It expands to no expression. A function that flattens its inputs leaves it out and is judged by the rest, and gives no expression where every input gives none; a call that joins more than one predicate or constraint leaves it out; any other call given one gives no expression and is not judged. |
| `a-literal-without-dtype-in-a-key` | A numeric literal without an explicit dtype whose dynamic dtype, such as `dyn float`, a join's key keeps, which Polars does not match with the dtype the other table's key resolves to: the literal after a call that gives back the dtype it follows, `repeat` of one, the values of a condition that are all literals without an explicit dtype, and a struct made of one, or the counts of one, which hold it as the field of their values, or a field read from either. |
| `several-columns-of-a-field-read` | A field read by several names gives several columns, which are no value of one dtype outside a select or a sort. |
| `an-unnest-among-predicates` | An unnest that is one of several predicates of a filter expands to a predicate for each field, or to none, which Polars takes as they come. |
| `arithmetic-on-a-struct` | It is done field by field, by the dtype of each field and of what meets it, and Polars does it irregularly: a sum with a string, a `Duration` times a numeric value and a struct against a struct are the rest after the rule below. |
| `supertype-of-structs-with-other-fields` | A call on a struct is given one whose fields differ, or the values of a condition are, which Polars casts field by field and refuses or not by what the fields are. |

An unnest of a struct of no field gives no expression, so a filter of it alone is refused by `one-column-is-needed`, as
Polars refuses it, and a field that is made of a numeric literal without an explicit dtype says no dtype once it is read, for it
adapts to what it meets. The strategies of a fill that Polars refuses for a struct where it holds a null are refused by
`struct-is-filled-forward-or-backward` whatever the rows hold, as the editor is strict where a pivot's missing
cells make nulls, and a kept case may be named for such a rule, as `by-rule-<what it shows>.case`. A list or an array
made a struct of names alike is refused by `to-struct-names-are-distinct`, for the reasons it holds.

What stays a limit is of these kinds. The count machinery settles a count by running the case with that count made
another, which it cannot do where an item holds two counts whose rows both decide, as a `value_counts` beside another
count of the rows does: each control changes both, so Polars refusing it for lengths does not say which one the tables
refused, and a control that changes one count alone is possible only for a count a numeric literal decides, not for one
the rows decide. A key of an inner join whose other side holds only null keys is never run by Polars, which a left join
of the same case shows. A condition whose predicate holds a struct, or a call that makes one of a string or a list, is taken
by Polars for a predicate that is none, and its branches are not run, which the same case run with each predicate made
`true` shows; a part Polars refuses and the tables allow, inside a case the tables cannot tell, is excused by the
limit that names what Polars refuses of it. The generator draws filters of one predicate and of several, for Polars
judges an expression that expands to none or to several alone and beside others differently. The walk's naming of an
unnest's columns is in `name_after` of `crates/dageist-editor/src/document/walk/output_names.rs`.
The methods that give [a count of values](#a-count-of-values) and the top-level functions that give one are
drawn only where `DAGEIST_FUZZ_FOCUS` names them, so the fixed seed does not draw them. The gate stays, though the
two kinds that a focused campaign found are now settled: a count that is the table's rows, or one value, by chance
is stricter by design, and a count that Polars never evaluates is asked of the part apart from the case, both as
above, and a `gather` that takes an index beyond the rows, and a `sample` without replacement of more values than it
follows, are limits. Drawn in broad campaigns, the methods and the
functions found fifty-four disagreements in two campaigns of 20000 cases, at the machine's own thread count and at
two, which no control settles, so broad campaigns would not pass. They are of these kinds:

- a count that is the rows, or one value, whatever the rows are, and so is no count by chance: the values that
  occur most, the values that differ and their first indices, of a column whose values are all different or all
  alike, as the indices that sort a column, a running count, a shift or a test for a null leave them;
- counts in more than one location of one expression, or of one condition, which a control changes together, so that
  Polars refusing it for lengths does not say which count was the refused one's (a first value beside a gathered
  quantile, a `top_k` beside a `bottom_k`);
- a count in a pivot's aggregate, whose groups hold one or two values, which no number of rows changes;
- a count met by a part that Polars folds to a null, which the controls for a count do not remove;
- a count that is a value that Polars broadcasts, as the predicate of a condition is, beside values of a count;
- a range that Polars refuses by the values its bounds hold at execution, or when the table has no rows:
  a `Time` or a `start` out of range, a number of samples that is not an integer, a null given to `int_range`,
  a step of the wrong sign, and a number of repeats given as a string, which Polars casts and the tables refuse.

These are what remains of the fuzz items of #129. The gate is lifted when a campaign without a focus agrees.

| Limit | Excuses |
| --- | --- |
| An `explode` changes the lengths | `Expr.over`'s `mapping_strategy` as `explode` gives other lengths, which meet those of what follows it. The tables do not measure what meets them. Polars refusing the rows, with a reason about lengths, in a case with an `explode` that is why: the case run again with each `explode` undone is not refused for lengths (no location: the reason gates it, and that run shows the cause); and the tables refusing, with a reason about lengths, at the window or at a call after it, or in the arguments of a method after it, in the same expression, which Polars allows; not before the window, not in its own arguments, and not an `explode` in another operand or item. |
| A literal | An argument or a root is measured as a column of the dtype, except the values of `shift` and the arguments of a pivot's group. A literal, or a condition of literals, is one value, which Polars casts and broadcasts as it does not a column. The tables refusing at a call that follows a literal or is given one, which Polars allows (a literal inside what the call is given counts at any depth, as the null of `b / null` in a comparison, which Polars folds into a null), and what a call after a literal is given, at any depth, is met by one value: the tables refusing it at execution, which Polars allows. A literal at the location is why only where Polars refuses the case for the tables' reason once each such literal is a column of its dtype (the class Polars gave it, the same case in all else): the case run again. Where the call is a replacement, an interval or a test of closeness, which the tables judge by each of its values beside a companion, Polars names whichever it meets, and a comparison of two series it cannot compare in the words of its in-memory or its streaming engine, so the run need only refuse the same call, or what the call is given, which a literal that the call follows makes Polars skip with the call. A literal beside a part Polars skips for another cause is no cause, for the column is allowed as well, and the limit that is the cause, or the probe of the call on columns, excuses the case. A key that the tables refused for a call and not as a position is run again as the only item of a `select`, for a column beside an aggregate is not elementwise and a literal is. None in a pivot's aggregate, which reads no column. |
| A pivot's aggregate | It is run on the values of each group, with kernels of its own, and on no groups when the table is empty. Polars refusing the empty table, with a reason that an operation is not supported or that a dtype is null, in either quoting (no location); and the tables refusing, with a reason about a dtype an operation does not support, a comparison, an operation, an evaluation, a cast, a struct field, a function that makes a `Duration` expecting numeric values, lengths of a window over a group, a replacement pattern per row, duplicates in what a replacement replaces, a fill by a strategy for a dtype, a dtype that two others have none in common with or the plan of the call saying another dtype than its rows give, at a call of the aggregate, which Polars allows; and a failed conversion of the values a replacement lists, whose string parses as the number where the sample's string does not, and of a cast of a literal, or of a value that a function made of literals alone, as a count since the Unix epoch of a null, which a select casts without a failure, or of a comparison or an arithmetic with a null, or of a bitwise call of integers given a null, which casts nothing the sample's rows hold, where a `skew` or a `kurtosis`, which cast what they follow to a float, stands in place of the cast, and of a string that a count or an index becomes (`count`, `len`, `n_unique`, `null_count`, `approx_n_unique`, `arg_sort`, `arg_max`, `arg_min`, `rle_id`, `cum_count`) through a fill with a string, or of the numeric values of the group cast or filled to a string by the first method after `element()`, which calls that keep each value (a fill, a reverse, a sort, one value picked, a running maximum or minimum) may follow, which parse as the numeric values, or of the values of a group written by the first method after `element()` with a format of digits alone, as the year, which parse as numeric values too, or of a comparison or an arithmetic of a column of the dtype `Null`, which a cast, a first, a last, a minimum, a maximum, a reverse or a sort may follow, whose values stay null; and Polars refusing the rows, with no location, of an aggregate that holds a quantile, with a reason that an expression of a numeric dtype is expected for it, which is a share written as a string that a select parses as the number it writes |
| A single value in a key | A key that is wholly a single value, an aggregate or a null, is not one that has to be elementwise in what it holds: Polars allows a running count under a `last` there. The context table measured the entry as the whole key. The tables refusing, with a reason about a key not being elementwise, inside a key that is wholly single, which Polars allows. A key that holds an aggregate beside a column, or a column compared with a null, is refused by the rule above, and is not this. |
| A null comparison in a key | Polars decides some comparisons while it coerces the types, before it asks whether a join's key is elementwise, and what it leaves depends on the dtypes and on what the comparison follows, such as an aggregate. A comparison with a null literal becomes a null repeated to the length of what is compared, which is not elementwise, or a plain null where that is one value. A column compared with a null literal is refused by the rule, and the rest, such as a comparison with what one decided, is found by running. An `eq_missing` or an `ne_missing` of an integer column with a literal that its dtype cannot hold, a float or an integer out of its range, is decided the same way and is refused by the rule, which reads the dtype of the column, so it is no cause. What stays is what is one value, as an aggregate is: Polars gives a plain constant that a key may be where the dtype of the value cannot hold the literal, as an unsigned count cannot hold a negative number, and keeps the comparison where it can, with the aggregate beside the column that makes the key not elementwise, and the rule does not follow the dtype of an aggregate. The literal is read as the cast of its value to its dtype: an integer, or a `Float32` or `Float64` that casts to the integer or the float it is exactly, or an integer above what `Int128` holds, which only `UInt128` does. A literal of `Float16`, of `Boolean` or of a string that is no number, and a float that does not cast exactly, are kept and no cause. Polars refusing the join as not elementwise, with no location, in a case where a join key, or the key of a window, holds a comparison with a null literal, or an interval with a null literal or a negative integer as a bound, or an `eq_missing` or an `ne_missing` of one value with such a literal, at any depth, and no other key of the join is a cause: a key that is not wholly one value and holds a running value, an aggregate or a window. A key that is wholly one value is allowed beside another key, so it is not. |
| A shift that leaves nulls | The tables ran every call on columns that hold values, so what Polars does with a call that has only nulls to meet was not measured: it does not meet the dtype that the tables refuse at execution. A shift fills with a null unless it is given a `fill_value`, and the sample's three rows decide what is left, so the target follows them through the expression. The column the expression begins with holds a value in each row, and `a` and `b` a null in the middle one; a root that is not one column of the sample holds nothing known, except the null literal that a fill of NaN follows, which keeps its null whatever it is given. A shift moves the rows down for a positive number and up for a negative one, and the rows it empties hold the `fill_value` (a null where there is none). A running sum or maximum and the parts of a date keep each row where it is and null where it was; `is_null`, `is_not_null` and `cum_count` give a value in every row; a comparison and arithmetic give a null in each row where the rows they follow hold one, or an operand does (a column with a null in the middle row, or an aggregate that is null, meets every row), and leave the others unknown; `and` and `or` carry no null, for a null with a true is a true; `xor` does carry one, and is left unknown, which excuses less; `offset_by`, a condition and a window that is not an `explode` keep the rows in place and leave what they hold unknown, and give the one value that an aggregate leaves to each of the sample's three rows; any other call leaves nothing known. The first and the last take a row, or the first or last that is not null where they skip nulls; the minimum and the maximum are null of rows that are all null and a value of any that holds one; a sum of rows that are all null is not known, since it is zero of numeric values and null of a column of `Null`. The tables refusing, at execution, at a call that follows an expression whose rows are all null, or is given one. Polars refuses a comparison of a list with a `Boolean` after zero, one or two shifts, and allows it after three. Nulls that Polars folds whatever the rows are, as those of a comparison with a null, are not the sample's: a probe settles them. A literal that holds a value is one value, where the sample's columns hold three, so a shift that moves it away leaves a null, as the one value a temporal value is counted from does. |
| A join key's dtype | The other table's key is made of the dtype the expression gives on its own, and the join may resolve the expression to another, as the precision of a decimal a null is taken from. Polars refusing the join, with a reason that names a decimal (no location). |
| The lengths of the rows | Whether lists, or other values, of different lengths combine depends on the rows. Polars refusing the rows with a reason about lengths, in a case with no `explode`, or one that is refused for lengths still when each `explode` is undone, as a sort by a replacement whose default is a value truncated to decimals is, and with no drop of nulls or NaNs, or one that is refused for lengths still when each is made a fill (no location). |
| An overflow | A debug build of Polars panics where a release build wraps. Polars panicking so (no location), in a debug build only: in `measure`, as in the application, the overflow wraps. |
| A value beyond a decimal | Polars compares a `UInt128` with a `Decimal` by casting the `UInt128` to `decimal[38,0]`, which holds 38 digits, and a `UInt128` holds more. The sample's values are within the decimal, so the tables measured what a value within it meets, and a comparison of a `UInt128` with a `Decimal` is allowed by the dtypes alone; a value beyond it, which a subtraction that goes below zero wraps to, fails the cast. Polars refusing the rows with a failed conversion of `u128` to a decimal, in a case that holds a subtraction (no location: the reason and the subtraction gate it). The table with no rows holds no value to fail, and another conversion is not this. |
| A panic | One is an internal check that failed on the plan Polars made in `select`; another context, or a combination of what was measured singly, may not reach it, or may reach another. Polars panicking where the tables allow (no location), and the tables recording a panic where Polars allows. |
| A window over a window | A window whose receiver holds another window, in its expression before it, or in the arguments of those calls, is run in the aggregation context of the outer one, where a key that is not elementwise is refused; the tables measured one window. Polars refusing the rows with that reason (no location). A window in a key, or two windows apart, is not this. |
| A hidden schema | The tables hold the schema of a method and what its rows give as one thing, and refuse a method whose plan says another dtype than its rows give. That is the target's own comparison, not a refusal of Polars, and it shows only where the method is the output of the step: inside an expression that goes on from it or compares it, Polars evaluates the method and the step's rows do not show the difference. The tables refusing, with the reason that the schema says one dtype and the rows give another, at a call that is not the last of the step's own expression, which Polars allows. A sort key and a join's key are no output of the step either, so the same reason at the last call of one is excused, unless a probe of the call on a column in the key settles it, which says more of it and is asked first. |
| A negative exponent | Polars raises an integer to a power by taking the exponent as a `UInt32`, so it refuses a negative integer as the exponent of an integer at execution. The exponent is a value, which the tables measured as the dtype and the number 1. Polars refusing the rows with a failed conversion to `u32`, in a case with a `pow` whose exponent is a negative integer literal or holds a subtraction, a negation, a not or a difference, which can make the values of a column negative (no location). The sample's rows are 1, a null and 3, so a sum or a product of them, a power of a positive number or of a column is not this. |
| A count no index holds | Polars reads how many values `top_k` and `bottom_k` keep as an index of 32 bits, so it refuses a negative count or one beyond 4294967295 at execution, in some contexts a step puts them (a literal, a group, an aggregate) and not in others (a plain column of a `select`), where the tables measured the number 1. Polars refusing the rows with a failed conversion to `u32`, in a case with a `top_k` or a `bottom_k` whose count is a negative integer literal or one beyond that (no location). The walk reads no value of the count, and the grid of the literal roles names it. |
| A literal that does not cast | The step engine builds a literal with an explicit dtype by casting its value to the dtype with `strict`, as Python's `lit` does, so an integer out of the dtype's range, a float that is such a numeric value, a string that is no number of the dtype and a string given `Boolean` are refused when the step is built, before the tables are asked, and the tables measured literals of a dtype that holds the number 1. Polars refusing the schema with a failed conversion or a cast it does not support, in a case that holds such a literal: the case run again with each such literal made the number 1 of its dtype is not refused for a failed conversion. A float with a fractional part is no such literal, for the cast truncates it. |
| A null in a bitwise call | A value of the dtype `Null`, a column or a literal (with that explicit dtype or not) or what a call gives that dtype, is an operand of `and_`, `or_` and `xor` that the tables allow, giving a `Boolean`, as `select` shows, and Polars meets it where `select` hides it. It negates what a bitwise call combines operand by operand, so a `not_` meets each operand and refuses the dtype `Null`: Polars refusing the rows with the dtype `Null` not supported in `not`, in a case with a `not_` after a run of `and_` and `or_`, any call of which meets a null, as the receiver or an operand, by the dtypes the tables give and as a null goes on through the calls after it, which the negation is pushed through (no location); an `xor` or any other call ends the run. It gives a filter's predicate the dtype `Null`: Polars refusing the rows with a predicate that must be a `Boolean`, got `Null`, in a filter with a predicate that ends in bitwise calls the first of which meets a null (no location). An `and_` with a null on either side gives `Null`, so does an `or_` of nulls, and the dtype goes on through an `and_`, and an `or_` of another null, that follows; an `or_` or an `xor` of a `Boolean` and a null is a `Boolean` and is not this, nor is a predicate that a call other than a bitwise one ends. |
| A division by zero | Polars refuses to divide a `Decimal` by zero, where an integer divided by zero is null and a float is infinite. The divisor is a value, which the tables measured as the dtype and the sample's values, none of them zero; a remainder or a difference of them can be, and the sum of no rows is. Polars refusing the rows or the empty table with the reason that it divides a `Decimal` by zero, in a case with a `Decimal` as a column that holds a division, a floor division or a remainder (no location). |
| A bound the dtype cannot hold | Polars casts a bound of `clip` to the dtype it clips as strictly as it can, and refuses the rows when the bound holds a value that dtype cannot hold: a numeric literal without an explicit dtype that is out of its range or negative beside an unsigned dtype, or a float value that is no integer it can hold, such as the infinity and the NaN that a logarithm to the base 1 or a root of a negative number gives beside integers. The tables measured a bound as a column of the sample's rows, whose numeric values every numeric dtype holds. Polars refusing the rows, with a failed conversion that has no location, in a case whose bound is why: the case run again with the bounds of every `clip` undone is not refused for a failed conversion, which is also why a failed conversion that another call causes, and a clip with no bound, are not excused. The table with no rows holds no value to cast, except for a bound that holds an aggregate, whose value on no rows, as the NaN of an entropy, is there. The values a `replace` or a `replace_strict` lists, what it replaces and what replaces it, are cast to the dtype it follows in the same way, and are bounds here: the run again makes each of them a null. |
| A bound with values of its own | Polars casts the values of a bound of `clip` to the dtype it clips, and the count of characters that a string method takes (`str.head`, `str.tail`, `str.slice`, `str.pad_start`, `str.pad_end` and `str.zfill`) to an integer, and a bound or a count whose values that dtype holds is cast whatever its dtype is: a string that parses as the number, or a list or another dtype that holds only nulls. The tables measured a bound or a count as a column of the sample's rows, whose string is a duration that parses as no number and whose lists no dtype holds, so they refuse the cast of a dtype that the values of another bound pass. The tables refusing, at execution, with a failed conversion or a failed cast of a dtype, at a `clip` that has a bound, or a string method that has a count, that is not a bare column, which Polars allows, and where the tables, asked again with the computed bounds of every clip undone and the computed counts the integer 1, no longer refuse the call: the computed bound or count is then why. A bound or a count that is a bare column holds the sample's rows, as the tables measured it, so a refusal that is its own is not this, whatever the other is, and neither is a clip with no bound, a method with no count or a refusal at another call. |
| A drop leaves no rows | `drop_nulls` can leave no value, as it does of a null literal or of a column of the dtype `Null`, so there are no rows to show a plan that they contradict. The tables hold the schema of a method and what its rows give as one thing, and refuse a method whose schema says the dtype `Null` and whose rows give another, as the cube root of a null does, which is the target's own comparison and shows only where rows are given. The tables refusing, at execution, with the reason that the schema says one dtype and the rows give another, at a call after a `drop_nulls` or a `drop_nans` in its expression, or in what the expression's root is given, which Polars allows; the drop is why only where Polars, asked again with each drop a fill of nulls forward, refuses the case for that reason. |
| A cast of a value the dtype cannot hold | A strict `cast`, a strict `replace_strict` asked for a dtype and given no default (given one it casts as a cast that gives a null does), the test of closeness and the fill by a value or of NaN, which cast what they meet to their supertype as a strict cast does, the difference, which casts unsigned numeric values to the signed dtype of its result (a subtraction of unsigned numeric values wraps to a numeric value beyond it), and the count of characters that `str.head`, `str.tail`, `str.slice`, `str.pad_start`, `str.pad_end` and `str.zfill` are given, which they cast to an integer as one does, signed for the offset and the count kept and unsigned for the length, refuse a value the dtype cannot hold: a numeric value out of its range, a negative number beside an unsigned dtype, the infinity or the NaN of a float beside an integer, a string that does not parse as the number, or a `UInt128` above the largest `Int128` beside one. The tables measured them on the sample's rows, whose values every numeric dtype holds, and a table with no rows has the value that an aggregate of no rows is. Polars refusing the rows or the empty table with a failed conversion that has no location, in a case with a strict cast, a test of closeness, a fill by a value or of NaN, a difference (where the failed conversion is of an unsigned number to a signed one), a count of characters, or a strict replacement given a dtype and no default: the case run again with each cast not strict, each test of closeness a comparison of the same two, each fill and each difference a fill forward, each count the integer 1 and each replacement not asked for a dtype is not refused for a failed conversion. A literal is one value that Polars casts at schema resolution, so the refusal may be the schema's, which names the scalar the literal is, where a column's is the rows'. |
| A drop changes the lengths | `drop_nulls` and `drop_nans` leave the values that are not null or not NaN, so a column that holds one has fewer values than the table has rows, which Polars refuses to meet the table's rows or another expression's values. The tables measure the two in a context on a column that holds no null, where they drop nothing. Polars refusing the rows with a reason about lengths, or about the shape of the exponent of a power that does not match its base, or about what a replacement replaces by being fewer than what it replaces, or about its default having other lengths than its input, that has no location, in a case with either: the case run again with each made a fill of nulls forward, which keeps every value, is not refused for lengths. |
| A replacement of columns in a window | A window evaluates what it follows once for each group, and what a replacement lists as the values of a column is then a list for each group, which Polars refuses as a replacement pattern per row where what it replaces is one value for each group, as an aggregate is, and as an output of the length of the column where what it replaces is one value, as a literal is. The tables measure a replacement in a context with the receiver's own rows. Polars refusing the rows with a reason that names a pattern per row or an output of another length than its input, in a case that has a window and a replacement that lists the values of a column: the case run again with what each replacement lists made null literals is not refused for it. |
| A strict replacement given no default | A strict replacement that is given no default is held to more than one that is: it refuses a value that it does not list, which depends on the rows, and values of a dtype that cannot become the dtype of the column it follows, which a default lets pass. The tables measured it with a default and with what it replaces the column it follows. Polars refusing the rows with the refusal of an incomplete mapping, of nothing listed to replace, or of values of a type that cannot replace the column's, which has no location, or, of the empty table, in the words of what follows it, for Polars gives back what the replacement follows where it lists nothing, in a case with a `replace_strict` given no default: the case run again with each given a null default is not refused for it. |
| A replacement of every match given a null value | `str.replace_all` refuses a value that is null where Polars reads the value as one value, which it does of a literal and of a morsel of one row. Polars' streaming engine processes the rows in morsels, whose length depends on how the rows are shared among the threads, so a column that holds a null is refused where a morsel is one row and not where it is longer, though Polars' in-memory engine and the tables allow it. A literal null is refused at every count. Polars refusing the rows or the empty table with the refusal that the value cannot be null, which has no location, in a case with a `str.replace_all`, or a `str.replace` given a negative count, which replaces every match: the case run again with the value of each made a string literal is not refused for it. |
| A replacement of more than the first match | Polars replaces more than the first match only of a literal string and of one value, and refuses a pattern that has an ASCII punctuation mark, which it takes for a regular expression, or a value that is many, with a count above one. The tables measured the first match, which is `n`'s default. Polars refusing the rows or the empty table with the refusal that a replacement of a pattern or of many values with a count above one is not yet supported, which has no location, in a case with a `str.replace` given a count above one: the case run again with each count left out is not refused for it. |
| A string literal beside many replacement values | A string literal is one value, which Polars' streaming engine broadcasts over the rows of a table only where each morsel it runs them in is no longer than that one value, and never over a table with no rows, so a replacement of it given many values is refused where the `String` column the tables measured it with is not. How long a morsel is depends on how the rows are shared among the threads: the rows of the target's three-row tables are one morsel of three at one thread, morsels of two and one at two, and morsels of one at three or more, so the rows are refused at the first two and pass at the others, and the empty table is refused at every count. Polars refusing the rows or the empty table with the refusal that the length of the value does not match that of the string, which has no location, in a case with a replacement in an expression that begins with a literal: the case run again with each such literal a `String` column is not refused for it. |
| A format the dtype cannot write | A format writes the fields of the calendar and of the clock that a dtype has, and Polars refuses one it has no field for: a year for a `Time`, an hour for a `Date`, a field that does not exist, and any but `iso` and `polars` for a `Duration`. The tables measured the format `iso`, which every dtype takes. Polars refusing the rows or the empty table with the refusal that it cannot format the dtype with the format, that a `Duration` has no such format or that the format is not a valid one, which has no location, in a case with a method that writes a temporal value as a string, given a format: the case run again with each format made `iso` is not refused for it. |
| A part of a date that depends on the rows | `dt.replace`, and the functions that make a `Date`, a `Datetime`, a `Time` or a `Duration` of parts, `polars.date`, `datetime`, `time` and `duration`, cast each part they are given to an integer of the width of the part and refuse a value outside the calendar's range, and one that cannot be cast, at execution, so what they do with a part that is not a numeric literal depends on the values of the rows. The tables measured the column that stands for an argument, whose values are 1 and 3, or true and false, of which false is a day of 0 that no date has; for the month and the day of the functions they measure a Boolean column of true, which Polars makes a date of, so that a row of false is for the rows to say. Polars refusing the rows or the empty table with the refusal that the components of a date or a time are invalid, or that a value cannot be cast, which has no location, in a case with a call given a part: the case run again with each part made the number 1 is not refused for it. The tables refusing the rows for invalid components that Polars allows, in such a case: the tables then no longer refuse it for them with each part made the number 1, and Polars refuses it for them with each part made `false`, which shows that it evaluates the part and does not skip it, as it skips one in a sort key of one value. The tables refusing the rows with a failed conversion of a string to the integer of a part, as of the strings of a column of durations, that Polars allows, in such a case given only literals for its parts, one of them a string: the tables then no longer refuse it with each part made the number 1, and Polars refuses it with each string part made the literal `x`, which shows that it casts a literal at schema resolution, so that a literal is cast whether or not execution evaluates it; a part that is a column is not excused, for Polars casts it only where it evaluates it. |
| A `Datetime` beyond the range of a time unit | `dt.cast_time_unit` to nanoseconds multiplies the count of a `Datetime`, and Polars refuses one outside the years that nanoseconds hold, such as the first of January of the year 1, at execution. The tables measured `Datetime` values from the Unix epoch on. Polars refusing the rows or the empty table with the refusal that a cast to a `Datetime` in nanoseconds failed, which has no location, in a case with a `dt.cast_time_unit` given nanoseconds: the case run again with each time unit made milliseconds, which a `Datetime` cannot overflow, is not refused for it. |
| A replacement of an aggregate in a window key | Polars' streaming engine does not meet a string of one value, a literal or an aggregate, with each of the many values of a replacement in the order key of a window, or in a key inside it, which it does in a select, where the tables measured the replacement. It refuses the lengths at every thread count. Polars refusing the rows or the empty table with the refusal that the length of the value does not match that of the string, which has no location, in a case with a window and a replacement: the case run again with the value of each replacement made a string literal is not refused for it, and nor is the case run again with each window made a fill. |
| A `Datetime` of one value filled in another time zone | A shift of a `Datetime` that is one value, which a function of literals alone or an aggregate of a column makes, takes the number it is filled with whatever the time zone of the fill is. Polars' schema names the time zone of the receiver, and so do the rows in memory; the streaming engine gives rows in the time zone of the fill for an aggregate and for a `Datetime` of literals in `with_columns`, and in the time zone of the receiver for a `Datetime` of literals in a `select`. The streaming engine panics when the same shift follows a `Datetime` column (in memory it shifts them), which the named rule that `Datetime` values share a time zone refuses for every receiver. The rule is the tables' own, so the disagreement is of a rule that refuses what Polars allows: the rule `moments-share-a-zone` refusing a shift that is filled, whose receiver gives one value (a `Datetime` literal, or an aggregate of a column such as its `max` or `first`), is excused, and a shift of a column or of what keeps a column's many values is not. |
| A part Polars folds to a null | Polars folds a call that carries nulls, given the null literal as an operand, or that is the first method of an expression that begins with the null literal, into a null before it runs what the call followed, so `h + null` is a null whatever `h` holds and what follows it is run on a null. As observed, it folds the comparisons and the `add` of a string; for a string it refuses `sub`, `mul`, `floordiv`, `mod` and `truediv` before it folds, so a case with one of them is excused only where the control, which runs Polars, shows the fold is why. The tables judge a call for the dtype of what it is given, as written. Polars allowing the step, where the call the tables refused is given an expression that holds such a call, at any depth, with another call after it (a fold that ends an expression leaves a null literal, which is a literal's, and a call after a fold in its own expression is asked of a value of its dtype), and Polars refusing the case run again with every such call left out for the reason the tables gave, at no location or inside the expression that holds the refused call: the fold is then why Polars allows it. The control puts the other operand in place of a null receiver. A panic is never excused here: it stays with the limit for a panic. A case that is the same without the folds, or that Polars still allows or refuses for another reason, is excused by nothing. |
| A numeric value written as json | `struct.json_encode` writes a value of any dtype as a string, a numeric value as its digits, which a pivot's aggregate parses as a numeric value of a group, where the sample's string, a duration, is no number. The tables refusing, in a pivot that holds a `struct.json_encode`, with the reason that a string cannot be cast to a numeric value, which Polars allows. |
| Several counts in one item | Each control makes every count of an item another at once: the rows and the numbers that decide each of them. Where the item holds a count in more than one location, Polars refusing it for lengths then shows that a count is the rows by chance, and not that the one the tables refused is. A control that changes one count alone is possible only for a count a numeric literal decides, and replacing the others would change what the refused count meets, so it is another case. The tables refusing a count, or a rule about counts doing so, in an item that holds a count in more than one location, which Polars allows on the sample's rows and refuses for lengths once the counts are made another. |
| A count no rows change | A count of values that the data decide is one value, or the rows, by what the values are made of: a test of a struct is never null, a comparison with a null is null, a column of the dtype `Null` holds one value. No rows the sample can give, nor ties, nor a null in every column, make it another, so it is no count that is the rows by chance, and the controls above show nothing of it. The tables refusing a count, or a rule about counts doing so, which Polars allows on the sample's rows and on every control, in a case where no probe of the part, of the part alone or of the call apart from the case settles the refusal first. It is asked of a case that holds several counts as of one that holds a single count: the controls change every count, so Polars allowing the case on all of them shows that none is by chance; a control that Polars refuses leaves the case to the counts the rows decide. |
| A gather beyond the rows | A gather takes indices, and Polars refuses one out of bounds of what it follows at execution, and every index when the table has no rows. The tables measured a gather that gives a null for such an index. Polars refusing the rows or the empty table with the words for an index out of bounds, with no location, in a case with a gather that is not told to give a null, where the case run again with each gather told to give one is no longer refused for them: the indices the rows leave it are why. A case with no gather, another reason, or a gather that already gives a null is excused by nothing. |
| A sample beyond what it follows | A sample without replacement draws no more values than it follows, and Polars refuses one that asks more at execution, as it refuses a fraction of the values of lists outside 0 to 1 whatever the rows are, and the default of one value on a table of no rows. The tables measured a sample drawn with replacement, which draws any number of values. Polars refusing the schema, the rows or the empty table with the words for a sample larger than what it follows or for a fraction outside 0 to 1, with no location, in a case with a sample that is not told to draw with replacement, where the case run again with each told to is no longer refused for them: what the sample follows is why. There is no control where the guard of the harness holds the case it would ask, as a thousand and one values are, and shows nothing then. A case with no sample, another reason, or a sample that already draws with replacement is excused by nothing. |
| An element the receiver cannot take | Polars casts the element of `index_of` to the dtype of the values it follows without a loss, and refuses a literal without an explicit dtype that cannot be cast so: a float literal beside a float dtype of fewer than 64 bits, an integer literal of 2^11 or more in magnitude beside `Float16`, of 2^24 or more beside `Float32` and of 2^53 or more beside `Float64`. A receiver that is itself a literal without an explicit dtype, which an integer literal is cast to ("cannot cast 2 losslessly to dyn float"), is excused too; an element with an explicit dtype beside such a receiver ("cannot cast losslessly from f32 to dyn float") is not. The tables read such a literal as the dtype of the values. Polars refusing the schema with the words for it, "cannot cast losslessly from dyn float to <dtype>" or "cannot cast <integer> losslessly to <dtype>", in a case with an `index_of` given an element that is no null, where the case run again with the element of each made a null, which every dtype takes, is no longer refused for them: the literal is why. A literal with a dtype of its own, or a string, is refused by the tables already, and a case with no `index_of` or another reason is excused by nothing. |
| A join key Polars does not run | Polars does not run the key of the left table in an inner join whose other table holds only null keys, which no key can match: it gives no rows, and a key it would refuse is never met. The tables measured the keys with columns of nulls on the other side. Polars refusing the join with its kind made a left join, which runs the key, for the reason the tables gave of a key of the join, where it allows the inner join. |
| A struct taken for a predicate | Polars takes a struct for a condition's predicate, where a comparison with one, or a string method on one, gives a struct and not a Boolean, and runs neither branch, so a part in a branch is never met. The tables measured a comparison as giving a Boolean, and judged the branches. The tables refusing a part of a branch of a condition whose predicate holds a struct or a call that makes one, which Polars allows, where the case run again with each predicate made `true` is refused for the same reason. |
| A bitwise call in a join's key | Polars refuses some dtypes of `and_`, `or_` and `xor` at schema resolution of a select, a filter or a sort key, and accepts them in a join's key, on either side: it checks the dtypes of a bitwise call there less than anywhere else (the pairs it accepts are listed below the table). The tables measured a bitwise call in select, and refuse it for the dtypes it is given; for an argument whose dtype they do not know, for one it might have. The tables refusing, with a reason that names the two dtypes of a bitwise call (`^ not allowed on date and i8`, `\| on Boolean and Int64 is not supported`), at an `and_`, `or_` or `xor` in one of a join's own keys, which Polars allows; the key is why only where Polars, asked to select the refused call on a column of each of the two dtypes the reason names, refuses it at that call for the tables' reason, which a call whose dtypes select accepts, a refusal about another call, a step that is no join and the key of a window do not meet. |


What Polars accepts of a bitwise call in a join's key, measured with `&`, `\|` and `^` on columns of each pair of `Boolean`, `Int8`, `Int64`, `UInt8`, `Float64`, `String`, `Date`, `Datetime`, `Duration` and `Time` in Polars 2.1, a join of either side, and compared with `select`. Every pair that select refuses and that has no temporal dtype (`Boolean`, an integer, a float or a string with another of them) is accepted. Of the pairs with a temporal dtype, accepted are a temporal dtype with `Int64` or `Float64`, in either order, and `String` with `Duration` in either order, and `str & time` but not `time & str`. A `Date` with `^` is also accepted with an `Int32`, `UInt32`, `UInt64` and `Float32`, and refused with an `Int16` and `UInt16`, as with an `Int8` and `UInt8`. Refused, as select refuses them, are a temporal dtype with `Boolean`, `Int8`, `UInt8`, a numeric literal without an explicit dtype after it or another temporal dtype, including its own (`date ^ date`), a `Date` or `Datetime` with `String` in either order, and `time & str`. The pairs that select accepts are accepted. The list was taken with an integer left key, and `String` with `Duration` passes the bitwise check only: Polars then refuses the join for the key dtypes not matching or for a cast. The limit's control has one weakness: it selects the call on the dtypes the tables' objection names, not on the argument's real dtype in the join, which for an argument whose dtype the tables do not know may be another one that a join key accepts.

A case that the tables cannot be asked about, because the dtype of an argument or
before a method is not known, is not predicted past that point and is counted. An
expression that holds such a call has the dtype of its own calls, and Polars refusing it
at that call, at schema resolution, is no dtype the tables got wrong. A join that
pairs one column of the other table with two keys that Polars gives different dtypes, as
an integer array and the float array that a division of it gives, which the
tables take for one class, and that Polars refuses for the dtypes of the keys not matching,
is no case at all: no dtype of the column fits both, and the target counts it apart
(`join keys of different dtypes share a column`) and does not compare it. Polars joins integers
of different widths with one column, so a join it accepts is compared. The root of an expression
is compared with what the walk says that call gives itself, and not with the location the next call follows,
where the walk has adapted a numeric literal without an explicit dtype to the operand the call is given: Polars gives
such a literal alone the dtype it falls back to, and the dtype it takes beside the operand is held by what
the call gives. The
generator keeps to what the tables measured where a value, not a dtype, decides, except for the
literals, which [grids](#grids-settle-what-a-campaign-does-not-reach) settle for the rules that read
one and which a campaign draws, a quarter of the time, at an edge of their dtype (its lowest and highest
value, zero and minus one, the numeric values 2^24 and 2^53 and one past them for the floats), written as a
float with no fractional part or as a string of the number, and now and then as a value that the cast to the dtype refuses,
which a limit holds; a numeric literal without an explicit dtype is drawn from 1, 0, 300, -1, 128, 255, 70000, 2^24,
2^53, their successors and the greatest integer, or from 1.5, 1e40, 0.0, minus zero, floats with no fractional part, 2^24
and 2^53 as floats; a string is `"1d"` in three draws of nine and otherwise empty, an integer, a float or a word; a literal given `Boolean` is the number 1, 0 or 2, a float, a Boolean, or a string of a numeric value, an empty string or a word, and the 128-bit dtypes and `Float16` are drawn at their edges too, the 128-bit ones as a string above 64 bits; the
count a slice is given reaches 2^32 and the greatest integer. Elsewhere it keeps to what the
tables measured: a `shift` by the number 1 of a dtype, or the number -1 of a signed integer dtype (the
tables measured the dtype, which the sign does not change), a number of significant figures
of one or more, durations that are strings of `b`, two values of a condition of one dtype, a join
without `validate`, a tolerance of `is_close` from zero, a fill of a value or of a strategy and
never both, a limit only for a fill that goes `forward` or `backward`, what a replacement
replaces a column of values that are all different or a literal, and a strict replacement mostly
given a default, for a value it does not list is refused at execution, and sometimes given
none, which a limit holds. A pattern is drawn from a small fixed set of fourteen that Polars compiles,
with groups, named groups in both spellings, classes, anchors, alternation and flags, and ten that it
cannot, an unclosed group or class, a repetition that ends before it begins, a group whose name is
no valid name or is named twice, a flag or a property that does not exist, an escape with nothing after it, a repetition of nothing and
an unopened group, so that the refusal of a pattern is checked as the pattern is, with the rule that
asks Polars, a replacement's value is often a string with a reference to a group, and a split's separator is often a string drawn from the same two sets, and the groups of a pattern are often tested for unique values. `n` and a group
number are drawn from a few values, and a limit holds the count that Polars refuses. A duration that
a method reads as a duration string is a string literal, drawn from twelve that Polars parses, which include
a sign and two units, and nine that it does not, with no amount, no unit, a fractional amount, a unit that does not
exist, one in the wrong case, a second sign, a space and an amount too large to hold, and otherwise
the column of the table that stands for an argument, whose strings are the durations the tables were measured
with. A time zone is drawn from eight names and offsets that Polars reads, four strings that it does not,
and, for a method that takes a time zone off, none, and a method that must be given a time zone or a unit
is always given one.

### Grids Settle What A Campaign Does Not Reach

A campaign draws a literal from a few values and a call from many, so a rule that reads a literal's value or
dtype, or a context that holds every call, is reached only by what the generator happens to write: the
disagreements of #207 were found by grids built by hand, in three rounds, and not by a campaign. A grid is the
product of named axes, and Polars judges every cell of it.

The grids are one framework with two layers, as campaigns are. `dageist_fuzz::grid` owns the mechanics: an axis
of labelled choices that names what it leaves out and why and how a quick run thins it, the product of the
axes, which makes each cell from its number so a grid of millions never lies in memory, the threads that judge
the cells on every core the host gives, each bounded by a deadline that ends the run naming a cell that does not
end, the lines that name the cells not agreed on, and the tally. `dageist-polars-fuzz` owns what the grids are
about: the one judge of a cell, the one table every grid runs on (a column of every class the tables know and of
every dtype they have no class of, three rows with a null between), the literals at the edges of every class,
worked out from its bounds and precision, every context an expression stands in, and the axes the catalogue and the
tables give, from which every grid is built: the entries by what they apply to, the parameters by their role, the
calls by what the tables say they do after a class, the aggregates, the options of a call and the order of two
operands. No grid lists a method, a class or a literal by hand, so a class or an entry the catalogue gains is in
every grid that crosses its kind, and a census test holds that every class, context and parameter is on its axis or
named as left out.

A cell is judged from the schema Polars resolves of the step on the table's schema, with no row read, and the
step is executed on the table's rows where a grid asks for it (a strict cast of a value, a length, a panic), where the walk
says Polars refuses the step at execution, and where the walk refuses a step whose plan Polars allows: a rule may say
what Polars refuses only at execution, so such a cell is a disagreement only where the step is executed too. The tally says
how many cells each decided and how many cells a second the grid ran at, a few hundred to ten thousand in a debug
build. A panic of Polars is the cell's outcome.

Each cell ends as both allow, both refuse, the walk refuses only, Polars refuses only, the walk cannot tell (where a
grid asks about the words that say a step is not told, and a walk that refuses nothing and cannot tell it is told
apart from one that allows it) and Polars refuses, which is agreement, or allows, the dtype differs (where a grid
asks, and both allow the step, the class the walk claims at the root of each expression and after each call is
held to the dtype Polars gives there, as the campaign holds it, which in an aggregate or a predicate of a group by is
a list of the values of each group), the walk panicked, unbuildable (the case cannot be made, such as a string of a
length that takes longer than a cell may, or a step Polars cannot be asked of), the catalogue refuses only (the
catalogue cannot build the step, so the step engine refuses it before the walk is asked, and the walk allows it: a
value that does not cast to the dtype it is given, a count outside the range Python's binding takes), or set aside
(Polars refuses it for another reason than the grid asks about). The walk must take what Polars takes and refuse
what Polars refuses. A cell where it does not is fixed, with the failing grid committed first, or named in the test
by the pattern of its axes with a reason; a cell that two lines name is counted by the more specific, and a line that
matches no cell fails as stale, so a limit that has gone does not stay.

The grids are in `crates/dageist-polars/fuzz/tests/grids/`:

- `literal.rs` holds every rule that reads a literal, which is every expression parameter whose role is not plain,
  and the other expression parameters of the same methods, given every value at the edges of every class with every
  dtype, on either side of a column of every class the tables measure: in a select, where a predicate stands (a
  filter, a group's `having` and a condition's predicate), where a count or a length is read at execution, and
  beside a `Date`, a `Datetime`, a `Duration` or a `Time`. It holds too every integer literal given to a parameter
  of a step or a method, and every part of every function as a join's key.
- `nulls.rs` holds every comparison with a literal, missing values compared too, as a join's key on both sides.
- `membership.rs` holds `is_in` of a value of every column of the world in every form of what it looks up in (a
  column of every class and dtype, imploded once and twice, a literal and a null of every class, a literal followed by
  each call that keeps it, a connected list), with `nulls_equal` both ways, as a value and as a join's key, and
  `implode` of every column with the dtype it gives in each context.
- `list_literals.rs` holds `polars.lit` of a list literal: every sequence of dtypes of element, of zero to three and the
  first of the longer ones, with every dtype of an element a document writes as a list and as one value; one element
  at the edges of every class; the strings a `Date`, a `Datetime` or a `Time` is parsed from; every context an expression
  stands in; every parameter that takes an expression, in a select and in a window; and a `shift` filled with a list.
- `business_days.rs` holds the business-day calls: every class as the receiver of `add_business_days` with each roll,
  and of `is_business_day`; the number of days in every form; every week mask of the lengths, Booleans and unset Booleans
  that decide; the holidays in every form beside every class; the two ends of a count of every class; the two ends of a count
  as many values as the rows, one value and two values, each beside each; and each call in every context.
- `explode_elements.rs` holds `explode`, `list.explode` and `arr.explode`: every class and dtype of the world, and every
  list and array nested a level deeper, as the receiver in each form; every setting of the two Boolean options beside every
  receiver; the tables of empty lists, of arrays of width 0 and of nulls alone; every context an expression stands in; a call
  after each explode, the plain calls that the tables say are aggregations or elementwise, of integers, and
  the slices, the counts, the readers of the inner dtype and the methods of lists, arrays and structs the grid names;
  and the values an explode gives beside a column, in a select beside a column, in `with_columns`, added to a column, as
  the key of `sort_by`, `top_k_by`, `min_by` and `max_by`, and as the key of a group whose aggregate reads a column,
  with an aggregate and a call that keeps the values after it, as the column and as one value of it; each in each
  engine, on a table of three rows and on an empty table.
- `seeds.rs` holds the seed of every entry of the catalogue that has a parameter named `seed`: `hash`, `rank` with its
  method `random` and with the one it is left to, `rolling_rank`, `rolling_rank_by`, `shuffle`, `sample` and
  `list.sample`; the integers on
  each side of zero and at the edges of the number a document holds, a float and a string, and a seed
  not set; a `String` column, an integer column and a float column as the receiver; each in each engine, on a table of three
  rows and on an empty table.
- `sorted_and_shuffled.rs` holds `set_sorted` and `shuffle` in five grids: every class and dtype of the world as the
  receiver in each form and a null literal, every setting of the two Boolean options of `set_sorted` and a seeded and an unseeded
  `shuffle`, on the world's rows and on rows that are all null; every context an expression stands in; a call after each,
  the calls that read an order, `sort`, `unique`, `unique_counts`, `max`, `median`, `quantile`, `rank`, `is_sorted`,
  `search_sorted`, `index_of`, `top_k`, a slice, and an aggregate and a window, in every context on the world's rows and in
  a select on rows in the order the claim says, on rows that are not in order and on rows of nulls alone; and the key
  of each method of `_by` that Polars reads as sorted, the rolling ones and `ewm_mean_by` and `ewm_sum_by`, called on
  by each, beside values that hold a null and values that hold no null, with every other method of `_by` named on the axis
  of the methods, a guard that fails where one is neither crossed nor named; each in each engine, on a table of three
  rows and on an empty table.
- `samples.rs` holds `sample` and `list.sample` in five grids: every class and dtype of the world as what they follow, as
  the column, its `first`, its `head(1)` and a literal, with neither `n` nor `fraction`, each alone, both, an `n` that is
  a column, a `head`, an arithmetic, `polars.len()`, a `first`, a `sum` and the length of an imploded column, and a
  `fraction` that is a column and the `first` of one, each with `with_replacement` not set, `False` and `True`; the
  literals given as `n` and as `fraction` with each dtype a literal can be given, with and without replacement;
  `shuffle`, `with_replacement` and a seed; every context an expression stands in, over three forms of a column and
  eight calls, one of which gives both; and the counts: a sample with replacement of the default and of 1 to 4 values,
  one without replacement of 1 and 2 values, and one with replacement whose `n` is a literal given the dtype `Boolean`,
  each beside a column, a `head` and another sample, in `select`, in `with_columns` and in the keys of a `group_by`.
  Equal counts are allowed and unequal ones refused by both, apart from the cells its `Known` lines name: a count of one
  value or of the table's rows that Polars takes and the walk refuses, a `head` that keeps fewer values than it is
  given, the keys of a `group_by` that the in-memory engine refuses for fewer values than the rows, a literal of the
  dtype `Boolean`, which Polars casts to 1, a sample without replacement of more values than it follows, which the rows
  and the elements of a list decide, and the table with no rows. A cell with replacement that the guard of the
  harness holds is left out by name, with the reason that is about the harness; the same cell is asked without
  replacement. Each in each engine, on a table of three rows and on an empty table.
- `reinterpret.rs` holds `reinterpret` in three grids: every class and dtype of the world as what it follows, in the
  column, one value, the first row and a literal, with a call that gives neither `signed` nor a `dtype`, `signed` as
  `None`, `True` and `False`, each dtype a document writes alone and beside `signed` as `None`, `True` and `False`; every context an
  expression stands in, over a signed integer, an unsigned one, a `Float16`, a `Float64` and a decimal, as the column
  and as one value, with `signed` and four dtypes; and the numeric literals without an explicit dtype, one for each dtype Polars
  falls back to, with and without an explicit dtype, after what keeps their dynamic dtype, among it a `clip` given a bound with an explicit dtype and a
  `pow` given an exponent with an explicit dtype, what resolves their dtype and what gives them a dtype, in every context but a pivot's aggregate,
  with `signed` and five dtypes. The last two grids cross a call that gives neither and one that gives both as well.
  For a call that gives neither or both the one refusal of the walk that counts is by
  `reinterpret-takes-signed-or-a-dtype`, and for an integer or float literal without an explicit dtype, or an
  expression of such literals, that keeps its dynamic dtype it is by `open-number-is-not-reinterpreted`,
  which the walk does not give after a `clip` given a bound with an explicit dtype and a `pow` given an exponent with an explicit dtype
  ([#459](https://github.com/bj-data-eng/dageist/issues/459)); each in each engine, on a table of three rows and on
  an empty table.
- `group.rs` holds [a step that groups](#the-step-that-groups): a key of every class in every form, with
  `maintain_order` unset, true and false; every aggregate, by position and by name, with its dtype; every call that
  does not aggregate, alone and around the first value, which gives a list of its dtype for each group; every
  finishing call with every setting of its options; a `having` predicate of every class, beginning with the values,
  the first, a null or a literal of a class and followed by every call, given once and twice; no key or no aggregate;
  and the expressions that do not end in one finishing call, which the document refuses before Polars is asked.
- `kernels.rs` holds what a group evaluates on the values of each group, in `agg` and in `having`, with a key and with
  none, beside a select of the same as the control: the key of a window in every form, every expression parameter of
  every method with a receiver of the class the method first accepts and an argument that are each a column, an
  aggregate, a literal or a null, and a condition whose predicate the tables refuse.
- `literals_without_dtype.rs` holds a numeric literal without an explicit dtype, below.

What the grids leave is named in each test with its reason, as the walk refusing by design what the data decide, a
limit of the tables measured as columns where a cell gives a literal, a check of a debug build, or a difference to
settle, which says so.

`grids/literals_without_dtype.rs` holds the grids of a numeric literal without an explicit dtype, which Polars keeps in the dynamic dtype
`dyn int` or `dyn float`. They cross such a literal, at the edges of the dtypes it falls back to and
past them, with its form (alone, repeated, the values of a condition, one of them without an explicit dtype, a struct's field,
a struct of its absolute value or of a repeat, the structs or the counts of it as the values of a condition) and the
calls that follow it, which are every method of the catalogue that is given no argument, by what the tables say it does
with a literal of each class it falls back to (`axes::does`): it gives back the class it follows, it aggregates and
gives it back, it gives it back for some, or it changes it. They are crossed as expressions of one to three methods, with every pair
of the first two kinds, the first of each family of them with every call that changes the class, and every expression of
three of the first of each family, beside a few given an operand or a value, which are named cases. One grid puts the expressions as a join's key, without an explicit dtype on either side against a key of the literal with
an explicit dtype, without one on both sides and with one on both: where Polars refuses the key the walk must say that it cannot tell it, in the words of
`a-literal-without-dtype-in-a-key`, and where Polars takes the key with an explicit dtype on both sides it must tell it; the other puts them in a
select, a filter and a sort key, without and with an explicit dtype, where no expression is refused for the literal and the dtypes at each location are
Polars'. A key that the walk cannot tell for another reason is not counted as agreeing, and is named where Polars
refuses it. What the grid of the keys leaves is named in the test: a key that holds a call that is no elementwise one by the
tables of contexts, which the walk refuses even where an aggregate follows, where Polars takes a key of one value
whole; two keys that are numeric literals without an explicit dtype, which the walk judges apart where Polars
matches them; the fields of the counts that a condition of such literals gives and of a condition of structs,
which the walk does not carry; a logarithm,
whose base the walk reads as an operand it is not given; a sum of two such literals; and the product of a float
literal, which Polars resolves as `Int64` at schema resolution and executes as `Float64`, a mismatch of its own
between the dtype of schema resolution and of execution that a literal with an explicit dtype does not have, so the
keys differ in the resolved dtype and the tables give the dtype of the rows. Polars resolves the dtype of the
literal that is alone as a key and an aggregate that directly follows the literal an expression begins with,
and keeps its dynamic dtype through a call that gives back the dtype for every class the call allows, whatever
follows it, aggregates included, and
through the same calls of a `repeat` and of the values of a condition; it resolves it through a call that gives a float
for an integer, as a square root and the mean do. The walk follows that by what the expression begins with and by what
the tables say the call after it gives. Calls that only integers take are crossed with integers alone, in a grid of
their own. `literals_without_dtype.rs` also crosses a column of every integer class with the comparisons that compare missing values, in
both orders, with the numeric values at the edges, as a join's key and in a select, and holds the dtype at the root and
after the call to Polars'.

A grid is cheap to run, so it is a gate of the engine's tests and a campaign is not one for each change: the
campaigns explore how calls compose, in the background, and a finding becomes a new choice or a new axis of a grid,
as [the how-to](how-to.md#hold-a-rule-to-polars-with-a-grid) says. A run judges every choice of every axis unless it asks for a quick one, and a sample of each grid projects
how long the whole would take; five grids of the literals ask the rows of every cell too.

## What The Step Editor Storyboard Has Settled

The step editor is where the design of a transform node is being worked out.
It was drawn first against fixed sample rows in the view, and now runs on the
engine. The decisions below are the ones the core is expected to carry.

- **Two windows.** The table is the centre of the main window, and the steps
  are listed down its right side, each said by its head, such as "Sort table
  by document_id" or "Add column step_index". Choosing a step there shows the rows
  after it, so the table can be followed step by step, and a step is dragged
  to another position in the list. The steps themselves are edited in a window
  of their own, opened by a button or a double click on a step, which shows
  every step written out beside the same list. The step chosen in either
  window is the one whose rows the table shows, and a change in one window
  shows in the other at once.
- **Words.** A step is named for what it does to the table: Add column,
  Filter table, Sort table, Group table, Select, Rename, Join table, Pivot table. Methods
  keep their Polars names, such as `shift`, `cum_sum` and `over`, because a
  plainer word would only rename them. A type is always shown by its exact
  dtype name, such as `Int64`, because dtypes decide which tables and values
  can meet.
- **A step that groups.** Group table is written as `by` and its keys, which are columns or expressions as
  the columns of Sort are, with a key that is named written as an Add column writes a new column: a name,
  `=` and what it holds. Beneath it stand an optional `having`, which holds predicates as a filter does and
  is taken away from its own word, a faint `+ having` where there is none, and the one call that finishes
  the grouping: its word lists the calls the catalogue says finish a grouping and changes it, its aggregates
  are drawn as the keys are, and its other parameters, such as `len`'s name, the `ignore_nulls` of `first`
  and `last`, the share and interpolation of `quantile` and the `n` of `head` and `tail`, are options of its
  word. The view decides none of it: the engine makes the three edits that put a call after `group_by`,
  swap it and take it away, and offers and refuses what stands in each location.
- **Text, not boxes.** A step is written as a line of code in a monospaced
  face. A word that can be changed is drawn as nothing but its letters, in
  the colour of what it names: a column, a method, a value, a comparison, a
  connected input. There are no fills, brackets, rails or animations. An
  earlier version drew every word as a filled block in brackets that parted
  when pointed at; all of it together was tiring to look at, and something
  moved wherever the pointer went. Now the only thing that answers to
  pointing is a faint flat fill on a word that can be pressed.
- **One click, one list.** A click marks a word and opens a searched list of
  what it can be changed to, in groups from the shortest to the longest, and
  a choice that does not fit says why. The top of the list says what is known
  about the word: a column's dtype and the step it comes from, what a method
  does and the dtypes it turns into each other, a step's Polars text. The
  foot of the list holds what can be done to the thing the word names: adding
  after it and taking it away. A step's name names the step, a method's name
  the method, a comparison's sign its line, and the word an expression begins
  with names the expression. A faint `step` waits after the last step and adds one there.
- **Expressions.** An expression is what it begins with, then methods, each
  behind a caret. It can stand wherever a value can: as what a new column
  holds, after `then` and `otherwise`, and as a line of a condition. A column
  begins an expression when a method is added after it. An expression too long
  for its row carries on set in, breaking before a caret. A method is moved by
  dragging its name. A function such as `when` is not called on a value, so
  it can only stand where an expression begins.
- **Lines under a step.** Whatever a step takes that is more than one thing
  is set out on lines beneath it, each set in under what it belongs to, as
  code is. A `when` is its condition, then `then` and `otherwise` with the
  values they give, then the rest of the expression. A `when` holds one condition;
  a further case is a `when` after `otherwise`. Several columns in one step,
  as in Sort table or Select, stay on the row and fold to the room there is,
  with a count of the rest. A column of such a list, an item of a list of
  expressions and an entry of pairs, as in Rename, is dragged by the first
  word it is written with to another position among those in view, and a ticked
  row of a list of columns is dragged among the ticked rows, which the list
  works out when it opens, first in the order the document holds them, and
  ticking or unticking leaves every row where it is. Each drop is one edit of
  the engine, `moveItem` or `movePair`, and what a sort keeps for each key,
  such as its `descending` value, moves with it.
- **Signs as they are typed.** The code face is set without ligatures, so
  two signs side by side are never drawn as one: `==` is two equals signs.
  In a step and in the list of steps, a comparison that has a sign of its
  own is written as it: `≠`, `≥` and `≤`, each one character wide. The
  Polars text of a step writes the method, such as `.ne(`, `.ge(` and `.le(`,
  and no operator. The signs are the engine's, from the language file, so the
  editor and the list of steps write them the same.
- **Conditions.** A comparison is a column, a comparison and a value. A
  condition is always a list of lines under `all of` or `any of`, even when
  it has one line, and a group is a list set in again. Nothing depends on
  whether `and` or `or` binds tighter, because the two are never mixed in one
  list. A line can also be an expression of its own that ends in a comparison
  method, such as `gt`. A condition can be taken away whole, which leaves an
  empty location that offers how to begin one again.
- **Missing things are marked at once.** What is still to be picked is
  written in the colour of a mistake as soon as it exists, and the step says
  what it lacks.
- **Values.** A value is typed into the search box of its list, where it is
  offered as a numeric value or as a string, or picked from the connected inputs and
  the columns. A string is shown between quotation marks that are drawn, not
  typed, and a numeric value as the engine writes it.
  The list never offers the values a column holds, since a column can hold
  millions of them.
- **Inputs, not variables.** A node declares no variables. What its steps can
  use arrives from the nodes connected to it: tables, single values and
  lists, each with a name, its dtypes and the node it comes from. Logic is
  reused by connecting several nodes to one node's output.
- **Leaving the lazy query.** A step the engine cannot keep in a lazy plan
  carries a marker, which the engine's report decides. Pivot is the only step
  marked so far, because it collects the rows before it to build its columns.
  Its columns are the values of a connected table.

## Current Limitations

The application opens its window on the flow canvas, which fills the window
behind everything else. A side panel at the left, which slides away, lists
the workspaces, and the one chosen is drawn over the canvas.

The canvas draws the graph the host holds: a box for each node with its slots,
its outputs, the columns it gives and its problems, and a wire for each
reference. The wires run at right angles, each on a lane of its own, around
the boxes, and are routed again once a box is dropped or a resize ends.

Every change on the canvas is an edit of the graph. You can:

- drag a wire between two pins, or drop one on a transform's "+ Input" pin to
  add an input;
- delete a wire;
- read a list from a column;
- add a node, on its own or after another;
- rename a node, choose its file, set its values, or remove it.

Where a box stands and its size are kept in the host's layout.

The graph is held in memory for as long as the application or the bridge runs,
and is not saved to files yet. An output does not write its file, and the graph
does not run as a whole: only a transform's steps run, on the working rows of
the table they start from. Nothing undoes an edit.

The steps of a transform are edited in the Transform workspace and the steps
window, offering the operations of the engine's catalogue. Choosing "Edit steps"
on a transform's box opens them, and the two windows keep the steps the same by
telling each other of every change. The step editor runs its steps on the
engine through the host and shows the engine's columns, dtypes, refusals and
rows. The table viewer shows a generated sample through the engine.

The side panel also lists the Pieces page. It is a design prototype, not a
feature: a static page in plain HTML, CSS and JavaScript where the way the step
editor is drawn is tried out in several versions before one is built. It
works on made-up samples of its own, shares no code with the view's
packages and calls no host command. The workspace that is open is kept in the
page's address, so reloading the page returns to it.

## The engine boundary

The native Tauri host owns windows, dialogs and IPC with the view. The
application owns the graph, workspace, revisions and document reports. The
editor walks the document and decides what may be built. The Polars engine
owns the tables and executes the operations the editor admits. Its allocator,
Polars features and release configuration follow the pinned Polars release.

The desktop and the bridge use the engine client to run Polars in an owned
child process over local pipes. The direct adapter provides a reference for
tests and measurements through the same engine interface. A walk, document,
offer or vocabulary change recompiles the editor and its users. The adapter
and Polars build independently.

The checked-in Polars grids hold the editor to an independent native oracle.
They compare the walk with native results and record intentional differences
at the rejection point, including refusals for branches Polars skips.

### Crates and dependencies

The editor and the Polars adapter share the catalogue and the engine contract. The editor uses them to read a step, offer edits and walk the resulting document. The adapter uses the same catalogue to build and check the calls it receives. Both use Dageist types at the boundary. The core receives the engine interface from the Tauri host, which supplies it to the native commands and the bridge.

| Package | Directory | Ownership and dependencies |
| --- | --- | --- |
| `dageist-engine-contract` | `crates/dageist-engine-contract` | Dageist types, handles, errors and neutral engine operations. Its `polars` module defines Polars-specific data and questions. |
| `dageist-catalog` | `crates/dageist-catalog` | Entry data, argument validation, measured classes and tables, backend-independent eligibility rules. It depends on the contract. |
| `dageist-editor` | `crates/dageist-editor` | Step documents, edits, the walk, reports and catalogue words. It depends on the catalogue and contract. |
| `dageist-polars` | `crates/dageist-polars` | Builders, the Polars implementation of the interface, startup, scans, storage, samples, previews and blocks. It depends on the catalogue, contract and pinned Polars. |
| `dageist-engine-client` | `crates/dageist-engine-client` | The process client and its implementation of the synchronous interface. It depends on the contract. |
| `dageist-polars-fuzz` | `crates/dageist-polars/fuzz` | The independent Polars oracle, grids, campaigns and their fixtures. It depends on the adapter, editor, catalogue, contract, grid framework and pinned Polars for testing. |

The packages replace `dageist-engine`, and callers use their owning interfaces directly. `dageist-text` uses the editor and catalogue to read and write the text form. The core uses the editor and contract. The default host build uses the client, and its release feature adds the adapter entry point for the engine child. The view keeps the host contract, including the words and formatted values it displays. The table and block timing example lives in `dageist-polars/examples/`. Editing performance is measured separately through the bridge. [Engine ownership](../crates/dageist-polars/src/lib.rs), [table timing example](../crates/dageist-polars/examples/measure.rs)

Shared, backend-independent eligibility helpers sit beside the measured tables
in the catalogue package. `dageist-editor` owns editor position discovery,
fit and offer enumeration, filtering, ranking, presentation and the
user-facing catalogue words. Adapter builders use stable entry identifiers,
argument schemas and their own error codes.

### Catalogue data and builders

An entry holds its identifier, family, accepted dtypes, ordered parameters, defaults, laziness and an `EntryKind`. The nine kinds are expression method, frame step, grouping start, grouping step, grouping end, function, condition start, condition step and condition end. The editor uses these kinds to check where a call may stand and when an expression ends. Semantic metadata such as column writes, comparison and counting rules, and panic-prevention rules stays with the catalogue. The adapter holds a private table of builder functions sorted by entry ID, with signatures for the matching stages. The contract carries the authored calls as data using textual IDs and ordered arguments. The adapter validates those arguments at request admission before it constructs Polars expressions or resolves table references. The catalogue works from the authored value itself, so argument validation can run before an engine starts. [Entry and builder model](../crates/dageist-polars/src/catalog/mod.rs), [document construction](../crates/dageist-editor/src/document/model.rs)

The catalogue validates borrowed, ordered `CallArgument<E, T>` values. The type separates expression and table leaves from scalar arguments, column and field names, options, lists and pairs. The editor's leaves hold an authored expression or a symbolic table reference. One validator serves document reading, programmatic construction and edits, including calls with holes or missing required arguments. It checks kind, shape and choices before duplicate arguments, and structural faults before nonfinite numbers. Per-item parameters accept one value or a list. Column availability, contextual cardinality and readiness to execute are determined at their existing stages. Validation preserves argument order, omitted and explicitly unset values, and nested error locations. The validation caller retains the entry. `ArgumentError` carries the reason, parameter and any item, key or value indexes. A refused edit leaves the document and revision intact. [Argument validation](../crates/dageist-catalog/src/arguments.rs), [document reading](../crates/dageist-editor/src/document/read.rs)

A census compares the metadata and builder tables in both directions. It checks sorted, unique IDs, matching stages, and coverage of every entry, and it rejects a builder for a deliberately omitted operation. Separate tests exercise real builders, check entry or exclusion against the Python inventory, verify Python parameter order, defaults and which parameters are variadic, and preserve the host's variant census. [Inventory tests](../crates/dageist-catalog/src/tests/inventory.rs), [host census](../crates/dageist-tauri/src/report/census.rs)

### Schemas, dtypes and scalars

A runtime `Dtype` carries integer and float widths, `Boolean`, `String`, `Null`, time units and time zones, decimal precision and scale, list inner dtypes, fixed array widths, and ordered struct fields. `Schema::try_from_columns` preserves order and rejects duplicate field names. Lookup uses exact names. The adapter can supply display metadata for an unclassified dtype, such as a backend-specific type. The editor can carry and display that metadata while the walk reports an unknown dtype. The catalogue derives its measured `Representative` from the structural dtype. The measured class inventory and the rules for unclassed results remain the same. What a call gives is held as a `Dtype` with its class, so that the time unit of a `Datetime`, its time zone and the width of an array are read from the dtype; no word is taken out of a name. The tables' own spelling of a dtype, such as `Datetime(us, UTC)`, is read and written only in the table module, which also names the classes; the display spelling is that of `Dtype`, and the document's that of `DocumentDtype`. [Measured classes and results](../crates/dageist-catalog/src/allowed/dtype.rs), [the tables' spelling](../crates/dageist-catalog/src/allowed/table.rs), [column descriptions](../crates/dageist-catalog/src/allowed/columns.rs)

`DocumentDtype` validates the subset a document can write. It preserves the existing names, their offered order, canonical temporal spellings and the 32-level list limit. Runtime schemas and transport decoding have their own bounds. The dtype printed in a block, the catalogue's short dtype name and the dtype spelling in a document retain their existing forms. [Document dtype grammar](../crates/dageist-engine-contract/src/dtype.rs), [block metadata](../crates/dageist-polars/src/block.rs)

An authored `LiteralValue` holds a finite number, a string, a Boolean or a null without an explicit dtype. The text editor keeps its existing candidate order and authored number formatting. A resolved `Scalar` couples a dtype with its checked payload, including the dtype of a null. It preserves signed and unsigned widths through 128 bits and the exact bits of half, single and double precision floats, including negative zero and observed nonfinite values. Dates use days, times use nanoseconds, and datetimes and durations specify their tick units. Supported literal lists use checked recursive values. Other table values stay with the adapter, which supplies previews and opaque Arrow blocks. Constructors and decoders enforce the same dtype and payload invariants. On the wire, fixed-width values use checked conversions and scalar integers and float bits use lossless decimal or hexadecimal strings. Scalar equality has explicit bit semantics for floats. [Literal casting](../crates/dageist-polars/src/catalog/builders.rs), [typed text](../crates/dageist-editor/src/allowed/literal_reading.rs)

### Timezone validation

The contract resolves time zones locally with `chrono-tz` 0.10.4, the version locked for Polars. An empty string resolves to no time zone, and `+00:00`, `00:00` and `utc` resolve to `UTC`. The selector `*` remains a distinct spelling. Database names keep their accepted spelling, including aliases. If a name fails database lookup, the parser tries the pinned whole-hour offset syntax, with an optional sign and colon, an hour from 00 through 14, and minute 00. It reverses the sign in the `Etc/GMT` name and checks that the database contains it. Zero offsets follow the same lookup order. Errors preserve the pinned edit-distance calculation, the database iteration order that breaks suggestion ties, and the wording used by the dtype reader and catalogue. A document dtype requires the canonical spelling and writes a missing time zone as `None`. A call's timezone argument retains the original spelling until it is resolved. [Pinned timezone implementation](../vendor/polars/crates/polars-core/src/datatypes/temporal/time_zone.rs), [catalogue timezone validation](../crates/dageist-polars/src/catalog/timezone.rs)

Validation is the startup default. The host reads the process's setting once, at its start, which the window and the bridge share, and launches its engine worker under that policy. The worker reads the setting once at its own start and refuses a host that chose another. The host's launch environment clears the inherited `POLARS_IGNORE_TIMEZONE_PARSE_ERROR` and sets it only for that shared bypass. Nothing else reads the environment: the editor takes the policy from the engine it asks, through `LocalPolarsQuestions::time_zone_policy`, which for the supervised worker is the policy it was launched under, and so its walk and its offers resolve time zones as the worker does. The readers of documents and dtypes (`Document::read`, `dageist_text::read`, `DocumentDtype::parse` and `Session::from_saved`) take the policy from their caller, which the host fills from the same engine, so a document is read before the worker starts under the policy the worker will run. The contract records bypassed names as unchecked so they remain distinguishable from database names. Editor tests run under both policies with an engine that reports each. The parity grid checks default validation against pinned Polars and, in a process that has the bypass, the bypass. [Current timezone behavior](#the-time-zone-kind)

### Pure questions

The answers to these questions depend on their inputs and the pinned backend. The editor uses the synchronous, object-safe `PolarsQuestions: Send + Sync` interface by reference, alongside the neutral engine operations. Those operations are capability traits, one for each of scanning a file, resolving a frame's schema and columns, collecting working rows, running a document, rendering a preview, reading inputs, the sample, stored tables and parking frames. `Engine` is their composition, `GraphEngine` is the part of it that working a graph out asks for (all of them but the schema, the sample and the stored tables), which the core's walk and preparations take, and `PolarsEngine` adds the Polars questions to `Engine`, so an engine built on another library implements the capabilities and owes nothing to Polars, except for running Polars step documents (below). Code requires the capabilities it uses, and a test double implements the capabilities its test uses: one behind the core's walk implements `GraphEngine` and nothing more, while one behind the host's `Workspace`, which holds a `PolarsEngine`, implements every capability and answers the unused ones with an error that names them, because the host's offers commands ask Polars' questions of the same engine. Running a Polars step document is the one capability that still asks for the questions: `DocumentRuns::execute_document` hands its gate a `WalkTurn`, which carries a `QuestionContext`, so an engine that runs a step document also answers Polars' questions. That follows from documents being Polars step documents, and is not a dependency of the other capabilities. Each backend request has a `RequestContext` with its deadline and its cancellation. Timezone parsing takes the policy the host chose at its start, which the engine reports, and runs locally, including before the first engine request.

| Operation | Inputs after the request context | Success and domain rejection |
| --- | --- | --- |
| `literal_dtype` | `&LiteralValue` | `Option<Dtype>`, `LiteralError` |
| `cast_literal` | `&LiteralValue`, `&DocumentDtype` | `Scalar`, `LiteralError` |
| `parse_date` | `&str` | Canonical date string, `DateReadError` |
| `check_pattern` | `&str` | `()`, `PatternError` |
| `check_json_path` | `&str` | `()`, `PatternError` |
| `pattern_groups` | `&str` | Ordered `Vec<String>` group names, `PatternError` |
| `check_duration` | `&str`, `DurationUse`, `&TemporalDtype` | `()`, `DurationError` |
| `range_count` | `&RangeRequest` | `RangeCount`, `RangeError` |

The backend methods return `Result<T, QueryError<E>>`. `QueryError::Rejected(E)` preserves the semantic reason and existing wording, including Polars' message where that is its only diagnostic. `QueryError::Engine(EngineError)` covers transport, deadline, cancellation and epoch failures. The caller propagates those failures separately from an unknown dtype or count and from a refused edit. The client caches bounded pure answers by exact typed question and verified engine build, including ordinary query rejections. [Current walk](../crates/dageist-editor/src/document/walk.rs), [pure answer cache](../crates/dageist-engine-client/src/pure_answers.rs)

The literal dtype comes from asking for the schema of the literal without an explicit dtype alone. That answer and whether the literal keeps a dynamic dtype are separate facts. Literals with an explicit dtype use the existing strict cast of a one-row series, including nulls with an explicit dtype and large numeric values written as strings. The date reader uses the existing format-less Polars date parser and returns the canonical string. Number syntax and candidate ordering stay local. Pattern checking uses the existing builder probe. JSON path checking runs `json_path_match` on a `String` column of one row, because Polars compiles the path with its own parser at execution, with or without rows, and so refuses a path it cannot read in its own words, which the question answers as a pattern error does. Group names come from the String fields of the output schema in order, including numeric names for unnamed groups. A pattern given `literal=True` bypasses the check in the same calls as today. [Literal dtype](../crates/dageist-polars/src/questions/literal.rs), [typed text](../crates/dageist-editor/src/allowed/literal_reading.rs), [patterns and groups](../crates/dageist-polars/src/questions/pattern.rs)

A duration is checked as `Offset`, `Cut` or `Round` against a `Date` or a `Datetime` with its specified time unit and time zone. The probe keeps the overflow check and defaults to a nanosecond `Datetime` when the receiver is unknown. It retains named time zones, including UTC where the measured rules already choose it. The range request covers Integer, LinearSpace, Repeat, Date, Datetime and Time. Bounds distinguish omitted, dynamic and constant. The temporal constants are the currently recognized literals and date, datetime and time constructors, with their time units, optional time zones and closure or ambiguity choices where applicable. Counting preserves the one-bound integer rule, step and dtype-width checks, and the 32-bit row limit. It keeps the default intervals of one day for dates and datetimes and one hour for times, along with the existing default clock bounds, full-day and unit checks, and the one-million-value temporal probe cap. `RangeCount::Unknown` covers dynamic inputs and bounds beyond the probe cap. The Polars probe keeps calendar and daylight-saving semantics. [Duration checking](../crates/dageist-polars/src/questions/duration.rs), [range counting](../crates/dageist-polars/src/questions/range.rs)

### Running a document

Each native turn carries the schema, input facts and question context for its
current request. The editor uses the turn's provider when validating a step.

The core and host call a synchronous, object-safe `Send + Sync` engine
interface from `dageist-engine-contract`. They pass the engine explicitly.
`dageist-editor` owns the walk and assembles the report. `dageist-catalog`
owns the shared call data, argument validation and rules.
`dageist-polars` builds the accepted calls and executes them.
`dageist-engine-client` carries the same interface over the worker connection.

A document run is one transaction with one request ID, deadline and final
answer. The editor retains the document snapshot. The initial request gives the
worker the source and named input bindings, the mode and the ordered step IDs.
The worker asks the editor to walk the next step against its exact input schema.
The editor also sees the typed facts of the connected inputs. If a step is
refused or incomplete, the editor tells the worker to stop and retains the
diagnostic. The worker receives executable calls only for steps the walk allows.
The editor reports an incomplete step before a refusal at that same step and
marks subsequent steps as blocked. [Current document execution](../crates/dageist-editor/src/document/run.rs)

An allowed turn carries the step index and ID, the continuation ordinal, the
normalized calls and whether the walk could judge them. Calls use catalogue
entry IDs, tagged arguments, ordered methods and pairs, and lossless contract
scalar encodings. Omitted arguments retain their catalogue defaults. Each side
checks the same argument contract. The worker checks the ordinal and builds method by method, applying rules that depend
on the actual receiver and argument dtypes it resolves. It returns the output
schema, changed columns, the resolutions of each expression's root and
methods and any diagnostic with its location. On a backend refusal the worker
stops at that step.
A successful output schema becomes the exact input to the next walk. The editor keeps the full walk, including the known shape and count
facts a later planner could use, alongside the engine's resolved facts. The
contract can carry a runtime dtype even where the walk cannot judge it.

Planning preserves steps that collect as part of building. A counted run
first plans, then collects each accepted step once on the working window with
the existing untraced row pass. It preserves row counts, first values, row
failures and the steps those failures leave unreached. A through-step preview
traces its prefix and applies the row limit to the result. The current window
and preview limits are 10,000 input rows and 1,000 output rows. The worker
publishes a result handle after the transaction succeeds. An empty document
retains the source. [Preview and working-window callers](../crates/dageist-tauri/src/node.rs)

Native commands run engine-dependent work on Tauri's blocking pool. The
bridge runs the shared handlers on its connection threads. The editor's
blocking caller performs walk turns. A suspended document retains
its input pins and releases registry locks and its execution permit. A separate
bounded lane answers pure questions while documents await decisions. This lets
a walk ask a contextual question without waiting behind its own run. The
client reuses cached answers when the question and build match. The
in-process adapter invokes the same gate directly. The worker round trips preserve
application-side refusal and real schemas without making each step a separate
document request. Editor changes leave the adapter and Polars fresh.

An edit uses the current document revision and prepares its report from the
same session snapshot outside the workspace lock. The host checks the revision
again before it commits and saves. A refused or incomplete step belongs in a
report. A worker failure before commit fails the command. [Current edit transaction](../crates/dageist-tauri/src/document.rs)

Working the graph out has one retry policy, in the core. Both ways of working
it out as a whole (`work_out_cached`, and `work_out_targets_cached_until`, which takes
targets) take the caller's request and walk again once
when the engine ended during the first walk, because every frame the walk
made belongs to that engine. The second walk is of the same session and under
the same request, and so under the same deadline: the whole work-out has one
total bound, and the second walk has only what the first left. It is not made
when the request was cancelled or expired, and it is not made when the engine
ran out of memory: the same walk takes the same memory again, and each attempt
would end the engine after it had grown to the stop, so only a person's Retry
asks it again. A second end of the engine, and any failure of another kind, is
the caller's to report. The one question that tells the two ends apart is
`EngineError::is_worth_asking_again`, which the walk and the host's own
fallbacks all use. The host adds no retry of its own, so the commands that
work the whole graph out all share it: the graph read, a graph edit and the
opening of a workspace. The run of a document, a block read and a question are
single engine requests, not walks: they are not made again, and they report
the stop as `engineStopped`, or `engineOutOfMemory`, so a document edit whose
run meets a stopped engine fails before it commits. A report or preview read
that finds its prepared input retired rebuilds it through a walk, which
retries as any other, unless the engine ran out of memory; the rows that
ended with that engine are of no use to the next read, which meets a handle of
an engine that has ended and starts its input again after Retry.
[The walk](../src/walk.rs)

The wire carries each pure question in its own `Ask` request, and the reply
is one typed result or query error. A transport failure fails the request.
The worker services these calls on the read-only lane while a document run
waits for the next editor decision.

### Tables and typed failures

The contract gives lazy frames, materialized windows, connected column lists
and stored tables distinct opaque handle types. A handle names its client
session, worker epoch and token. A fresh worker has a fresh epoch. Releases
from an old epoch are discarded, and old handles are reported stale. A handle of
a worker that failed reports the stop that ended it, a stopped engine, and a
stale handle follows a worker that retired in order, such as one that idled out. The
client shares a lease among local clones and sends Release when the last drops.
The supervisor records releases separately from work admission so a full work
queue cannot discard one. An admitted request pins its dependencies until it
has finished. The worker releases an entry when its lease and all pins are gone. A result dropped as
superseded releases its handles.

Scan opens a source at its location in the engine. Schema resolves the resulting
lazy frame where the application currently asks for its schema. Local locations
keep the format and lossless native path units. The protocol assumes no
shared memory, file descriptors or shared filesystem. Table inputs use handles,
while a connected column is read as a list with its origin, dtype and first
display values. A working table window keeps whole keys in memory, up to
50,000 keys. A stored table keeps a Parquet descriptor and reads only the row
range and ordered columns needed by each block. A block has up to 10,000 rows.
The worker sends the dimensions, its build duration and opaque Arrow IPC
bytes. The host preserves the existing view envelope and the application
needs no Arrow reader. [The engine's limits](../crates/dageist-engine-contract/src/limits.rs)

Step results preserve the variant, location, phase and available rule, build or
backend cause, with the existing display words. Request failures distinguish
invalid arguments, unknown columns or bindings, unsupported operations and
wrong-kind handles. An `EngineError` has a closed set of kinds a caller
decides on without reading words or the client's own failure type: a
request the engine could not accept, a backend or I/O failure,
cancellation, a deadline, a stopped engine, an unavailable engine and a stale
handle. A stopped engine is one that ended before it answered, or whose start
failed in a way another attempt can recover from; the next request meets a new
engine. An unavailable engine cannot be started, as when its hello is
incompatible or it lacks a capability the application needs. A stale handle
names which kind of handle (a frame, working rows, a connected column or a
table) belongs to an engine that ended. A stopped engine and a stale handle
are alike in that the engine they met has ended, so the same work can be asked
again. Supervision failures carry the affected epoch and request where known.
The client sets these kinds, and the host reads them from the error, not
from the client's failure type. They are conclusions of the client about its
worker, so a worker never sends them. The wire's error type cannot hold one: a
worker that meets an error of such a kind reports it as the backend failure it
is, a message that carries one is invalid, and the client retires the worker
that sent it, as it does for any other violation of the protocol. The client
copies its own errors in memory, which keeps their kinds, and does not send one
to a worker.
Polars error values are translated in the adapter. An ordinary returned backend
error leaves the worker available. A lost worker fails the whole graph attempt
and invalidates the epoch. [The contract's errors](../crates/dageist-engine-contract/src/error.rs), [the client's classification](../crates/dageist-engine-client/src/failure.rs)

The core reuses successful worked results within one workspace. Each lookup
checks the issuing generation, the node and document content, and the input
identities. The source check uses the canonical path, file identity, size and
timestamps for supported regular files on Unix and local NTFS drives on
Windows. Windows checks that the path used for the scan resolves to the same
file and bypasses reuse while a writer holds it open. Recent NTFS changes need
a second observation once the timestamp can distinguish another change. The
host checks the workspace snapshot and the observed files before retaining
staged results.
Parked output frames let the worker retire while idle.
[Worked-result cache](../src/worked_cache.rs)

The same check of a source file, in one place, serves the prepared working rows
of a transform: the capped rows its report and its step previews are read from.
The core's preparations keep them ready for a workspace, key them by the source
file's identity, the lineage and its documents, and refresh them after each
accepted save. Rows collected before a save, a replaced file, a retired engine
or a reopened workspace are not published afterwards. The host holds the
workspace, tells the preparations of each save and asks them for rows; it has
no scheduler or file check of its own.
[Source stamps](../src/source_stamp.rs), [preparations](../src/preparations.rs)

The host keeps the graph, authored documents and revisions across a restart.
An interrupted command can return `engineStopped`, or `engineOutOfMemory` when
the worker ended for passing the memory it was launched to stop at, and a
command that cannot be served because the engine cannot be started returns
`engineUnavailable`. A graph read, a graph edit or a workspace opening that
recovers during the core's retry returns the recovered result through its
ordinary reply. The view says that the engine stopped or ran out of memory, on
the canvas and in the steps window, and offers Retry, which calls
`retry_engine` and asks again. The steps window asks again by itself the
offers, fits and readings that failed with `engineStopped`, as it does those
that failed because the host was not there, and asks for none that failed with
`engineUnavailable` or `engineOutOfMemory`: the same request would take the
same memory again, so asking again is the person's, through Retry. The host
drops superseded preview replies. The release recovers by replacing its worker.

The host stops its worker for memory, so that a query that runs away ends the
worker and not the machine. It chooses the engine's settings once, at its start,
for the window and the bridge alike: the memory past which the worker stops and
the memory past which the streaming engine spills to disk, as shares of the
machine's memory, 75 and 50 percent, and Polars' own number of threads. The
stop is above the budget, so that a query the engine can keep within its budget
by spilling is never stopped; the 25 points between them are what the
in-memory engine may allocate that spilling does not bound, and the quarter left
over is room for the window, the system and the cache of its files. Polars counts
the worker's allocations and ends the process, with a message of its own on its
diagnostics, when they pass the stop. The client reads that message in the tail
of the diagnostics of the worker that ended, and the engine error it makes is a
stop for memory, which is a stopped engine that the view tells from another by
`engineOutOfMemory`. [Startup](../crates/dageist-tauri/src/startup.rs),
[settings](../crates/dageist-engine-contract/src/settings.rs)

The host retains the selected table's descriptor. A window keeps its key
count and sample directory. A stored table keeps its directory. A block
request can reopen that selection when a replacement worker is ready. The
host checks the selection and epoch when it binds a reopened table and
before it returns a block. While a failed worker remains unavailable, the
block request returns the engine failure.
[Table selection and block reads](../crates/dageist-tauri/src/sample_table.rs)

### Limits the engine owns

The engine owns what one request may make it hold, so that no client can
drive the worker's memory without bound. The contract names each limit:

| Limit | Most |
| --- | --- |
| Keys of a working window | 50,000 |
| Rows of a block | 10,000 |
| Bytes of a block, in the [wire's chunk module](../crates/dageist-engine-contract/src/wire/chunks.rs) | 256 MiB |
| Rows one collection of working rows may ask for | 100,000 |
| Estimated bytes of one set of working rows | 128 MiB |
| Values of a connected column | 1,000,000 |
| Keys of a generated sample | 1,000,000 |
| Filler columns of a generated sample | 512 |
| Live leases of every kind | 16,384 |
| Live working windows | 8 |
| Estimated bytes of live working rows | 1 GiB |
| Width of `str.zfill`, in characters | 65,535 |

The last limit is of a call and not of what the engine keeps: Polars panics on a padding of zeros wider than 65,535
characters, so [the width is refused](#what-polars-panics-on-of-a-size-or-a-count) where the call is built. No limit
counts the memory of a call: that is a setting the worker is started with.

The worker checks a request against its limits when it admits the request and
answers a request past one with a typed refusal: a rejection that names the limit and the amount asked for. The
worker goes on serving the requests that follow, and the refusal never ends the
engine. A request to make working rows is admitted while one more worst-case
set still fits under the live byte limit, so the working rows the engine holds
never pass it. Only a preview document makes working rows. A plan and a counted
document make no working rows, so that limit does not hold them back.

The limits on what the engine keeps are soft by the requests in flight. The
count of leases, the count of windows and the bytes of working rows are checked
against what is live when a request is admitted, and a request in flight is not
counted. The engine can therefore pass each of them by one lease, one window or
one worst-case set of working rows for each of its eight outstanding requests.

The limits on bytes bound what the engine streams and holds, not what one
request allocates. A set of working rows is measured after it is built, and a
block's bytes are checked when the worker has built it: the worker refuses a
set or a block past the limit instead of keeping or streaming it, but the
request has already built it. What bounds that allocation is the limit on the
rows a request may ask for. A window's size is known only after it is loaded, so
the count of windows bounds it. A connected column's length is known only when
it is read, so the adapter reads at most one value past the limit and refuses a
longer column. A sample is collected one partition of keys at a time, so its
keys and its filler columns are limited at admission, and the request is asked
before each partition. At the largest sample the limits allow, a partition of
25,000 keys has about 125,000 rows (at most 200,000), and its 512 filler columns
take about 340 MB (at most about 550 MB), besides its intermediate columns and
the Parquet writer's buffers. The whole sample has about 5 million rows, about
14 GB before compression, and roughly 9 GB of Parquet at an assumed ratio of
about two thirds. These figures are computed from the generator's column types
and its average of five rows a key, not measured. A generation that is cancelled
leaves its `.partial` directory, which the next generation of the same sample
clears. The client refuses an announcement of more block bytes
than a block may carry before it reads any body, as a worker that violates the
contract, retiring that generation.

The host asks the contract's own functions, before it loads a window or reads
a block, and presents a refusal to the view as the `limit` kind. It repeats no
limit. The sample it generates is fixed, and a check at compile time holds its
keys and filler columns to the sample limits. [Contract limits](../crates/dageist-engine-contract/src/limits.rs), [worker admission](../crates/dageist-polars/src/engine_worker/operations.rs), [the host's table commands](../crates/dageist-tauri/src/sample_table.rs)

### The wire and the worker

The desktop and bridge share the supervised client. The worker serves the
seven Polars question methods, source scans and schema reads, working rows
and input descriptions, sample generation, table reads and document
transactions. A scan or materialization returns an opaque handle backed by
the worker's native resource. The client ties its clones to one lease.
Dropping the last clone queues release of its epoch and token. The worker
keeps a pin for any request it has already admitted. A new worker starts
with an empty registry and a new epoch.

A working-row caller can stop before sending the request. When the request
is already sent, the client sends one stop control for that epoch and
request. The worker observes it at the existing checkpoint before Polars
collects. A stop observed there returns `None`. Once the checkpoint passes,
Polars completes the collection and the worker returns its result. An
explicit request cancellation or deadline retires the generation after
transmission, as it does for other operations.

The worker uses private stdin and stdout pipes. The [shared codec](../crates/dageist-engine-contract/src/wire/mod.rs)
checks frame bytes independently of the transport. Each frame starts with a
20-byte header.
It contains the eight bytes `DAGEIST` followed by NUL, a kind byte, a reserved
zero byte, a 16-bit framing version, a 32-bit payload length and a 32-bit CRC-32C
of the payload. Integers are big-endian. A JSON control frame has the named fields `epoch`, `id` and `body`. The
body has one tag, such as `request`, `reply`, `walk` or `decide`. ID zero
marks connection-level messages. A document's schema read or question
has its own request ID and names the document request it serves.
The receiver checks IDs and message roles before converting the body into
the shared engine types. The checked conversions preserve integer widths,
float bits, field order, native path units and typed error reasons. The wire
carries wide integers as decimal strings and floats as hexadecimal bit
strings. Nested calls, types and values travel in bounded postorder lists,
so the JSON nesting stays shallow across the supported document depths.

The control frame admits up to 8 MiB and a binary chunk frame up to 1 MiB,
including its 28-byte chunk prefix. The prefix holds the nonzero epoch,
request and stream IDs followed by a 32-bit ordinal. A transfer announcement
specifies the stream and exact encoded byte count. A request announcement
also carries the same remaining budget as the request inside its stream.
The receiving worker checks the job’s epoch and order before accepting
chunks, and its deadline starts at the announcement. The client accepts a
reply transfer for its active request. Each direction can carry one control
transfer up to 64 MiB. Each reader checks the frame kind before reading the
body for that phase, verifies each checksum before retaining sequential
chunk bytes, and checks the assembled control’s role and identity before
dispatch. Incomplete, stray, out-of-order or invalid frames invalidate
the generation. One writer emits and flushes whole frames. A worker whose
request transfer expires sends a terminal notice with the original epoch,
request and stream IDs. The caller can receive that notice during a blocked
write. Large native String values exercise both directions of this path.
The document and block checks cover each supported large workload before
switching the host to the worker.

The application sends the first Hello with its protocol version, epoch,
expected compatibility digest and time-zone policy. The worker responds
with a Welcome carrying its protocol version, capabilities, digest, build
identity and the same epoch and time-zone policy. The client admits work
after validating Welcome. The stock catalogue supplies the compatibility
digest to both ends. Its SHA-256 input is a sorted, domain-tagged,
length-delimited manifest of explicit wire and contract sources, their
relevant dependency pins, catalogue data, shared rules and the four
measured tables. Editor walk rules and user-facing catalogue words stay
outside this manifest. The build identity covers the Polars pin, adapter
builders, effective features, profile and settings that can change
answers; it leaves out the adapter's tests, the modules compiled only for a test
build and a module of tests that ends a file, so a change to a test does not
change it. Compatible builds may have different build identities. Pure
cached answers include the build identity. Graph-derived cached results
include the epoch, document content and input identity.

A Tokio supervisor task owns the child, readiness and correlation IDs.
Blocking callers use bounded plain channels, and a caller does not poll them:
it parks until its deadline, and what it waits for wakes it. An answer or the
end of a channel wakes it through the reply it holds, and the cancellation of its
request wakes it through a hook that the request runs when it is cancelled. A
document call's hook also latches the cancellation into the call and wakes the
supervisor, so the supervisor does not look at the documents' requests either.
The wait for a free slot among the calls is woken the same way: the caller polls
the capacity semaphore's acquire future once with a waker that unparks its
thread, so a released permit, a cancellation and the deadline each end its park,
and closing the capacity at shutdown wakes every waiter, which then finds the
shutdown. One wait still looks again every five milliseconds, and only when the
caller passes a stop predicate. The predicate is an opaque function of the
caller, threaded through the contract's engine traits, so nothing can wake the
call when it turns true. It is not joined to the cancellation hook because the
two mean different things: a cancellation retires the worker's generation and
fails the call, while a stop is cooperative, returns the work done so far and
leaves the worker available. Joining them would also change the public
signatures of the engine traits. Tauri dispatches synchronous
engine calls with `spawn_blocking`. Bridge connection threads use the same
facade, and the harness can exercise either it or the in-process adapter.
Independently runnable pipe tasks read stdout, write stdin and drain stderr.
The worker accepts concurrent requests subject to bounded admission. Its single
frame writer can interleave bounded block chunks with other replies. Workspace
and table-selection mutexes are released before waiting on the engine.

Pass the expected digest to the contract-only client constructor. The
supervisor allocates a fresh nonzero epoch before it launches a child and
sends it in Hello. The child echoes it in Welcome and accepts only that
epoch for the lifetime of the pipe.

Requests carry the remaining deadline as unsigned milliseconds, written as a
string of twenty decimal digits, the width of the largest 64-bit value. The
sender encodes the operation with a placeholder, samples the budget afterwards
and overwrites the digits in place, so the time the encoding took is not the
receiver's to spend and the budget never changes the size of the body: it does
not decide whether a body is sent directly or streamed, and cannot push one over
its limit. The receiver refuses any other width or form. The caller
owns one absolute deadline on its own monotonic clock and checks it when a
frame is queued or the worker is silent. The worker starts a local deadline
from the remaining budget when it accepts the first frame. Each
continuation can shorten that deadline. Zero remaining budget or an
expired local deadline returns the typed deadline failure and discards
the unfinished operation. Once an operation has been sent, either
deadline expiring retires that generation. The client discards late replies and supervises the replacement before
dispatching another operation.

After a working-row reply that leaves the worker available, the client
settles that request's stop scope. It writes any pending stop first. The
worker accepts settlement once its writer claims the terminal reply and
releases the scope after both settlement and the writer acknowledgement. The request deadline bounds the wait for
settlement.

### One definition for each operation

Each operation of the engine is named once, in the list that the wire's
`define_operations!` macro reads ([the operation list](../crates/dageist-engine-contract/src/wire/operations.rs)).
An entry gives the operation's request fields, its reply type, the capability a
worker must advertise to serve it and what a deadline answers. From the entries
the macro writes the request enum `WireOperation`, the reply enum `WireReply`,
the payload-free `OperationKind`, with the list of every kind, and the lookups
between them: an operation's kind and capability, the reply that answers its
deadline, and the check that a reply is the one its operation expects. The
client, the worker and the tests read these lists and keep none of their own, so
a deadline is answered in the reply of its own operation and a worker is asked
only what it advertised.

Adding an operation takes one entry in that list, its implementation, and a
line in the contract's test table. Every other place that must decide what the
operation means is an exhaustive `match` over the operations or their kinds,
with no wildcard arm and no `matches!` list, so the compiler names each one that
was left out:

- the contract's `WireOperation::validate` and `WireReply::validate`;
- the client's test of whether a request binds handles of an old epoch
  (`stale_binding`) and its decoding of a reply (`decode_reply`);
- the worker's variant of `Operation` and its admission (`admit`), its
  `kind`, `execute`, `requires_native`, `inline_reply`, `stop`, `schema_resolution_stop` and
  `Refusal::of`, which say whether the operation needs a native session, which
  reply an operation answers on its own, and how a stop and a refusal reach it;
- the contract's test table, which holds one sample and one expected capability
  for each kind, written apart from the macro so that the macro is not its own
  oracle. A kind left out of the capability table does not compile, and one left
  out of the samples fails the test that compares them to the list of kinds.

The reply to a deadline is a field of the entry, so the macro refuses an entry
without one, and the contract's test checks the reply of each kind against that
of a sample operation. A trial with an added `Ping` operation, left out of each
of these in turn, showed the compiler or the test naming each of them.

Two operations do not answer a deadline from their kind alone. A question
answers it in the role of the question it asked, so the entry gives the answer of
the question and the worker asks the question; the memory has no deadline to
miss, and its entry says so. Neither of them has a reply by kind, and
`OperationKind::deadline_reply` is `None` for both.

Questions are one operation, `Ask`, with one question and one answer. The
cache of pure answers is keyed by that question, so a pure answer is cached
whether it was asked alone or by a document. The group of questions is the
capability `Questions`, which every worker advertises, so the client requires it
at negotiation as it requires the capabilities of the others. Where questions
cross the wire, and who holds the gate of a document's walk, are decisions with
reasons. The questions stay in the one list, because they are served by the same
worker, admitted by the same queue and answered under the same deadline as the
other operations, and a second list would repeat the lookups that the first one
exists to write once. `DocumentGate` and `QuestionContext` stay where they are, in
the contract's engine traits: the gate is part of running a document, which the
`DocumentRuns` capability owns, and a question asked from a turn has no meaning
apart from the turn that carries it, so moving them next to the wire would give
the wire a place in the editor's walk.

Faults of the protocol have types. A worker that breaks the protocol (a reply
that nothing was waiting for, a handle of another epoch, a chunk out of order) fails with
`WorkerFailure::Protocol`, whose `ProtocolViolation` names the violation, and a
test matches on the variant. `WorkerFailure::Unexpected` stays for the client's
own invariants, such as a reservation that was not taken, which a worker cannot
cause. A worker's error travels in `WireEngineError`, which can hold only the
conclusions a worker reaches: a stopped, out-of-memory, unavailable or stale
engine is the client's conclusion, so a worker that sends one is refused as a
violation instead of being believed. The client keeps all kinds in memory, and
`EngineError::duplicate` copies an error without losing its kind.

One reader, `FrameReader`, turns the bytes of a stream into frames for both the
client and the worker. It does no input or output: it says how many bytes it
wants next, the caller reads them into the buffer it shows and tells it how many
arrived, and it reports the header once it has read it and the frame once it is
complete. It refuses an oversized length before any payload is read, and a frame
whose checksum or fields are wrong.

A cooperative stop and a settlement are one pair of messages, each carrying
the kind of call it addresses, `StoppableCall`: a read of working rows or a document
plan. `WireOperation::stoppable_call` says which operations are such calls. The
worker refuses a stop or a settlement whose kind does not fit the request it
names. After a call that leaves the worker available is answered, the client
settles its stop scope, and the idle worker retires after sixty seconds, as
described below.

### Deadlines, restart, and cleanup

The desktop and bridge resolve their worker launch configuration before
opening the shell. The first engine request starts negotiation. Engine
work waits for a verified Welcome with the required capabilities. The
five-second handshake budget applies while the shell remains available.
A failure before initial readiness returns a typed error and stays
latched across ordinary requests: a worker that stops or misses its
deadline while starting is a stopped engine, and one that is incompatible or
lacks a capability is an unavailable engine. The `retry_engine` command can
start a new attempt for a retryable failure, which is a stopped engine and never
an unavailable one. Requests have their own monotonic
deadlines for queueing,
transport, execution and walk turns. A request cannot be made without a
deadline: the caller chooses it when it makes the request, and neither the
client nor the worker supplies one of its own. The host chooses the budget for
each kind of work, once for all the engine calls of a command:

| Work | Budget |
| --- | --- |
| A question about the steps | 30 seconds |
| Working the graph out, with the document run or node read that comes with it | 60 seconds |
| Opening a table, generating the sample where it is not stored | 180 seconds |
| Reading a block | 60 seconds |
| Starting the engine, or starting it again at the view's request | 5 seconds |

A work-out has one total deadline for all its engine calls, including the walk
the core makes again after an engine stop. The edit measurements use a separate
latency budget.
[Shared startup](../crates/dageist-tauri/src/startup.rs), [the host's budgets](../crates/dageist-tauri/src/budget.rs), [bridge time limits](../crates/dageist-tauri/src/bridge.rs)

Expiry or cancellation of an unsent request removes it from the queue. Once
a request starts going over the pipe, expiry or explicit cancellation ends the
worker and all its outstanding operations. This preserves the executor used
today. A superseded preview drops its answer on arrival or is skipped while
still queued. Losing its reply receiver alone does not end the worker. The
supervisor serializes admission and idle retirement. After 60 seconds with
no requests, active handles, dependency pins or pending releases, it closes
stdin. It allows up to five seconds for graceful exit and kills and reaps a
child that remains. A worker holding only parked frames can retire.
The next engine request can start a worker after a clean idle retirement.

A worker-only panic hook decides whose a panic is. A panic raised in this
repository's own source, or on a thread of the worker's own that runs no native
question, terminates the process. Any other panic is raised in what Polars is
built from or calls: the hook keeps it, and the lane that runs the question
catches the unwind and answers the question in its own role with the typed
failure "Polars panicked", carrying the panic's message and where it was
raised. The worker then finishes, since a panic can leave Polars' shared state
broken: a panic of one of the streaming executor's tasks leaves it unable to run
the queries after it. The client treats that answer as it treats a missed
deadline and retires the worker. The calls that were running beside the panic
are asked again of the next worker, in the order they were admitted, and those
that were waiting stay queued for it, so none fails with the end of the worker;
a document is walked turn by turn by its caller, and a call that holds a handle
of the retired worker has none to ask with, so those still fail. The answer
counts as completed work, so a replacement that panics on its first question is
not one that failed to start. The same call is not asked again unless its caller
asks again, which the host does only on a retry the view offers. An abort, a
fault, the end of the memory the worker is allowed and a request past its
deadline end the worker as before, and the client starts another. Stdin EOF is detected independently of
executing queries, so host exit also ends the worker during a job. The
supervisor reaps the child before replacing it. A previously ready worker
gets one automatic replacement attempt after failure. An incompatible Welcome
or one lacking a required capability stops retries for that executable.
A replacement that fails before completing a request leaves one typed
supervision failure latched. Concurrent callers share the same replacement.

The worker reserves stdout for frames. The client drains stderr into a
64 KiB diagnostic tail per epoch. The contract, catalogue, adapter library
and standalone worker binary deny Clippy's `print_stdout`, `print_stderr`
and `dbg_macro` at their crate roots. A subprocess fixture uses a scoped
test-only stdout marker. The client names no variable of any engine: the
environment a worker starts in is data its host supplies, as an ordered list of
variables to set and to remove over what the host process has. For the Polars
worker the host asks `dageist_engine_contract::polars::worker_environment`,
which removes the diagnostic variables the worker refuses to start with
(`DIAGNOSTIC_VARIABLES`, the one list that the worker, its build identity and
the launch share), sets the spill directories to a private app cache root,
sets or removes the time zone bypass and gives the worker the host's
`EngineSettings`: it sets the variable of each setting that is chosen, in
megabytes or as a fraction of the machine's memory, and removes the others and
the override of the machine's memory, so that what the host inherited never
decides them or what a share is a share of. The worker starts with Polars'
release execution defaults, including generic handling of unknown extensions.
The worker holds `PolarsSession` through graceful shutdown. On a crash the
pinned cleaner removes dead-process spill directories at the next startup,
skipping live siblings. Stored files stay available. Sample generation takes
a per-cache file lock through readiness and publication, and recovers its own
staging files after the old worker exits. Pipe inheritance, no-window launch,
locks and cleanup were checked on Windows.
[Polars startup and spill cleanup](../crates/dageist-polars/src/startup.rs),
[Windows parity](https://github.com/bj-data-eng/dageist/issues/204)

The process checks cover framing, large transfers, stalled or invalid
handshakes, stderr floods, host exit, concurrent restart callers, stale
handles, cancellation, superseded previews and spill cleanup. The
application-survival check terminates the stock worker during an admitted
Orders plan, then verifies the same host and its recovered graph and report.
The historical streaming stall has its own investigation.
[Crash containment](https://github.com/bj-data-eng/dageist/issues/101),
[Streaming stall](https://github.com/bj-data-eng/dageist/issues/102)

### How the memory is read

The side panel's foot shows what the machine uses of its memory and what the
engine worker holds: the machine's used and total, the worker's size, what the
engine counts as its own and, where one is set, the memory it stops at. The host
reads and writes every figure, and the view draws the text it is sent.
[Host command](../crates/dageist-tauri/src/memory.rs),
[view](../ui/apps/desktop/src/MemoryStatus.tsx)

Three readings make it, and each has the owner that can read it:

- The machine's memory, from the system, read by the client in its own process.
  The total is the lesser of what the machine has and what a control group
  limits that process to, where the system has one (on Linux). Polars reckons
  the total it takes the stop's share of in the worker as the least of the
  machine's memory, the system's group limit and the limit of the worker's own
  group, and takes an override from its environment, which the host removes. The
  figures agree where the worker is in the same group as the client, on macOS
  and Windows and on a Linux machine with no limit, and can differ where the two
  groups differ; the view shows the client's reading and the stop the worker
  reports, and does not compute one from the other.
- The worker process's size in physical memory, from the system, by the process
  identity the client records with the generation when the worker is welcomed.
  A reading never names the process of another generation.
- What the engine counts as its own and the memory it stops at, from the worker.
  The count is taken at the allocator and is the memory its work holds; the
  size is larger while the worker holds memory it freed and has not given back.
  The stop is read from the setting that makes the worker stop, so the host does
  not repeat how Polars derives it.

A reading must not wait behind a running query. Reading only the process by its
identity would not wait, but it gives neither the engine's count nor the stop. A
file or a socket the worker writes beside its pipe would be a second channel
with no generation or request in it. The worker already reads its requests on a
loop of its own, apart from its eight native lanes, and answers some of them
there without a lane. A memory request is one more: the loop reads the count and
the stop and replies at once, whatever the lanes hold, and the reply carries the
epoch and request of every other, so a reply of a replaced worker is refused as
stale. The reply is published like any other: after a reply that is already
being written, so it can wait behind that writing, but never behind a query.

The client asks it as a probe, which is not a call and not work. It has a slot
and a channel of its own beside the eight slots for calls, and the worker
accepts one memory request beside its eight outstanding ones, so when all eight
hold a question the count is still read. Only one probe is open at a time: a
reading asked while one has no answer yet reports no count at once and does not
ask the worker again, and the view shows no count rather than an old one. A
probe never starts a worker, so with none running a reading holds the machine
alone. It does not restart the idle timer and does not count as work that keeps
the worker running, so a window left open never keeps an idle worker alive: the
worker retires a minute after its last work, and a probe open then ends with it.
A probe never proves a replacement either, so a replacement that has only
answered readings and then fails is still the end of the automatic
replacements, and the person's Retry still stands.

A probe ends at its caller's deadline or when the caller cancels, and ending it
does not retire the worker. A missed question of a call retires the generation
because the worker may be in a state the client cannot know, and a memory
request leaves none. The client keeps the probe's reply expectation and its slot
after it ended, until the worker's late answer comes, which it reads and drops,
or until the generation ends; an answer of another generation is dropped as the
stale reply it is. A probe that fails any other way, by a failed write or an
answer that is not a memory reply, is a fault of the worker and retires it as
any other call would.

The view calls the command again two seconds after its last answer, one at a
time, rather than receiving pushes. There is no subscription to end and the host
keeps no state between answers; the desktop window and the bridge call one
function. It stops when the panel is closed or the page is hidden, which is when
nothing shows the figures. The command is given two seconds; a reading that takes
longer is skipped, and the next is asked. The fixture
`ui/packages/host/fixtures/memory.json` holds the views the host writes for a
worker that holds a table, one that did not answer, one with no limit and no
worker.

### Development and release builds

The feature-off application starts a separate `dageist-polars-engine` from the
`dageist-polars` package. The GUI and bridge share discovery. Both use an
absolute `DAGEIST_POLARS_ENGINE` path when supplied, then look in the `measure`
directory beside the Cargo profile directory containing the host executable
when the setting is absent. The lookup uses the platform executable suffix.
A missing or incompatible worker returns a typed startup failure. On a
feature-off build, an explicit `dageist engine polars` invocation reports
the standalone worker path or its selection error and names the absolute
`DAGEIST_POLARS_ENGINE` override. Tests can pass their chosen executable
directly to the client.
[Worker selection](../crates/dageist-tauri/src/startup.rs)

The release build enables the default-off `embedded-polars` feature and
distributes one `dageist` executable built with stripped symbols and fat LTO.
Its client launches `current_exe()` with the arguments `engine polars`. The host
dispatches that mode before the ordinary
CLI, Tauri or workspace initialization. The standalone binary and the release
host both call `dageist_polars::run_engine_worker` and use the same worker
implementation. Worker stdout carries engine frames. The client captures
stderr. The Windows executable keeps the console subsystem for worker pipes and
the client launches the child with no window.
[Host entry](../crates/dageist-tauri/src/main.rs),
[standalone entry](../crates/dageist-polars/src/bin/dageist-polars-engine.rs),
[shared worker](../crates/dageist-polars/src/engine_worker/mod.rs)

The adapter's build script generates the native build fingerprint as
`OUT_DIR/polars-build-fingerprint`. The shared worker combines it with runtime
settings and the engine compatibility digest to report its build identity in
Welcome. In both launch modes the client validates the protocol frame version,
the Welcome response, the compatibility digest and the timezone policy. It
records the build identity supplied by the worker. The release check and API
generator use the feature-on graph to audit the adapter's Polars build. The
feature-off host audit checks its normal dependencies for the absence of Polars.
A release check pointed at the feature-off graph fails.
[Build script](../crates/dageist-polars/build.rs),
[worker build identity](../crates/dageist-polars/src/engine_worker/build_identity.rs)

Each executable that runs Polars declares the adapter-supplied
`polars_ooc::Allocator` once. This includes the standalone worker, the host
with `embedded-polars`, and native test and example targets. The default host
keeps its ordinary allocator. The standalone worker and the embedded host have
separate launch checks. The adapter library owns the shared worker's unit
tests. The development build check confirms that editor-only changes leave the
separate worker and Polars build artifacts untouched. [Allocator checks](how-to.md#check-native-allocator-selection),
[build and worker checks](how-to.md#build-the-application-and-its-engine-worker)

### Where the tests run

Editor and catalogue tests construct Dageist schemas, fields, scalars and input descriptions. They use fixed query replies where the test exercises the consumer of a reply. The standalone contract, catalogue, editor, text and client suites build without Polars. Native execution tests create tables through the engine interface using fixture data, scans or stored tables. The harness retains the direct plan and row oracle, including engine selection, refusal wording, dtype and shape checks, fixtures and Known cases. Core and host integration tests inject the adapter through the interface. Production host commands use the engine client. [Engine suites](../crates/dageist-polars/tests/), [oracle and campaigns](../crates/dageist-polars/fuzz/tests/)

The tables below record where the split moved the existing tests. Their
source columns refer to the layout before the corresponding move.

#### Catalogue, rules and adapter tests

Paths in this table start at `crates/dageist-polars/src/`. The test module declarations move with the tests they register.

| Original file or test group | Destination |
| --- | --- |
| `catalog/tests/{defaults,every_variant,inventory,patterns,roles,writes}.rs` | `dageist-catalog`. Keep the Python signature and omission inventory as data. `patterns.rs` checks parameter metadata, including the `literal` parameters and groups. |
| `catalog/tests/comparison.rs` | `dageist-catalog` for comparison identity and its operand parameter. `dageist-editor` for the tests of the English sign and its summary wording. |
| `catalog/tests/language.rs` | `dageist-editor`, alongside the language file and vocabulary checks. |
| `catalog/tests/accepts.rs` | `dageist-polars-fuzz` for all three tests. Keep the positive and negative Polars schema sweeps and the six individual date, time and cumulative-maximum controls in `the_dtypes_a_method_claims_are_those_the_documentation_names`. |
| `catalog/tests/arguments.rs` | `dageist-catalog` for structural argument acceptance and error paths, including duplicate names, shapes, choices, pairs and literal kinds. `dageist-polars` for `arguments_that_fit_every_parameter_are_kept_for_building` and `arguments_that_fit_can_still_be_refused_by_building`. |
| `catalog/tests/starting.rs` | `dageist-catalog` for parameter defaults and the distinction between adding an option and leaving it omitted. `dageist-editor` for the initial settings of steps and methods using entry kind and parameter data. The harness keeps the real-builder checks that fill each initial slot, then omit one at a time, in `a_method_starts_with_a_slot_for_each_parameter_a_step_must_give_and_is_incomplete_for_those_only`. |
| `catalog/tests/{condition,grouping}.rs` | `dageist-catalog` for `the_calls_of_a_when_then_otherwise_expression_are_of_the_condition_family` and `the_methods_of_a_lazy_group_by_are_of_the_grouped_family_and_group_by_begins_them`. `dageist-polars` for the other tests of condition and grouping builders and their execution. |
| `catalog/tests/durations.rs`, `catalog/tests/timezones.rs` | `dageist-catalog` for the two tests beginning `only_the_duration_of_a_method` and `only_the_zone_of_a_call`. `dageist-polars` for the duration query's read, truncate, round and receiver-unit cases. `dageist-engine-contract` for timezone parsing and reported errors. The harness compares the contract with pinned Polars in the timezone grid. |
| `catalog/tests/{build,dates,maths,nulls,text}.rs` | `dageist-polars` for actual builds, schema, row values and refusals. `dageist-catalog` owns the structural wrong-kind and closed-choice arguments in `build.rs`. Missing required arguments remain covered where the builder demands them. The adapter also owns the two-way entry/builder census. |
| `allowed/{candidates,count,fields,offers}.rs` inline tests and `allowed/tests/{every_variant,tables}.rs` | Keep neutral count, field and shared eligibility tests in the catalogue. Move fit, offer enumeration and editor-facing context assertions to `dageist-editor`. Keep real Polars controls with the adapter oracle. |
| `allowed/tests/{artifacts,broadcast,build,generate,oracle,panics,probe,rebuilt,sample,siblings}.rs` | `dageist-polars-fuzz` for measurement, oracle fixture construction, rebuild and sibling checks, and comparison with raw Polars. In `panics.rs`, the rule's exact refusal and element wording can be tested in the catalogue with neutral values. The positive and negative panic probes stay with the harness. The tracked tables continue to be checked byte for byte by the measured oracle. |
| `allowed/tests/nested.rs` | `dageist-catalog` for class, width, time zone, refusal and measured sibling rules. `dageist-polars-fuzz` for `a_cast_is_allowed_as_polars_allows_it_and_gives_the_dtype_it_is_given_after_any_list_or_array`. |
| `allowed/tests/candidates.rs` | Move the fit, ordered candidates and editor argument traversal tests to `dageist-editor`. Check shared eligibility by rule and stable entry ID in the catalogue. Keep the cases paired with native `polars_dtype` and `polars_dtype_after` in `dageist-polars-fuzz`. |
| `allowed/tests/{offers,nulls,structs,text}.rs` | Move calls to editor `offers` or `fit`, including their null, struct and string controls, to `dageist-editor`. Keep shared eligibility assertions in the catalogue and paired Polars oracles in `dageist-polars-fuzz`. |
| `allowed/tests/literal_reading.rs` | `dageist-editor` for candidate order, local number and string reading, path/pattern handling and displayed unread reasons. The adapter keeps the date and duration probes, including overflow bounds. The two tests comparing date reading with raw string execution and duration reading with `offset_by` stay in the harness. |
| `document/tests/aggregates.rs`, `document/tests/conditions.rs` | `dageist-editor` for the two comparisons of walk cardinality with measured tables. `dageist-polars-fuzz` for the condition-state transition census `the_table_of_methods_matches_what_the_catalogue_builds`, which exercises both the editor's table and actual builders. |
| Inline `frame.rs` and `startup.rs` tests | `dageist-polars`, together with the file-format and initialization behavior they exercise. |

#### Document, table and campaign tests

Paths in the first table start at `crates/dageist-editor/tests/document/`. `main.rs` and `support.rs` supply the destinations with the modules and fixture builders each needs. Common document JSON builders come from neutral test support. Production packages gain no dependency on a test harness.

| Original file or test group | Destination |
| --- | --- |
| `reading.rs`, `writing.rs`, `nesting.rs`, `floats.rs`, `shown.rs`, `summary.rs`, `syntax.rs` | `dageist-editor` for source grammar, output words, authored bounds and round trips. The finite-number constructor check in `floats.rs` also holds the shared validator to the same refusal. |
| `dtypes.rs` | `dageist-engine-contract` for accepted and rejected spellings, listed order, canonical time zones, representation and nesting bounds. The native dtype construction control `a_polars_dtype_of_lists_nests_up_to_the_same_limit` exercises the adapter's checked conversion as well. |
| `edits/{arguments,chains,groups,refusals,round_trip,steps,values}.rs` | `dageist-editor` for edits, revision-safe failures, grouping/default argument changes, and round trips. The grouping round trip uses entry kind for the same census. In `steps.rs`, keep the executed missing-table and unfinished-step reports in `dageist-polars-fuzz` and the assertions of authored initial settings in the editor. |
| `defaults.rs`, `holes.rs`, `groupings.rs` | `dageist-editor` for authored defaults, read/write and position rules, holes and walk facts. The harness keeps `a_step_report_carries_the_default_locations_whether_or_not_the_step_ran`, the two report/no-rows hole checks, and the five grouping tests from `a_group_by_that_ends_in_one_finishing_call_is_a_step_that_gives_a_table` through `a_step_that_groups_runs_before_the_steps_after_it_and_gives_them_its_table`. |
| `counted.rs`, `join_keys.rs`, `temporals_walked.rs`, `walk.rs` | `dageist-editor` for count/shape, names and paths, unknown and refused states, contexts and locations, using neutral schemas and bindings. The harness keeps `counted.rs`'s `is_in_given_a_taken_array_is_refused_by_a_window_and_given_an_array_is_not` oracle. In `walk.rs` it keeps the direct Polars controls for an integer literal without an explicit dtype as a predicate, condition dtype and connected list length, and the running-report tests `the_report_gives_each_expression_its_context_and_what_each_method_follows` and `an_expression_after_a_refused_one_is_walked_all_the_same`. The 30 join-key Polars plans already live in the harness's grid. |
| `inputs.rs`, `omitted.rs`, `nulls.rs` | `dageist-editor` for input name/origin/shape, no inputs, omission refusal locations, and the nulls tests for unknown dtypes, counts, the exact replacement path and the cast location. The harness keeps `inputs.rs`'s table-schema error and rendered value/list descriptions, the valid executed report for the identical-branch condition in `nulls.rs`, and the actual Int32 cast result schema. `dageist-catalog` owns the declaration and ordering census in `omitted.rs`. Polars null one-offs already live in the grids. |
| `lists.rs` | `dageist-catalog` for the 40-entry census. `dageist-editor` for walked classes and array widths. The harness keeps all direct Polars comparisons and no-panic sweeps, including the cases of two nested receiver or argument levels, the exact refusal location and wording in `a_refused_method_of_lists_is_reported_at_its_location_with_the_words_of_the_walk`, and the checks that execution never reaches a refused call. |
| `counts.rs`, `documents.rs`, `preview.rs` | `dageist-polars-fuzz`. Keep document runs, previews, counted rows, results, failures and skipped steps through the engine interface. Their expected values read the timing corpus in `dageist-test-support`, whose hand-computed dates, checked-in Parquet data and step document are shared with the adapter's, the editor's and the host's tests. |
| `dates.rs`, `frames.rs`, `membership.rs`, `temporals.rs`, `order.rs`, `patterns.rs`, `pivot_groups.rs`, `statistics.rs`, `strings.rs` | `dageist-polars-fuzz` for report and row tests of the document with the real adapter. Keep the standalone walk checks from `dates.rs` for time zone compatibility, from `frames.rs` for the refused `drop_nans` column, from `order.rs` for shape and count location, and from `statistics.rs` for aggregate/running shapes in `dageist-editor`. Keep membership warning controls, actual string and pivot rows, and standalone native value controls in the harness. |
| `not_run.rs`, `ranges.rs`, `refusals.rs`, `structs.rs`, `literals_without_dtype.rs` | `dageist-polars-fuzz`. Keep paired walk, plan, row and refusal assertions together, including the raw Polars calls in the tests that have them. Preserve the empty/populated struct report fixtures, refusal positions and named rules, and the existing distinction between a known refusal, an unknown result and a skipped execution. The editor's own Polars-free `tests/document/ranges.rs` holds what the walk asks of the engine for a range or a repeat, with a fake that records each request. |

The adapter owns `crates/dageist-polars/tests/{allocator,frames,sample_generation,sample_window,startup,stored_table}.rs` and the helpers they share with other packages' tests in `dageist-test-support`, along with `examples/measure.rs`. The block text and startup entry tests, which share native fixtures with the editor's previews and documents, are in the harness's `tests/adapter_clients/`. The allocator check covers every executable linked against Polars, including the host/core tests that choose the in-process adapter. [Current adapter tests](../crates/dageist-polars/tests/), [table timing example](../crates/dageist-polars/examples/measure.rs)

The entire engine fuzz package moves to `crates/dageist-polars/fuzz/`. Its `tests/ask.rs` stays with the raw oracle and `tests/framework/main.rs` stays with the adapter-facing case and axis checks. The `grids/` target carries `main.rs` and `{group,join_keys,kernels,lists,literal,literal_dtype_claims,literals_without_dtype,membership,null_legacy,nulls,ranges,taken}.rs`. The `allowed_fuzz/` target carries `main.rs` and `{asked,campaign,case,counts,frames,generate,limits,literal,masks,observe,predict,probe,reduce,structs,target,timeout,watchdog}.rs` with `descriptor.toml`, `probes/`, `regressions/` and the fixed campaign seed. Keep these as the owners of Known scopes, retained cases, reduction and watchdog evidence. The notation target at `crates/dageist-syntax/tests/notation_fuzz/` and the framework's own `crates/dageist-fuzz/tests/` stay with their existing packages. [Oracle and grids](../crates/dageist-polars/fuzz/tests/), [notation target](../crates/dageist-syntax/tests/notation_fuzz/), [framework tests](../crates/dageist-fuzz/tests/)

#### Core, host, text and tooling tests

| Original sources | Destination |
| --- | --- |
| Root `tests/{session,sample}.rs` and `tests/corpus/` | The core keeps graph and workspace behavior, revision and layout checks, the orders sample's graph integration and expected totals. Tests that work the graph out or inspect its outputs receive an adapter through the interface. Import the checked-in corpus and sample fixtures through the same table source paths. |
| `crates/dageist-tauri/src/{document/tests,graph/tests,node/tests,offers/tests,bridge/tests}.rs` | Tauri keeps command, bridge and serialized report checks, including refused/restarted engine state, limits, previews and rows. Tests needing engine answers use the interface. The HTTP parser and local transport tests remain at the host. |
| `crates/dageist-tauri/src/{catalogue,failure,report/census/tests,corpus/tests,sample_table}.rs` | Tauri keeps the catalogue and variant census, corpus generation and its Polars-style text round trips, plus every command and open-table check in `sample_table.rs` and the error kinds in `failure.rs`. Keep its sample creation, same-sample reuse and concurrent opening assertions, window/stored-block offsets and Arrow headers, figures and columns, command limits, error kinds and snapshots. The adapter suites exercise storage, window and block behavior through their own interfaces. Keep `corpus/{arguments,chains,documents,facts,grid,parameters,reach,refused,source,steps}.rs`, `catalogue/fixtures.rs` and `report/fixtures.rs` with their generating host tests. The host continues to own the checked-in UI fixtures and the decoder tests stay in `ui/packages/host/`. |
| `crates/dageist-tauri/src/bridge/tests.rs::serve_edit_latency`, `crates/dageist-tauri/tests/measure_edits.py`, `crates/dageist-tauri/tests/corpus/edit-latency.json` and the timing corpus in `crates/dageist-test-support/corpus/timing` | Tauri owns the existing measurement route and test driver. Run the same fixtures and exact reply checks for the in-process host and the worker-backed host. Record call and rebuild timings alongside the edit timings. |
| `crates/dageist-text/src/names.rs`, `crates/dageist-text/tests/{groups,text}.rs` | `dageist-text` keeps name, syntax, span and authored round-trip checks using neutral types. Move `text.rs::a_step_read_from_text_runs_and_reports_as_the_same_step_made_in_the_editor` and its table fixture to `dageist-polars-fuzz`, where both documents run through the same interface and retain their report, row and previous-order assertions. |
| `api/generator/src/{lib,release,python}.rs` and `api/generator/python/inventory.py` | The standalone generator keeps its tests and fixtures. They cover package discovery and public API inventories, the pinned build and features, and the Python inventory. The builder census belongs to the adapter. The Python Polars execution comparison introduced by #272 belongs to the harness. |

Tests for frames, client state and transport belong to `dageist-engine-client` and use controlled non-Polars workers for process failures and deadline/restart scenarios. Protocol and data shape checks belong to the contract. The host checks the user-visible state when an engine stops, and the real worker is exercised in an integration suite with the adapter. Across the move, preserve the original suites' acceptance direction, exact oracle depth, fixed seed, per-grid counts, measured table bytes and generated host fixture bytes. Each package must pass its owning checks. [Host test and fixture commands](how-to.md#refresh-the-catalogue-snapshot), [API and release checks](how-to.md#check-the-api-tool), [measurement method](#measuring-the-boundary)

The worker uses the native engine to read connected columns, parse scalar
parameters and describe inputs. It pins referenced frames and connected
columns when it admits an input description, so release can proceed even
while an earlier reply is being written. Descriptions follow binding-name
order and keep each binding's origin and role. The client checks that
correspondence before returning a description to its caller.

For table reads, the worker opens keyed windows and stored Parquet tables
through the same native methods as the in-process engine. Each open returns
a lease for that table kind. Metadata keeps the native row count and column
order, display dtypes and whether each column is numeric. The client retains
the table until its metadata request settles, and the worker pins it at
admission.

The worker also returns the native Arrow IPC block from either table kind.
The direct reply carries its dimensions, byte length and build duration.
The writer streams the bytes in consecutive chunks, and the client returns
the block when the whole stream has arrived within the request's deadline.
Each binary frame is at most 1 MiB. The client checks the declared length
and reserves space as it receives validated bytes.
A keyed window's explicit projection has a fixed width. Stored Parquet
uses the output width that Polars reports for the projection.

Direct and worker sample generation take the same exclusive sibling file
lock for a destination. With the lock held, the writer clears its stale
staging directory, builds the new sample and publishes the completed files.
A request can give up waiting for the lock or stop before publication.
An explicit generation replaces the destination. The caller coordinates
when to replace a sample its readers can still reach.

### Measuring the boundary

Use the same [edit driver](../crates/dageist-tauri/tests/measure_edits.py)
against the in-process reference and the worker-backed host. Build the
host test executable in the `measure` profile with
`cargo test --offline --locked --profile measure -p dageist-tauri --bin dageist --no-run`,
then pass its executable path to the driver's `--binary` option and use
`--worker` to compare against the chosen worker executable. Build the
embedded view beforehand. The ignored test starts the ordinary bridge
handler on a loopback port with a disposable workspace. The driver owns
the workspace and server and closes them after the run.

The [workload recipe](../crates/dageist-tauri/tests/corpus/edit-latency.json)
uses the checked-in orders workspace and a deterministic chain of ten
transforms with five steps each. Open and prepare each workspace, prove
the chain's connections, and read the edit revisions before timing. Toggle
the same parameter values through the normal edit route. Require the
accepted reply to carry the next revision, the same step identifiers, the
requested parameter value and a complete run report. Measure through the
complete response. Run ten warmups and a hundred measured edits per
workload and report the median, 95th percentile and maximum separately.

Count calls in a separate build with temporary instrumentation. Start at
an accepted edit request and emit a summary at its end. Count entries to
the session graph walk, expression and step builds, schema and expression
resolution, and working-window, step and pivot collection. Keep the
Polars-backed literal, pattern, duration, timezone and range questions
separate. Record zero counts and distinguish the counted request from the
driver's setup edits. Use an uninstrumented build for elapsed times.

For rebuilds, warm the ordinary host build and the document-test build in
the development profile. Dirty the same editor source for each
incremental rebuild. Record the editor library's compiler time, the
final executable's compiler time and its native linker time separately.
Record the whole command's elapsed time as well. Instrument the compiler
and linker invocations and keep that instrumentation outside shipped
binaries. Repeat after the editor and adapter separate to show which units
rebuilt and which linked Polars.

Keep the measured values on the tracking issue. Run the same workload,
profile and response checks against both implementations. Set the edit
budget from the observed distributions and count the calls across the
process boundary as well as the calls made inside the worker.

### Implementation checkpoints

These checkpoints record the order and verification of the engine split.

1. **#263.** Separate entry data from builders inside the current package. Move editor position checks and argument validation onto entry data, and add the builder census.
2. **#264 A.** Introduce neutral schemas, dtypes and scalars, preserve the authored dtype grammar, and add local timezone validation with its Polars grid. Convert the types used by the walk, reading, writing and edits.
3. **#264 B.** Put the pure questions behind neutral inputs, outputs and errors in the in-process implementation. Hold each probe and error boundary to the old Polars behavior.
4. **#265 A.** Inject the synchronous engine interface and route the pure questions through it. Keep the in-process implementation and carry the request context through the calls.
5. **#265 B.** Switch schema and table operations, previews, blocks and whole-document execution to the interface. Split input descriptions from engine handles, and move the core and host to the new calls.
6. **#266 A.** Extract the contract and catalogue with their model and metadata tests. Update dependency paths, API inventories, attribution and release checks.
7. **#266 B.** Extract the editor and adapter, remove the old package and editor conversions, and move the harness and the table timing example. Check that the normal catalogue, contract, editor and text dependency trees are Polars-free and that an editor source edit leaves the adapter and Polars fresh. #267 completes the move of tests and removes the remaining Polars dev dependencies from the application-side libraries.

Model, timezone parsing and wire-value tests belong to the contract. Catalogue tests own metadata, argument errors and table parsing and coverage. Editor tests own document, edit and walk behavior that uses Dageist schemas and values. Adapter tests own builder behavior, query probes, allocator and startup checks, scans, stored tables, samples and blocks. The harness keeps the independent Polars comparisons, measured table verification and campaigns. Core and host integration tests receive the adapter through the interface. Each checkpoint compares the existing grid tallies, measured table bytes and generated host fixtures, runs the touched suites, and records any intentional failure-mode changes. [Current catalogue tests](../crates/dageist-polars/src/catalog/tests/), [engine grids](../crates/dageist-polars/fuzz/tests/grids/), [API audits](how-to.md#check-the-public-api-audits)

The dependency check uses `cargo tree --offline --locked -e normal,dev`
for the catalogue, contract, editor, text and engine client. Those package
graphs exclude Polars. The default host build leaves Polars and its
allocator in the separate worker. The release host with `embedded-polars`
links both and starts the worker in a child process. The browser bridge
and Tauri use the same client.
