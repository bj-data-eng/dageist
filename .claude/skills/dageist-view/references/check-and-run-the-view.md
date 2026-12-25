# Check And Run The View

[The command inventory](../../../../AGENTS.md#command-inventory) lists the view checks. This
reference says what each check reports, and how to run the view in a browser and in the
application window. The scripts are in [`ui/package.json`](../../../../ui/package.json).

## The Checks

All five checks must exit successfully.

| Script | What it adds to the account of the repository guide |
| --- | --- |
| `check` | It type-checks each package and the configurations of Vite and Vitest. It writes no file. |
| `lint` | It prints nothing when it finds no problem. |
| `format:check` | It changes no file. |
| `build` | It leaves `index.html` and an `assets/` folder with the script and the stylesheet in `ui/dist/`. |
| `test` | It runs Vitest once. |

[`vitest.config.ts`](../../../../ui/vitest.config.ts) names the test files of every package and the
shell, and it gives the reason that only data layers have tests. Each decoder reads the snapshots
that the host writes.
[The host snapshots page](../../../../docs/reference/host-snapshots.md#refresh-a-snapshot) says how
to refresh a snapshot.

To run the tests of one file, name the file after `--`, as in
`npm --prefix ui run test -- decode-run`.

## Add A Development Dependency

Run this command:

```sh
npm --prefix ui install --save-dev --save-exact --legacy-peer-deps <package>
```

Npm 10 stops without the flag `--legacy-peer-deps`. It reports `Cannot read properties of null
(reading 'edgesOut')` while it resolves the optional peers of Vitest. The lock file that the flag
writes passes `npm ci`.

## Work In A Browser

A view in a plain browser reaches the real engine through the bridge. The bridge is a subcommand of
the `dageist` binary. It serves the commands of the host over local HTTP. The host embeds `ui/dist/`
when it compiles. A fresh checkout therefore builds the binary only after the view is built once.

To prepare a checkout, fill `vendor/polars` as
[the Polars skill](../../dageist-polars/SKILL.md#get-the-source-in-a-worktree) says. Then restore
`ui/node_modules/` with `npm --prefix ui ci --offline`, which
[the command inventory](../../../../AGENTS.md#command-inventory) lists. If the caches of Cargo and
npm are empty, run `cargo fetch --locked` and `npm --prefix ui ci` instead. To build the view and
the worker, run the commands of
[the development build](../../dageist-host/references/build-and-launch.md#build-for-development).

1. Start the bridge in one terminal. It builds the binary if the binary is missing.

   ```sh
   cargo run --offline --locked -p dageist-tauri -- bridge
   ```

2. Start the development server of Vite in another terminal.

   ```sh
   npm --prefix ui run dev
   ```

3. Open `http://localhost:5173`.

The bridge prints `dageist bridge listening on http://127.0.0.1:7878` when it is ready. The
development server forwards the requests of the page under `/bridge` to the bridge. When the bridge
answers, the status at the foot of the side panel shows the name and the version of the core. The
page then shows what the application shows. The page updates as files under `ui/` change, with no
build of the application.

If the bridge is not running, the page says so and shows the command of step 1. Start the bridge and
reload the page. The bridge holds the open table for as long as it runs. A restart of the bridge
closes the table that the page had open.

To use another port, give both sides the same port:

```sh
cargo run --offline --locked -p dageist-tauri -- bridge --port 7000
DAGEIST_BRIDGE_PORT=7000 npm --prefix ui run dev
```

The browser opens the step editor as a second tab where the application opens a window.
[The command reference of the host skill](../../dageist-host/references/change-a-command.md) says how the tabs exchange
messages. Stop the bridge and the development server with Ctrl+C.

The bridge listens on `127.0.0.1`. It serves a page that reaches it through that address or through
`localhost`. The module comment of
[`bridge.rs`](../../../../crates/dageist-tauri/src/bridge.rs) gives the reason. Run the bridge with
`cargo run`, which builds a debug binary. A release build without the feature `embedded-polars` has
no console on Windows, because [`main.rs`](../../../../crates/dageist-tauri/src/main.rs) sets
`windows_subsystem = "windows"` for it.

## Open The Gallery

The bridge can serve the files of another workspace in place of the sample. It copies the folder
into a temporary folder and serves the copy. The files in the repository therefore stay as they
are, and each start of the bridge begins from them again.

1. Stop a bridge that uses the same port.
2. Start the bridge on the folder of the gallery.

   ```sh
   cargo run --offline --locked -p dageist-tauri -- bridge --from samples/gallery
   ```

3. Start the development server, and open `http://localhost:5173/#gallery`.

The group of an example is the part of its name before the first colon and space, as in
`Windows: two keys`. To change the examples:

1. Edit an example on the page, or add a transform in the graph.
2. Copy each folder in `nodes/` that you changed from the temporary folder to
   `samples/gallery/nodes/`. The bridge names the temporary folder when it starts. A new connected
   value also changes the folder of its node. For a new transform, copy `layout.json` too.
3. Refresh the snapshot `gallery.json` as
   [the page of host snapshots](../../../../docs/reference/host-snapshots.md) says.
4. Run `npm --prefix ui run test`.

## Work In The Application Window

Some parts exist in the application window. These are the title bar, the position of the window
controls and the browser keys that the window turns off. See them in the window.

A debug build can load the view from the development server instead of from `ui/dist`. The window
then updates as files under `ui/` change, as the browser does. Start the development server. Then
build and open the window with a development address for this build only. This command leaves
`tauri.conf.json` unchanged:

```sh
npm --prefix ui run dev
TAURI_CONFIG='{"build":{"devUrl":"http://localhost:5173"}}' cargo run --offline --locked -p dageist-tauri
```

The window needs no bridge, because it reaches the host through Tauri. A change to the window
settings in `tauri.conf.json` or to the permissions in `capabilities/` takes effect when the window
is built and opened again.

If the page fails its first load, the window stays blank. A missing file that the page imports is
one cause. A later change does not bring the page back. Quit the window and open it again.

## Format The View

If `format:check` reports a file, let the formatter rewrite it:

```sh
npm --prefix ui run format
```

The formatter owns all layout in `ui/`, including the JSON, CSS and HTML files. Do not adjust its
output by hand. Run `format:check` again to confirm that its report is empty.

## Suppress A Lint Finding

Fix the code when the linter reports a problem. If a finding is a deliberate exception, suppress that
rule on that line and give the reason after `--`:

```ts
// oxlint-disable-next-line typescript/no-non-null-assertion -- the menu opens after the click handler sets `selection`
const node = selection!;
```

Keep the suppression to one line. The one file-level suppression in
[`TableGrid.tsx`](../../../../ui/packages/table/src/TableGrid.tsx) has a comment that gives its
reason. Do not relax [`.oxlintrc.json`](../../../../ui/.oxlintrc.json) to clear one finding.
