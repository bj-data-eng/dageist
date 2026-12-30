# Move Polars To A New Release

`vendor/polars` holds the Polars source at the commit of one Python Polars
release tag, such as `py-2.2.0`. Python Polars and the Rust crates of Polars
have separate releases, from different commits. For this reason, a `py-*` tag
is the only source that matches a Python release. To move to another release,
fetch its tag into the submodule. Then check out the tag. The option
`--depth 1` keeps the submodule without history:

```sh
git -C vendor/polars fetch --depth 1 origin tag <new tag>
git -C vendor/polars checkout --detach <new tag>
git add vendor/polars
```

`git submodule status` now shows the new commit with the tag beside it.
`git diff --cached --submodule=short` shows the previous commit. Then make the
build agree with the new release:

1. Set the toolchain in [rust-toolchain.toml](../../../../rust-toolchain.toml)
   and the `RUSTDOC_TOOLCHAIN` of the generator to the one in
   `vendor/polars/rust-toolchain.toml`.
2. Copy the `hashbrown` and `tikv-jemalloc-sys` entries of `[patch.crates-io]`
   in `vendor/polars/Cargo.toml` into the root manifest. Also add each new
   patch of a crate that dageist builds.
3. Set the features of the `polars` crate in
   [crates/dageist-polars/Cargo.toml](../../../../crates/dageist-polars/Cargo.toml)
   to those of the release. Run this command to list the features with which
   the release builds the crate:

   ```sh
   cd vendor/polars
   cargo tree --offline --locked -p polars-runtime-32 -e normal --prefix none --format '{p}|{f}' | grep '^polars v'
   cd ../..
   ```

4. Run the [release check](check-against-the-release.md). It names every
   remaining difference. If a package has a version other than the release's,
   move it with
   `cargo update --offline -p <name>@<version> --precise <release version>`.
   The Python binding turns on some features in Polars crates directly. Add
   each such feature to the dependency of the engine on its crate. The
   exception is a feature that only connects Polars to Python.
5. Check the start-up of the engine against the new release. Read
   `vendor/polars/crates/polars-python/src/on_startup.rs` beside the
   [start-up module](../../../../crates/dageist-polars/src/startup.rs) of the
   engine. That module lists the parts of the start-up of the release that it
   does and that it leaves out, each with its reason.

   If the release adds a part that does more than connect Polars to Python, do
   it in the module. Keep the order of the release. Add a test for that part in
   [startup.rs](../../../../crates/dageist-polars/tests/startup.rs).

   If the release changes, moves or removes a part, make the same change in the
   module. Make sure that the module still gives a reason for each part that it
   leaves out. This applies to the parts that only connect Polars to Python,
   and to the two other parts.
6. Build the engine. Run its tests. Then
   [refresh the Polars audits](public-api-audits.md#refresh-the-audits-after-a-change).
7. [Refresh the tables of allowed combinations](../../dageist-catalogue/references/refresh-the-tables.md).
   Then review them. Polars decides what each combination does. For this
   reason, a new release can allow what the old one refused, and refuse what
   it allowed. Explain each outcome that changed. For each named rule, say
   whether it still holds what Polars does not hold.
8. [Refresh the step report snapshots](../../../../docs/reference/host-snapshots.md#refresh-a-snapshot).
   Then review them. They hold Polars' own error messages, which a new release
   can write differently. They also hold the verdicts of the tables on the
   steps of the sample.
9. An engine test holds each parameter that the release renamed, moved or made
   keyword-only to the refreshed `api/polars/python.txt`. The keyword-only and
   starred marks of the catalogue are those of Python's signature.
10. Check the settings of the engine against the release. Read
    `vendor/polars/crates/polars-config/src/lib.rs` for the variables that set
    the threads, the memory stop and the spill budget. In that file, also find
    their units and the way that Polars parses them. Read
    `vendor/polars/crates/polars-ooc/src/global_alloc.rs` for the words that
    the allocator writes when it ends the process. The
    [launch environment](../../../../crates/dageist-engine-contract/src/polars/environment.rs)
    names the variables and recognises the words. The adapter's
    [engine settings test](../../../../crates/dageist-polars/tests/engine_settings.rs) and
    [memory stop test](../../../../crates/dageist-polars/tests/worker_memory.rs)
    hold both to the release.

After the move, [follow the bugs of Polars](prepare-a-polars-issue.md#follow-a-bug)
that the new release fixes.

Set the release and the version of its crates in the paragraph on Polars in
[NOTICE.md](../../../../NOTICE.md). Name the tag in the commit message of this
change.

To make sure that the pinned commit is the release's, compare it with the tag
on the Polars repository:

```sh
git submodule status vendor/polars
git -C vendor/polars ls-remote --tags origin <new tag>
```

The two commits are the same. In a fresh clone, the tags stay on the Polars
repository. For this reason, `git submodule status` in that clone shows the
commit without its tag.
