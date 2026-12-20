# Check The Tables Against Polars

The tables are measured one combination at a time. A property target in
`crates/dageist-polars/fuzz/tests/allowed_fuzz/` makes the combinations they were not
measured as and checks them against Polars, as
[the explanation](../../../../docs/explanation.md#what-the-tables-are-checked-against) says. It runs
with the engine's tests, from a fixed seed, on 1000 cases, with the replay of every kept case,
which takes seconds. Campaigns run in the profile `measure`, as Polars' release runs, and the
fixed seed and the kept cases are run there too, in the build the tables are measured in:

```sh
cargo test --offline --locked --profile measure -p dageist-polars-fuzz --test allowed_fuzz
```

The engine's ordinary tests run the same target in a debug build, a stricter pass: a debug build
of Polars checks overflows and its own assertions, which a release build does not. A finding only
that build makes is a candidate to report to Polars, not a fact for the tables; the limit
`an-overflow` excuses the overflows it panics on, and its kept case replays as one the tables and
Polars agree on in `measure`. A case runs on the stack the application gives the engine there, two
megabytes, so an expression that overflows it ends the process, and the case is `current.case` among the
kept evidence; the bound is approximate, since the application is optimised further and its frames
differ. A debug build, whose frames are far larger, runs a case on 256 megabytes.

It is built on [dageist-fuzz](../../../../crates/dageist-fuzz/README.md)'s `property`
feature, which is a dev-dependency of the engine. A case is the dtypes of the
columns `a` and `b` and a step document, written by the document's own writer
under one line that names the dtypes, and the fields of a column that is a struct and names them, as
`"a_struct":[["k","Int64"],["n",[["p","Date"]]]]`, so a case is plain text:

```text
{"a":"UInt32","b":"String","revision":5}
{"version":1,"steps":[{"id":"s","call":{ … }}]}
```

To run more, name the seed and the number of cases. A campaign runs every case its
seed makes, whatever the cases before it did. It reduces each one that disagrees to the
smallest case that disagrees in the same way, writes that to `target/tmp/allowed-fuzz/`
(or the directory `DAGEIST_FUZZ_KEEP` names) as `<seed>-<its number in the campaign>-<its
length>.case`, and prints them all at the end with how many cases ended each way. Run it
alone, since a case that runs Polars is heavy:

```sh
DAGEIST_FUZZ_SEED=7 DAGEIST_FUZZ_CASES=20000 cargo test --offline --locked --profile measure \
  -p dageist-polars-fuzz --test allowed_fuzz a_campaign -- --ignored --nocapture --test-threads=1 --exact
```

A campaign draws its methods evenly, so the more methods the catalogue holds, the
fewer cases of a seed hold any one of them, and the fewer still hold two together. To
check the methods a change is about as deeply as before, focus the campaign on them.
Name them in `DAGEIST_FUZZ_FOCUS`, separated by commas: a method by its name,
`dt.replace`, or by its identifier in the catalogue, `Expr.dt.replace`, every method
of a namespace by a name that ends in a dot, `dt.`, and a function that
takes expressions, such as the ones that make a `Date` or a `Datetime`, by its name, `date`, or its
identifier, `polars.date`. A function that takes none, `col` and `lit`, is no focus. A step of a table that
the target draws for itself, as it holds no expression (`reverse`, `head`, `limit`, `tail`, `slice`, `first`,
`last`, `gather_every`, `drop`, `drop_nulls`, `drop_nans`, `fill_nan`, `with_row_index`, `max`, `min`, `mean`,
`median`, `sum`, `std`, `var`, `quantile`, `null_count` and `count`), is named by
its identifier, `LazyFrame.head`, and `LazyFrame.` names all of them, for a name such as `reverse` is that
of the method of an expression. The pivot, whose aggregate is evaluated against the values of a group and so
has `element` as its root most of the time, is named by `LazyFrame.pivot` alone. A step that groups, whose keys, aggregates
and `having` predicates are expressions and whose shortcuts are steps of their own, is named by `LazyFrame.group_by` alone:
the target draws it only where it is named, for a campaign without a focus finds the disagreements that the
[grids of the grouping](../../../../docs/explanation.md#grids-settle-what-a-campaign-does-not-reach) and the limits do not settle. A
campaign focused on steps draws one of them for six cases of ten.

Every case of a focused campaign then holds at least one of them. Where an expression draws
another method, or draws its root, it draws one of them instead one time in four, and the
rest of the case is drawn as without a focus. A case that still holds none is drawn again, and the tally
counts how many were, and so is a case written in more than the 65536 bytes the target admits. Unset or empty, the variable names no focus, and a seed makes the
same cases as without it. A name that is no method, function or step the variable may name is
refused, and the refusal names it. A campaign focused on the methods of `dt` and on `replace_strict`:

```sh
DAGEIST_FUZZ_FOCUS=dt.,replace_strict DAGEIST_FUZZ_SEED=7 DAGEIST_FUZZ_CASES=8000 \
  cargo test --offline --locked --profile measure -p dageist-polars-fuzz --test allowed_fuzz \
  a_campaign -- --ignored --nocapture --test-threads=1 --exact
```

A campaign runs only when the user asks for one; a batch lands on its grids.
A campaign on a batch runs fresh seeds focused on the batch's methods of an expression and its functions that take
expressions, each at the default number of threads and again with `POLARS_MAX_THREADS=2 RAYON_NUM_THREADS=2`, for
Polars meets some parts differently on fewer threads. A broad campaign, with no focus, runs apart from the focused
ones. A disagreement it finds outside the batch is filed as an issue and does not hold the batch back.

Each case is timed. A case that has not ended in `DAGEIST_FUZZ_DEADLINE_MS`
milliseconds, 15000 unless set, ends the campaign: it exits at once with status 75,
which `cargo test` passes on, after it has kept the case as
`<seed>-<number>-timeout.case`, kept the last case in which any thread panicked, which is
the likely cause when a panic of Polars' streaming executor has left it unable to finish
a query (#102), as `<seed>-<number>-panicked.case`, and printed the findings so far, the
number of the case that did not end and the settings to go on from the next one. The
same settings are in `timeout.env` in the kept directory:

```text
the case 4012 did not end in 15000 ms
the case 4012 is kept as target/tmp/allowed-fuzz/00000000002c402a-4012-timeout.case
likely cause: a thread panicked in the case 4009, an earlier case, kept as …-4009-panicked.case
findings so far: 0
to go on from the next case, run again with
DAGEIST_FUZZ_START=4013 DAGEIST_FUZZ_COUNTED=3980
```

Read the two kept cases, replay them if you like, and run again from the next case.
A case's number counts every case the seed makes that is run, including ones that checked
nothing; the cases a focused campaign draws again for holding no method in focus are not
cases and have no number. `DAGEIST_FUZZ_COUNTED` counts only the cases that checked something,
so it is below the number of the case that did not end: in the example 32 of the 4011 cases
before it checked nothing. A case that did not end counts as one that was checked. `DAGEIST_FUZZ_START` makes the cases before it and
passes them over without running them, so the cases from it on are those of a run that began
at the first, and `DAGEIST_FUZZ_COUNTED` makes the run end where that run would have;
without it every case before the start counts, so the run ends earlier than the one it goes
on from by the cases before the start that checked nothing, and a start beyond the last of
the campaign's cases, which would make none, is refused. `--exact` keeps the other tests whose
names contain `a_campaign` out of the run. A
setting that is not an integer (the seed and the number of cases too), a number of cases of
0, a deadline of 0, a count above the cases before the start or above the number of cases,
and a start that makes more cases than a campaign counts are refused, with the variable
named. A timed campaign removes a `timeout.env` that an earlier run left in the kept directory
when it starts, so one that is there after a timed run is that run's. A campaign that draws more
than a million cases again, as one focused on very few methods does, ends as insufficient coverage, which it says, and still tells
what it found. A relative `DAGEIST_FUZZ_KEEP` is
from the root of the repository, which is where these commands are run, and not from the
package's directory, `crates/dageist-polars/fuzz`, that the tests run in.

A timeout that happens while a case that disagrees is being reduced is kept as
`<seed>-<number>-reduction-timeout.case`, with the case that disagreed kept as it was,
as `<seed>-<number>-unreduced.case`, and told of in the findings so far.

This loop goes on until a campaign ends by itself. It runs in a subshell, so the settings
do not stay in yours, and it follows `DAGEIST_FUZZ_KEEP` if that is set. It stops at any end
that leaves no `timeout.env`, which is a campaign that ran to its last case or one that failed
for another reason, such as a case that disagrees, and leaves every timeout in the kept
directory. A case that ends the process otherwise, as one that overflows the stack does, leaves
no `timeout.env` and stops the loop, and is `current.case` in the directory:

```sh
(
  keep=${DAGEIST_FUZZ_KEEP:-target/tmp/allowed-fuzz}
  case $keep in /*) ;; *) keep=$PWD/$keep ;; esac
  export DAGEIST_FUZZ_KEEP=$keep DAGEIST_FUZZ_SEED=7 DAGEIST_FUZZ_CASES=8000
  rm -f "$keep/timeout.env"
  while :; do
    if [ -f "$keep/timeout.env" ]; then
      set -a; . "$keep/timeout.env"; set +a
      mv "$keep/timeout.env" "$keep/timeout.env.$(date +%s)"
    fi
    cargo test --offline --locked --profile measure -p dageist-polars-fuzz --test allowed_fuzz \
      a_campaign -- --ignored --nocapture --test-threads=1 --exact
    [ -f "$keep/timeout.env" ] || break
  done
)
```

A case that disagrees is kept in the directory as `<seed>-<number>-<length>.case` when the run that
found it goes on, so a run that ended at a timeout after one has told it in its findings so far, and the runs
after it end without a failure: list the directory for such files, not only the last status.

The case that is about to run is written to `current.case` in that directory
first. To run one kept case again, and see what the tables predicted and Polars did,
name its file. A kept timeout is timed in the same way and ends the replay with the same
status:

```sh
DAGEIST_FUZZ_REPLAY=$PWD/target/tmp/allowed-fuzz/<file>.case cargo test --offline --locked \
  --profile measure -p dageist-polars-fuzz --test allowed_fuzz replay_a_case -- --ignored --nocapture
```

It prints the case, what the tables predicted of it and where, what Polars did and
where, the probe and what Polars said of it where the tables refuse a part and
Polars allows the step, which limits excuse the difference if there is one, and the
outcome. Name the file by its whole path, since the test runs from the crate's
directory.

A disagreement is a finding to settle, not to silence. Read it, run the case in
Polars by hand, and decide which it is:

- **A defect of the engine.** Write the failing test with the code it judges.
  The editor owns offers, the catalogue owns rules, and the native harness
  owns the table generator and Polars controls. Refresh the tables as
  [the how-to describes](../../../../docs/how-to.md#refresh-the-tables-of-allowed-combinations) if they change. Keep the
  case as `crates/dageist-polars/fuzz/tests/allowed_fuzz/regressions/fixed-<what>.case`.
  The normal run replays it and expects it to check something.
- **A part Polars does not evaluate**: the tables refuse a part, and Polars allows
  the step because it never evaluates the part. The target settles it by itself: it
  asks Polars about the part with a probe, and counts the case as refused where
  Polars does not evaluate the part when the probe shows the tables right. The part
  is asked as it is written, and Polars refusing that for the tables' reason, at the
  refused call, settles it. Where that does not, the limits are asked next, and then
  the part apart from what surrounds it: the refused call on a column of the dtype
  that reaches it, and again with each literal it is given a column of its dtype; a
  join's key by itself as the key, and the refused call on a
  column as the key; for a refusal that is the target's own comparison of a
  call's plan with its rows (no refusal of Polars), the call on a column in the
  position the case holds it, which counts only with the evidence that Polars' plan
  and rows differ as the tables say, Polars refuses it there, and a call whose plan
  and rows agree and the column alone are allowed there; and, for a call the tables
  refused without knowing the dtype of an argument, whose reason is Polars' for
  another dtype, the part as written, where Polars refusing it at the refused call
  counts without the reason being compared, and the part before the call alone is
  allowed; and, for a refusal of Polars' own words inside a predicate of a condition that
  has an `otherwise`, which Polars drops where the values of the condition are one
  expression, the case with the last value of each condition made a fill forward of what
  it was, where Polars refusing it for the tables' reason shows that the predicate is one
  it skips, and, for a call judged by its parts as below, refusing it for any reason, with the
  same case allowed once the predicate that holds the refused call is made `false`; and, for a predicate that the rule that a condition's predicate be a `Boolean`
  refused where no column of its dtype can be asked or no column is to be had, as in a
  pivot's aggregate, the condition alone with what follows it removed, where Polars refusing
  it in the predicate, and allowing it with the predicate made `false`, shows that a sort key
  of one value or a fold to `true` is why Polars never evaluated it. A call that the tables
  judge by each of its values beside a companion, `replace`, `replace_strict`, `is_between`, `is_close` and `dt.replace`, counts when Polars refuses
  the part at the call, or in what the call is given, whatever words it uses, for the
  value the tables refused first is not always the one Polars meets; the limit for a
  literal asks the same of the case run again with columns, and for a comparison that
  follows the null literal accepts either the tables' reason or a refusal at the call or
  in what it is given. The replay shows the probe
  and what it showed. Where it does not settle a case, Polars allows the probe,
  refuses it for another reason or at another call, or the evidence is missing, and
  the case is one of the other kinds. Keep a case the probe settles as
  `regressions/stricter-<what it shows>.case`, which the normal run replays and
  expects to say so. Do not add a limit for it; a part Polars skips is not a limit
  of the tables, since the editor holds every part to its types. The probe is in
  `allowed_fuzz/probe.rs`; extend it where a part has no probe, with tests that
  Polars allowing the probe, refusing it for another reason, or refusing it at
  another call settles nothing, and that a refusal that a control meets too does not
  settle a mismatch. A part Polars skips is skipped for a cause, and the same part
  without the cause is evaluated: `allowed_fuzz/masks.rs` holds each cause with a
  case that differs from it in that alone, so that a part is not settled where the
  cause is not there.
- **A count that is the rows or one value by chance**: the tables refuse a count of values that
  the data or the arguments decide (the rules `values-meet-in-count` and `window-input-is-not-counted`,
  or `it cannot end here` for a count), and Polars allows the step because the count is the table's
  rows, or one value, as `head(10)` of three rows or `mode` of a column with one most common value is.
  The target settles it by itself: it reduces the step to the one item that holds the refused location, runs
  that item again on twelve rows, on four rows that tie, on three rows with a null in every column and with the
  argument that decides its count made 2,
  and counts the case as stricter by design where Polars refuses one of them for lengths. An item with
  counts at more than one location settles nothing, so report it. A sort key of one value that Polars drops is asked by the probe above,
  where the part alone is refused for lengths, and a part dropped whose count is by chance is asked of
  the part apart from the case. Keep such a case as `regressions/by-design-<what it shows>.case`, which
  the normal run replays and expects to say so. A count that stays the rows with any rows, as the most common
  values of the indices that sort a column, is no case of this: it is excused by the limit of a count no
  rows change, as the sample's rows, the controls above and nothing else make it the rows or one value, and a
  case that the limit does not excuse is for you to report, for the walk could know it.
- **A case the tables say they do not cover**, where the tables allow and Polars
  refuses, or Polars evaluates a part and accepts it (a literal it broadcasts, the
  nulls that the sample's rows leave), which the probes do not show. A finding of a
  campaign first becomes a cell or an axis of a grid on the shared helper, added in a commit
  that fails, and is then settled by a fix of the walk in the next one or by a `Known`
  line with a true reason; a kept case is no replacement for the cell. A limit is the answer
  only where a grid cannot express the cause: the data decide the outcome on rows the grid's
  sample cannot fix, Polars names refusals in a nondeterministic order, or the cause sits in the
  harness itself, and it has a control that Polars runs, never a match of the refusal's words alone. Add or
  extend a `Limit` in `allowed_fuzz/limits.rs`, with the sentence that says what
  the tables were not measured on, and say it in
  [the explanation](../../../../docs/explanation.md#what-the-tables-are-checked-against). A limit
  excuses a case only where it is the cause, so where the feature it is about may be
  there beside another cause (a literal beside a part Polars skips), gate it on the
  case run again without the feature, as the limits for an `explode` and for a
  literal do, and show it with a case that has the cause and one that differs in
  that alone. A control that cannot be built, or that is the case itself, shows
  nothing, so the limit does not apply. Keep the
  case as `regressions/uncovered-<limit>.case`, which the normal run replays and
  expects the limit to excuse; every limit has one. A limit may have others, filed as
  `regressions/uncovered-<limit>--<what it shows>.case`, with `--also-<limit>` after
  it where another limit explains the case too.
- **A mistake of the generator** (a case that Polars refuses for what no table
  is about, such as a value that depends on the rows): correct
  `allowed_fuzz/generate.rs` and say why in a comment there.
- **The asker differing from the engine** (the finding `asker-differs-from-the-engine`
  of the property `asker-agrees-with-engine`, which is no disagreement between the
  tables and Polars): the target asks Polars about a step the walk refuses through
  `crates/dageist-polars/fuzz/src/ask.rs`, a copy of what the step engine builds, and for a case whose
  step the walk allows it asks the engine and the asker both and compares whether and where
  Polars refuses it, in what words and the dtype of every expression. The words of a refusal
  of the rows are compared with the values they name left out, and of the schema exactly.
  Read the two answers in the finding, replay the case, and find which of the two builds the
  step another way: the copy, if the engine's builder changed (`document/run.rs`, and the
  patterns and durations of `document/model.rs`), which then follows it; or a refusal of the
  engine that the asker lacks, which belongs in the asker if Polars panics without it. Add
  the case as a test in `allowed_fuzz/observe.rs` with the fix. Do not excuse it with a
  limit: a limit is about the tables, and the finding is about the target.

`DAGEIST_FUZZ_STRICT=1` makes the limits and the probe excuse nothing, which shows
what each one would otherwise report. The tally printed with `--nocapture` counts the
cases a limit excused and the cases refused where Polars does not evaluate the part,
and ends with the totals of the cases that agreed, that both the tables and Polars
refused for different reasons, that a limit excused, that were refused where Polars
does not evaluate the part, that a stricter rule refused and that disagreed, so a
limit that excuses most of what a campaign makes shows. A case refused by both for
another reason is no finding: the allowance is right, but Polars never judged what
the tables refused, so it is not counted as agreement, and its outcome names both
reasons.
