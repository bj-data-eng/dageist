# dageist

dageist is a desktop application for dataframe pipelines. You build a pipeline
as a graph of nodes on a canvas. The engine of dageist runs the steps of each
transform with Polars.

## What dageist Does

- It opens on a sample workspace with orders, products and customers.
- It shows the graph of a workspace on a canvas. Sources, transforms, outputs
  and parameters nodes are boxes, and each reference is a wire.
- It changes the graph through edits on the canvas. dageist checks each edit
  and saves it as a commit in the git repository of the workspace.
- It reads Parquet and CSV files as sources.
- It edits the steps of a transform in the step editor. The engine shows the
  columns, dtypes, refusals and rows of each step.
- It shows a generated sample table of about two million rows.

The [user guide](docs/user-guide.md#current-limitations) lists the limitations
of the application.

## Open dageist

Before you start, do the procedures in
[Prerequisites](docs/user-guide.md#prerequisites) and
[Prepare A Checkout](docs/user-guide.md#prepare-a-checkout). Then run these
commands from the root folder of the checkout.

1. Build the view.

   ```sh
   npm --prefix ui run build
   ```

2. Build the engine worker.

   ```sh
   cargo build --offline --locked --profile measure -p dageist-polars --bin dageist-polars-engine
   ```

3. Open the application.

   ```sh
   cargo run --offline --locked -p dageist-tauri
   ```

The window opens on the `Graph` page with the sample workspace. To stop the
application, close the window.

## Documentation

| Document | Contents |
| --- | --- |
| [User guide](docs/user-guide.md) | How to prepare a checkout, open the application and use its parts. |
| [Catalogue](docs/reference/catalogue.md) | Each Polars operation that dageist offers, by family, with its parameters, the dtypes it takes and its words. |
| [Packages](docs/reference/packages.md) | The Cargo packages of the workspace and the npm packages of the view, with the dependencies between them. |
| [Grids](docs/reference/grids.md) | Each grid that holds the engine to Polars, the file that builds it, and whether the engine worker also judges it. |
| [Host snapshots](docs/reference/host-snapshots.md) | The snapshot tests of the host, the fixture files they write and their refresh commands. |

A test or a tool writes each page under `docs/reference/` from the source. Do not edit these pages.

## License And Attribution

dageist has the [MIT License](LICENSE).
[Dependency attribution](NOTICE.md) lists the direct dependencies, the adapted
source code and the typefaces of dageist, with their licenses.
