# Refresh The Tables Of Allowed Combinations

The files `counts.txt`, `dtypes.txt`, `contexts.txt` and `options.txt` in
[api/catalogue/](../../../../api/catalogue/dtypes.txt) hold what Polars does
with every combination of the catalogue, as
[the explanation](../../../../docs/explanation.md#which-combinations-polars-allows)
describes. The `tables` target makes them again. A failed comparison names the
changed file and some of the lines that differ. The generator is in
`crates/dageist-polars/fuzz/tests/tables/`.

```sh
cargo test --offline --locked -p dageist-polars-fuzz --test tables
```

The tables hold measurements made in the profile `measure`. This profile builds
Polars as its release does: optimised and without debug assertions or overflow
checks. Thus the tables show what Polars does in the application.
[The explanation](../../../../docs/explanation.md#how-dageist-is-built) gives
the reasons for this choice.

Today a debug build measures the same tables and checks them with the engine's
tests. It refuses to write them. To write the tables again, run the test in the
profile `measure` with `DAGEIST_REFRESH_TABLES` set, as the first command shows.
The refresh takes between a few and twenty seconds. Then run the second command.
This command builds and runs the tests again, so that the engine embeds the new
files:

```sh
DAGEIST_REFRESH_TABLES=1 cargo test --offline --locked --profile measure -p dageist-polars-fuzz --test tables allowed::tests::artifacts
cargo test --offline --locked -p dageist-polars-fuzz --test tables
```

If a debug build measures a table differently from `measure`, the engine's
tests fail there. Only a debug build of Polars makes such a difference. It is a
candidate to report to Polars, and not a fact for the tables.

Never edit the files by hand. Read the diff. Explain each changed line from its
source. A line that was allowed and is now refused shows a change of what the
editor may offer. If the stage of a refusal moves from `schema` to `rows`, the
line shows the same kind of change. A changed reason with the same outcome is a
rewording by Polars.

Each context has a line for an expression that continues and another for one
that ends. A refresh shows the two separately. If a line that continues is now
allowed, the entry may stand where it was refused. If a line that ends is
refused, the entry may not end an expression there.

The header of each file names the tag of the Python Polars release that
`vendor/polars` is at, as `git describe` gives it there. It also names the
commit of that release and the counts of allowed and refused combinations by
stage. A refresh is reviewed together with the change that caused it.

A named rule is a variant of `Rule` in
`crates/dageist-engine-contract/src/refusal.rs`. Its statement and its checks
are in `crates/dageist-catalog/src/allowed/rules.rs`. Each new rule changes the
`rules` column of the context table. Refresh the tables together with it.

Some rules of how an expression ends are about a dtype. In `forbids_end`, such
a rule also says what it does with a result whose dtype is not known. It does
not refuse that result. Then `offer` reports that it is not known whether the
expression may end.

Some rules are about a whole expression or about all the keys of a join, such
as `key-is-elementwise` and `join-key-names-are-not-repeated`. The walk in
`crates/dageist-editor/src/document/walk.rs` finds what the expression holds
and asks each of these rules.
