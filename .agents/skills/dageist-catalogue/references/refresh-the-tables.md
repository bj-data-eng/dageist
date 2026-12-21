# Refresh The Tables Of Allowed Combinations

The files `counts.txt`, `dtypes.txt`, `contexts.txt` and `options.txt` in
[api/catalogue/](../../../../api/catalogue/dtypes.txt) hold what Polars does with every combination
of the catalogue. [The tables](the-tables.md) tells what each file holds, and [counts of
values](counts-of-values.md) tells where each fact about `counts.txt` lives. The `tables` target makes
the files again. A failed comparison names the changed file and some of the lines that differ. The
generator is in `crates/dageist-polars/fuzz/tests/tables/`.

```sh
cargo test --offline --locked -p dageist-polars-fuzz --test tables
```

The tables hold measurements made in the profile `measure`.
The [build profiles reference](../../dageist-polars/references/build-profiles.md#the-profile-measure)
gives the reason.

A debug build makes the same tables and compares them with the committed files. It refuses to
write them. To write the tables again, run the test in the profile `measure` with
`DAGEIST_REFRESH_TABLES` set, as the first command shows. Then run the second command. This
command builds and runs the tests again, so that the engine embeds the new files:

```sh
DAGEIST_REFRESH_TABLES=1 cargo test --offline --locked --profile measure -p dageist-polars-fuzz --test tables allowed::tests::artifacts
cargo test --offline --locked -p dageist-polars-fuzz --test tables
```

If a debug build measures a table differently from `measure`, the tests of the engine fail there.
A difference of this kind comes from the debug build of Polars. It is a candidate to report to
Polars. The tables record the result of `measure`.

Never edit the files by hand. Read the diff. Explain each changed line from its source. A line that
was allowed and is now refused shows a change of what the editor may offer. If the stage of a
refusal moves from `schema` to `rows`, the line shows the same kind of change. A changed reason with
the same outcome is a rewording by Polars.

Each context has a line for an expression that continues and another for one that ends. A refresh
shows the two separately. If a line that continues is now allowed, the entry may stand where it was
refused. If a line that ends is refused, the entry may not end an expression there.

The header of each file names the tag of the Python Polars release that `vendor/polars` is at, as
`git describe` gives it there. It also names the commit of that release and the counts of allowed
and refused combinations by stage. Review a refresh together with the change that caused it.

A named rule is a variant of `Rule` in `crates/dageist-engine-contract/src/refusal.rs`. Its
statement and its checks are in `crates/dageist-catalog/src/allowed/rules.rs`. A rule that governs
a line of the context table changes the `rules` column of that line. Refresh the tables together
with the rule.

A rule of how an expression ends can be about a dtype. The comment of `forbids_end` in
`crates/dageist-catalog/src/allowed/rules.rs` tells what such a rule does with a dtype that is not
known. `Ending::NotKnown` in `crates/dageist-editor/src/allowed/offers/outcome.rs` reports the case.

Some rules are about a whole expression or about all the keys of a join, such as
`key-is-elementwise` and `join-key-names-are-not-repeated`. The walk in
`crates/dageist-editor/src/document/walk.rs` finds what the expression holds and asks each of these
rules.
