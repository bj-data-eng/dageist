# Lists, Arrays And Structs

A `List` and an `Array` are classes of their own for each scalar inner dtype. A step follows a
`List(Date)` column as it follows a `Date` column. Each call carries the inner dtype through, so
`first` of a list of `Date` gives a `Date`. A `Struct` is one class for the tables, and the walk
carries its fields beside the class. This reference maps each fact to its owner.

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
| `array-place-is-in-the-width`, `place-is-not-a-struct` | The index that `get` reads |

The data decide some failures. Examples are an index out of bounds, a step of zero and a width
that the lists do not have. A `Known` line of the grid holds each one, with a control that runs
Polars. The tables leave `null_on_oob` unmeasured.

The tables test [panics.rs](../../../../crates/dageist-polars/fuzz/tests/tables/panics.rs) shows
each panic that a rule names, in a process of its own.

## Structs

The tables measure `Struct` on a struct of two fields, `Struct(x: Int64, y: String)`, and judge
every ordinary method by that one class. The walk carries what depends on the fields. The module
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
