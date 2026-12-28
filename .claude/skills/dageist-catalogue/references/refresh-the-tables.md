# Refresh The Tables Of Allowed Combinations

The files of [api/catalogue/](../../../../api/catalogue/format.txt) hold what Polars does with every
combination of the catalogue. [The tables](the-tables.md) tells what each file holds, and [counts
of values](counts-of-values.md) tells where each fact about `counts.txt` lives. The `tables` target
makes the files again. A failed comparison names the files that are missing, that no entry makes or
that changed, and some of the combinations that differ. The generator is in
`crates/dageist-polars/fuzz/tests/tables/`.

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

A refresh writes each file, removes each file of the folder that no entry makes and prints the
counts of allowed and refused combinations of each table. It also writes
`tmp/table-changes.txt`: one line for each combination that changed, with what it was and what it
is. A new combination was `-`, and a removed one is `-`. Before these lines, a line `held twice`
names each combination that two committed lines hold, as a merge can leave it, with the file, the
line and the value of each.

Never edit the files by hand. Read `tmp/table-changes.txt` and explain each of its lines from its
source. One line of the diff of a file stands for many combinations, so the diff alone does not
show which combinations changed. A combination that was allowed and is now refused shows a change
of what the editor may offer. If the stage of a refusal moves from `schema` to `rows`, the
combination shows the same kind of change. A changed reason with the same outcome is a rewording by
Polars.

Each entry in a context has two combinations: one for an expression that continues and one for an
expression that ends. A line of a file can give both as `both`, and `tmp/table-changes.txt` shows
the two separately. If a combination that continues is now allowed, the entry may stand where it
was refused. If a combination that ends is refused, the entry may not end an expression there.

## Where The Text Does Not Read

A build of `dageist-catalog` fails where the committed text does not read, and names the file and
the line. This follows a change that the text no longer agrees with, such as a removed rule, class
or context, or another way to write an outcome. It also follows a missing `classes.txt`, a
conflict of a rebase and a refresh that ended before it had written each file.

A refresh compares what it makes with the folder as it is, so its report leaves out what an earlier
run has written. After a refresh that ended before it had written each file, restore
`api/catalogue/` from git before you run the refresh again. Do the same before you run a refresh a
second time for a report that you review. These commands restore the files. They also work after a
conflict and where the files of the earlier refresh are staged:

```sh
git reset -q HEAD -- api/catalogue
git restore --source=HEAD --staged --worktree api/catalogue
git status --short api/catalogue
```

The last command marks each new file with `??`. Remove these files. If the earlier refresh is
already committed, give the commit before it in place of `HEAD` in the second command. Then stage
the folder again after the refresh, because the second command stages the older files.

Run the refresh as usual. With `DAGEIST_REFRESH_TABLES` set, the build script leaves the tables of
the library empty where the text does not read, and it says so in a warning. The tables are then
measured and written from the catalogue and Polars alone. A build without the variable fails until
the text reads.

In this state, `tmp/table-changes.txt` starts with a line `not read` for each file, line or name
that the reader of the form cannot read. The combinations of these places show as new. A line that
reads but that the build refuses, such as one that names a removed rule, shows in the changes, and
the warning of the build names only the first such line. Where `classes.txt` is missing, the
refresh reads the sets with the lists that the catalogue measures then. Compare each `not read`
place with git before you accept the refresh.

## Review A Refresh

`format.txt` names the tag of the Python Polars release that `vendor/polars` is at, as
`git describe` gives it there, and the commit of that release. Review a refresh together with the
change that caused it.

A named rule is a variant of `Rule` in `crates/dageist-engine-contract/src/refusal.rs`. Its
statement and its checks are in `crates/dageist-catalog/src/allowed/rules.rs`. A rule that governs
a combination of the context table changes the rules field of that combination. Refresh the tables
together with the rule.

A rule of how an expression ends can be about a dtype. The comment of `forbids_end` in
`crates/dageist-catalog/src/allowed/rules.rs` tells what such a rule does with a dtype that is not
known. `Ending::NotKnown` in `crates/dageist-editor/src/allowed/offers/outcome.rs` reports the case.

Some rules are about a whole expression or about all the keys of a join, such as
`key-is-elementwise` and `join-key-names-are-not-repeated`. The walk in
`crates/dageist-editor/src/document/walk.rs` finds what the expression holds and asks each of these
rules.
