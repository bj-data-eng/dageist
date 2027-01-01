# Lists, Arrays And Structs

A `List` and an `Array` are classes of their own for each scalar inner dtype and for `Struct`. A
step follows a `List(Date)` column as it follows a `Date` column. Each call carries the inner dtype
through, so `first` of a list of `Date` gives a `Date`. A `Struct` is one class for the tables, and
so are a `List` and an `Array` of `Struct`. The walk carries the fields beside the class. This
reference maps each fact to its owner.

## How The Tables Read A List Or An Array

Most methods have lines for the classes of `Representative::MEASURED` only. A call that follows or
takes another class of `Representative::ALL` is read as the class that stands for it. For some
methods the tables judge such a call by no class. Four items decide this.

| Question | Owner |
| --- | --- |
| Which class stands for a list or an array of another inner dtype | `Representative::sibling` in [dtype.rs](../../../../crates/dageist-catalog/src/allowed/dtype.rs) |
| Which methods Polars judges differently for the inner dtype, so that they have lines of their own | `SENSITIVE` and `CORE_NESTED` in [table.rs](../../../../crates/dageist-catalog/src/allowed/table.rs) |
| Which classes the tables measure a method on, and how a class is read for it | `measured_classes` and `measured_as` in [table.rs](../../../../crates/dageist-catalog/src/allowed/table.rs) |
| What a line of a table says, written for the class that was asked | `restored` in [table.rs](../../../../crates/dageist-catalog/src/allowed/table.rs) |

- The tables measure these methods on every class: each method of the `list` or the `arr`
  namespace, `Expr.explode`, `Expr.reshape`, `Expr.is_in`, `Expr.struct.json_encode` and `polars.from_epoch`.
  Their result, or what Polars refuses of them, depends on the inner dtype. The functions `is_of_nested_dtypes` and `measured_classes` name them.
- A method depends on the inner dtype, and no measured class covers a given list. The rule
  `element-dtype-is-measured` refuses the call. The engine asks Polars only about the classes
  that the tables measure, because Polars panics on some of the others.
- The test [siblings.rs](../../../../crates/dageist-polars/fuzz/tests/tables/siblings.rs) holds
  `SENSITIVE` to Polars. It runs every combination of every class that is read as another, and
  fails unless the methods that differ are the ones that `SENSITIVE` names.
- The tables measure an `Array` at width 2 (`MEASURED_WIDTH`). The walk carries the width of an
  array that a call gives, and the tables write only the class. `sort` of an `Array` of width 3
  is an `Array` of width 3.
- A class does not say the unit, the time zone and the precision of the elements. The walk carries
  them for each list and array that a call gathers, at every depth, in
  [gathered.rs](../../../../crates/dageist-editor/src/document/walk/gathered.rs).

[add-entries.md](add-entries.md) tells what a new method needs to be measured on these classes.

## Lists And Arrays Of Structs

`List(Struct)` and `Array(Struct)` are measured on the elements `Struct(x: Int64, y: String)`. The
walk carries the fields of the inner `Struct` as it carries those of a `Struct`, and puts them in
what the tables give
([`with_element_struct`](../../../../crates/dageist-catalog/src/allowed/dtype.rs)). Where it does
not know them, it tells `List(Struct)` or `Array(Struct)`, and never the measured fields.

| What the walk meets | What it does |
| --- | --- |
| A call that takes an element or gathers the values of one set of fields | Gives a `Struct`, or a `List` or an `Array` of it, of those fields. `to_physical` gives each field as it is stored |
| A call that puts them beside `Struct` values of other or unknown fields | Cannot tell. A run of a step with a part that the walk did not judge refuses it, in any part of that step, with `nested-structs-share-fields` for the calls that `refuse_struct_values_not_measured` in [eligibility.rs](../../../../crates/dageist-catalog/src/allowed/eligibility.rs) names: those of the sensitive methods, of `list` and `arr`, of `is_in` and of the functions that put their expressions in one dtype. A `shift` with a `fill_value` of other fields is none of them ([#889](https://github.com/bj-data-eng/dageist/issues/889)) |
| `cast`, and `new`, `default` or the `value` that `replace_strict` or `repeat` casts | The rule `nested-struct-casts-to-strings` takes a `List` or an `Array` of `String` only |
| A set method of `list` beside an `Array` of `Struct` of any fields | The rule `element-dtype-is-implemented` refuses it |
| `shift` with a fill of the same dtype and fields, or a null | The tables measure the shift on these classes, with the first value of a column as the fill |
| A null given as a count, a length or a share of a method that does not tell the inner dtypes apart | Cannot tell, for the line of the class that stands for these says nothing of a null |
| A shift of a list or an array of structs beside a list or an array of `Null` or `String` that the tables do not measure, on either side | Cannot tell, for the line of the class that stands for these is that of a list of numbers |
| A field that a call makes of a value | Is written with the dtype that the walk follows. Where it does not follow it and the class stands for more than one dtype, the field keeps the class and has no dtype: what the class decides is judged, and a message names the class |
| Arithmetic of a `Struct` with a null, or a `Struct` as a bound of `clip` | The rule `struct-arithmetic-needs-numbers` refuses the forms that panic or give another dtype. The walk cannot tell arithmetic on a `Struct`, and may not know the dtype of a field, so a run of such a step judges an operator beside a null again by the dtypes that Polars resolves, where they resolve |
| `struct.json_encode`, and a slice with `as_array` or a linear `interpolate` of an `Array`, of unknown fields | Cannot tell, for the rule of the call reads the fields |

The tables measure no option of `cast` after these classes
([`option_receivers`](../../../../crates/dageist-catalog/src/allowed/table.rs)). The grids are
[struct_lists.rs](../../../../crates/dageist-polars/fuzz/tests/grids/struct_lists.rs). The
walk does not judge the fields of two values: their arithmetic and comparisons are
[#893](https://github.com/bj-data-eng/dageist/issues/893), and their supertype is
[#894](https://github.com/bj-data-eng/dageist/issues/894). A connected list gives no fields
([#682](https://github.com/bj-data-eng/dageist/issues/682)).

## Categorical And Enum

`Categorical` and `Enum` are classes, scalar and as the inner dtype of a `List` or an `Array`. The
tables measure each on the categories of `MEASURED_CATEGORIES`, which hold the sample strings of
the tables. The tables hold lines of a `List` and of an `Array` of each for the methods of
`SENSITIVE`, and the lists of each are dtypes that `cast` is measured with.

The walk takes the categories of what a call gives from the values that Polars decides them by, or
from the dtype that the call names, and from no other. The tables give none: `judge` removes them
from each dtype that the tables give
([`with_unknown_categories`](../../../../crates/dageist-catalog/src/allowed/dtype.rs)). Where the
walk knows no categories of a call, it tells the class alone, or a dtype with `?` in their place. A
value holds the categories of the dtype that the walk tells for it, at every depth. For example,
`coalesce` of an `Enum` and a `String` column gives a `String`, which holds none.

A value takes its categories from the dtype that the walk tells for it, with these exceptions. A
`Struct` holds them in its fields. A chain without `otherwise`, for which no call tells a dtype,
takes them from its values. The columns that `exclude` leaves take them from the table. `implode`
of a `List` or an `Array` is told as a list of the sibling class of the inner dtype, as for every
inner dtype, and keeps the categories of the value. A list of arrays and an array of lists have no
class. Where no call tells the dtype of such a value, such as `first` of a column of them, the walk
keeps the dtype of the column, and the categories with it. The walk knows no field of a connected
`Struct`, so it compares the categories of no field of one.

| The call | The categories of what it gives |
| --- | --- |
| A column, a connected value or list, a literal with a dtype, `repeat` with a `dtype` | Those of the dtype |
| `polars.struct` with a `schema` | The fields are those of the `schema`, with their dtypes. The adapter builds no step with a `schema`, so an editor test alone holds this |
| `cast`, `str.json_decode`, `replace_strict` with a `return_dtype` | Those of the dtype given |
| `replace_strict` without a `return_dtype` | Those of `new` and `default` |
| `struct.field`, `struct.__getitem__`, `struct.unnest` | Those of the field |
| `implode` of a `Struct` | The list holds the fields of the `Struct`, with their categories |
| `fill_null`, `fill_nan`, `shift`, `append`, `list.concat` | Those of the value the method follows, and of the value given where that holds none, as a `Null` column does |
| `coalesce`, `concat_list`, `concat_arr`, `list`, `max_horizontal`, `min_horizontal`, `repeat` without a `dtype`, a condition | Those of the values |
| Each other method that gives a `Categorical` or an `Enum` | Those of the value it follows |
| `value_counts`, `rle`, `list.to_struct`, `arr.to_struct` | The fields hold those of the value |
| `hist` with `include_category` | The category field is a global `Categorical` |

A `Struct` holds its categories in its fields, which `categories-are-the-same` compares where two
`Struct`s meet.

| Fact | Owner |
| --- | --- |
| What the dtypes keep: the categories and the physical dtype, and the categories that are too many to list | [categories.rs](../../../../crates/dageist-engine-contract/src/categories.rs) |
| The most categories that the walk carries, and their bytes | `MAX_WALKED_CATEGORIES` and `MAX_WALKED_CATEGORY_BYTES` in [limits.rs](../../../../crates/dageist-engine-contract/src/limits.rs) |
| Which calls put two values in one dtype, give the values of a parameter, cast a literal to an `Enum` or fill an `Enum` | [allowed/categories.rs](../../../../crates/dageist-catalog/src/allowed/categories.rs) |
| How the walk follows the categories and the string literals | [walk/categories.rs](../../../../crates/dageist-editor/src/document/walk/categories.rs) |
| The two statements on the categories of a told dtype, for methods, functions and conditions in a `select` and in an `agg`, methods after `element` in a `pivot`, and the expressions of each step but the `constraints` of `LazyFrame.filter` and `LazyFrame.remove` | [told_categories.rs](../../../../crates/dageist-editor/tests/document/told_categories.rs) |
| The grids | [categories.rs](../../../../crates/dageist-polars/fuzz/tests/grids/categories.rs) |

The rule `categories-are-the-same` refuses two values of other categories where Polars puts them in
one dtype or matches them, as join keys and as the values of `on` and `on_columns` of a `pivot`.
The rule `enum-literal-is-a-category` refuses a string literal that is no category of the `Enum`
that it is cast to, a number given `String` among them. The rule
`enum-fill-takes-no-string-literal` refuses a string literal that fills an `Enum`: in `coalesce`,
where it is one of two values. The walk does not judge the categories of a literal past its bound.

## The Binning Methods And The `cat` Namespace

`bin_intervals`, `bin_quantiles` and `bin_ranks` take a count or a list in one parameter, and
`labels` is a list of strings or `False`, so each is a literal or a list literal of the document.
The tables measure them with no breakpoint or two bins and no label, which says which dtypes of a
column they take. The walk says what each call gives: an `Enum` of the labels or `UInt32`, and with
`include_intervals` a `Struct` of the bin and the two breakpoints beside it. The breakpoints are of
the supertype of the column and the list where both are numeric, and of the column's dtype
otherwise.

| Fact | Owner |
| --- | --- |
| The form of the count, the fractions, the list of breakpoints and the labels | [binning.rs](../../../../crates/dageist-catalog/src/binning.rs) |
| What the column takes of a list of breakpoints, and the dtypes of the result | [walk/binning.rs](../../../../crates/dageist-editor/src/document/walk/binning.rs) |
| The most bins of a count | `MAX_BIN_COUNT` in [limits.rs](../../../../crates/dageist-engine-contract/src/limits.rs) |
| The grids | [binning.rs](../../../../crates/dageist-polars/fuzz/tests/grids/binning.rs), [cat_methods.rs](../../../../crates/dageist-polars/fuzz/tests/grids/cat_methods.rs) |

The data decide the bins of `bin_quantiles`, of `bin_ranks` and of a count of `bin_intervals`, so
Polars takes none of them as a join key. `bins_by_the_data` names them for the rule
`key-is-elementwise`.

The five methods of `cat` that read the strings of the categories panic on a receiver of another
dtype, so `forbids_receiver` refuses each. It also refuses `cat.to` of a `Struct`, on which Polars
panics, and of a `String`, which Polars takes as codes. `cat.physical` gives
the physical dtype that the walk carries, also above the bound on the categories, and `cat.to`
the dtype that the call names, with its categories.

## The Methods Of Lists And Arrays

The entries are in [entries.rs](../../../../crates/dageist-catalog/src/entries.rs), and the
[catalogue reference](../../../../docs/reference/catalogue.md) lists them. The builders follow
Python's builders. `first`, `last`, `item`, `n_unique`, `any`, `all`, `reverse`, `unique` and
`arr.reverse` are an evaluation over the elements of one list, as Python builds them.

The role of a parameter decides how a numeric literal without an explicit dtype adapts to the inner
dtype. `Role::Element` is what `count_matches` counts. `Role::Member` is what `contains` looks
for. `Role::Peer` is the other list of a call that sets two lists beside each other. The `Role`
documentation in [lib.rs](../../../../crates/dageist-catalog/src/lib.rs) tells each meaning.

The calls that take another list are `list.concat`, `list.gather`, the four `list.set_*` methods
and `arr.dot`. The grid [list_pairs.rs](../../../../crates/dageist-polars/fuzz/tests/grids/list_pairs.rs)
holds them to Polars on every pair of classes. The grid
[list_set_nulls.rs](../../../../crates/dageist-polars/fuzz/tests/grids/list_set_nulls.rs)
holds the set methods beside a null. Its documentation tells why a panic of Polars there is a
`Known` line and not a refusal.

A method gives a value for each sub-list, so a `List` column keeps as many values as it has rows.
`explode` gives a value for each element instead. The rule `key-is-elementwise` therefore
refuses `explode` and `list.explode` as a join key, unless an aggregation follows them.

## The Rules Of Lists And Arrays

[refusal.rs](../../../../crates/dageist-engine-contract/src/refusal.rs) documents each rule, and
[rules.rs](../../../../crates/dageist-catalog/src/allowed/rules.rs) holds its statement. These
rules apply to lists and arrays:

| Rule | Subject |
| --- | --- |
| `element-dtype-is-measured`, `element-dtype-is-implemented` | The inner dtypes that the tables measure and that Polars implements |
| `arrays-meet-at-one-width` | Arrays of two widths in arithmetic, `arr.dot` and `list.concat` |
| `flat-number-is-no-list` | A numeric literal without an explicit dtype where a list or an array is needed |
| `array-cut-is-of-a-constant`, `array-cut-keeps-its-dtype` | The offset and length of `arr.head`, `arr.tail` and `arr.slice` with `as_array` |
| `array-interpolate-keeps-its-dtype` | A linear `interpolate` of an `Array`, as `Expr.interpolate` and `LazyFrame.interpolate` run it |
| `array-place-is-in-the-width`, `place-is-not-a-struct` | The index that `get` reads |
| `element-only-in-a-body`, `body-gives-one-column`, `column-in-a-body-meets-the-rows`, `rolling-stands-in-no-element-body`, `arg-sort-by-names-its-first-key` | `element()` and the bodies of `list.eval`, `list.agg`, `list.filter`, `arr.eval`, `arr.agg` and `cumulative_eval` |
| `array-eval-body-is-length-preserving` | A body of `arr.eval` without `as_list` whose [planned height](../../../../crates/dageist-catalog/src/height.rs) is not that of a column |
| `aggregated-body-is-no-constant` | A body of `list.agg`, of `arr.agg` or of `arr.eval` with `as_list` that Polars evaluates once for each element, or of `cumulative_eval` with `min_samples=0` that gives one value for the whole column. The [judge of the catalogue](../../../../crates/dageist-catalog/src/constant_body.rs) reads the body as written, for the walk and the engine. The [check of the plan](../../../../crates/dageist-polars/src/plan_check.rs) of each built step, converted and optimized, carries the memory safety |
| `list-filter-predicate-is-boolean` | The predicate of `list.filter` |
| `cumulative-eval-body-is-scalar`, `cumulative-eval-min-samples-is-unsigned` | The body and `min_samples` of `cumulative_eval` |
| `cumulative-eval-body-keeps-its-dtype` | The calls of a body that Polars can run on no prefix, where another call loses the dtype. [The list](../../../../crates/dageist-catalog/src/kept_dtype.rs) holds the calls that keep it, and its module tells where Polars loses it and how a condition is judged by its parts |
| `cumulative-eval-window-reads-no-column`, `cumulative-eval-body-reads-no-column-in-a-group` | A column that the body of `cumulative_eval` partitions a window of its own by, or reads in a group or window |
| `cumulative-eval-follows-no-scalar-in-a-group` | A scalar before `cumulative_eval` in a group or window. The [check of the plan](../../../../crates/dageist-polars/src/plan_check.rs) carries the memory safety too |

A count of values beside the elements of a sub-array is the elements where it is the width of the
`Array`, or where the walk does not know it at the root of an expression, as for a connected list.
`values-meet-in-count` refuses a written count that differs from a known width.

The data decide some failures. Examples are an index out of bounds, a step of zero and a width
that the lists do not have. A `Known` line of the grid holds each one, with a control that runs
Polars. The tables leave `null_on_oob` unmeasured.

The tables test [panics.rs](../../../../crates/dageist-polars/fuzz/tests/tables/panics.rs) shows
each panic that a rule names, in a process of its own.

## Structs

The tables measure `Struct` on a struct of two fields, `Struct(x: Int64, y: String)`, and judge
every ordinary method by that one class. The same holds for the inner `Struct` of a `List` and an
`Array`. The walk carries what depends on the fields. The module
documentation of [fields.rs](../../../../crates/dageist-editor/src/allowed/fields.rs) tells how.
The function `gives` in that file tells what each call gives of a struct.
[structs.rs](../../../../crates/dageist-editor/src/document/walk/structs.rs) carries the fields
through the walk.

- The walk can lose the fields, for example after a condition whose values are structs. The dtype
  of a call that needs the fields is then unknown to the walk.
- The walk holds each set of fields once, by its index in a list, as it holds a time zone by its
  name. An operand and a method then carry a handle that can be copied.
- `struct.unnest` writes a column for each field, so the call has no single dtype. Polars
  accepts an unnest in a join key where the other side's keys expand to as many columns. The
  tables measured one column, so the walk does not judge such a key.
- `Expr.struct.with_fields`, `Expr.struct.eval` and `polars.field` take a body. The comment before
  `LEFT_OUT` in [left_out.rs](../../../../crates/dageist-catalog/src/left_out.rs) gives the reason
  that they have no entry.

The rules that hold what Polars does of fields are `field-is-of-the-struct`,
`field-names-fit-the-struct`, `one-column-is-needed`, `struct-arithmetic-needs-numbers`,
`to-struct-names-are-distinct`, `struct-is-filled-forward-or-backward` and
`written-names-are-distinct`. Their documentation in
[refusal.rs](../../../../crates/dageist-engine-contract/src/refusal.rs) tells where each is
stricter than Polars. The tests in
[structs.rs](../../../../crates/dageist-polars/fuzz/tests/document/structs.rs) hold the walk to
Polars on the fields of each call, field by field.
