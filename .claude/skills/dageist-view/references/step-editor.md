# The Decisions Of The Step Editor

The step editor draws the steps of a transform node and runs on the engine. The decisions below
hold for the editor and for the core that it asks. [The view structure](view-structure.md) says
which package owns the editor. Where a file draws or decides a point, the section links to it.

## Two Windows

The table is the center of the main window. The steps stand in a list down its right side, and
each step shows its head, such as "Sort table by `column`". A choice in the list shows the
rows after that step. A drag moves a step to another position in the list.

The steps are edited in a window of their own. A button opens it, and so does a double click on a
step. It shows every step written out beside the same list. The step chosen in either window is
the step whose rows the table shows. A change in one window shows in the other at once.
[`StepsWorkspace.tsx`](../../../../ui/packages/steps/src/StepsWorkspace.tsx) draws the first window,
and [`StepsWindow.tsx`](../../../../ui/packages/steps/src/StepsWindow.tsx) draws the second.

## Words

A step is named for what it does to the table. Examples are Add column, Filter table, Sort table,
Group table, Select, Rename, Join table and Pivot table. The `head` of each entry in
[`en.toml`](../../../../crates/dageist-editor/src/catalog/en.toml) holds the name. A method keeps
its Polars name, such as `shift`, `cum_sum` or `over`, because a plainer word only renames it.
A dtype is always shown by its exact name, such as `Int64`, because dtypes decide which tables and
values a call can combine.

## Text, Not Boxes

A step is written as a line of code in a monospaced face. A word that can be changed is drawn as
its letters in the color of what it names. The things that a word can name are a column, a
method, a value, a comparison and a connected input. The words `when`, `then` and `otherwise` all
have the color of a method, although only `when` can be pressed. A word has no fill, bracket, rail or
animation. The pointer changes one thing: a word that can be pressed gets a faint flat fill.

The code face has no ligatures. Two signs side by side stay two signs, so `==` is drawn as two
equals signs.

## One Click, One List

A click marks a word and opens a searched list of what the word can be changed to. The list has
groups from the shortest to the longest. A choice that does not fit says why.

The top of the list says what is known about the word:

- For a column, its dtype and the step that it comes from.
- For a method, what it does and the dtypes that it turns into each other.
- For a step, its Polars text.

The foot of the list holds what can be done to the thing that the word names, such as adding after
the thing and taking it away.
[The table of parts](what-the-editor-cannot-express.md#the-table-of-parts) says which actions each
thing has. The name of a step stands for the step, and the name of
a method stands for the method. The sign of a comparison stands for its line. The `=` of a new
column, a named key or a named aggregate stands for the name and what it holds. The root of an
expression stands for the expression. A faint `step` after the last step adds a step there.

A column, a connected input, a value or a function at the root of an expression can be changed to
another of these where it stands, and the methods after it stay. The list of a function offers no typed
value. A `when`, `element` and the column of a comparison have lists of their own.

## Expressions

An expression is a root followed by methods, each behind a caret. It can stand wherever a
value can. These places are what a new column holds, the position after `then` and `otherwise`,
and a line of a condition. A column becomes the root of an expression when a
method is added after it.

The methods of an expression stand on one line with its root where all of them fit there. Where they
do not, or where one of them holds lines of its own, such as those of a `when`, each method has a
line of its own, set in. A method that is wider than the row wraps after its caret. A drag of the
name of a method moves the method. A function such as `when` is not called on a value, so it stands
only at the root of an expression.
[`Expression.tsx`](../../../../ui/packages/steps/src/Expression.tsx) draws an expression.

## An Expression Inside Another

An expression that a method or a function is given is written out where it stands, at any depth. Each
word of it does what the same word does elsewhere. No sign stands for an expression that is not shown.

- **In a method:** An expression with methods, or a `when`, stands in round brackets, as in
  `quantity › mul (unit_price › mul 1.2)`. What follows the brackets belongs to the outer expression.
- **In a function:** What a function is given stands in round brackets directly after its name, as in
  `duration(days=quantity)`. A function that is given nothing, such as `len`, has none.
- **On the line or on lines:** The brackets and what is in them stand on the line where they fit. Where
  they do not, what is in them has lines of its own, set in, and the closing bracket stands below them.
  This is always so for a `when`. It is also so for a function that is given several things, one of
  which is more than one word. No comma stands between lines.
- **The faint `+`:** In a function, `+ value` adds a value. In a method or a step, a `+` directly after
  the last word of a list adds an item to that list. After a bracket, a comma or the `+` of another
  list it says what it adds, as `+ predicate`, `+ key` and `+ entry` do.

[`arguments.ts`](../../../../ui/packages/steps/src/model/arguments.ts) and
[`rootFunctions.ts`](../../../../ui/packages/steps/src/model/rootFunctions.ts) hold these rules, and
[`arrange.ts`](../../../../ui/packages/design/src/arrange.ts) measures the room.

## Punctuation

What a call is given is written by the conventions of Python, as in the text form of a step. The text
form also leaves out the name of a further argument that Python needs, which the editor writes.

- **Position and name:** The first argument stands without its name, unless Python takes it only by
  its name. So do the arguments of a starred parameter that follow it, such as the further keys of
  `over`. Every other argument is `name=value`, with no space around the equals sign. An option on a
  line of its own always has its name, and so has one that waits for its value. In the brackets of a
  function, only the values of a list stand without a name. Before keyword
  arguments, such as the constraints of a filter, the name of their parameter stands as a word.
- **Commas:** A comma stands between two things on one line, directly after the first.
- **Brackets:** Several things of one argument stand in square brackets where the argument has its
  name, or where another argument follows it on the line. One thing stands alone. The arguments of a
  starred parameter without its name need no brackets. A closing bracket stays with the last word
  before it where a line has room for both.
- **Dictionaries:** Pairs are `key: value`, and stand in curly brackets under the same rule. A value
  for each key of a sort is written so too, beside its key, though Python takes a list there. One
  value for every key is written once.
- **Booleans:** They are `True` and `False`. A `week_mask` is added as its default, written in full: a
  Boolean for each of the seven days, Monday first. A click on a Boolean opens the list of `True` and
  `False`, and a pick there changes that day. The editor keeps the mask at seven days: it takes no day
  away and draws no faint `+` after the last one. For a mask of another length, which a document can
  hold, it offers only what brings the mask to seven.
- **An argument that is not given:** It is not written. The list of the name of the method adds it,
  and takes it away again, but not an argument that the method needs. An option that is not starred
  goes away with its last item or column. Where the editor draws such an option that a document
  gives with no items, it is `[]`, because Polars does not read it as an option that is not given. A
  slot waits for an argument that the method needs and that is not given. A slot also waits for the
  first argument where the engine puts the problem of the step at the method itself, as at an `over`
  with no keys and no order.

The equals sign between a new name and its expression has a space on each side, as an assignment has.
A name and its equals sign go to the next line with the value, where a line would part them. A value
stands under its name where a word of the value has no room beside it.
The words `by` and `on` of Sort table, Group table and Join table belong to the name of the step.
[`arguments.ts`](../../../../ui/packages/steps/src/model/arguments.ts) holds the rules of names and
brackets.

## A Row With Little Room

A word goes to the next line whole. A word that is wider than a line wraps within itself, and a name
that is typed ends with an ellipsis until it is edited. What the step gives, at the end of its row,
goes to a line of its own where the code would have less than 320 pixels beside it.

## What A Step Gives

The end of a row says how many rows and columns the step gives, and lists the columns that it adds,
replaces and removes when it is pressed. A filter says how many rows it keeps instead, a step that
groups how many groups it gives, and a join which columns it adds. Each new column, named key and
named aggregate has its dtype after it as a comment, such as `# Int64`. A comment has the quiet color
of the brackets and does not answer to the pointer. A click on it shows the first values of the column.
[`report.ts`](../../../../ui/packages/steps/src/model/report.ts) prepares these.

## Lines Under A Step

A step that takes more than one thing sets them out on lines beneath it. Each line is set in under
what it belongs to, as code is. A `when` has its condition, then `then` and `otherwise` with the
values that they give, then the rest of the expression. A `when` holds one condition. A further
case is a `when` after `otherwise`.

Several columns in one step, as in Sort table or Select, stay on the row. A list goes to the next
line whole when only that line has room for it, together with its name where it has one. A list that
is wider than a line folds to the room there is, with a count of the rest. The first column shows
beside the count, unless both together are wider than a line. The closing brackets after the list
count as part of it, but they go to the next line where they would leave no column in view.
[`arrange.ts`](../../../../ui/packages/design/src/arrange.ts) breaks the long expressions, opens the
brackets, folds the lists and keeps the closing brackets with the word before them after each drawing.
These items are
dragged to another position among those in view:

- A column of such a list.
- An item of a list of expressions.
- An entry of pairs, as in Rename.

The first word of the item is its handle. A ticked row of a list of columns is dragged among the
ticked rows. The list works out these rows when it opens. They stand first, in the order of the
document. Ticking or unticking leaves every row where it is.

The new columns of Add column, and the named keys and named aggregates of Group table, are dragged to
another position by their `=`.

Each drop is one action. Where each item of a list is one thing, the action is one edit of the
engine, `moveItem` or `movePair`. What a sort keeps for each key, such as its `descending` value,
moves with the key.

One argument can also hold several columns, such as `on` of `unpivot` or an item of `more_columns`.
The view sets all the columns of such a parameter when a column is added, removed or moved. When a
column is removed or moved, the same action sets the values for each column, such as `descending` of
`set_sorted`.
[`columns.ts`](../../../../ui/packages/steps/src/model/columns.ts) makes these edits.

[`Ordered.tsx`](../../../../ui/packages/steps/src/Ordered.tsx) holds the lists that are dragged.

While a thing is dragged, its list shows an order that no document holds. The list keeps that order
until the engine answers the edit of the drop. The lists that are dragged, the steps and the methods
of an expression therefore keep to two rules:

- A drag does not start in a list that waits for the answer to its last move.
- A drop edits the document that was drawn when its drag started. If anything but a rename in this
  window has changed that document, the host refuses the edit as stale.

The list is drawn again in the order of the document in these cases:

- The edit is not made. The rows of an open list of columns instead return to the order that they had
  before the drag, and the list stays open.
- A drag puts nothing down, and the document has changed since the drag started.
- The edit is made, in a list that draws its items by their index: the methods, the items of a list,
  the pairs, and the new columns, named keys and named aggregates.

[`model/drags.ts`](../../../../ui/packages/steps/src/model/drags.ts) holds these rules.

## Signs

In a step and in the list of steps, a comparison with a sign of its own is written as that sign.
These signs are `≠`, `≥` and `≤`, each one character wide. The Polars text of a step writes the
method, such as `.ne(`, `.ge(` or `.le(`, and no operator. The signs come from the language file
[`en.toml`](../../../../crates/dageist-editor/src/catalog/en.toml), so the editor and the list of
steps write them the same.

## Conditions

A comparison is a column, a comparison and a value. A condition is a list of lines under `all of`
or `any of`, even when it has one line. A group is a list set in again. The two words are never
mixed in one list, so nothing depends on whether `and` or `or` binds tighter. A line can also be an
expression that ends in a comparison method, such as `gt`.

A condition can be taken away whole. This leaves an empty location, which offers how to begin a
condition again. [`conditions.ts`](../../../../ui/packages/steps/src/model/conditions.ts) holds the
reading of a condition, and [`Values.tsx`](../../../../ui/packages/steps/src/Values.tsx) draws it.

## Missing Parts

The step says what it lacks: the parameter, the item of a list by its index, or the expression of a
named column. A part that must be picked and is not has the color of a mistake as soon as it exists.
An expression that can be left out has the color of a value while it is not given. A condition with
no predicate has the color of a mistake in a `when` that has no keyword constraint, and where the
engine refuses the call that takes it. The name of a refused method has this color, and the values that
it is given keep their own. A filter and a `having` run without a predicate.

## Values

A value is typed into the search box of its list. The list offers it as a numeric value or as a
string. A value can also be picked from the connected inputs and the columns. A string is shown
between quotation marks that are drawn and not typed. A numeric value is shown as the engine writes
it.

A dtype is picked by its name. The parameters of a `Datetime`, a `Duration` and a `List` stand
between round brackets after it, and each is a word of its own: `Datetime("ms", "UTC")`. A pick of
`List` makes a list of the dtype that is held, unless that is a `List` already, which stays as it
is. The host sends and takes a dtype by its parts, so the view reads no spelling of one.
[`dtypes.ts`](../../../../ui/packages/steps/src/model/dtypes.ts) holds these rules.

The list does not offer the values of a column, because a column can hold millions of them. The
engine formats each value that the view shows.

## Inputs, Not Variables

A node declares no variables. What its steps can use comes from the nodes connected to it. These are
tables, connected values and lists. Each has a name, its dtypes and the node that it comes from. To
reuse logic, connect several nodes to the output of one node.

## A Step That Leaves The Lazy Query

A step that the engine cannot keep in a lazy plan carries a marker. The report of the engine sets
the field `lazy` from the property `laziness` of the entry, as `Laziness` in
[`lib.rs`](../../../../crates/dageist-catalog/src/lib.rs) says. The entry `LazyFrame.pivot` is the
only entry that needs a collect. It collects the connected table that gives its `on_columns`.

## A Step That Groups

Group table is written as `by` and its keys. The keys are columns or expressions, as the columns of
Sort are. A named key is written as Add column writes a new column: a name, `=` and what it holds.
A faint line after the last one, such as `+ named key`, adds another.
Beneath the keys stand these parts:

- An optional `having` holds predicates, as a filter does. It is taken away from its own word. A
  faint `+ having` shows where there is none.
- The one method that finishes the grouping. Its word lists the methods that the catalogue says
  finish a grouping, and the word changes the method.
- The aggregates of that method are drawn as the keys are.
- The other parameters of that method are options of its word. Examples are the name of `len`, the
  `ignore_nulls` of `first` and `last`, the `quantile` and `interpolation` of `quantile`, and the
  `n` of `head` and `tail`.

The view decides none of this. The engine makes the three edits that add a method after the call
that groups, replace it and take it away. The engine also offers and refuses what stands in each
location.
[The step that groups](../../dageist-catalogue/references/the-step-that-groups.md) names the owner
of each of these facts.

## Where The Contract Between The Editor And The Engine Is Held

The editor draws the document that the host sends and asks the engine for each edit, offer and
verdict. A window never builds or changes a document, as the module comment of
[editor.tsx](../../../../ui/packages/steps/src/editor.tsx) holds. Each part of the contract has one
owner:

| Part | Owner |
| --- | --- |
| One request for an action, against the revision drawn or the one that renames of this window alone made of it, that the host makes whole or refuses with the index of the edit | [editor.tsx](../../../../ui/packages/steps/src/editor.tsx), [editSession.ts](../../../../ui/packages/steps/src/editSession.ts), [document.rs](../../../../crates/dageist-tauri/src/document.rs) |
| The revision of a host, which starts at the milliseconds since the Unix epoch, and the reload after a restart | `first_revision` in [document.rs](../../../../crates/dageist-tauri/src/document.rs), [editSession.ts](../../../../ui/packages/steps/src/editSession.ts) |
| The graph revision that a report was made at | [graphRevisions.ts](../../../../ui/packages/steps/src/model/graphRevisions.ts) |
| The newest request only, and the retry of a failure that may pass | [latest.ts](../../../../ui/packages/steps/src/model/latest.ts) |
| The lists that ask while open, and what they say while they wait | [ask.ts](../../../../ui/packages/steps/src/ask.ts), [engineLists.ts](../../../../ui/packages/steps/src/engineLists.ts) |
| The commands `offers_at`, `wraps_at`, `candidate_fits`, `read_literal`, `option_offers` and `step_entries` | [offers.rs](../../../../crates/dageist-tauri/src/offers.rs) |
| What the person has begun and not finished | [drafts.tsx](../../../../ui/packages/steps/src/drafts.tsx), [waiting.ts](../../../../ui/packages/steps/src/model/waiting.ts) |
| The arguments of an edit | [requests.ts](../../../../ui/packages/steps/src/model/requests.ts) |
| The settings of a new part, a hole for an expression included | [starting.rs](../../../../crates/dageist-editor/src/document/edit/starting.rs) |
| The values as one line, with a dash for a null and an ellipsis where more follow | [values.ts](../../../../ui/packages/steps/src/model/values.ts) |
