# Frame Steps

A frame step is a method of a `LazyFrame`, or a function of tables, that a step document offers
under the name Polars gives it. This reference covers the frame steps that keep, number, fill,
shift, clear, reshape or reduce the rows of a table, `set_sorted`, which claims their order, and
`match_to_schema`, which gives a table a schema. [The catalogue
reference](../../../../docs/reference/catalogue.md#steps) lists each step with its parameters. Each
step is built as the Python wrapper of the pinned Polars release builds it.

## Where Each Part Lives

| Part | Owner |
| --- | --- |
| Entries and parameters | [`entries.rs`](../../../../crates/dageist-catalog/src/entries.rs), with the words in [`en.toml`](../../../../crates/dageist-editor/src/catalog/en.toml) |
| Builders, with what Python does in the doc comment of each | [`builders/frames.rs`](../../../../crates/dageist-polars/src/catalog/builders/frames.rs) |
| Which columns `fill_null` fills | [`fill.rs`](../../../../crates/dageist-catalog/src/fill.rs), which the walk and the builder both read |
| Checks of a step in the walk | [`walk/steps.rs`](../../../../crates/dageist-editor/src/document/walk/steps.rs), and `sliced_by_an_integer` in [`walk/counts.rs`](../../../../crates/dageist-editor/src/document/walk/counts.rs) for `slice` and `gather_every` |
| Rules, with their evidence in the doc comment of each | `Rule` in [`refusal.rs`](../../../../crates/dageist-engine-contract/src/refusal.rs), and the words in [`rules.rs`](../../../../crates/dageist-catalog/src/allowed/rules.rs) |
| The rows and the counts of a step that the engine reports | `StepRows` and `Counted` in [`observations.rs`](../../../../crates/dageist-engine-contract/src/observations.rs) |
| Value tests of each builder | [`catalog/tests/`](../../../../crates/dageist-polars/src/catalog/tests/mod.rs): `frame_aggregates.rs`, `frame_fills.rs`, `frame_reshape.rs`, `frame_rows.rs`, `interpolation.rs` and `match_to_schema.rs` |
| Grids, with the axes and the leave-outs in the module comment of each file | [`frame_aggregates.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/frame_aggregates.rs), [`frame_fills.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/frame_fills.rs), [`frame_reshape.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs), [`frame_rows.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/frame_rows.rs), [`interpolate.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/interpolate.rs), [`match_to_schema.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/match_to_schema.rs) and [`set_sorted.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/set_sorted.rs) |

[Add entries](add-entries.md) gives the procedure for a new step. The rest of this reference holds
the facts that span several steps and the facts of single steps that no rule or doc comment holds.

## Steps On Several Tables

`polars.concat` and `polars.union` are functions of tables, not methods of a `LazyFrame`. The table
of the step is the first table, and `items` holds the tables after it. An entry of `Applies::Frame`
with an identifier that begins `polars.` is such a function. The text form writes one around the
steps before it, as `is_of_tables` in [`names.rs`](../../../../crates/dageist-text/src/names.rs)
reads that convention.

| Part | Owner |
| --- | --- |
| Builders | [`builders/several_tables.rs`](../../../../crates/dageist-polars/src/catalog/builders/several_tables.rs) |
| Checks of a step in the walk | [`walk/several_tables.rs`](../../../../crates/dageist-editor/src/document/walk/several_tables.rs) |
| What the rules refuse of each `how` | [`allowed/several_tables.rs`](../../../../crates/dageist-catalog/src/allowed/several_tables.rs) |
| Value tests of the builders | [`catalog/tests/several_tables.rs`](../../../../crates/dageist-polars/src/catalog/tests/several_tables.rs) |
| Grids | [`concat.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/concat.rs) |

## What Python Does Before It Asks Polars

Read the wrapper in `vendor/polars/py-polars/src/polars/lazyframe/frame.py` before you change a
builder. Three habits of the wrapper reach several steps.

### The Counts Have Bounds

The binding of Python gives each count a type. Python refuses a count outside the type before it
asks Polars, and the builder refuses it as the step is built.

| Step and parameter | Python takes | Outside the type |
| --- | --- | --- |
| `head`, `limit`: `n` | the length of a slice, an integer of the platform | a negative `n` gives `ValueError`. An `n` above 32 bits is taken and keeps every row. |
| `tail`: `n` | an index, a `UInt32` | a negative `n` or one above `2^32 - 1` gives `OverflowError` |
| `slice`: `offset`, `length` | a signed `offset`, counted from the end where it is negative. A `length` of the platform's width. | a negative `length` gives `ValueError`. A `length` that is not given reaches the end of the table, whatever the `offset` is. |
| `gather_every`: `n`, `offset` | unsigned integers of the platform | a negative integer gives `OverflowError`. Polars refuses an `n` of zero at execution. |
| `top_k`, `bottom_k`: `k` | a `UInt32` | a negative `k` or one above `2^32 - 1` gives `OverflowError` |
| `clear`: `n` | a count, `0` unless it is given | a negative `n` gives `ValueError` |
| `with_row_index`: `offset` | a `UInt32` | a negative `offset` or one above `2^32 - 1` gives `ValueError` |
| `fill_null`: `limit` | a `UInt32` | a negative `limit` or one above `2^32 - 1` gives `OverflowError` |
| `std`, `var`: `ddof` | a byte | an integer outside 0 to 255 gives `OverflowError` |

`limit` is `head` under another name, and the catalogue offers both because Polars names both.
`first` and `last` are `head` and `tail` of one row. `unsigned` and `index` in
[`reading.rs`](../../../../crates/dageist-polars/src/catalog/builders/reading.rs) hold these bounds
for every builder.

Polars refuses a `slice` whose offset and length together exceed `2^63 - 1`, the largest row index
it counts. The walk refuses such a `slice`. The walk also refuses a `gather_every` with an `n` of
zero (`sliced_by_an_integer`). `with_row_index` names its `UInt32` column `index` unless the step
gives a name. Polars refuses a name that a column of the table has, with `duplicate column name`.

### A Table With No Columns Keeps Its Height

Python runs `reverse`, `gather_every`, `shift`, `fill_null` where it fills every column,
`interpolate` and the ten frame aggregates beside a column of its own. This column holds an empty struct for each row, and
Python drops it after the step. `height_preserving` and `height_preserving_select` in
[`frames.rs`](../../../../crates/dageist-polars/src/catalog/builders/frames.rs) do the same.

With this column, a table with no columns keeps the height that the step gives it. A reverse keeps
its rows, and `gather_every` keeps the rows it gathers. Each aggregate gives one row with no
columns, in the in-memory engine and in the streaming engine. The native method on its own gives as
many rows as the table had, or zero rows.

`clear` and `unique` run on the table as it is. `clear` of a table with no columns gives zero rows,
whichever `n` is, because the table has no height for rows of nulls. `unique` of such a table gives
one row where the table has rows, and zero rows where it has none, as Polars does.

### A Bare Value Is Not An Expression

Python picks the columns that `fill_null` fills by the Python type of `value`, and `fill.rs` holds
the pick. A `value` with an explicit dtype and every strategy fill every column by the method of an
expression, whatever `matches_supertype` is.

A step document tells the forms apart by whether an integer, a float or a Boolean has an explicit
dtype. Its text form reads `pl.lit(n)` of such a literal as the bare literal, as it does for a key
of `unique`. The document cannot write Python's `lf.fill_null(pl.lit(0))`, `lf.unique(pl.lit(5))`,
or a `String`, `Date`, `Datetime`, `Duration` or `Time` literal without an explicit dtype as
`value`. The `Known` lines of the grids name these leave-outs.

`fill_nan` takes `value` as `lit` makes it, a literal without an explicit dtype. It fills the NaN of
each float column. A `value` that is a string turns a float column into a `String` column. Integer
columns and `String` columns hold no NaN, so they keep their dtype. Python also takes an expression.
The step takes a literal, because the tables hold no context for an expression.

## A Name Can Be A Pattern

`drop` takes its columns by name, as Python's `*columns` does. A name of the form `^...$` in `drop`,
`explode`, `unnest` or `unpivot` is a pattern, and Polars reads it as the columns it matches. In
these steps, the walk does not read which columns a pattern picks
([#412](https://github.com/bj-data-eng/dageist/issues/412)), so it leaves the pattern to Polars.
Polars decides these cases:

- Polars refuses an `explode` of a pattern that picks no column, or that picks a column that is not
  a `List` or an `Array`.
- Polars refuses an `unnest` of a pattern that picks a column that is not a `Struct`.
- Polars keeps the table for an `unnest` of a pattern that picks no column.
- Polars panics at schema resolution of an `unpivot` whose pattern picks columns with no supertype.

`is_a_pattern` in `rules.rs` tells a pattern from a name. `drop` refuses a name that the table lacks
where `strict` is true. A `drop` of every column leaves a table with no columns and the rows it had.
`drop_nulls` looks at every column unless it is given a `subset`, and `drop_nans` looks at the float
columns. Both refuse a name that the table lacks. A `subset` that is empty looks at no column.

## How The Engine Reports A Step

The result of a step is a table, so the number of its rows is not known before execution. The engine
reads the schema from Polars. When it runs the working window, it counts the rows that each step was
given and kept. The next step receives the table that the step before it gave. A `tail` of three
rows followed by a `head` of two rows keeps two rows.

The walk reads the schema of the table that a step gives from the engine. This schema is the one
that Polars resolves for the step. The steps after it are judged against that schema, and the grids
of the dtypes hold it to Polars' own method.

## The Walk Judges Some Steps By The Method Of An Expression

Python builds these steps from the method of an expression. The walk asks the
[tables of allowed combinations](the-tables.md) about that method for each
column, as a `select` of the method would. A refusal of a column is the refusal of the step.

| Step | Method asked of the tables | What is asked |
| --- | --- | --- |
| `cast` | `Expr.cast` | Each pair of a column and a dtype, or each column for one dtype. A column with two pairs is cast by the last pair, and the walk judges that pair. |
| `shift`, `fill_null` | `Expr.shift`, `Expr.fill_null` | A select of the method over each column that the step picks, with the arguments of the step. |
| `interpolate` | `Expr.interpolate` | A select of the linear method over every column. |
| `drop_nans` with a `subset` | `Expr.is_nan` | Each column that the `subset` names. A `String` column is refused. An integer column holds no NaN, so it is no reason to drop a row. |
| `quantile` | `Expr.quantile` | Each column for which Polars computes a quantile, with the share and the interpolation. |
| `unpivot` | `polars.coalesce` of two columns | The supertype of the dtype found so far and the dtype of the next column, in the order of `on`. |
| `update` | `polars.coalesce` of two columns | The supertype of each column that both tables hold and no right key names: the column of the second table first, as Python gives them. The walk asks it whatever `include_nulls` says. |

### Cast

`cast` takes pairs of a column and a dtype, or one dtype for every column, in one parameter. The
parameter has its own kind, `Kind::ColumnDtypes`, and the doc comment of the kind gives the reason.
The view draws the second form as `every column` in
[`forms.ts`](../../../../ui/packages/steps/src/model/forms.ts). The step does not offer a dtype key,
a `Schema` or a dtype expression as `dtypes`, because the step names its columns as `drop` does.

Among the dtypes that a document has a word for are `Datetime` and `Duration` in each time unit, a
time-zone-aware `Datetime`, `Binary`, a `Categorical`, an `Enum` and a `List`. The word of
`Categorical` is that of the global categories, and the word of `Enum` lists its categories:
`Enum(categories=['a', 'b'])`. A decimal, a `Categorical` of named categories, an `Array` and a
`Struct` have no word.

### Quantile

Polars reads the share of `quantile` once for each column it computes a quantile of. These columns
hold integers, floats, decimals and temporal dtypes. Polars refuses a share that is neither an
integer nor a float, or that is the rows of a column, with the words of `Expr.quantile`. Where every
column of the table is `Boolean`, `String`, `Null` or nested, Polars skips the share and allows any
value of it. The walk asks for a scalar share, as it does for a parameter that must be a
scalar. Polars refuses a share outside 0 to 1, and the walk leaves that check to Polars.

### Unpivot

Polars takes the supertype of the columns one after another in the order of `on`, starting from
`Null`. The walk does the same. Three columns that have a supertype in each pair can have none
together. For example, integers of each signedness have a supertype of 128 bits, and that supertype
has none with a `Date`. The doc comment of `unpivot_string_supertype` in `rules.rs` gives the rule
for `Binary`, `Categorical` and `Enum`.

Where the tables do not say the supertype of two columns, the walk marks the step as not known and
stops judging at that pair. Examples are arrays of other widths, structs of other fields and an
integer beside a decimal. Polars gives a `List` for arrays of other widths and a decimal for an
integer beside a decimal.

## What A Step Gives

The dtype of each column is the dtype that Polars resolves. The grids of each file hold it to
Polars' own method, and the module comment of each file names the tables and the engines.

| Step | Dtype of each column |
| --- | --- |
| `clear`, `unique`, `remove`, `gather`, `drop_nulls`, `drop_nans`, `top_k`, `bottom_k` | The dtype of the table's own column. |
| `shift` | The dtype of the table's own column where there is no fill. With a fill, the supertype of the column's dtype and the dtype of the fill. |
| `fill_null` of a strategy | The dtype of the table's own column. |
| `interpolate` | `Float64` for integers and `Boolean`. Every other dtype as itself. |
| `fill_null` of an integer literal without an explicit dtype | A column that is filled keeps its dtype. A decimal becomes a decimal of 38 digits with its scale, and a `Null` column becomes `Int32`. |
| `fill_null` of a float literal without an explicit dtype | An integer, a decimal or a `Null` column becomes `Float64`. A float column keeps its dtype. |
| `fill_null` of a Boolean literal without an explicit dtype | A `Null` column becomes `Boolean`. |
| `with_row_index` | A `UInt32` column first, then the columns of the table. |
| `cast` of pairs, `cast` of one dtype | The column of each pair, or every column, in the dtype asked. |
| `match_to_schema` | The columns of `schema`, in its order and dtypes. |
| `explode` | A `List` column or an `Array` column takes its inner dtype. |
| `unnest` | A column for each field of each `Struct`, in the dtype of the field and at the position of the `Struct`. |
| `unpivot` | The `index` columns as they are, `variable` as a `String` and `value` as the supertype of the `on` columns. |
| `select_seq`, `with_columns_seq` | The dtypes that `select` and `with_columns` give. |

The ten frame aggregates give one row. Python builds each from the native frame method, and not from
`pl.all().<method>()`. For a dtype that the method does not compute, Polars resolves a null of that
dtype. The method of an expression of the same name refuses that dtype. Therefore a frame aggregate
refuses no column by its dtype.

| Step | Dtype of a column | The method of an expression |
| --- | --- | --- |
| `max`, `min` | The dtype of the column, whatever it is. | The same. |
| `mean`, `median` | `Float64` for integers, decimals and `Boolean`. A float as itself. `Date` gives `Datetime` in microseconds. `Time`, `Datetime` and `Duration` as themselves. Any other dtype as itself, with a null. | The same where the method takes the dtype. It refuses `String`, `Binary`, `Categorical`, `Enum` and nested dtypes. |
| `sum` | `Int64` for integers of 8 and 16 bits. `UInt32` for `Boolean`. A decimal of 38 digits with its scale. Other integers, floats and `Duration` as themselves. Any other dtype as itself, with a null. | The same where the method takes the dtype. It refuses `String`, `Binary`, `Date`, `Time`, `Datetime`, `Categorical`, `Enum` and nested dtypes. |
| `std`, `var` | `Float64` for integers, decimals and `Boolean`. A float as itself. Any other dtype as itself, with a null. | The same where the method takes the dtype. It refuses the rest. |
| `quantile` | `Float64` for integers and decimals. A float as itself. `Date` gives `Datetime` in microseconds. `Time`, `Datetime` and `Duration` as themselves. `Boolean` and any other dtype as itself, with a null. | The same, but a `Boolean` gives `Float64`. It refuses `String`, `Binary`, `Categorical`, `Enum` and nested dtypes. |
| `null_count`, `count` | `UInt32` for every dtype. | The same. |

## Facts Of Single Steps

A rule in `refusal.rs` or a `Known` line in a grid holds the evidence of each refusal named below.

### Rows

`top_k` and `bottom_k` rank by `by`, a list of expressions. `reverse` is one Boolean for every key,
or one Boolean for each key (rule `key-flags-are-one-for-each-key`). The steps keep the `k` rows
that rank highest or lowest, or every row where the table has fewer. A key that is not null ranks
before a key that is null, whatever `reverse` is. The schema of the table stays the same. Polars
does not promise which tied rows it keeps, or the order of the rows kept.

An empty `by` is accepted. In both of Polars' engines, Polars keeps the first `k` rows of a table,
and zero rows of a table with no rows. The expression methods `top_k_by` and `bottom_k_by` panic on
an empty `by`.

The doc comments of `remove` and `gather` in
[`builders/frames.rs`](../../../../crates/dageist-polars/src/catalog/builders/frames.rs) say how
Python builds them. Polars takes a predicate of `remove` that is not a `Boolean`, such as an
integer, because it compares the predicate with `True`. The rule `filter-predicate-is-boolean`
refuses it, and this refusal is stricter than Polars by design.

`gather` takes `indices` as an integer, a list of integers or an expression. The catalogue marks the
parameter with `or_list_of_integers` in
[`lib.rs`](../../../../crates/dageist-catalog/src/lib.rs), which `Parameter::list_items` answers as
`ListItems::Integers`, because a `pl.lit` of a list gives a
column of lists, which Python does not build.

An index can be negative, which counts from the last row. A null index gives a row of nulls. An
index that is out of bounds is an error, or a row of nulls where `null_on_oob` is set. The rows
decide whether an index is out of bounds, so the walk allows it and a `Known` line names the cells.
The step does not offer a `LazyFrame` of indices. The rule `gather-indices-are-whole-numbers`
refuses indices of a dtype that is no integer.

### Match A Schema

`match_to_schema` takes `schema` as pairs of a column and a dtype, and the four policies
`missing_columns`, `extra_columns`, `integer_cast` and `float_cast` as one word for every column.
Python takes a policy for one column too, an expression for a missing column and two policies on
the fields of a struct; the document holds the words alone. A new step starts with the columns and
dtypes of its table, which `starts_from_the_schema` in
[`starting.rs`](../../../../crates/dageist-editor/src/catalog/starting.rs) says of an entry, so
that the host gives them. A column of a dtype that a document has no word for, such as `Struct`,
is left out of the start, and the step refuses it until `extra_columns` is `ignore`.

`match_columns` in [`walk/steps.rs`](../../../../crates/dageist-editor/src/document/walk/steps.rs)
checks in the order of Polars: a dtype that Polars does not cast, then the missing columns, then
the extra columns. `matches_by_cast` in `rules.rs` is the cast policy. A table that has the columns,
their order and their dtypes as `schema` says is given back. A schema that keeps no column of the
table and inserts one gives one row, whatever the table holds.

### Claim An Order

`set_sorted` marks the columns it names as sorted. Polars does not check the claim. Where it
executes the step, it looks up the first column alone, so the rule
`first-sorted-column-is-in-the-table` refuses a first column that the table lacks, and a later one is
accepted. A later step that reads the plan reads the claim of every column. Where the claim is false
of the rows, a later step can give other rows.

The counted replay of a run collects each step's table before the next step. Only the flag of the
first column is kept there. Under a false claim, the rows that a later step is counted to keep can
thus differ from the rows of the output.

### Shift, Fill And Unique

`shift` takes `n`, `1` unless it is given, and `fill_value` for the positions that the shift
vacates. The rule `shift-fill-meets-the-shifted-dtype` refuses a fill that has no supertype with the
dtype shifted. Its doc comment lists the pairs and the Polars releases that refuse them.

`fill_null` takes `value`, or `strategy` with a `limit` of how many nulls in a row it fills. The
rules `fill-null-takes-a-value-or-a-strategy` and `fill-null-limit-needs-a-direction` hold the calls
that Python refuses before it asks Polars.

`unique` takes `subset` as a list of expressions. Each key is a column, or a value that Polars adds
to the table as a column of its own for the rows to compare. `keep` is `first`, `last`, `any` or
`none`. The rules `unique-keys-are-not-empty` and `unique-key-is-not-a-bare-value` hold the evidence
for the refusal of an empty list and of a bare key. A literal with an explicit dtype is an
expression, so Python takes it as a key.

### Explode, Unnest And Unpivot

`explode` takes `columns` and `more_columns` as one union of names, so a name written twice is one
column. The rules `explode-takes-a-column` and `explode-takes-lists-and-arrays` hold the refusals.
The rows decide whether the columns exploded together hold lists of one length on each row, and a
`Known` line names these cells.

`unnest` takes `columns`, `more_columns` and `separator`, and reads the names of `columns` and
`more_columns` as one union. A field becomes a column at the position of its `Struct`. The column is
named by the field, or by the name of the `Struct`, the separator and the field where a separator is
given. The rule `unnest-fields-meet-no-column` refuses a name that is made twice. Where `columns` is
left out, every `Struct` is unnested. Where `columns` is a list of no column and `more_columns` has
none, no `Struct` is unnested.

`unpivot` names its two new columns `variable` and `value` where it is given no name. The rule
`unpivot-names-meet-no-column` refuses a name that a column of the table has. The step can read that
column as `on` or as `index`, or leave it out. Where the columns have no supertype, Polars unwraps
the failure at schema resolution and panics. The walk refuses the step with the rule
`unpivot-values-share-a-dtype`, and the grids show these cells as a Polars bug candidate.

A `String` column beside a `Binary` column makes the value column a `Binary`. At execution, Polars
cannot cast some values to `Binary`. These are the values that are not null of a `Date`, `Time`,
`Datetime`, `Duration`, decimal, `Categorical`, `Enum`, `List` or `Array` column of the same
`unpivot`. A table with no rows or with nulls only executes. The walk models schema resolution and
leaves this failure to Polars. The `Known` line `schema_resolves_a_binary` in
[`frame_reshape.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/frame_reshape.rs) holds the
cells and says why the walk refuses a `List` or an `Array` beside a `String`.

Polars tells two `Enum` columns apart by their categories, and two `Categorical` columns the same
way. The walk reads the categories and refuses such a pair by the rule of the step.

### Select Sequentially

`select_seq` and `with_columns_seq` take what `select` and `with_columns` take. The walk reads them
in the same contexts, with the same rules for the count of values and the dtypes of what is written.
Polars refuses two items of one name where no field names them. The walk allows the two items, as it
does for the steps that run in parallel, and a `Known` line names the cells.
