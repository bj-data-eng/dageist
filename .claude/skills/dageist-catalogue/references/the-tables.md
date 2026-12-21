# The Tables Of Allowed Combinations

The catalogue holds the result of every combination of its entries, measured once in Polars, as
four text files in [api/catalogue/](../../../../api/catalogue/dtypes.txt). The module comment of
[allowed/mod.rs](../../../../crates/dageist-editor/src/allowed/mod.rs) tells why the files exist
and how a combination becomes a line.

This reference tells which file holds which combinations, and where each other fact about the
tables lives. Each fact has one owner. Read the fact there.

## The Four Tables

| File | One line for |
| --- | --- |
| [counts.txt](../../../../api/catalogue/counts.txt) | An expression that ends in a context, by its result length: one value, as many values as the rows, or a counted number of values. [counts-of-values.md](counts-of-values.md) tells the rest. |
| [dtypes.txt](../../../../api/catalogue/dtypes.txt) | A method on a receiver of each class, and each expression parameter of it with an argument of each class. |
| [contexts.txt](../../../../api/catalogue/contexts.txt) | An entry in a context. Each entry has two lines: one where the expression continues from the entry, and one where it ends there. |
| [options.txt](../../../../api/catalogue/options.txt) | An entry with each pair of its options: the Booleans, the words of a choice and the dtype that a call gives. |

The header of each file holds the format of its lines and the set-up of the measuring. It also
holds the meaning of `allowed`, `one` and `many`, and of the stages `schema`, `rows` and `empty`.
It names the Polars release and the counts of allowed and refused combinations. Read the header
before you read a line.

## Where A Fact About The Tables Lives

| Fact | Owner |
| --- | --- |
| The format of a line, the frames that the lines were measured on and the refresh command | the header of each file in [api/catalogue/](../../../../api/catalogue/dtypes.txt) |
| How a line is read, and the outcome, the stage and the result length of a line | [table.rs](../../../../crates/dageist-catalog/src/allowed/table.rs) |
| The classes of dtype that the tables cover, the member that each class was measured on, and the dtypes that have no class | `Representative` in [dtype.rs](../../../../crates/dageist-catalog/src/allowed/dtype.rs) |
| The context positions, and how a position inside another is judged | [context.rs](../../../../crates/dageist-catalog/src/allowed/context.rs) |
| How each combination is built through the catalogue, and the sample tables that it runs on | [generate.rs](../../../../crates/dageist-polars/fuzz/tests/tables/generate.rs), [sample.rs](../../../../crates/dageist-polars/fuzz/tests/tables/sample.rs) |
| Why the measuring runs on one thread in a process of its own, and the test that compares the files | [artifacts.rs](../../../../crates/dageist-polars/fuzz/tests/tables/artifacts.rs) |
| How the editor answers whether an entry may stand at an insertion point and may end there: the order of rules and tables, one parameter at a time, and a result that is not known | [offers.rs](../../../../crates/dageist-editor/src/allowed/offers.rs), [judge.rs](../../../../crates/dageist-editor/src/allowed/offers/judge.rs), [outcome.rs](../../../../crates/dageist-editor/src/allowed/offers/outcome.rs) |
| How the walk asks the editor for each call of a step, and where it stops asking | the module comment of [walk.rs](../../../../crates/dageist-editor/src/document/walk.rs) |
| The receiver and the arguments that a method is measured on, and why the lines of `continues` and `ends` differ | the header of [contexts.txt](../../../../api/catalogue/contexts.txt) |
| How the options that a call is given decide what it gives | `read_options` in [judge.rs](../../../../crates/dageist-editor/src/allowed/offers/judge.rs) |
| The rules that Polars does not hold: the statement of each, and the evidence for it | `rule_statement` in [rules.rs](../../../../crates/dageist-catalog/src/allowed/rules.rs), and the comment of each variant of `Rule` in [refusal.rs](../../../../crates/dageist-engine-contract/src/refusal.rs) |
| What a refusal read from the tables loses of the frame that they were measured on | [measuring_frame.rs](../../../../crates/dageist-catalog/src/allowed/measuring_frame.rs) |
| How the walk treats a `List`, an `Array` or a `Struct` | [lists-arrays-and-structs.md](lists-arrays-and-structs.md) |
| The omitted forms, which the tables refuse with a rule | [omitted-forms.md](omitted-forms.md) |
| The check of the tables against combinations that were not measured | [campaigns.md](../../dageist-fuzz/references/campaigns.md) |
| The check of each rule against Polars | [grids.md](../../dageist-fuzz/references/grids.md) |
| How to refresh the files | [refresh-the-tables.md](refresh-the-tables.md) |

## Change A Table

The tables hold what they were measured on. A fact about a case that they were not measured on
needs a rule. The doc comment of `offer` in
[offers.rs](../../../../crates/dageist-editor/src/allowed/offers.rs) gives the example of a
predicate that must be `Boolean`.

A change to the catalogue, to a rule or to Polars changes the files. The `tables` target of
`dageist-polars-fuzz` compares them with what Polars gives. Refresh the tables with the command in
[refresh-the-tables.md](refresh-the-tables.md). Then read the diff.
