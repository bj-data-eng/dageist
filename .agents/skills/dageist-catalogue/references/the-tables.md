# The Tables Of Allowed Combinations

The catalogue holds the result of every combination of its entries, measured once in Polars, as
four tables of text in [api/catalogue/](../../../../api/catalogue/format.txt). The module comment of
[allowed/mod.rs](../../../../crates/dageist-editor/src/allowed/mod.rs) tells why the tables exist
and how a combination becomes a line.

This reference tells which file holds which combinations, and where each other fact about the
tables lives. Each fact has one owner. Read the fact there.

## The Four Tables

| Table | Files | A combination is |
| --- | --- | --- |
| Counts | [counts.txt](../../../../api/catalogue/counts.txt) | An expression that ends in a context, by its result length: a scalar, one value per row, or a counted number of values. [counts-of-values.md](counts-of-values.md) tells the rest. |
| Dtypes | `dtypes/<entry>.txt` | A method on a receiver of each class, and each expression parameter of it with an argument of each class. |
| Contexts | `contexts/<entry>.txt` | An entry in a context. Each entry has two combinations: one where the expression continues from the entry, and one where it ends there. |
| Options | `options/<entry>.txt` | An entry with each pair of its options: the Booleans, the words of a choice and the dtype that a call gives. |

A combination is one line of text, with fields separated by ` | `. A line of the file of an entry
names a set of classes or of contexts and one outcome, so it stands for many combinations. In the
dtype and option tables, `{R}` and `{A}` in an outcome stand for the receiver's and the argument's
class. [classes.txt](../../../../api/catalogue/classes.txt) lists the classes that the head of a
block names by `measured`, `measured+core` and `all`, and the contexts that `*` stands for in the
context table.

[format.txt](../../../../api/catalogue/format.txt) gives the form of the files and the fields of a
combination of each table. It also gives the set-up of the measuring, the meaning of `allowed`,
`one` and `many` and of the stages `schema`, `rows` and `empty`, the Polars release and the rules.
Read it before you read a line. The counts of allowed and refused combinations are in no file: a
refresh prints them.

## The Copy That The Engine Reads

The library embeds one packed copy of the tables. The build script of `dageist-catalog` makes it
from the text, and nothing that it makes is committed. A text that does not read fails the build
with its file and its line, except in [a refresh](refresh-the-tables.md#where-the-text-does-not-read). Each program reads the packed copy where it lies, and it reads each
outcome when it is first asked for. The same script takes the digest of the text, which is part of
the compatibility digest.

## The Budgets

The test `the_tables_are_within_their_budgets` in
[tests.rs](../../../../crates/dageist-catalog/src/allowed/tests.rs) bounds the size of the folder
and of its largest file, the size of the packed copy, the records that a load reads and the
distinct outcomes. A change that goes over a bound needs a smaller form or a decision to raise it.

## Where A Fact About The Tables Lives

| Fact | Owner |
| --- | --- |
| The form of the files, the fields of a combination, the frames that the combinations were measured on and the refresh command | [format.txt](../../../../api/catalogue/format.txt), written by [artifacts.rs](../../../../crates/dageist-polars/fuzz/tests/tables/artifacts.rs) |
| How a file of the text is read into its combinations, and the names of the sets | [text_form.rs](../../../../crates/dageist-catalog/src/allowed/text_form.rs) |
| How the files are written from the combinations, and how the folder is compared with them | [write.rs](../../../../crates/dageist-polars/fuzz/tests/tables/write.rs), [folder.rs](../../../../crates/dageist-polars/fuzz/tests/tables/folder.rs) |
| How an outcome and a dtype are written and read | [spelling.rs](../../../../crates/dageist-catalog/src/allowed/spelling.rs) |
| The layout of the packed copy, and how it is made | [packed.rs](../../../../crates/dageist-catalog/src/allowed/packed.rs), [pack.rs](../../../../crates/dageist-catalog/src/allowed/pack.rs), [build.rs](../../../../crates/dageist-catalog/build.rs) |
| How a combination is looked up | [table.rs](../../../../crates/dageist-catalog/src/allowed/table.rs) |
| The classes of dtype that the tables cover, the member that each class was measured on, and the dtypes that have no class | `Representative` in [dtype.rs](../../../../crates/dageist-catalog/src/allowed/dtype.rs) |
| The context positions, and how a position inside another is judged | [context.rs](../../../../crates/dageist-catalog/src/allowed/context.rs) |
| How each combination is built through the catalogue, and the sample tables that it runs on | [generate.rs](../../../../crates/dageist-polars/fuzz/tests/tables/generate.rs), [sample.rs](../../../../crates/dageist-polars/fuzz/tests/tables/sample.rs) |
| Why the measuring runs on one thread in a process of its own, and the test that compares the files | [artifacts.rs](../../../../crates/dageist-polars/fuzz/tests/tables/artifacts.rs) |
| How the editor answers whether an entry may stand at an insertion point and may end there: the order of rules and tables, one parameter at a time, and a result that is not known | [offers.rs](../../../../crates/dageist-editor/src/allowed/offers.rs), [judge.rs](../../../../crates/dageist-editor/src/allowed/offers/judge.rs), [outcome.rs](../../../../crates/dageist-editor/src/allowed/offers/outcome.rs) |
| How the walk asks the editor for each call of a step, and where it stops asking | the module comment of [walk.rs](../../../../crates/dageist-editor/src/document/walk.rs) |
| The receiver and the arguments that a method is measured on, and why the lines of `continues` and `ends` differ | the context table in [format.txt](../../../../api/catalogue/format.txt) |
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
