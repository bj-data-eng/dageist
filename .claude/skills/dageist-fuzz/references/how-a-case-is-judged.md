# How A Case Is Judged

The target `allowed_fuzz` in
[crates/dageist-polars/fuzz/tests/allowed_fuzz/](../../../../crates/dageist-polars/fuzz/tests/allowed_fuzz/main.rs)
checks the tables of allowed combinations against Polars. A case is one step
document and the dtypes of the columns `a` and `b`. This reference says what the
target concludes from a case. [campaigns.md](campaigns.md) says how to run a
campaign and how to settle a finding.

The files of the target hold these parts. The module doc comments of `probe.rs`,
`masks.rs`, `counts.rs`, `asked.rs`, `limits.rs` and `watchdog.rs` hold the
mechanics of their parts. This reference holds the order in which the target judges
a case and the outcomes of a run.

| File | Part |
| --- | --- |
| [generate.rs](../../../../crates/dageist-polars/fuzz/tests/allowed_fuzz/generate.rs), [literal.rs](../../../../crates/dageist-polars/fuzz/tests/allowed_fuzz/literal.rs), [structs.rs](../../../../crates/dageist-polars/fuzz/tests/allowed_fuzz/structs.rs) | What a campaign draws |
| [predict.rs](../../../../crates/dageist-polars/fuzz/tests/allowed_fuzz/predict.rs) | What the tables say of a case |
| [observe.rs](../../../../crates/dageist-polars/fuzz/tests/allowed_fuzz/observe.rs), [asked.rs](../../../../crates/dageist-polars/fuzz/tests/allowed_fuzz/asked.rs) | What Polars does with a case |
| [target.rs](../../../../crates/dageist-polars/fuzz/tests/allowed_fuzz/target.rs) | The comparison, the named rules and the tally; this reference gives its order |
| [probe.rs](../../../../crates/dageist-polars/fuzz/tests/allowed_fuzz/probe.rs), [masks.rs](../../../../crates/dageist-polars/fuzz/tests/allowed_fuzz/masks.rs) | A subexpression that Polars does not evaluate |
| [counts.rs](../../../../crates/dageist-polars/fuzz/tests/allowed_fuzz/counts.rs) | A count that is the rows by chance |
| [limits.rs](../../../../crates/dageist-polars/fuzz/tests/allowed_fuzz/limits.rs) | What the tables were not measured on |
| [watchdog.rs](../../../../crates/dageist-polars/fuzz/tests/allowed_fuzz/watchdog.rs) | The timer of a campaign |

## What Each Side Says

The walk of the step document predicts the case from the tables and the named
rules. It asks the tables about each call at the location where the call stands.
It asks whether each expression may end where it ends. It asks which options a
step may have. From these answers the target predicts whether Polars allows the
case and the dtype after each call.

If the dtype of a root or an argument is not known, the case is undetermined from
that call. The target counts such a case and compares it up to that call. The
reasons are the variants of `Unknown` in
[outcome.rs](../../../../crates/dageist-editor/src/allowed/offers/outcome.rs).

The target runs the case through the step document, as the editor does. First it
resolves the schema. Then it collects the rows of a table with three rows and a
null. Last it collects a table with no rows. A case is allowed when all three
succeed. A panic of Polars is its answer, as it is for the step engine.

The step document does not run a step that the walk refuses. For such a step the
target builds the step through the catalogue's own builders and asks Polars
directly. This is how a table that is stricter than Polars shows.

The builder of the step engine is private, so the target keeps a copy of it. The
property `asker-agrees-with-engine` holds the copy to the builder. The target asks
both about each case that the walk allows. A case that the step document refuses
by what it holds of its own is not asked. The target compares these facts:

- whether Polars refuses the step, at which stage and at which location
- the words of the refusal
- the dtype of each expression at its root and after each method

The words of a refusal at schema resolution must be equal. The row that fails
first changes from run to run. For a refusal at execution, the target therefore
compares the words by their shape, with the values left out and every digit
equal. A difference is the finding `asker-differs-from-the-engine`.

## What Is Compared

The property `tables-predict-allowance` compares whether the case is allowed. The
property `tables-predict-dtypes` compares the dtype after each call that the
tables gave with the class that Polars gives. The target compares the dtypes
before any other answer, so that a wrong dtype is a finding whatever the verdict
is.

The target skips a case where one column of the other table is paired with join
keys of different dtypes. No dtype of that column fits both keys. The target
counts such a case as `join keys of different dtypes share a column`. It applies
this to a join that Polars refuses because the dtypes of the keys differ. Polars
joins integers of different widths, so these keys make no case of this kind.

## When The Tables And Polars Differ

The target judges the difference in a fixed order. The order matters, because each
step settles only what the earlier steps leave.

**The tables refuse and Polars allows the step:**

1. The probe asks Polars about the refused subexpression as it is written. See
   [A Subexpression That Polars Does Not Evaluate](#a-subexpression-that-polars-does-not-evaluate).
2. The limits say what Polars evaluates and accepts.
   [limits.rs](../../../../crates/dageist-polars/fuzz/tests/allowed_fuzz/limits.rs)
   says when a limit excuses a case.
3. The probes apart from the case ask Polars about the refused call on a column
   of its dtype. They also ask about the call as the key of a join.
4. A count of values that is the rows by chance makes the refusal stricter by
   design. [counts.rs](../../../../crates/dageist-polars/fuzz/tests/allowed_fuzz/counts.rs)
   says how the target shows it.
5. A step that groups takes the outcome of the same expression in a `select`,
   where a `select` excuses the refusal.
6. A case that no step settles is the finding `refused-but-allowed-<why>`.

**The tables allow the step and Polars refuses it:** a limit may excuse the
refusal. A limit may also excuse a prefix of an expression that Polars refuses. A
step that groups can hold two refusals of the rows, and Polars names either of
them first. The target will then observe the case again, up to eight times. A
limit may excuse the refusal that Polars names then. A case that no limit excuses
is the finding `allowed-but-refused-<why>`.

**A named rule refuses and Polars allows the step:** the rule is stricter than
Polars by design where it is in `STRICTER_BY_DESIGN` in
[target.rs](../../../../crates/dageist-polars/fuzz/tests/allowed_fuzz/target.rs).
That list holds the reason of each such rule. The target compares the dtypes
before the refusal of such a case. It does not ask whether Polars allows the
rest. For example, `pivot-aggregate-gives-one-value` refuses many pivot cases, so
the aggregates of these pivots are checked less.

The tally counts each such rule apart. It also counts the pivot cases apart.

A rule that is not in the list goes through these steps in order. They are the
probe as written, the limits and the same expression in a `select`. Then come the
count control of the keys of a group and the control of a key that drops values.
The probe of a predicate follows for a rule about a predicate. The count control
and the engine control come last. A case that no step settles is the finding
`rule-refuses-what-polars-allows-<rule>`.

The engine control applies to the rule `replacement-values-match-in-number`. The
streaming engine runs a default of many values beside a scalar with the one value.
The in-memory engine refuses it for lengths. The target asks the in-memory engine
and counts such a case as stricter than Polars' streaming engine.

**Both refuse the step:** the case is evidence of agreement only where Polars
refuses it for the reason that the tables gave. The reason is the objection and
the call that it names. For a named rule it is what Polars says of what the rule
is about. If the reasons differ, Polars never judged what the tables judged. The
target will count the case apart, as refused by both for another reason, and the
outcome names both reasons.

## A Subexpression That Polars Does Not Evaluate

The editor holds every subexpression of an expression to its dtypes, whether or
not Polars evaluates it. Polars skips some subexpressions, so it can allow a step
where the tables refuse a part of it. The target does not model what Polars skips.
It asks Polars about the part in a document in which Polars must evaluate the
part. This question is a probe.

If Polars refuses the probe for the reason that the tables gave, the tables are
right about the part when Polars evaluates it. The target will then count the case
as refused where Polars does not evaluate the subexpression. The editor keeps
refusing the subexpression.

A limit is not for a subexpression that Polars skips. A limit is for what Polars
evaluates and accepts, and for a case where the tables allow and Polars refuses.
[probe.rs](../../../../crates/dageist-polars/fuzz/tests/allowed_fuzz/probe.rs)
lists each form of probe and says when a probe settles nothing.
[masks.rs](../../../../crates/dageist-polars/fuzz/tests/allowed_fuzz/masks.rs)
shows each cause of a skipped subexpression with two cases. The cases differ in the
cause.

## The Outcomes

The tally of a run lists each way that a case ended. It ends with these totals:

| Total | Meaning | Kept case |
| --- | --- | --- |
| agreeing | Both allow, or both refuse for the same reason. | `fixed-<what>.case`, a disagreement that was settled |
| refused by both, for another reason | Both refuse, and not for the same reason. | None |
| excused by a limit | A limit is the cause of the difference. | `uncovered-<limit>.case` |
| refused where Polars does not evaluate the subexpression | A probe shows the tables right. | `stricter-<what it shows>.case` |
| refused by a rule that is stricter than Polars | A named rule in `STRICTER_BY_DESIGN` refuses. | `by-rule-<what it shows>.case` |
| refused where a count is the rows by chance | The control with another count shows it. | `by-design-<what it shows>.case` |
| disagreeing | No step settles the difference. | None, because it is a finding |

The tally also lists the cases that the in-memory engine refuses and the streaming
engine runs. Their kept cases are `by-in-memory-engine-<what it shows>.case`. The
test `every_kept_case_replays_as_settled` in
[main.rs](../../../../crates/dageist-polars/fuzz/tests/allowed_fuzz/main.rs)
replays every kept case and holds each to the outcome that its name says. It needs
one kept case of each kind and one for each limit.

The test of the fixed seed asserts that no case disagrees. It also asserts that at
least half of the cases checked something. It asserts none of the totals.

## Threads

The tables are measured on one thread. The thread count of Polars changes which
reason it gives where both refuse. A case where Polars panics at some counts and
not at others moves between totals. The totals of one seed can therefore differ
between thread counts, at one thread, at two and at the thread count of the
machine.

A probe can fail in two ways, and Polars names the failure of the thread that
arrives first. If Polars refuses a probe for another reason, the target will run the
probe again, up to 16 times. After that it counts the probe as refused for another
reason.

The kept cases settle for the usual pool of threads. At two threads or fewer, two
kept cases can settle another way. `settled_on_few_threads` in main.rs names them.

## What A Campaign Draws

A campaign draws its methods evenly, or it focuses on chosen methods.
[campaigns.md](campaigns.md) says how. The generator keeps to what the tables
measured where a value decides and a dtype does not. For example, a `shift` is by
1. A limit holds the values that the draws reach beyond what the tables measured.
`is_held_back` in
[generate.rs](../../../../crates/dageist-polars/fuzz/tests/allowed_fuzz/generate.rs)
lists the methods that a campaign draws when its focus names them. The focus must
name each of these methods for a campaign to draw it:

- the methods that give a count of values, and the functions that give one
- `is_in`, `implode` and `set_sorted`
- the methods of `list` and `arr`, and `explode`
- the methods that read, name or make a `Struct`

A column under test has the inner dtypes of a `List` or an `Array` where the focus
names a method of these namespaces. A `Struct` column has fields of its own where
the focus names a method that reads or makes a `Struct`.
[structs.rs](../../../../crates/dageist-polars/fuzz/tests/allowed_fuzz/structs.rs)
says how a case names these fields.

The focus must name a step that groups for a campaign to draw it. Grids and limits
hold that step. A campaign draws the methods that give a count when the focus names
them, because the controls leave counts of these kinds open:

- A count that is the rows or one value whatever the rows are, as the indices that
  sort a column are. The limit `a-count-no-rows-change` holds it.
- Counts in more than one location of one expression or condition. The limit
  `several-counts-in-one-item` holds them.
- A count in the aggregate of a pivot, where the groups hold one or two values.
- A count that meets a subexpression that Polars folds to a null.
- A count that is a value that Polars broadcasts, as the predicate of a condition
  is, beside the values of a count.
- A range that Polars refuses by the values its bounds hold at execution, or when
  the table has no rows.

## Where Grids Take Over

A grid settles what a campaign does not reach. [grids.md](grids.md) says how to
hold a rule to Polars with a grid. The catalogue skill gives the rule for a form
where Polars panics in
[Verify A Change](../../dageist-catalogue/SKILL.md#verify-a-change).
[polars-panics.md](../../dageist-catalogue/references/polars-panics.md) lists the
calls that Polars panics on of a size or a count.
