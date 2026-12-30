# Add Entries To The Catalogue

A new entry is data in `crates/dageist-catalog/src/entries.rs`, and its words
are in `en.toml`. Each of its parameters agrees with the signature in
`api/polars/python.txt`. Refresh [the tables](refresh-the-tables.md) and [the
snapshots that the host
writes](../../../../docs/reference/host-snapshots.md#refresh-a-snapshot). The tests of
the engine check the entry against Polars: its dtypes, its parameters and
defaults, its words and the facts that the walk reads. [The order of the
checks](../SKILL.md#review-before-the-long-checks) says which of them run before
the review.

`allowed::tests::broadcast` checks each method that has an expression parameter.
For each such parameter, the test gives Polars a scalar receiver and a
column for the operand. Then it holds the `broadcasts` of the catalogue to one
fact: whether the result has many values.

Polars does not broadcast a scalar receiver to the values of some parameters.
A parameter that must be a scalar is an example. Each of these parameters
must declare this with `not_broadcasting`. The test lists each parameter that it
cannot measure, with the reason.

A new method or function of an expression also needs its planned height in
[height.rs](../../../../crates/dageist-catalog/src/height.rs): how many values Polars plans for the
call beside those it is evaluated on. The grid `array-body-heights` holds it to Polars.

Wherever the generator of the tables builds a call, it gives the pattern of the
harness to each parameter of the [pattern
kind](patterns.md#the-pattern-kind). This pattern has a
named group, and every method of the `str` namespace accepts it. Some patterns
name the fields of the result of a method, as for `str.extract_groups`. For such
a pattern, the walk names the result from it, and the table does not.

Wherever the generator builds a call, it also gives the values below. A
parameter of the time zone kind gets the zone `UTC`. A required choice gets its
first word. `dt.strftime` gets the format `iso`, which every dtype takes.

The walk finds the effect of the zone that a call gets on its result: a
time-zone-aware `Datetime` in that zone, or a naive one. For each method that
reads a duration string, the walk also asks Polars whether that string is a
duration. The question uses the dtype that the method follows.

The tables are measured on a few rows, the same for every entry. Where Polars
refuses a dtype of an entry on the values of these rows, name the rows of the
entry in `OWN_ROWS` of
[`sample.rs`](../../../../crates/dageist-polars/fuzz/tests/tables/sample.rs).
There, an entry names rows for a class of the receiver, a receiver or a key
with no null, lists of one value, or the first value of the receiver, which is
one value on each table. Every dtype, option and context line of the entry is
then measured on these rows. The rows that the data make fail are for the grids
of the entry.

Some methods take part of the values that they follow, so the data or the
arguments decide how many they give. Name each such method in `Counting::of` in
`crates/dageist-catalog/src/counting.rs`, with what decides its count. In
`counted_by` in `crates/dageist-editor/src/document/walk/counts.rs`, the walk
calculates the count from the arguments. The [counts of values](counts-of-values.md)
reference tells where each fact about counts lives.

For some functions, the arguments decide the length of the result, as for the
ranges and `repeat`. Name each such function in `Counting::of` too, as
`Counting::TheArguments`. The walk asks `made_by` in
`crates/dageist-editor/src/document/ranges.rs` how many values the function
gives, and the refusal where no arguments can make it. Polars takes some
expression parameters of such a function as a scalar. Each of these parameters
declares this with `reading_a_scalar`, and the generator of the tables lists
them in `SCALAR_ONLY`.

For each method and function in `Counting::of`, except those of
`Counting::TheArgument`, the generator writes `counted` in the dtype and option
tables, whatever three rows give. It also measures the context of the call with
the expression continued to a scalar. The fuzz target draws a method or
function of `Counting::of` only when `DAGEIST_FUZZ_FOCUS` names it. Otherwise, a
campaign that draws them finds counts that every control leaves open, as
[How A Case Is Judged](../../dageist-fuzz/references/how-a-case-is-judged.md#what-a-campaign-draws)
lists.

The methods that read, name or make a struct are each method of the `struct`
namespace, `value_counts`, `rle`, `to_physical`, `str.split_exact`,
`str.splitn`, `polars.struct`, `name.prefix_fields` and `name.suffix_fields`.
`makes_or_reads_structs` of `allowed_fuzz/generate.rs` lists them. The fuzz
target holds back `list.to_struct` and `arr.to_struct` with the other methods of
nested dtypes. It draws a method of `makes_or_reads_structs` only when
`DAGEIST_FUZZ_FOCUS` names it. Then it also draws struct columns with fields of
its own. The first line of a case names these fields under `a_struct` and
`b_struct`, so that Polars gets the same schema that the walk reads.

Give a new call of that kind its numeric arguments, options and names in
`struct_arguments` of the same file. Include some names that are fields and some
that are not. A campaign focuses on the new call in the same way as on
`struct.,value_counts,rle,to_physical,str.split_exact,str.splitn,list.to_struct,arr.to_struct,struct`.

For a method that follows a list or an array, [how the tables read a list or an
array](lists-arrays-and-structs.md#how-the-tables-read-a-list-or-an-array) tells which classes
the tables measure.

If Polars panics on a method for an inner dtype, the method declares this in
`forbids_receiver` in `crates/dageist-catalog/src/allowed/rules.rs`. The tables,
the offers and a run of a document read `forbids_receiver` before they ask
Polars. `allowed::tests::panics` runs the combination in a separate process to
show the panic.

For some methods, Python takes one of two parameters. For example, `fill_null`
takes a `value` or a `strategy`, and `reinterpret` takes a `signed` or a
`dtype`. Such a method marks the parameter that a step always gives with
`with_at_least_one`. A Boolean parameter may carry this mark, as an expression
parameter does. The method marks the other parameter as `given_in_place_of` the
first.

As Python does, a named rule refuses a call with neither parameter or with both.
The refusal of neither is at the call, and the refusal of both is at the second
parameter. Where `companions` names the method, the generator of the tables
gives it the parameter with `with_at_least_one`. It writes each option that is
given in place of another as a separate line. The campaign draws one of the two
parameters.

Some calls may give neither parameter. For example, `sample` may give neither
`n` nor a `fraction`, and then its result is a scalar. Such a call marks the
parameter that it takes in place of the other with `given_in_place_of` alone.
Both parameters of this pair are expressions. The generator gives that parameter
no separate line. `axes::arguments` does not give the two together, and a named
rule refuses both at the second parameter.

A new step of a table also needs what it starts with, in `step_entry` in
`crates/dageist-editor/src/catalog/starting.rs`. If it has a Boolean or a choice
parameter, it also needs what the generator of the option table gives it to run
on. This is in `option_step` under `crates/dageist-polars/fuzz/tests/tables/`.
The fuzz target draws each step that holds no expression, for itself. For this,
the step is in the list of `Plain` steps of `allowed_fuzz/generate.rs`, with the
arguments that Polars takes for it. The facts of the existing frame steps are in
[frame-steps.md](frame-steps.md).

A call of a group by follows the call that groups. [The step that groups](the-step-that-groups.md) lists
where each part of such a call lives, the shortcuts included.

A campaign over the new entries runs only when the user asks for it, [as the
campaigns reference of the `dageist-fuzz` skill
describes](../../dageist-fuzz/references/campaigns.md).
