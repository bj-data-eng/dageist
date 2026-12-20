# Move Polars To A New Release

`vendor/polars` holds the Polars source at the commit of one Python Polars
release tag, such as `py-2.2.0`. Python Polars and Polars' Rust crates are
released separately and from different commits, so a `py-*` tag is the only
source that matches a Python release. To move to another release, fetch its
tag into the submodule and check it out; `--depth 1` keeps the submodule
without history:

```sh
git -C vendor/polars fetch --depth 1 origin tag py-2.2.0
git -C vendor/polars checkout --detach py-2.2.0
git add vendor/polars
```

`git submodule status` then shows the new commit with the tag beside it, and
`git diff --cached --submodule=short` the commit it replaces. Then bring the
build into line with the new release:

1. Set the toolchain in [rust-toolchain.toml](../../../../rust-toolchain.toml) and the
   generator's `RUSTDOC_TOOLCHAIN` to the one in
   `vendor/polars/rust-toolchain.toml`.
2. Copy the `hashbrown` and `tikv-jemalloc-sys` entries of `[patch.crates-io]`
   in `vendor/polars/Cargo.toml` into the root manifest, and add any new patch
   of a crate dageist builds.
3. List the features the release builds the `polars` crate with, and set them
   in [crates/dageist-polars/Cargo.toml](../../../../crates/dageist-polars/Cargo.toml):

   ```sh
   cd vendor/polars
   cargo tree --offline --locked -p polars-runtime-32 -e normal --prefix none --format '{p}|{f}' | grep '^polars v'
   cd ../..
   ```

4. Run the [release check](check-against-the-release.md). It
   names every remaining difference. A package at another version than the
   release's is moved with
   `cargo update --offline -p <name>@<version> --precise <release version>`.
   A feature the Python binding turns on in a Polars crate directly is added
   to the engine's dependency on that crate, unless it only connects Polars to
   Python.
5. Check the engine's start-up against the new release. Read
   `vendor/polars/crates/polars-python/src/on_startup.rs` beside the engine's
   [start-up module](../../../../crates/dageist-polars/src/startup.rs), which lists what it
   does of the release's start-up and what it leaves out, each with its reason.
   A part the release added that does not only connect Polars to Python is done
   in the module, in the release's order, with a test in
   [startup.rs](../../../../crates/dageist-polars/tests/startup.rs); a part the release
   changed, moved or removed is changed the same way; and each part left out
   still has a reason in the module, whether it only connects Polars to Python
   or is one of the two that do not.
6. Build and test the engine, and [refresh the Polars audits](../../../../docs/how-to.md#refresh-the-audits-after-a-change).
7. [Refresh the tables of allowed combinations](../../dageist-catalogue/references/refresh-the-tables.md)
   and review them: Polars decides what each combination does, so a new release
   can allow what was refused and refuse what was allowed. Explain each changed
   outcome, and say whether each named rule still holds what Polars does not.
8. [Refresh the step report snapshots](../../../../docs/how-to.md#refresh-the-step-report-snapshots) and
   review them: they hold Polars' own error messages, which a new release can
   word differently, and the tables' verdicts on the steps of the sample.
9. A parameter the release renamed, moved or made keyword-only is held to the
   refreshed `api/polars/python.txt` by an engine test: the catalogue's
   keyword-only and starred marks are those of Python's signature.
10. Check the engine's settings against the release. Read
    `vendor/polars/crates/polars-config/src/lib.rs` for the variables that set
    the threads, the memory stop and the spill budget, their units and how
    they are parsed, and `vendor/polars/crates/polars-ooc/src/global_alloc.rs`
    for the words the allocator writes when it ends the process. The
    [launch environment](../../../../crates/dageist-engine-contract/src/polars/environment.rs)
    names the variables and recognises the words; the adapter's
    [engine settings test](../../../../crates/dageist-polars/tests/engine_settings.rs)
    and [memory stop test](../../../../crates/dageist-polars/tests/worker_memory.rs)
    hold both to the release.

Update the tag and commit in the [reference](../../../../docs/reference.md#vendored-sources),
and name the tag in the commit message.

To confirm that the pinned commit is the release's, compare it with the tag
on the Polars repository:

```sh
git submodule status vendor/polars
git -C vendor/polars ls-remote --tags origin py-2.2.0
```

The two commits are the same. A fresh clone fetches no Polars tags, so there
`git submodule status` shows the commit without its tag.
