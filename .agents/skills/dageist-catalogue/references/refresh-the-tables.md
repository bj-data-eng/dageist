# Refresh The Tables Of Allowed Combinations

The files `counts.txt`, `dtypes.txt`, `contexts.txt` and `options.txt` in
[api/catalogue/](../../../../api/catalogue/dtypes.txt) hold what Polars does with every
combination of the catalogue, as
[the explanation](../../../../docs/explanation.md#which-combinations-polars-allows) describes.
The `tables` target makes them again. A comparison failure names the changed
file and some of the differing lines. The generator lives under
`crates/dageist-polars/fuzz/tests/tables/`.

```sh
cargo test --offline --locked -p dageist-polars-fuzz --test tables
```

The tables are measured in the profile `measure`, which builds Polars as its release does,
optimised and without debug assertions or overflow checks, so they are what Polars does in the
application ([the explanation](../../../../docs/explanation.md#how-dageist-is-built) says why). A debug build
measures the same tables today and checks them with the engine's tests, and refuses to write them.
To write them again, which takes a few seconds to twenty, run the test with the variable set in
that profile, then build and test again so that the engine embeds the new files:

```sh
DAGEIST_REFRESH_TABLES=1 cargo test --offline --locked --profile measure -p dageist-polars-fuzz --test tables allowed::tests::artifacts
cargo test --offline --locked -p dageist-polars-fuzz --test tables
```

A table that a debug build measures otherwise than `measure` fails the engine's tests there: that
is a difference only a debug build of Polars makes, a candidate to report to Polars and not a fact
for the tables.

Never edit the files by hand. Read the diff and explain each changed line from
its source: a line that was allowed and is refused, or was refused at the
schema and now only at the rows, is a change of what the editor may offer; a
changed reason with the same outcome is Polars rewording. Each context has a
line for the expression that continues and one for the expression that ends, and a
refresh shows them apart: a line that continues and is now allowed is an entry
that may stand where it was refused, and one that ends and is refused is an
entry that may not end an expression there. The header of each file names the tag
of the Python Polars release that `vendor/polars` is at, as `git describe`
gives it there, and its commit, and the counts of allowed and refused
combinations by stage. A refresh is reviewed with the change that caused it.

A named rule is a variant of `Rule` in `crates/dageist-engine-contract/src/refusal.rs`, with its
words and its checks in `crates/dageist-catalog/src/allowed/rules.rs`. Adding one
changes the `rules` column of the context table, so refresh the tables with it.
A rule of how an expression ends, which is about a dtype, also says in
`forbids_end` what it makes of a result whose dtype is not known: it does
not refuse it, and `offer` then reports that whether the expression may end is not
known. A rule about a whole expression, or about the keys of a whole join, such as
`key-is-elementwise` and `join-key-names-are-not-repeated`, is asked by
the walk in `crates/dageist-editor/src/document/walk.rs`, which finds what the
expression holds.
