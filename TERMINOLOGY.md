# Terminology

dageist is written for people who work with dataframes professionally. Every
text it shows or holds uses the terms that reader already knows: the view,
refusals and errors, documentation, comments, test names and identifiers.

## The standard

1. **Polars' API and documentation** (`vendor/polars/py-polars`) for anything
   Polars names: dtypes, methods, namespaces, parameters, contexts and engines.
2. **Established data-engineering usage** where Polars has no term.
3. **dageist's own terms**, listed [below](#dageists-own-terms), where neither
   has one.

## Rules

- **Use the standard term. Never paraphrase it.** A term is not replaced by a
  description of what it means.
- **One term per concept, one concept per term**, across every crate, the view
  and the documentation.
- **Write Polars' names as Polars writes them**, in code font where the text
  allows it: `ignore_nulls`, `str.to_datetime`, `Int64`. A parameter's label
  is its Polars name. A hint may explain a name, in standard terms, but does
  not stand in for it.
- **Use no deprecated Polars term** (`min_samples`, not `min_periods`).
- **Write quantities in notation**: `0`, `n >= 1`, `0 < alpha <= 1`,
  `2^64 - 1`, negative, non-zero.
- **A new term enters this file in the change that introduces it.**

## Terms

| Write | Not |
| --- | --- |
| null; `ignore_nulls`, `nulls_last` | empty value, nothing, none |
| NaN (a float value, not a null) | not a number |
| integer; `Int8` … `Int128`, `UInt8` … `UInt128` | whole number |
| float; `Float16`, `Float32`, `Float64` | a number with a fraction, a number |
| numeric (of an integer, a float or a `Decimal`, as in Polars' numeric dtypes); numeric literal (an integer or a float literal) | a number, for a value |
| Boolean | flag, true-or-false value |
| string; `String` | text, a text, texts |
| `Datetime`; naive, time-zone-aware; time unit | moment, a moment of no time zone |
| `Date`, `Time`, `Duration` | a calendar day, a time of day, a length of time |
| `List`, `Array` (fixed width), `Struct` and its fields | a list of one length, a value of several parts |
| sub-list, sub-array (an element of a `List` or `Array` column that is itself a list or an array, as Polars' docstrings write them) | each list, each array, for the value of one row |
| inner dtype (of a `List` or `Array`); width (of an `Array`) | element dtype, the dtype of its elements |
| dtype; supertype | kind, the dtype two values meet in |
| supertype; broadcast; operand | meet, for two values in one operation |
| column (of a frame); field (of a `Struct` only); row | field for a frame's column |
| expression; method; namespace (`str`, `dt`, `list`, `arr`, `bin`, `struct`, `name`) | chain, link, start, piece |
| parameter; argument; literal; literal without an explicit dtype | typed in, written without a dtype |
| list literal (`[1, 2]`, `pl.lit([1, 2])`) | a list typed in |
| context (`select`, `with_columns`, `filter`, `group_by`/`agg`, `over`) | place an expression stands |
| aggregation; elementwise; window function (`over`) | a method that gives one value, a method that keeps the rows |
| scalar (a result that Polars broadcasts); one value per row; one value per group | gives one value, for a scalar |
| index, indices; offset; length | place, places |
| cast; `strict` | converted, read as |
| parse (a string into another dtype: `str.strptime`, `str.to_date`, `str.to_datetime`, `str.to_time`, `str.to_integer`, `str.to_decimal`) | cast, for a string read into another dtype |
| truncate; round; bitwise | cut, bit by bit |
| out of bounds; `null_on_oob` | past the end |
| regular expression, pattern; format string | a text that matches, a text of the form |
| placeholder (`{}` in `f_string` of `pl.format`) | place, for a `{}` of a template |
| Unix epoch | the start of 1970 |
| schema resolution (`collect_schema`); execution (`collect`) | plans the step, runs the rows |
| the in-memory engine, the streaming engine (Polars') | both its engines |
| ambiguous, non-existent (datetimes at a DST transition) | a clock read twice, a clock never read |
| negative; non-zero; zero; empty | below nothing, other than nothing, nothing |

## dageist's own terms

| Term | Meaning |
| --- | --- |
| workspace | A folder holding a graph, its step documents and their history. |
| graph | The directed acyclic graph of nodes on the canvas. |
| node | One source, transform, output or Parameters node in the graph. |
| canvas position; node bounds | Where a node is on the canvas; its position with the width and height it was given. |
| step | One operation on a table inside a transform, such as `join` or `filter`. |
| step document | The stored form of a query: its ordered steps, its start where that is not the connected table, and its writer where it ends in one. |
| query | A start, the steps on it and a writer where it ends in one, as a step document holds them. It names no kind of node. |
| start of a query | What gives the table of the first step: the connected table, an empty table, or a reader. A step document writes it under `start` where it is not the connected table. It is no expression or method, and no node. |
| reader | A call that reads a file and gives the table of the start of a query. In a step document it has an identifier of its own. |
| reader entry | A catalogue entry that a reader calls, such as `polars.scan_parquet`. |
| writer | A call that writes the table of the last step of a query to a file, and ends the query. In a step document it has an identifier of its own. It is no step and no node. |
| writer entry | A catalogue entry that a writer calls, such as `LazyFrame.sink_parquet`. |
| empty table | A table of zero columns and zero rows, as `pl.LazyFrame()` gives. |
| location | The path to a step, to the start or to the writer of a query, or to an expression, argument or element inside one, in a step document. |
| table | The tabular data a source, a transform or a step gives: a Polars `DataFrame` or `LazyFrame`. |
| catalogue | The Polars operations dageist offers, with their parameters. |
| parameter kind | What a parameter of the catalogue holds, such as an expression, a dtype or a pattern. The argument of the parameter has the same kind. |
| held parameter | A parameter of Python's signature that dageist does not offer: it stays at its default, and each argument for it is refused with the reason. |
| insertion point | Where an entry would be added in an expression: the context it is in and what precedes it. |
| root | The function call, connected input or hole that an expression's methods follow. |
| connected input | A table, a value or a list that a step reads from the graph by its name. A connected value is one value. A connected list holds the values of one column of another node's table. |
| receiver | The expression a method is called on. |
| body | An expression that a call evaluates over the elements of a value, such as the `aggregate_function` of `pivot`, where `element()` stands for those elements, or over the fields of a struct, such as an item of `struct.eval`, where `field()` reads a field. |
| step entry | A catalogue entry a step can begin with. |
| syntax unit | One drawn element of an expression in the step editor. |
| part (of a step) | What the step editor draws and a person can act on, such as a method, an entry of pairs or a line of a condition. |
| form (of a part) | What a part holds, which gives the actions on its contents: a word, an expression, a call or a group. |
| place (of a part) | Where a part stands, which gives the actions on the part there: alone in a slot, or an item among others. It is no index and no context. |
| side action | An action on a part that stands at the end of the list of the word that names the part. |
| cast literal | A literal given an explicit dtype, which the engine is asked to cast and check. |
| literal target | What a literal entered in an argument is read into: its dtype or its form. |
| dynamic | Polars' `dyn int` and `dyn float`: the dtype a literal without an explicit dtype keeps through calls until a supertype settles it. |
| context position | A parameter of a step, or a parameter inside an expression, that holds an expression and sets its context. |
| result length | Whether an expression gives a scalar, one value per row or a counted number of values. |
| window grouping | A grouping by `rolling` or `group_by_dynamic` over an index column, and the step that holds it. |
| working window | The rows of a table the engine holds in memory for the view to page through. |
| rule | A named constraint dageist enforces on a step document. |
| refusal | dageist's answer that a step, expression or argument is not valid, with its reason. |
| engine | dageist's process that runs Polars. Polars' own engines are always named in full. |
| measuring frame | The small frame the tables of allowed combinations are measured on. |
| coverage engine | The instrumented fuzzing engine a campaign runs, which proposes inputs and reports coverage; distinct from dageist's engine and Polars' engines. |
| dtype group | A set of dtypes a grid or a rule treats alike, such as the signed integers or the temporal dtypes. |
| host; view | The Tauri application; the React interface it serves. |

## Messages

**A refusal** is shown as three parts:

- **The statement**, fixed for its rule: the constraint, then what to write
  instead, in one or two sentences.
- **The case**: the expression at the refusal's location, and its dtype.
- **Polars' own error**, quoted, where there is one.

```text
`explode` takes `List` or `Array` columns only. Cast the column to a `List`, or remove it from `columns`.
At: quantity (Int64)
Polars: `explode` operation not supported for dtype `Int64`
```

The evidence for a rule stays out of the message: which Polars engine refuses,
whether at schema resolution or execution, on which builds, and how the rule
was measured. It belongs in the rule's code comment, its grid and its `Known`
lines.

**A hint** in a list is a fragment in standard terms that names the result:
"rolling mean over a time-based window", not "average of the values within a
length of time". It starts lowercase and ends without a full stop.

**A label, title or status** names the action and its object, or the state
and what it concerns: "Add a join key", "Required parameter `on` is not set".
It never says "something", "here" or "this" for a thing it could name.
