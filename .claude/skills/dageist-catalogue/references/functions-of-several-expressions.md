# Functions Of Several Expressions

This page tells which rules and which source files own the calls that read a list literal or
several expressions. [The page on counts of values](counts-of-values.md) tells where a grid states
what it crosses and what its `Known` lines hold. This page holds the decisions that cover a group
of calls. A rule statement is in
[`rules.rs`](../../../../crates/dageist-catalog/src/allowed/rules.rs). The name of a rule is a
variant of `Rule` in
[`refusal.rs`](../../../../crates/dageist-engine-contract/src/refusal.rs).

## List literals

`polars.lit` takes a list literal, as Python's `pl.lit([1, 2, 3])` does. The parameter `value` has
the value type `any-or-list`. A document holds the list as the list of its arguments, and the text
form writes it as the list that Python takes. The list is a scalar of the dtype `List(T)`, whatever
it holds. Python types it as the constructor of a series does, and the engine holds that to the
released Python, element by element.

Three rules hold the typing. The module
[`list_literal.rs`](../../../../crates/dageist-catalog/src/allowed/list_literal.rs) works it out.

| Rule | It refuses |
| --- | --- |
| `typed-list-meets-one-dtype` | A list with no explicit dtype whose elements need more than one dtype. |
| `typed-list-is-given-a-list-dtype` | A dtype other than `List` or `Null`. The rule refuses it before the elements are cast. |
| `typed-list-elements-fit-their-dtype` | An element that the inner dtype does not take, whatever its value. |

The rules ask the dtypes of the elements, so the walk can judge a list from these dtypes. The
engine's builder judges the values. An integer out of the range of the dtype
and a string that is no date are examples. The builder refuses them as it builds the list, as
Python does. The grid
[`list_literals.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/list_literals.rs) names
these cells with a `Known` line.

Python casts a string given to `Duration` to null, silently. The engine refuses it by the same
rule, so it is stricter by design. No cell of a grid shows the difference, because the walk and the
engine both refuse. The test `a_string_in_a_list_literal_of_durations_is_refused_by_both` holds
these cells.

The engine also refuses a float, or a mix of strings and numeric values, given to `Date`,
`Datetime`, `Time` or `Duration`. It uses its own words there, because Python's words differ. A
document offers no `Array` dtype for a list literal. The grid leaves `Array` out of its axis and
says so.

- `is_in` takes a list literal as `other`. The list is a scalar that Polars broadcasts to
  each row, as an imploded list is. A plain collection, as in `is_in([1, 2])`, is the form that Polars
  deprecates. The catalogue [omits](omitted-forms.md) it.
- A method can read values in a parameter. Examples are the quantiles of `approx_quantile`, the
  values that `replace` replaces and the values that `replace_strict` gives. Polars takes a list
  literal there as those values. It does not take it as a column of lists. The tables measure a
  list there. The walk refuses a list literal where the tables refuse a list, and the grid names
  each cell.
- Polars disagrees with itself in two cases, and the walk refuses both. The first is a `shift` of
  a column that is a scalar in a row, filled with a list literal. In memory, Polars drops the
  fill. The streaming engine drops the fill in `over` and `agg`, and panics in `select` and
  `with_columns`. The second is the quotient of a Boolean or a null by a list of Booleans. Its
  resolved schema differs from its rows.

## Business-day calls

`Expr.dt.add_business_days`, `Expr.dt.is_business_day` and `polars.business_day_count` count the
days that a week allows. The grid
[`business_days.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/business_days.rs) holds
them.

- `week_mask` is seven Booleans, Monday first. The default is the working week of Python. A mask of
  another length, or with a Boolean that is not set, is refused by `week-mask-is-seven-flags`. A
  mask with every day off is refused by `week-mask-has-a-business-day`. Both rules hold whatever
  the dates are. `week_mask_refused` in
  [`call.rs`](../../../../crates/dageist-catalog/src/call.rs) reads the mask from the call's own
  arguments.
- For a mask with every day off, Polars resolves the schema and refuses the call at execution. It
  does so in the in-memory engine and in the streaming engine, on a table with rows or with no
  rows.
- `holidays` is a list of dates. It is a list literal of `polars.lit` with the dtype `List(Date)`,
  or an expression of that dtype. Polars refuses an expression of another dtype at schema
  resolution, whatever the rows. `holidays-are-a-list-of-dates` holds this.
  `holidays_refused` in
  [`holidays.rs`](../../../../crates/dageist-editor/src/document/walk/holidays.rs) lists the
  dtypes that it refuses.
- The count of `polars.business_day_count` is an `Int32` for each row, whatever it is given. A key
  made of one is judged as that number.
- The data decide two cases, so the grids hold them as `Known` lines of the rows. The first is a
  `start` that is no business day when `roll` is `raise`. The second is a null among the holidays.
  Polars refuses both at execution. The line of the `start` is one that the grids of every method
  share.

## Functions of several expressions

Nine functions take expressions as Python's `*exprs` do, and give one value for each row of what
they receive. The grids of
[`horizontal.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/horizontal.rs) hold each
function to Polars.

- `all_horizontal` and `any_horizontal` give a `Boolean`.
- `min_horizontal`, `max_horizontal`, `sum_horizontal` and `mean_horizontal` give the numeric values
  or the `Datetime` values that they receive.
- `coalesce` gives the first value that is not null.
- `concat_str` gives a `String`.
- `cum_sum_horizontal` gives the running sum along each row, as a `Struct`.

A call gives at least one expression, as `polars.struct` does. Polars refuses a call of zero
expressions with a compute error at an unfixed point, whatever the function. The catalogue refuses
it where the step is built, because `exprs` is required. `coalesce` and `concat_str` take a first
expression of their own, and the others after it. The other seven take all expressions as one
starred parameter.

### The pair decides the dtype

What the expressions give together differs from what each gives alone. The tables therefore hold a
function that combines its expressions as a pair. They hold a line for each dtype of the first
expression with none beside it. They also hold a line for each dtype of the first beside each dtype
of the second. The first is the receiver, and the second is the argument of the parameter that
holds the others.

Polars casts every expression to the supertype of all of them. It casts to `Boolean` for
`all_horizontal` and `any_horizontal`, and to `String` for `concat_str`. It finds the supertype by
a fold of the supertype of two expressions at a time.

- The pairs say what a call of more than two expressions gives where the expressions are of one
  class. For more than one class, the fold of Polars differs from the pairs.
- The walk says that the supertype is unknown in three cases. These are three or more expressions
  of different classes, arrays of different widths and structs of different fields.
  `supertype_not_known` in
  [`structs.rs`](../../../../crates/dageist-editor/src/document/walk/structs.rs) holds the cases.
  The grid leaves the call to Polars with a `Known` line.
- `Categorical` and `Enum` values of other categories have no supertype, and the rule
  `categories-are-the-same` refuses them.
- A numeric literal without an explicit dtype is another case. `kept_dynamic` in
  [`expressions.rs`](../../../../crates/dageist-editor/src/document/walk/expressions.rs) holds it.
- `Datetime` values in two time zones have no supertype. `moments-share-a-zone` refuses them for the
  functions that cast their expressions to a supertype.
  [temporal-kinds.md](temporal-kinds.md#two-time-zones-in-one-operation) tells which they are.
  `concat_str` casts `Datetime` values to `String` in any time zones. `all_horizontal` and
  `any_horizontal` cast them to `Boolean`.

The walk follows the dtype of the result in full where the tables measured one dtype of a class.
The supertype of two `Datetime` dtypes or of two `Duration` dtypes has the coarser of their time
units. A `Datetime` also keeps the time zone that the two share. `Supertype::decimal` in
[`time.rs`](../../../../crates/dageist-editor/src/document/walk/time.rs) gives the dtype of
decimals.

The grid of the units crosses every unit, time zone and precision beside each other. It holds the
dtype of the call, which the harness resolves, to Polars in full. A decimal beside another class
gets the class `Decimal` alone, because Polars finds its precision by rules of its own.

### Names

Each call is named as its first expression is, and `cum_sum_horizontal` is named `cum_sum`.
[`output_names.rs`](../../../../crates/dageist-editor/src/document/walk/output_names.rs) holds the
naming. `written-names-are-distinct` refuses a select that holds two items with one name, where one
of them reads a field. The grid of the names crosses every function.

`cum_sum_horizontal` gives a `Struct` with a field for each expression, named as the expression is.
Polars refuses a name that is given twice. The walk names the fields as it names those of
`polars.struct`, and `field-names-fit-the-struct` refuses a repeated name. The walk leaves the dtype
of each field open, because it is the dtype of the sum. Where the values of a pivot's group make the
struct, their names are unknown to the walk. The grid names the call there as one that the walk
cannot tell.

### Disagreements that are Polars' own

The `Known` lines of `horizontal.rs` give each case with its reason. Three cases need a note here.

- `sum_horizontal` of a list, an array or a struct fills the nulls that it skips. Where the values
  hold a null, Polars refuses this with "fill null strategy not yet supported". The tables measure a
  column of rows that hold one.
- Polars resolves the mean of one decimal to a float and gives a decimal in its rows. The tables
  record this as a refusal of the rows.
- In the predicate of a filter, Polars reads the dtype of an `all_horizontal` or an `any_horizontal`
  of numeric values before it casts them. It refuses the call there and takes it under a condition.
  The walk allows the call in every context.

## Statistics of two expressions

`polars.corr` and `polars.cov` read two expressions together and give one `Float64`. `rolling_corr`
and `rolling_cov` give a `Float64` for each row of a window over them. `arctan2` gives the angle of
a point from its `y` and its `x`. The grids of
[`two_expressions.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/two_expressions.rs) hold
each function both ways.

- `values-meet-in-count` holds that the two expressions are as many as one another, or that one of
  them is a scalar.
- `moments-share-a-zone` refuses `Datetime` values of two time zones for `rolling_corr` and
  `rolling_cov`, as it does for the supertype functions above.
- The walk names each value as the first expression is. That is `a`, or `y` for the angle, whatever
  order a document writes the arguments in.
- `angle-is-not-of-a-struct` refuses a `Struct` for `arctan2`. As `y`, it overflows the stack of
  Polars in the in-memory engine and in the streaming engine and ends the process. As `x`, it
  panics where the cast of the struct is unwrapped.

## Methods that change the length

`Expr.append`, `Expr.extend_constant` and `Expr.arg_true` give a column of another length than the
column that they follow. `append` gives the values and then the values of another expression.
`extend_constant` gives the values and then a scalar that it repeats. `arg_true` gives the indices
of the true values.

Each gives a count that the data decide. A context that takes a scalar, or one value per
row, refuses that count. The grids of
[`lengths.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/lengths.rs) hold them.

- `append` casts its two expressions to their supertype. If `upcast` is false, it
  joins two columns of one dtype. `append-without-upcast-meets-one-dtype` refuses a class, a unit,
  a width, a precision and a numeric literal without an explicit dtype that differ.
  `moments-share-a-zone` refuses two time zones before that rule is asked.
- `extend_constant` casts its value to the dtype of the receiver, as a filler is cast. It takes its
  count as an unsigned integer. `range-is-valid` refuses a literal count that Polars cannot cast to
  `UInt64`. A null, a negative integer, a float of `-1` or less and a string that is no integer are
  examples. A column that gives the count is checked as
  [polars-panics.md](polars-panics.md) tells.
- Polars truncates a float count toward zero. The streaming engine parses a string of a float, and
  the in-memory engine refuses it. The walk follows the in-memory engine, which is the stricter.
- `arg_true` takes a `Boolean` and gives `UInt32`.

## Counting, gathering, writing and indices

Seven functions count the rows of a table, gather expressions, write a string or give indices. The
grids of
[`gathering.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/gathering.rs) hold them.

- `polars.len` is the number of rows of the table that the step reads. It is one `UInt32`, named
  `len`, whatever the table.
- `concat_list` and `concat_arr` gather the values of each row into a list or into an array. A list
  has the supertype of the values, as in `coalesce`. An array is as wide as all of them
  together: an array adds its width and any other value adds one.
  [`gathered.rs`](../../../../crates/dageist-editor/src/document/walk/gathered.rs) holds the dtype
  of the result at every depth of the lists and the arrays. Both functions take a first expression
  and the others after it, as `coalesce` does, and are named as the first is.
- `concat_arr` holds one dtype, so `concat-arr-meets-one-dtype` refuses the cases that differ.
  Examples are an integer beside a float, one time unit beside another and one precision beside
  another. The time unit counts inside the arrays and the lists that it gathers, which the classes
  of the tables do not tell apart.
- `concat_list` casts two time units to the coarser one, at any depth. A `Date` beside a naive
  `Datetime` gets the time unit of that `Datetime`.
- `list` collects each value into a list as one element, a list or an array included: a `List` or an
  `Array` is not extended. Its dtype is a `List` of the supertype of the values, so lists and arrays
  of two widths give a list of lists. The walk works that dtype out from the dtypes of the values,
  and leaves a part it does not know open. A numeric literal without an explicit dtype is not told,
  as in `concat_list`.
- `polars.format` writes a string from a template. `format-places-are-the-arguments` holds the
  template, and `format_refusal` in
  [`rules.rs`](../../../../crates/dageist-catalog/src/allowed/rules.rs) works out the refusal.
  Polars reads the template when it builds the call, so the rule answers before the table is asked.
- A column of the dtype `Null` makes the whole call of `format` null before the other expressions
  are cast. The rows decide this, so a `Known` line of the grid names it.
- `polars.arg_where` gives the indices of the rows where its condition is true. This is a count of
  `UInt32`, at most as many as the values of the condition. A context that takes a count accepts
  it, and a context that takes the rows refuses it. The parameter `eager` is refused, because it
  makes a series where a step makes a plan.
- `polars.arg_sort_by` gives, for each position in the sorted order, the row that takes it. The
  result is a `UInt32` for each row of the table. `key-flags-are-one-for-each-key` holds
  `descending` and `nulls_last`: each is one Boolean for every expression, or a list with one
  Boolean for each expression. `maintain_order` is a Boolean. Where two rows tie, the first row
  comes first. A key that is a count of values is not as many as the rows, so
  `values-meet-in-count` refuses it.

## Functions that name or pick a column

These functions have their facts in the source file that owns them.

- `alias` and the methods of `name`: the module comment of
  [`output_names.rs`](../../../../crates/dageist-editor/src/document/walk/output_names.rs).
- `first`, `last` and `nth`: the module comment of
  [`by_index.rs`](../../../../crates/dageist-editor/src/document/walk/by_index.rs).
- `row_index`, `ones` and `zeros`: the module comment of
  [`named_and_indexed.rs`](../../../../crates/dageist-polars/fuzz/tests/grids/named_and_indexed.rs).
  The count of `ones` and `zeros` is the count of a repeat, as
  [ranges-and-repeats.md](ranges-and-repeats.md) tells.

`one-or-zero-fits-the-dtype` refuses a dtype for which Python has no one or zero. These dtypes are
`Date`, `Datetime`, `Time`, `Duration`, `Null`, `Binary`, `Categorical`, `Enum` and a `Struct`.
Python refuses them with "invalid dtype" before it asks Polars, whatever the rows.

A list or an
array of such an inner dtype is taken, and Python fills it with nulls. A document has no word for a
decimal or an array. A step cannot give either as the dtype. The builder follows Python for them all
the same.

[`left_out.rs`](../../../../crates/dageist-catalog/src/left_out.rs) says which top-level functions
of Python the catalogue leaves out, and why.
