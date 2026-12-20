# Add Entries To The Catalogue

A new entry is data in `crates/dageist-catalog/src/entries.rs` and its words in
`en.toml`, with each parameter as the signature in `api/polars/python.txt` has it. Refresh
[the tables](refresh-the-tables.md) and the
[snapshots the host writes](../../../../docs/how-to.md#refresh-the-offers-snapshots), then run the engine's tests, which check
the entry against Polars: its dtypes, its parameters and defaults, its words, and the facts the walk
reads. A method with an expression parameter is checked by
`allowed::tests::broadcast`: for each such parameter it gives Polars a receiver of one value and a
column for the operand, and holds the catalogue's `broadcasts` to whether the result is many values,
so a parameter that Polars does not meet a receiver of one value with each value of, as one that takes
one value only, has to say so with `not_broadcasting`. A test that cannot measure a parameter is
listed there with the reason. A parameter of the [pattern kind](../../../../docs/explanation.md#the-pattern-kind) is
given the harness's pattern, one with a named group that every method of the `str` namespace accepts, wherever the
generator of the tables builds the call; a pattern that names the fields of what the method gives, as
`str.extract_groups` does, has its result named by the pattern at the walk and not by the table. A
parameter of the time zone kind is given the zone `UTC` and a required choice its first word, and `dt.strftime` the
format `iso`, which every dtype takes, wherever the generator builds the call; what the zone a call is given
decides of what it gives, a time-zone-aware `Datetime` in it or a naive one, is the walk's, as is whether a duration string
given to a method that reads one is a duration Polars reads, which it asks of Polars with the dtype that the method follows.
A method that takes some of the values it follows, so that the data or the arguments decide how many it
gives, is named in `Counting::of` in `crates/dageist-catalog/src/counting.rs` with what decides it, and the
walk works its count out of the arguments in `counted_by` in `crates/dageist-editor/src/document/walk/counts.rs`. A function whose
result's length its arguments decide, as the ranges and `repeat` do, is named there too, as
`Counting::TheArguments`, and the walk asks `made_by` in `crates/dageist-editor/src/document/ranges.rs` how many values it
gives and what no arguments make of it; its expression parameters that Polars takes as one value say so with
`reading_a_scalar`, and the generator of the tables lists them in `SCALAR_ONLY`. The
generator of the tables then writes `counted` for it in the dtype and option tables, whatever three rows give, and
measures its context going on to one value. The fuzz target draws such a method, and such a function, only where
`DAGEIST_FUZZ_FOCUS` names it: a campaign without a focus that draws them finds counts that no control settles, as
[the explanation](../../../../docs/explanation.md#what-the-tables-are-checked-against) lists.
A method that reads, names or makes a struct, which is a method of the `struct` namespace, `value_counts`, `rle`,
`to_physical`, `str.split_exact`, `str.splitn`, `polars.struct`, `name.prefix_fields` or `name.suffix_fields`, is
listed in `makes_or_reads_structs` of `allowed_fuzz/generate.rs`; `list.to_struct` and `arr.to_struct` are held
back with the other methods of nested dtypes. The fuzz target draws it only where `DAGEIST_FUZZ_FOCUS`
names it, and then draws struct columns of fields of its own, which the first line of a case names under `a_struct`
and `b_struct`, so that Polars is given the same schema the walk reads. A new call of that kind is given its names,
numeric arguments and options in `struct_arguments` of the same file, with the names that are fields and names that are not,
and it is focused on as `struct.,value_counts,rle,to_physical,str.split_exact,str.splitn,list.to_struct,arr.to_struct,struct` is.
A method that follows a list or an array is measured on the classes `measured_classes` in
`crates/dageist-catalog/src/allowed/table.rs` names: the 26 of `Representative::MEASURED`, to which `Representative::sibling` maps a list or an
array of another inner dtype; those and the lists and arrays of
the core inner dtypes, for a method `SENSITIVE` names, whose answer depends on the inner dtype; and every
class, for a method of the `list` or the `arr` namespace and for `Expr.explode`, the native explode that
`Expr.list.explode` is, which gives the elements of a list or an array whatever their dtype, and for `Expr.is_in`,
which looks a value up in a list or an array of an inner dtype that fits it. The test
`allowed::tests::siblings` runs Polars on every combination that is mapped to another and fails with the
methods that need to be named, or that are named and need not be, so a new method is held to the claim by
running it. A method that Polars panics on for an inner dtype says so in `forbids_receiver` in
`crates/dageist-catalog/src/allowed/rules.rs`, which
the tables, the offers and a run of a document read before they ask Polars, and `allowed::tests::panics`
runs the combination in a process of its own to show it.
A method that Python takes one of two parameters of, as `fill_null` takes a `value` or a `strategy` and `reinterpret`
a `signed` or a `dtype`, marks the one a step always gives with `with_at_least_one`, which a Boolean parameter may carry as an
expression parameter does, and the other `given_in_place_of` it. A named rule refuses neither and both, as Python does, at the
call and at the second; the generator of the tables gives the method the one it always gives where `companions` names
it, writes each option in place of another as a line of its own, and the campaign draws one of the two.
A call that may give neither, as `sample` may give neither `n` nor a `fraction` and takes one value, marks the one it
takes in place of the other with `given_in_place_of` alone: an expression stands in place of an expression, the
generator gives it no line of its own, `axes::arguments` does not give the two together, and a named rule refuses both
at the second.
A new step of a table also needs what a new step starts with, in `step_entry` in
`crates/dageist-editor/src/catalog/starting.rs`, and, where it has a Boolean or a choice parameter, what the generator
of the option table gives it to run on, in `option_step` under `crates/dageist-polars/fuzz/tests/tables/`.
A step that holds no expression is drawn for itself by the fuzz target, where it is listed among the
`Plain` steps of `allowed_fuzz/generate.rs` with the arguments Polars takes of it.
A call of a group by, which follows `group_by` in [a step that groups](../../../../docs/explanation.md#the-step-that-groups),
is built by `Build::GroupedMethod`, which continues the group by, or `Build::GroupedEnd`, which finishes it in a
table, and is in the family `Grouped`. What it starts with when the editor adds it is `start_method` in
`crates/dageist-editor/src/catalog/starting.rs`. A shortcut that aggregates every column that is not a key is
asked of the tables for the method it stands for in `shortcut_columns` of
`crates/dageist-editor/src/document/walk/steps.rs`, and `crates/dageist-polars/fuzz/tests/grids/group.rs` holds it to Polars.
A campaign over the new entries runs only when the user asks,
[as the campaigns reference of the `dageist-fuzz` skill
describes](../../dageist-fuzz/references/campaigns.md).
