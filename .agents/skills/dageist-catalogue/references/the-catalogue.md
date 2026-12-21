# The Catalogue Model

The catalogue is data in `dageist-catalog`. The crate documentation in
[lib.rs](../../../../crates/dageist-catalog/src/lib.rs) tells what an entry holds. This reference
maps each other fact about the catalogue to its owner and lists the checks that hold the
catalogue to Polars.

## Where Each Fact Is

| Fact | Owner |
| --- | --- |
| The entries, one for each Python item, with their parameters and defaults | [entries.rs](../../../../crates/dageist-catalog/src/entries.rs) |
| The kinds of parameter, their shapes, roles and options | `Kind`, `Shape`, `Role` and `Parameter` in [lib.rs](../../../../crates/dageist-catalog/src/lib.rs) |
| A default as Python writes it, and its parsed value | [defaults.rs](../../../../crates/dageist-catalog/src/defaults.rs) |
| The check of an argument against its parameter | [arguments.rs](../../../../crates/dageist-catalog/src/arguments.rs), [call.rs](../../../../crates/dageist-catalog/src/call.rs) |
| Where a call may stand: the position, the stage of a condition and of a grouping | `CallPosition`, `ConditionStage` and `GroupStage` in [call.rs](../../../../crates/dageist-catalog/src/call.rs) |
| The words that the editor shows | the header of [en.toml](../../../../crates/dageist-editor/src/catalog/en.toml) |
| The items that have no entry, with the reason | [left_out.rs](../../../../crates/dageist-catalog/src/left_out.rs) |
| The forms of a parameter that the catalogue omits | [omitted.rs](../../../../crates/dageist-catalog/src/omitted.rs), [omitted-forms.md](omitted-forms.md) |
| The function that builds each entry in Polars | `BUILDERS` in [builders.rs](../../../../crates/dageist-polars/src/catalog/builders.rs) |
| Which combinations Polars allows | [the-tables.md](the-tables.md), refreshed by [refresh-the-tables.md](refresh-the-tables.md) |
| The list of every entry and its parameters | [the catalogue reference](../../../../docs/reference/catalogue.md) |

## What The Entries Hold Apart From The Tables

An entry holds the dtype groups that it accepts on the value it follows. A group names what Polars
takes of some dtype in it. The tables say which members of a group, and which inner dtypes of a
`List` or an `Array`, a call takes.
The adapter test [accepts.rs](../../../../crates/dageist-polars/src/catalog/tests/accepts.rs)
builds each method on a column of each group, with a `List` column and an `Array` column, and
asks Polars. An entry that claims a dtype that Polars refuses is wrong. An entry that leaves out a
dtype that Polars takes is also wrong.

A method that claims every dtype must take a `List` and an `Array`. A method that Polars refuses
for a `List` names the groups that it takes instead. `pct_change`, `replace`, `replace_strict`
and the ordering comparisons are examples.

## The Checks

- The inventory tests in
  [inventory.rs](../../../../crates/dageist-catalog/src/tests/inventory.rs) compare the catalogue
  with `api/polars/python.txt`. Each item is exactly one of an entry or a left-out item.
  The parameters, their order, their defaults, the keyword-only parameters and the starred
  parameters of each entry equal Python's signature. A left-out item is deprecated exactly when
  the inventory says so.
- When Polars moves, the refreshed inventory makes these tests name each item that changed. Move
  Polars by [the move procedure](../../dageist-polars/references/move-polars.md).
- The test `metadata_and_builders_are_a_sorted_bijection` in
  [registry.rs](../../../../crates/dageist-polars/src/catalog/tests/registry.rs) holds the entries
  and the builders to one list, sorted by identifier, with the same kind for each identifier.
- [accepts.rs](../../../../crates/dageist-polars/src/catalog/tests/accepts.rs) holds the dtype
  groups to Polars, as above.
- [census.rs](../../../../crates/dageist-tauri/src/report/census.rs) lists each variant that the
  step editor handles, from the Rust types, for the tests of the view.
- [add-entries.md](add-entries.md) lists what a new entry needs besides its data.

## Related References

- [the-tables.md](the-tables.md) tells where each fact about the four tables lives.
- [the-step-that-groups.md](the-step-that-groups.md) tells how a step that groups is held.
- [lists-arrays-and-structs.md](lists-arrays-and-structs.md) tells how the tables read the
  nested dtypes.
