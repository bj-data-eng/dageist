//! The Python Polars items the catalogue does not have an entry for, each with
//! the reason. Together with the entries they are every item of
//! `api/polars/python.txt`; a test proves it, so a new, renamed or removed
//! Polars item shows up as a name to list here or in the entries.

/// Why an item of the inventory in `api/polars/python.txt` has no entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reason {
    /// Polars marks the item deprecated.
    Deprecated,
    /// A parameter takes a Python function. The item belongs to the custom expression language,
    /// and not to an entry.
    TakesPythonFunction,
    /// The item needs an object that exists in Python alone, such as a pyarrow dataset or a Delta
    /// table.
    PythonObject,
    /// The item is not an operation that a step can use. It always raises an error, is Python's
    /// syntax for an operation with its own entry, returns its input, sets state of the Python
    /// process, gives several tables, or runs, reads or shows a query or an expression. The host
    /// runs, reads and shows queries and expressions itself. The comment before `LEFT_OUT` gives
    /// the reason for each item.
    NeverOffered,
    /// A step can use the item, but the catalogue has no entry for it. The number of these items
    /// shows how far the catalogue is from complete.
    NotYetCatalogued,
}

/// One item of the inventory without an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeftOut {
    id: &'static str,
    reason: Reason,
}

impl LeftOut {
    const fn new(id: &'static str, reason: Reason) -> Self {
        Self { id, reason }
    }

    /// The item's name in the inventory, such as `Expr.abs`.
    #[must_use]
    pub const fn id(&self) -> &'static str {
        self.id
    }

    /// Why the item has no entry.
    #[must_use]
    pub const fn reason(&self) -> Reason {
        self.reason
    }
}

/// Every item of the inventory without an entry, ordered by name.
#[must_use]
pub fn left_out() -> &'static [LeftOut] {
    LEFT_OUT
}

// Items marked `NeverOffered`, and why each is not an operation a step could use:
//
// - `LazyFrame.__eq__`, `__ne__`, `__lt__`, `__le__`, `__gt__` and `__ge__` only raise a
//   `TypeError`: a lazy frame has no value to compare until it is collected.
// - `LazyFrame.__contains__` is Python's `in`: it asks whether a column name is in the schema and
//   gives a bool, not a table or an expression.
// - `LazyFrame.__getitem__` is Python's subscript syntax for `LazyFrame.slice`, which has its own
//   entry; it supports no other subscript.
// - `LazyFrame.clone` and `LazyFrame.lazy` return the frame they are given, unchanged.
// - `LazyFrame.collect`, `collect_async`, `collect_batches`, `execute`, and `polars.collect_all`
//   and `collect_all_async` run a query and hand the rows to Python. The host runs queries and
//   reads their rows itself.
// - `LazyFrame.collect_schema`, `columns`, `dtypes`, `schema` and `width` read a schema, which the
//   host reads itself to know what each step gives.
// - `LazyFrame.explain`, `show`, `show_graph`, `inspect` and `polars.explain_all` print, draw or
//   describe a plan or its rows and leave the table as it was.
// - `LazyFrame.describe` runs a query and hands Python a table of statistics of its rows, and
//   `LazyFrame.remote` hands a query to a client that exists in Python alone, which runs it on a
//   cluster.
// - `LazyFrame.serialize` and `Expr.meta.serialize` give a plan or an expression as bytes or a
//   string for Python to keep, or write it to a file. A workspace keeps a step document itself.
// - The readers of `Expr.meta` give Python a value that says what an expression is, and not an
//   expression: `eq` and `ne`, with `__eq__` and `__ne__`, Python's `==` and `!=` for them, say
//   whether two expressions are the same; `has_multiple_outputs`, `is_column`,
//   `is_column_selection`, `is_known_length`, `is_length_preserving`, `is_literal`,
//   `is_regex_projection`, `is_row_separable` and `is_scalar` give a bool; `output_name` gives a
//   name, and where the schema decides it raises or, if asked not to, gives `None`, `root_names`
//   the names of the columns an expression reads and `pop` the inputs of its last call, the
//   expression the call follows and those it is given. Python works each out when it is called, so
//   a step would see only the value. The walk reads an expression itself to know what each step
//   gives.
// - `Expr.meta.tree_format` and `show_graph` print or draw an expression, or give it as a string,
//   as `LazyFrame.explain` and `show_graph` do a plan.
// - `Expr.meta.as_expression` returns the expression it is given, unchanged.
// - `Expr.meta.as_selector` gives the selection it is given again, and raises for every other
//   expression. `col("a")` becomes the selector of the column `a`, which gives the same column.
// - `Expr.meta.undo_aliases` gives the expression it is given without its `alias` and `name` calls.
//   Python applies it to an expression that it holds. A step document holds the expression itself,
//   so it is written without these calls.
// - `Expr.deserialize` and `LazyFrame.deserialize` read an expression or a plan that Python keeps
//   as bytes or in a file, the inverse of `Expr.meta.serialize` and `LazyFrame.serialize`. A step
//   document is the form that a workspace keeps, and the walk cannot judge a plan it reads from a
//   file.
// - `LazyFrame.cache` gives the same rows and schema as the frame it is given. It is a hint for how
//   Polars runs a plan that uses the frame more than once, and the host runs the plans.
// - `polars.set_random_seed` returns `None` and sets the random seed of the Python process. The
//   calls that draw at random, such as `Expr.shuffle` and `Expr.sample`, take `seed`.
// - `polars.self_dtype` gives the dtype of the expression that a Python function is applied to, in
//   the `return_dtype` of that function. Anywhere a step can write it, Polars refuses it.
// - `polars.align_frames` returns a list of tables, one for each table it is given. A step gives
//   one table. Each of these tables is made by joins, a sort and a select, which have entries of
//   their own.
// - `Expr.inspect` prints the values of an expression and gives them back as they were, as
//   `LazyFrame.inspect` does the rows of a table. Python builds it from a Python function.
// - The dunder methods of `Expr` are Python's operator syntax, `+`, `~`, `<` and the rest. Each
//   spells an operation that has its own entry, and offering both would show one operation twice:
//   - `__add__`, `__sub__`, `__mul__`, `__truediv__`, `__floordiv__`, `__mod__` and `__pow__` spell
//     `Expr.add`, `sub`, `mul`, `truediv`, `floordiv`, `mod` and `pow`;
//   - `__neg__` spells `Expr.neg` and `__abs__`, which is Python's `abs(expr)`, `Expr.abs`;
//   - `__and__`, `__or__` and `__xor__` spell `Expr.and_`, `or_` and `xor`, and `__invert__`,
//     Python's `~`, spells `Expr.not_`;
//   - `__eq__`, `__ne__`, `__lt__`, `__le__`, `__gt__` and `__ge__` spell `Expr.eq`, `ne`, `lt`,
//     `le`, `gt` and `ge`;
//   - the reflected forms, `__radd__`, `__rsub__`, `__rmul__`, `__rtruediv__`, `__rfloordiv__`,
//     `__rmod__`, `__rpow__`, `__rand__`, `__ror__` and `__rxor__`, are the same operations with
//     the sides swapped, which is what Python does when the value on the left of the operator is
//     not an expression. A step puts a value on the left by making that value the root of its
//     expression, as `lit(2)` and then `Expr.sub`, so each reflected form is the entry of its own
//     operation with the expression on the other side;
//   - `__pos__` returns the expression it is given, as `LazyFrame.clone` returns its frame.
// - `Expr.list.__getitem__` is Python's subscript for `Expr.list.get`, which has its own entry; a
//   subscript by an expression or an index is the same call as `get`.
// - `polars.escape_regex` gives a Python string, the string with the characters of a pattern
//   escaped, and not an expression, so no root function of the catalogue is its form. What a step
//   needs of it is there already: every method that takes a pattern takes `literal`, which matches
//   the pattern as a literal string, and `Expr.str.escape_regex` escapes the strings of a column or
//   a literal.
// - The functions of the names of columns that Python writes as a shorter way to the method of a
//   column, `polars.sum`, `mean`, `min`, `max`, `median`, `std`, `var`, `quantile`, `n_unique`,
//   `approx_n_unique`, `head`, `tail`, `cum_sum`, `cum_count`, `count`, `implode` and `any`, are
//   `polars.col` of the names followed by the method of the same name, as Python's source writes
//   them: `sum(*names)` is `col(*names).sum()`, `quantile(column, quantile, interpolation)` is
//   `col(column).quantile(quantile, interpolation)`, and so on. The spelling gives the same
//   expression as the two entries it stands for, `polars.col` and the method, which are offered, so
//   offering both would show one operation twice. `polars.count` without a name is refused by
//   Python, which counts nothing without a column. `polars.all` and `exclude` are entries and not
//   spellings: given no name, `all()` reads the columns of the table as a whole, as the wildcard
//   `col("*")`, and `exclude` is always the wildcard without the names it is given. Given names,
//   Python writes `col(*names).all(ignore_nulls=ignore_nulls)`, which the entry builds the same way
//   and does not offer, as for `polars.first`. `polars.first` and `last` are entries: given no
//   name, each is the selector of the first or the last column of the table, which `polars.col` and
//   `Expr.first` have no form for, and given names Python writes `col(*names).first()` or
//   `.last()`, which the entry builds the same way and does not offer, for the two entries it is
//   made of are offered already.
// - `polars.arange` is Python's `int_range` under another name: it takes the same `start`, `end`,
//   `step`, `dtype` and `eager` with the same defaults and returns `int_range` of them, so offering
//   both would show one operation twice.
// - `polars.merge_sorted` takes the tables as a list and merges them two at a time by
//   `LazyFrame.merge_sorted`, which is the step: a step is a method of the table before it, and
//   each further table is merged by a further step.
//
// Items marked `NotYetCatalogued` that wait for something, and what:
//
// - `Expr.interpolate` gives as many values as it follows, but whether Polars takes a column
//   depends on its rows: it interpolates a column of `Boolean` that holds no null to a `Float64`
//   and panics on one that holds a null, and the method `nearest` does the same for strings and
//   arrays, where the tables measured the sample's rows, which hold a null, and refuse them. A
//   column that holds no null is accepted by Polars and refused by the tables, so it waits for a
//   way to say that a column holds no null.
// - `Expr.interpolate_by` refuses a key that holds a null at execution, with "null values in `by`
//   column are not yet supported", which no dtype tells, and `Expr.interpolate` is accepted or
//   refused by the rows alike, as the note before it says: they wait for a way to say that a column
//   holds no null.
// - `Expr.item` gives the single value of an expression and refuses one that has none or more than
//   one, with "aggregation 'item' expected a single value, got 4 values". The shapes of the walk
//   say when it is accepted without the rows: after a scalar, which it gives again, and after a
//   count of exactly one; and when it is refused: after a count of more than one, and after none
//   unless `allow_empty` says so. What it is for is to find out that a table holds one row, and the
//   rows are no shape of the walk: the editor, which is strict where the data decide, would refuse
//   it there, so what it would accept is a call that gives back the value it is given. It waits for
//   a way to say how many rows a table has; `allow_empty` only admits a table of no rows.
// - `Expr.struct.with_fields`, `Expr.struct.eval` and `polars.field` take a body whose `field(...)`
//   reads the fields of the one struct it is a body of, the shape that `list.eval` is of lists: a
//   position that no table is measured in and that gives what its body gives. They wait for the
//   body shape, which the walk does not have, though it now carries the fields of a struct for the
//   body to read. `polars.struct_with_fields` builds a dtype expression, which is no expression of
//   a step.
// - The methods of `Expr.list` and `Expr.arr` that are left take more than the list or the array
//   they follow, and wait for what each takes. The methods that take no expression argument, a
//   value, an index, a count, a separator or another list are catalogued, on a column of every
//   inner dtype:
//   - `list.agg`, `eval` and `filter` and `arr.agg` and `eval` take a body whose `element()` is one
//     list's elements, a position that no table is measured in and that gives what its body gives;
//     `list.item` is the body `element().item()`;
//   - `list.to_map` gives a dtype that is not a class.
// - `polars.concat` takes several tables, which are no receiver of a step: a step is a method of
//   the table before it, and a function that gives a table from a list of them is not an entry of
//   any applies-to the catalogue has.
//
// Forms of a catalogued parameter that wait:
//
// - `columns` and `more_columns` of `Expr.exclude` and `polars.exclude` take in Python a name or a
//   dtype, and not both. The catalogue takes the names. A dtype, where a class such as
//   `pl.Datetime` stands for every time unit and time zone, waits for a parameter that holds names
//   or dtypes.
// - `missing_columns`, `missing_struct_fields`, `extra_struct_fields`, `integer_cast` and
//   `float_cast` of `LazyFrame.match_to_schema` take in Python a word or a mapping of a column to a
//   word, and `missing_columns` also an expression, for one column or for all. The catalogue takes
//   the word. The mapping waits for a parameter that holds one word, or a word for each column, and
//   the expression for a form of the parameter that holds an expression.
// - `dtype` of `Expr.str.json_decode` takes in Python a `Struct`, which a JSON object is read as,
//   and a dtype expression such as `pl.dtype_of("a")`. The catalogue takes a dtype that a step
//   document writes. A `Struct` waits for a word for it, and the expression for dtype expressions.
// - `ambiguous` of `Expr.str.strptime` and `to_datetime`, as of `Expr.dt.replace`,
//   `replace_time_zone` and `polars.datetime`, takes in Python one of its words or an expression,
//   which reads a word for each row. The catalogue takes the word, a choice, and the expression
//   waits for a way to give a column of words where a choice stands.
const LEFT_OUT: &[LeftOut] = &[
    LeftOut::new("Expr.__abs__", Reason::NeverOffered),
    LeftOut::new("Expr.__add__", Reason::NeverOffered),
    LeftOut::new("Expr.__and__", Reason::NeverOffered),
    LeftOut::new("Expr.__eq__", Reason::NeverOffered),
    LeftOut::new("Expr.__floordiv__", Reason::NeverOffered),
    LeftOut::new("Expr.__ge__", Reason::NeverOffered),
    LeftOut::new("Expr.__gt__", Reason::NeverOffered),
    LeftOut::new("Expr.__invert__", Reason::NeverOffered),
    LeftOut::new("Expr.__le__", Reason::NeverOffered),
    LeftOut::new("Expr.__lt__", Reason::NeverOffered),
    LeftOut::new("Expr.__mod__", Reason::NeverOffered),
    LeftOut::new("Expr.__mul__", Reason::NeverOffered),
    LeftOut::new("Expr.__ne__", Reason::NeverOffered),
    LeftOut::new("Expr.__neg__", Reason::NeverOffered),
    LeftOut::new("Expr.__or__", Reason::NeverOffered),
    LeftOut::new("Expr.__pos__", Reason::NeverOffered),
    LeftOut::new("Expr.__pow__", Reason::NeverOffered),
    LeftOut::new("Expr.__radd__", Reason::NeverOffered),
    LeftOut::new("Expr.__rand__", Reason::NeverOffered),
    LeftOut::new("Expr.__rfloordiv__", Reason::NeverOffered),
    LeftOut::new("Expr.__rmod__", Reason::NeverOffered),
    LeftOut::new("Expr.__rmul__", Reason::NeverOffered),
    LeftOut::new("Expr.__ror__", Reason::NeverOffered),
    LeftOut::new("Expr.__rpow__", Reason::NeverOffered),
    LeftOut::new("Expr.__rsub__", Reason::NeverOffered),
    LeftOut::new("Expr.__rtruediv__", Reason::NeverOffered),
    LeftOut::new("Expr.__rxor__", Reason::NeverOffered),
    LeftOut::new("Expr.__sub__", Reason::NeverOffered),
    LeftOut::new("Expr.__truediv__", Reason::NeverOffered),
    LeftOut::new("Expr.__xor__", Reason::NeverOffered),
    LeftOut::new("Expr.arr.agg", Reason::NotYetCatalogued),
    LeftOut::new("Expr.arr.eval", Reason::NotYetCatalogued),
    LeftOut::new("Expr.bin.contains", Reason::NotYetCatalogued),
    LeftOut::new("Expr.bin.decode", Reason::NotYetCatalogued),
    LeftOut::new("Expr.bin.encode", Reason::NotYetCatalogued),
    LeftOut::new("Expr.bin.ends_with", Reason::NotYetCatalogued),
    LeftOut::new("Expr.bin.find", Reason::NotYetCatalogued),
    LeftOut::new("Expr.bin.find_many", Reason::NotYetCatalogued),
    LeftOut::new("Expr.bin.get", Reason::NotYetCatalogued),
    LeftOut::new("Expr.bin.head", Reason::NotYetCatalogued),
    LeftOut::new("Expr.bin.reinterpret", Reason::NotYetCatalogued),
    LeftOut::new("Expr.bin.size", Reason::NotYetCatalogued),
    LeftOut::new("Expr.bin.slice", Reason::NotYetCatalogued),
    LeftOut::new("Expr.bin.starts_with", Reason::NotYetCatalogued),
    LeftOut::new("Expr.bin.tail", Reason::NotYetCatalogued),
    LeftOut::new("Expr.bin_intervals", Reason::NotYetCatalogued),
    LeftOut::new("Expr.bin_quantiles", Reason::NotYetCatalogued),
    LeftOut::new("Expr.bin_ranks", Reason::NotYetCatalogued),
    LeftOut::new("Expr.cat.ends_with", Reason::NotYetCatalogued),
    LeftOut::new("Expr.cat.len_bytes", Reason::NotYetCatalogued),
    LeftOut::new("Expr.cat.len_chars", Reason::NotYetCatalogued),
    LeftOut::new("Expr.cat.physical", Reason::NotYetCatalogued),
    LeftOut::new("Expr.cat.slice", Reason::NotYetCatalogued),
    LeftOut::new("Expr.cat.starts_with", Reason::NotYetCatalogued),
    LeftOut::new("Expr.cat.to", Reason::NotYetCatalogued),
    LeftOut::new("Expr.cumulative_eval", Reason::NotYetCatalogued),
    LeftOut::new("Expr.cut", Reason::Deprecated),
    LeftOut::new("Expr.deserialize", Reason::NeverOffered),
    LeftOut::new("Expr.ext.storage", Reason::NotYetCatalogued),
    LeftOut::new("Expr.ext.to", Reason::NotYetCatalogued),
    LeftOut::new("Expr.inspect", Reason::NeverOffered),
    LeftOut::new("Expr.interpolate", Reason::NotYetCatalogued),
    LeftOut::new("Expr.interpolate_by", Reason::NotYetCatalogued),
    LeftOut::new("Expr.item", Reason::NotYetCatalogued),
    LeftOut::new("Expr.list.__getitem__", Reason::NeverOffered),
    LeftOut::new("Expr.list.agg", Reason::NotYetCatalogued),
    LeftOut::new("Expr.list.eval", Reason::NotYetCatalogued),
    LeftOut::new("Expr.list.filter", Reason::NotYetCatalogued),
    LeftOut::new("Expr.list.item", Reason::NotYetCatalogued),
    LeftOut::new("Expr.list.to_map", Reason::NotYetCatalogued),
    LeftOut::new("Expr.map.contains_key", Reason::NotYetCatalogued),
    LeftOut::new("Expr.map.entries", Reason::NotYetCatalogued),
    LeftOut::new("Expr.map.get", Reason::NotYetCatalogued),
    LeftOut::new("Expr.map.keys", Reason::NotYetCatalogued),
    LeftOut::new("Expr.map.len", Reason::NotYetCatalogued),
    LeftOut::new("Expr.map.values", Reason::NotYetCatalogued),
    LeftOut::new("Expr.map_batches", Reason::TakesPythonFunction),
    LeftOut::new("Expr.map_elements", Reason::TakesPythonFunction),
    LeftOut::new("Expr.meta.__eq__", Reason::NeverOffered),
    LeftOut::new("Expr.meta.__ne__", Reason::NeverOffered),
    LeftOut::new("Expr.meta.as_expression", Reason::NeverOffered),
    LeftOut::new("Expr.meta.as_selector", Reason::NeverOffered),
    LeftOut::new("Expr.meta.eq", Reason::NeverOffered),
    LeftOut::new("Expr.meta.has_multiple_outputs", Reason::NeverOffered),
    LeftOut::new("Expr.meta.is_column", Reason::NeverOffered),
    LeftOut::new("Expr.meta.is_column_selection", Reason::NeverOffered),
    LeftOut::new("Expr.meta.is_known_length", Reason::NeverOffered),
    LeftOut::new("Expr.meta.is_length_preserving", Reason::NeverOffered),
    LeftOut::new("Expr.meta.is_literal", Reason::NeverOffered),
    LeftOut::new("Expr.meta.is_regex_projection", Reason::NeverOffered),
    LeftOut::new("Expr.meta.is_row_separable", Reason::NeverOffered),
    LeftOut::new("Expr.meta.is_scalar", Reason::NeverOffered),
    LeftOut::new("Expr.meta.ne", Reason::NeverOffered),
    LeftOut::new("Expr.meta.output_name", Reason::NeverOffered),
    LeftOut::new("Expr.meta.pop", Reason::NeverOffered),
    LeftOut::new("Expr.meta.root_names", Reason::NeverOffered),
    LeftOut::new("Expr.meta.serialize", Reason::NeverOffered),
    LeftOut::new("Expr.meta.show_graph", Reason::NeverOffered),
    LeftOut::new("Expr.meta.tree_format", Reason::NeverOffered),
    LeftOut::new("Expr.meta.undo_aliases", Reason::NeverOffered),
    LeftOut::new("Expr.name.map", Reason::TakesPythonFunction),
    LeftOut::new("Expr.name.map_fields", Reason::TakesPythonFunction),
    LeftOut::new("Expr.pipe", Reason::TakesPythonFunction),
    LeftOut::new("Expr.pipe_with_dtype", Reason::TakesPythonFunction),
    LeftOut::new("Expr.qcut", Reason::Deprecated),
    LeftOut::new("Expr.rolling", Reason::NotYetCatalogued),
    LeftOut::new("Expr.rolling_map", Reason::TakesPythonFunction),
    LeftOut::new("Expr.str.decode", Reason::NotYetCatalogued),
    LeftOut::new("Expr.struct.eval", Reason::NotYetCatalogued),
    LeftOut::new("Expr.struct.with_fields", Reason::NotYetCatalogued),
    LeftOut::new("LazyFrame.__contains__", Reason::NeverOffered),
    LeftOut::new("LazyFrame.__eq__", Reason::NeverOffered),
    LeftOut::new("LazyFrame.__ge__", Reason::NeverOffered),
    LeftOut::new("LazyFrame.__getitem__", Reason::NeverOffered),
    LeftOut::new("LazyFrame.__gt__", Reason::NeverOffered),
    LeftOut::new("LazyFrame.__le__", Reason::NeverOffered),
    LeftOut::new("LazyFrame.__lt__", Reason::NeverOffered),
    LeftOut::new("LazyFrame.__ne__", Reason::NeverOffered),
    LeftOut::new("LazyFrame.cache", Reason::NeverOffered),
    LeftOut::new("LazyFrame.clone", Reason::NeverOffered),
    LeftOut::new("LazyFrame.collect", Reason::NeverOffered),
    LeftOut::new("LazyFrame.collect_async", Reason::NeverOffered),
    LeftOut::new("LazyFrame.collect_batches", Reason::NeverOffered),
    LeftOut::new("LazyFrame.collect_schema", Reason::NeverOffered),
    LeftOut::new("LazyFrame.columns", Reason::NeverOffered),
    LeftOut::new("LazyFrame.describe", Reason::NeverOffered),
    LeftOut::new("LazyFrame.deserialize", Reason::NeverOffered),
    LeftOut::new("LazyFrame.dtypes", Reason::NeverOffered),
    LeftOut::new("LazyFrame.execute", Reason::NeverOffered),
    LeftOut::new("LazyFrame.explain", Reason::NeverOffered),
    LeftOut::new("LazyFrame.from_lazyframe_resolver", Reason::PythonObject),
    LeftOut::new("LazyFrame.group_by_dynamic", Reason::NotYetCatalogued),
    LeftOut::new("LazyFrame.inspect", Reason::NeverOffered),
    LeftOut::new("LazyFrame.interpolate", Reason::NotYetCatalogued),
    LeftOut::new("LazyFrame.join_where", Reason::NotYetCatalogued),
    LeftOut::new("LazyFrame.lazy", Reason::NeverOffered),
    LeftOut::new("LazyFrame.map_batches", Reason::TakesPythonFunction),
    LeftOut::new("LazyFrame.pipe", Reason::TakesPythonFunction),
    LeftOut::new("LazyFrame.pipe_with_schema", Reason::TakesPythonFunction),
    LeftOut::new("LazyFrame.remote", Reason::NeverOffered),
    LeftOut::new("LazyFrame.rolling", Reason::NotYetCatalogued),
    LeftOut::new("LazyFrame.schema", Reason::NeverOffered),
    LeftOut::new("LazyFrame.serialize", Reason::NeverOffered),
    LeftOut::new("LazyFrame.show", Reason::NeverOffered),
    LeftOut::new("LazyFrame.show_graph", Reason::NeverOffered),
    LeftOut::new("LazyFrame.sink_batches", Reason::TakesPythonFunction),
    LeftOut::new("LazyFrame.sink_csv", Reason::NotYetCatalogued),
    LeftOut::new("LazyFrame.sink_delta", Reason::PythonObject),
    LeftOut::new("LazyFrame.sink_iceberg", Reason::PythonObject),
    LeftOut::new("LazyFrame.sink_ipc", Reason::NotYetCatalogued),
    LeftOut::new("LazyFrame.sink_ndjson", Reason::NotYetCatalogued),
    LeftOut::new("LazyFrame.sink_parquet", Reason::NotYetCatalogued),
    LeftOut::new("LazyFrame.sql", Reason::NotYetCatalogued),
    LeftOut::new("LazyFrame.width", Reason::NeverOffered),
    LeftOut::new("LazyGroupBy.map_groups", Reason::TakesPythonFunction),
    LeftOut::new("polars.align_frames", Reason::NeverOffered),
    LeftOut::new("polars.any", Reason::NeverOffered),
    LeftOut::new("polars.approx_n_unique", Reason::NeverOffered),
    LeftOut::new("polars.arange", Reason::NeverOffered),
    LeftOut::new("polars.collect_all", Reason::NeverOffered),
    LeftOut::new("polars.collect_all_async", Reason::NeverOffered),
    LeftOut::new("polars.concat", Reason::NotYetCatalogued),
    LeftOut::new("polars.count", Reason::NeverOffered),
    LeftOut::new("polars.cum_count", Reason::NeverOffered),
    LeftOut::new("polars.cum_fold", Reason::TakesPythonFunction),
    LeftOut::new("polars.cum_reduce", Reason::TakesPythonFunction),
    LeftOut::new("polars.cum_sum", Reason::NeverOffered),
    LeftOut::new("polars.dtype_of", Reason::NotYetCatalogued),
    LeftOut::new("polars.escape_regex", Reason::NeverOffered),
    LeftOut::new("polars.explain_all", Reason::NeverOffered),
    LeftOut::new("polars.field", Reason::NotYetCatalogued),
    LeftOut::new("polars.fold", Reason::TakesPythonFunction),
    LeftOut::new("polars.head", Reason::NeverOffered),
    LeftOut::new("polars.implode", Reason::NeverOffered),
    LeftOut::new("polars.map_batches", Reason::TakesPythonFunction),
    LeftOut::new("polars.map_groups", Reason::TakesPythonFunction),
    LeftOut::new("polars.max", Reason::NeverOffered),
    LeftOut::new("polars.mean", Reason::NeverOffered),
    LeftOut::new("polars.median", Reason::NeverOffered),
    LeftOut::new("polars.merge_sorted", Reason::NeverOffered),
    LeftOut::new("polars.min", Reason::NeverOffered),
    LeftOut::new("polars.n_unique", Reason::NeverOffered),
    LeftOut::new("polars.pipe_with_dtype", Reason::TakesPythonFunction),
    LeftOut::new("polars.quantile", Reason::NeverOffered),
    LeftOut::new("polars.reduce", Reason::TakesPythonFunction),
    LeftOut::new("polars.scan_arrow_c_stream", Reason::PythonObject),
    LeftOut::new("polars.scan_csv", Reason::TakesPythonFunction),
    LeftOut::new("polars.scan_database", Reason::PythonObject),
    LeftOut::new("polars.scan_delta", Reason::PythonObject),
    LeftOut::new("polars.scan_external_reader", Reason::PythonObject),
    LeftOut::new("polars.scan_iceberg", Reason::PythonObject),
    LeftOut::new("polars.scan_ipc", Reason::NotYetCatalogued),
    LeftOut::new("polars.scan_lance", Reason::PythonObject),
    LeftOut::new("polars.scan_lines", Reason::NotYetCatalogued),
    LeftOut::new("polars.scan_ndjson", Reason::NotYetCatalogued),
    LeftOut::new("polars.scan_parquet", Reason::NotYetCatalogued),
    LeftOut::new("polars.scan_pyarrow_dataset", Reason::PythonObject),
    LeftOut::new("polars.select", Reason::NotYetCatalogued),
    LeftOut::new("polars.self_dtype", Reason::NeverOffered),
    LeftOut::new("polars.set_random_seed", Reason::NeverOffered),
    LeftOut::new("polars.sql_expr", Reason::NotYetCatalogued),
    LeftOut::new("polars.std", Reason::NeverOffered),
    LeftOut::new("polars.struct_with_fields", Reason::NotYetCatalogued),
    LeftOut::new("polars.sum", Reason::NeverOffered),
    LeftOut::new("polars.tail", Reason::NeverOffered),
    LeftOut::new("polars.union", Reason::NotYetCatalogued),
    LeftOut::new("polars.var", Reason::NeverOffered),
];
