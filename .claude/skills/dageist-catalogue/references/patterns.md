# Patterns And The Methods That Take Them

A pattern is a regular expression as Polars reads one. This reference names the source file that holds
each fact about patterns and about the methods that take them. It also tells how to check a change to
one of these methods. [add-entries.md](add-entries.md) tells how to add any entry.

## The Pattern Kind

Polars takes a pattern as an expression, which can be a column of patterns. The catalogue holds a
pattern as a string literal of the pattern kind, and a column of patterns is not offered.

| Fact | Owner |
| --- | --- |
| The kind, and the `literal` option that makes the pattern a literal string | `Kind::Pattern` and `Parameter::literal_parameter` in [lib.rs](../../../../crates/dageist-catalog/src/lib.rs) |
| The parameters `pattern`, `literal` and `strict`, and the reason that `strict` is not offered | `PATTERN`, `PATTERN_OR_LITERAL`, `LITERAL`, `STRICT` and `STRICT_NOT_OFFERED` in [entries.rs](../../../../crates/dageist-catalog/src/entries.rs) |
| The strings of a call that are regular expressions, with the `literal` default of each method | `patterns` in [call.rs](../../../../crates/dageist-catalog/src/call.rs) and the entries in [entries.rs](../../../../crates/dageist-catalog/src/entries.rs) |
| How a string entered into a pattern parameter is read | [literal_reading.rs](../../../../crates/dageist-editor/src/allowed/literal_reading.rs) |

## How Polars Decides That A Pattern Is Valid

The engine asks Polars, so Polars is the only parser of a regular expression.
[`check_pattern`](../../../../crates/dageist-polars/src/questions/pattern.rs) holds the question that it
asks. Its module doc also names the one path of `str.contains` that skips the compile. A change to `check_pattern`
keeps the test `a_pattern_is_asked_of_polars_and_refused_in_its_words_where_it_is_no_regular_expression`
of the [adapter](../../../../crates/dageist-polars/src/catalog/tests/strings.rs) true. This test checks
that Polars refuses each invalid pattern with the same words when a method runs.

The editor refuses an invalid pattern in three places:

- The catalogue build refuses it at the parameter with `BuildError::NotAPattern`, as
  [execution.rs](../../../../crates/dageist-polars/src/execution.rs) holds.
- The walk refuses it with the rule `pattern-is-valid`, in the rule's words followed by Polars'. The
  function `in_polars_words` in
  [refusals.rs](../../../../crates/dageist-editor/src/allowed/offers/judge/refusals.rs) asks Polars for
  each pattern of the call. A step with a half-typed pattern is still a document, so the walk reports the
  step as refused at the pattern, whatever follows it.
- The walk refuses a `^...$` name of a selection of columns, such as `polars.col("^($")`, with the
  same rule. It asks the engine which columns each pattern of a selection matches, by the question
  [`matching_names`](../../../../crates/dageist-polars/src/questions/pattern.rs), and
  [selection.rs](../../../../crates/dageist-editor/src/document/walk/selection.rs) works out the
  columns that the selection takes.

## The Families Of The Methods

The `Family` doc comments in [lib.rs](../../../../crates/dageist-catalog/src/lib.rs) say which family
holds each kind of method that takes a pattern. `swap_method` in
[expressions.rs](../../../../crates/dageist-editor/src/document/edit/expressions.rs) says what a swap
keeps.

## Where Each Fact About A Method Is Held

Each fact has one owner, which this table names.

| Fact | Owner |
| --- | --- |
| The dtype and the refusal of each method for each receiver | [api/catalogue/](../../../../api/catalogue/format.txt), refreshed as [refresh-the-tables.md](refresh-the-tables.md) says |
| The values that `str.find`, `str.count_matches`, `str.extract` and `str.replace` give, with the `group_index` of `str.extract` | [strings.rs](../../../../crates/dageist-polars/src/catalog/tests/strings.rs) of the adapter tests, worked out by hand |
| The `$1`, `${name}` and `$$` of a replacement | `REPLACEMENT` in [entries.rs](../../../../crates/dageist-catalog/src/entries.rs) |
| What Polars refuses of `str.replace` and `str.replace_all` that the tables do not measure, such as a count above 1 | the `Known` lines in [limits.rs](../../../../crates/dageist-polars/fuzz/tests/allowed_fuzz/limits.rs) |
| The dtype of `str.extract_groups`, which is not known until the pattern is: the name of each group, or its number where the group has no name | `names_the_fields_of_the_result` in [lib.rs](../../../../crates/dageist-catalog/src/lib.rs), `pattern_groups` in [pattern.rs](../../../../crates/dageist-polars/src/questions/pattern.rs) and [fields.rs](../../../../crates/dageist-editor/src/allowed/fields.rs), which carries the fields to `struct.field` |
| The reason that `polars.escape_regex` is no entry | [left_out.rs](../../../../crates/dageist-catalog/src/left_out.rs) |

## The Methods That Match Many Patterns

`str.contains_any`, `str.extract_many`, `str.find_many` and `str.replace_many` match a list of literal
strings. No string is parsed as a regular expression, so none is of the pattern kind. They are built as
Python Polars builds them, and the table below names the sources of their facts. Python marks
`extract_many` and `find_many` as unstable, and the catalogue leaves this mark out. `bin.find_many`
matches such a list, or a list of `Binary`, in each binary value, and shares the parameters and the
rule `overlapping-is-not-leftmost`. Its values are in
[binary.rs](../../../../crates/dageist-polars/src/catalog/tests/binary.rs) of the adapter tests, and
its grid is in [bin_methods.rs](../../../../crates/dageist-polars/fuzz/tests/grids/bin_methods.rs).

| Fact | Owner |
| --- | --- |
| The parameters and the form of each list | `MANY_PATTERNS`, `PATTERNS_FOR_THE_COLUMN` and `REPLACE_WITH` in [entries.rs](../../../../crates/dageist-catalog/src/entries.rs) |
| The rules `overlapping-is-not-leftmost`, `replacement-list-meets-the-patterns` and `replacement-lists-hold-no-null`, with the order in which `replace_many` checks its two lists | the doc comments of `Rule` in [refusal.rs](../../../../crates/dageist-engine-contract/src/refusal.rs) |
| The effect of `leftmost`, `overlapping` and `ascii_case_insensitive` on the values | [many_patterns.rs](../../../../crates/dageist-polars/src/catalog/tests/many_patterns.rs) |
| What the grids cross, what they leave out, and each `Known` line, including the panic of `extract_many` with an empty string over multibyte characters | [str_many.rs](../../../../crates/dageist-polars/fuzz/tests/grids/str_many.rs) |

## Check A Change To A Pattern Method

These targets check such a change. The grids run at quick scale, and of them only the
[focused grids](../SKILL.md#run-only-the-focused-grids).
[SKILL.md](../SKILL.md#review-before-the-long-checks) tells when each target runs.

- `grids`, whose [str_many.rs](../../../../crates/dageist-polars/fuzz/tests/grids/str_many.rs) covers
  the methods that match many patterns.
- `document`, whose [patterns.rs](../../../../crates/dageist-polars/fuzz/tests/document/patterns.rs)
  checks what the walk and a run say of the methods that take a pattern.
- `editor_queries`, whose
  [strings.rs](../../../../crates/dageist-polars/fuzz/tests/editor_queries/strings.rs) checks what the
  editor asks about them.
- The tests of [patterns.rs](../../../../crates/dageist-catalog/src/tests/patterns.rs) in
  `dageist-catalog`, which check that each `literal` option belongs to a parameter of the same entry.
