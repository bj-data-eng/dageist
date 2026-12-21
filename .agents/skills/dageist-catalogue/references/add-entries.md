# Add Entries To The Catalogue

A new entry is data in `crates/dageist-catalog/src/entries.rs`, and its words
are in `en.toml`. Each of its parameters agrees with the signature in
`api/polars/python.txt`. Refresh [the tables](refresh-the-tables.md) and [the
snapshots that the host
writes](../../../../docs/reference/host-snapshots.md#refresh-a-snapshot). Then run the
tests of the engine. They check the entry against Polars: its dtypes, its
parameters and defaults, its words and the facts that the walk reads.

`allowed::tests::broadcast` checks each method that has an expression parameter.
For each such parameter, the test gives Polars a receiver of one value and a
column for the operand. Then it holds the `broadcasts` of the catalogue to one
fact: whether the result has many values.

Polars does not meet a receiver of one value with each value of some parameters.
A parameter that takes one value only is an example. Each of these parameters
must declare this with `not_broadcasting`. The test lists each parameter that it
cannot measure, with the reason.

Wherever the generator of the tables builds a call, it gives the pattern of the
harness to each parameter of the [pattern
kind](../../../../docs/explanation.md#the-pattern-kind). This pattern has a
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

Some methods take part of the values that they follow, so the data or the
arguments decide how many they give. Name each such method in `Counting::of` in
`crates/dageist-catalog/src/counting.rs`, with what decides its count. In
`counted_by` in `crates/dageist-editor/src/document/walk/counts.rs`, the walk
calculates the count from the arguments.

For some functions, the arguments decide the length of the result, as for the
ranges and `repeat`. Name each such function in `Counting::of` too, as
`Counting::TheArguments`. The walk asks `made_by` in
`crates/dageist-editor/src/document/ranges.rs` how many values the function
gives, and the refusal where no arguments can make it. Polars takes some
expression parameters of such a function as one value. Each of these parameters
declares this with `reading_a_scalar`, and the generator of the tables lists
them in `SCALAR_ONLY`.

For each method and function in `Counting::of`, except those of
`Counting::TheArgument`, the generator writes `counted` in the dtype and option
tables, whatever three rows give. It also measures the context of the call with
the expression continued to one value. The fuzz target draws a method or
function of `Counting::of` only when `DAGEIST_FUZZ_FOCUS` names it. Otherwise, a
campaign that draws them finds counts that every control leaves open, as
[the explanation](../../../../docs/explanation.md#what-the-tables-are-checked-against)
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

For a method that follows a list or an array, `measured_classes` in
`crates/dageist-catalog/src/allowed/table.rs` names the classes of the
measurement. If neither of the two conditions below applies, these are the 26
classes of `Representative::MEASURED`. `Representative::sibling` maps a list or
an array of another inner dtype to one of them. `SENSITIVE` names the methods
whose answer depends on the inner dtype. For these methods, the classes are the
26 and the lists and arrays of the core inner dtypes.

For some methods, `measured_classes` names every class. These are each method of
the `list` or the `arr` namespace, `Expr.explode` and `Expr.is_in`.
`Expr.explode` and `Expr.list.explode` are the same native explode, which gives
the elements of a list or an array, whatever their dtype. `Expr.is_in` looks for
a value in a list or an array of an inner dtype that fits it.

The test `allowed::tests::siblings` runs Polars on every combination that is
mapped to another. It fails with a list of the methods that `SENSITIVE` must
name and does not. The list also includes the methods that `SENSITIVE` names
without need. As a result, a run in Polars holds each new method to the claim.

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
`n` nor a `fraction`, and then its result is one value. Such a call marks the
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
arguments that Polars takes for it.

A call of a group by follows `group_by` in [a step that
groups](../../../../docs/explanation.md#the-step-that-groups). One of two
builders makes such a call: `Build::GroupedMethod`, which continues the group
by, or `Build::GroupedEnd`, which finishes it in a table. The call is in the
family `Grouped`. When the editor adds such a call, `start_method` in
`crates/dageist-editor/src/catalog/starting.rs` gives what it starts with.

Some shortcuts aggregate every column that is not a key. In `shortcut_columns`
of `crates/dageist-editor/src/document/walk/steps.rs`, the walk asks the tables
about the method that the shortcut stands for.
`crates/dageist-polars/fuzz/tests/grids/group.rs` holds the shortcut to Polars.

A campaign over the new entries runs only when the user asks for it, [as the
campaigns reference of the `dageist-fuzz` skill
describes](../../dageist-fuzz/references/campaigns.md).
