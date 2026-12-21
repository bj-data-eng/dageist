# Check The Tables Against Polars

The tables are measured one combination at a time. A property target in
`crates/dageist-polars/fuzz/tests/allowed_fuzz/` makes combinations that were
not measured. It checks them against Polars, as
[the explanation](../../../../docs/explanation.md#what-the-tables-are-checked-against)
says.

The target runs with the tests of the engine, from a fixed seed, on 1000 cases.
It also replays every kept case. This run takes seconds. Campaigns use the
profile `measure`, in which Polars runs as its release does. The fixed seed and
the kept cases also run in this profile, which is the build that the tables are
measured in:

```sh
cargo test --offline --locked --profile measure -p dageist-polars-fuzz --test allowed_fuzz
```

The ordinary tests of the engine run the same target in a debug build, as a
stricter pass. In that build, Polars checks overflows and its own assertions. A
release build does not check them.

A finding that is specific to the debug build is a candidate to report to
Polars. It is not a fact for the tables. The limit `an-overflow` excuses the
overflows that this build panics on. Its kept case replays in `measure`, where
the tables and Polars agree on it.

In that profile, a case runs on the stack that the application gives the engine:
two megabytes. An expression that overflows this stack ends the process. The
case is then `current.case` among the kept evidence. This bound is approximate,
because the application is optimised further and its frames differ. A debug
build has much larger frames, so it runs a case on 256 megabytes.

The target is built on the `property` feature of
[dageist-fuzz](../../../../crates/dageist-fuzz/README.md), a dev-dependency of
the engine. A case holds the dtypes of the columns `a` and `b`, and a step
document. The document comes from its own writer, below one line that names the
dtypes. For a column that is a `Struct`, the line also names its fields, as
`"a_struct":[["k","Int64"],["n",[["p","Date"]]]]`. So a case is plain text:

```text
{"a":"UInt32","b":"String","revision":5}
{"version":1,"steps":[{"id":"s","call":{ … }}]}
```

To run more, name the seed and the number of cases. A campaign runs every case
that its seed makes, whatever the earlier cases did. It reduces each case that
disagrees to the smallest case with the same disagreement. The campaign writes
that case to `target/tmp/allowed-fuzz/` (or the directory that
`DAGEIST_FUZZ_KEEP` names) as
`<seed>-<its number in the campaign>-<its length>.case`. At the end, it prints
them all, with the number of cases that ended in each way. Run the campaign
alone, because a case that runs Polars uses many resources:

```sh
DAGEIST_FUZZ_SEED=7 DAGEIST_FUZZ_CASES=20000 cargo test --offline --locked --profile measure \
  -p dageist-polars-fuzz --test allowed_fuzz a_campaign -- --ignored --nocapture --test-threads=1 --exact
```

A campaign draws its methods evenly. So, as the catalogue holds more methods,
fewer cases of a seed hold any one of them. Even fewer hold two of them
together. To check the methods that a change is about as deeply as before, focus
the campaign on them. List them in `DAGEIST_FUZZ_FOCUS`, separated by commas.

Write a method as its name, `dt.replace`, or as its identifier in the catalogue,
`Expr.dt.replace`. For every method of a namespace, write a name that ends in a
dot, `dt.`. For a function that takes expressions, write its name, `date`, or
its identifier, `polars.date`. Examples are the functions that make a `Date` or
a `Datetime`. A function is a focus only if it takes expressions, which
excludes `col` and `lit`.

The target draws some steps of a table for itself, because they hold no
expression (`reverse`, `head`, `limit`, `tail`, `slice`, `first`, `last`,
`gather_every`, `drop`, `drop_nulls`, `drop_nans`, `fill_nan`, `with_row_index`,
`max`, `min`, `mean`, `median`, `sum`, `std`, `var`, `quantile`, `null_count`
and `count`). Write such a step as its identifier, `LazyFrame.head`. The reason
is that a name such as `reverse` belongs to the method of an expression.
`LazyFrame.` names all of these steps.

The aggregate of the pivot is evaluated against the values of a group, so its
root is `element` most of the time. The one name for this step is
`LazyFrame.pivot`. A step that groups has keys, aggregates and `having`
predicates that are expressions, and its shortcuts are steps of their own. Its
one name is `LazyFrame.group_by`. The target draws it only when the focus names
it. This is because a campaign with no focus finds the disagreements that the
[grids of the grouping](../../../../docs/explanation.md#grids-settle-what-a-campaign-does-not-reach)
and the limits leave unsettled.

A campaign that focuses on steps draws one of them in six cases of ten.

Every case of a focused campaign then holds at least one method, function or
step in focus. When an expression draws another method or its root, it draws one
of these instead, one time in four. The target draws the rest of the case as in
a campaign with no focus. If a case still holds nothing in focus, the target
draws it again. The same applies to a case written in more than 65536 bytes,
which is the most that the target admits. The tally counts these cases.

If `DAGEIST_FUZZ_FOCUS` is unset or empty, it names no focus. A seed then makes
the same cases as when the variable is unset. The campaign refuses a name that
matches no method, function or step that the variable can hold. The refusal
shows the name. For example, this campaign focuses on the methods of `dt` and
on `replace_strict`:

```sh
DAGEIST_FUZZ_FOCUS=dt.,replace_strict DAGEIST_FUZZ_SEED=7 DAGEIST_FUZZ_CASES=8000 \
  cargo test --offline --locked --profile measure -p dageist-polars-fuzz --test allowed_fuzz \
  a_campaign -- --ignored --nocapture --test-threads=1 --exact
```

A campaign runs only when the user asks for one. A batch lands on its grids. A
campaign on a batch runs new seeds. They focus on the batch: its methods of an
expression and its functions that take expressions. Each seed runs at the
default number of threads, and again with
`POLARS_MAX_THREADS=2 RAYON_NUM_THREADS=2`. This is because Polars handles some
parts differently on fewer threads.

A broad campaign, with no focus, runs separately from the focused ones. A
disagreement that it finds outside the batch is filed as an issue. It does not
delay the batch.

A campaign times each case. `DAGEIST_FUZZ_DEADLINE_MS` sets the deadline in
milliseconds. If the variable is unset, the value is 15000. If a case runs past
that deadline, it ends the campaign.

First, the campaign keeps the case as `<seed>-<number>-timeout.case`. It also
keeps the last case in which any thread panicked, as
`<seed>-<number>-panicked.case`. If Polars' streaming executor cannot finish a
query because of a panic of its own (#102), this case is the likely cause. Then
the campaign prints the findings so far and the number of the case that did not
end. It also prints the settings to continue from the next one. Last, it exits
immediately with status 75, and `cargo test` also returns this status.

The file `timeout.env` in the kept directory holds the same settings:

```text
the case 4012 did not end in 15000 ms
the case 4012 is kept as target/tmp/allowed-fuzz/00000000002c402a-4012-timeout.case
likely cause: a thread panicked in the case 4009, an earlier case, kept as …-4009-panicked.case
findings so far: 0
to go on from the next case, run again with
DAGEIST_FUZZ_START=4013 DAGEIST_FUZZ_COUNTED=3980
```

Read the two kept cases. You can replay them. Then run the campaign again from
the next case.

Each case that the seed makes and that runs gets the next number. The cases that
checked nothing also get a number. If a draw holds no method in focus, a focused
campaign draws again. The replaced draw is not a case. The next case gets the
number instead.

`DAGEIST_FUZZ_COUNTED` counts only the cases that checked something. Thus its
value is below the number of the case that did not end. In the example, 32 of
the 4011 earlier cases checked nothing. A case that did not end counts as
checked.

`DAGEIST_FUZZ_START` makes the cases before the start but does not run them.
Thus, from the start on, the cases are those of a run that began at the first.
`DAGEIST_FUZZ_COUNTED` makes the new run end where that run would end.

If `DAGEIST_FUZZ_COUNTED` is unset, every case before the start counts. Thus the
run ends earlier than the one it continues, by the number of cases before the
start that checked nothing. A start beyond the last case of the campaign would
make no case. The campaign refuses such a start.

The campaign also refuses a setting that is not an integer, the seed and the
number of cases included. It refuses a number of cases of 0 and a deadline of 0.
It refuses a count above the cases before the start or above the number of
cases. It refuses a start that makes more cases than a campaign counts. Each of
these refusals names the variable.

With `--exact`, the run excludes the other tests whose names contain
`a_campaign`. When a timed campaign starts, it removes any `timeout.env` that an
earlier run left in the kept directory. Thus, after a timed run, any
`timeout.env` there is from that run.

Some campaigns draw more than a million cases again, as one focused on very few
methods does. Such a campaign ends as insufficient coverage, and it says so. It
still tells what it found.

The tests run in `crates/dageist-polars/fuzz`, the directory of the package. A
relative `DAGEIST_FUZZ_KEEP` still starts at the root of the repository, where
these commands run.

A timeout can occur during the reduction of a case that disagrees. The campaign
keeps the timeout as `<seed>-<number>-reduction-timeout.case`. It keeps the case
that disagreed as it was, as `<seed>-<number>-unreduced.case`. The findings so
far tell of the timeout.

This loop continues until a campaign ends by itself. It runs in a subshell, so
the settings do not stay in your shell. If `DAGEIST_FUZZ_KEEP` is set, the loop
follows that variable. It stops at each end that leaves no `timeout.env`. This
end is a campaign that ran to its last case, or one that failed for another
reason, such as a case that disagrees. Every timeout stays in the kept
directory.

A case can end the process in another way, as one that overflows the stack does.
Such a case leaves no `timeout.env` and stops the loop. It is `current.case` in
the directory:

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

If a run continues after it finds a case that disagrees, the campaign keeps that
case in the directory as `<seed>-<number>-<length>.case`. Thus a run that ended
at a timeout after such a case reported it in its findings so far. The later
runs end without a failure. For this reason, the last status can hide such a
case. List the directory for such files.

Before each case runs, the campaign writes it to `current.case` in that
directory. To replay one kept case and see what the tables predicted and what
Polars did, name its file. A kept timeout is timed as in a campaign, and it ends
the replay with the same status:

```sh
DAGEIST_FUZZ_REPLAY=$PWD/target/tmp/allowed-fuzz/<file>.case cargo test --offline --locked \
  --profile measure -p dageist-polars-fuzz --test allowed_fuzz replay_a_case -- --ignored --nocapture
```

The replay prints the case, what the tables predicted of it and where, and what
Polars did and where. Where the tables refuse a part and Polars allows the step,
the output also shows the probe and what Polars said of it. If there is a
difference, the replay prints the limits that excuse it. It also prints the
outcome. Name the file by its full path, because the test runs from the
directory of the crate.

A disagreement is a finding to settle. Do not silence it. Read it. Run its case
in Polars by hand. Then decide which kind it is:

- **A defect of the engine.** Write the failing test with the code that it
  judges. The editor owns offers, the catalogue owns rules, and the native
  harness owns the table generator and Polars controls. If the tables change,
  refresh them as
  [the catalogue skill describes](../../dageist-catalogue/references/refresh-the-tables.md).
  Keep the case as
  `crates/dageist-polars/fuzz/tests/allowed_fuzz/regressions/fixed-<what>.case`.
  The normal run replays it and expects it to check something.
- **A part Polars does not evaluate**: the tables refuse a part, and Polars
  skips that part and so allows the step. The target settles such a disagreement
  by itself. It asks Polars about the part with a probe. If the probe shows that
  the tables are right, the target counts the case as refused where Polars does
  not evaluate the part.

  The target first asks about the part as it is written. If Polars refuses the
  part for the tables' reason, at the refused call, this answer settles the
  case. Otherwise, the target asks the limits next. Then it asks about the part
  apart from its surroundings, in the forms that follow.

  It asks about the refused call on a column of the dtype that reaches the call.
  It asks again with each literal of the call made a column of the literal's
  dtype. It asks about a join's key alone in the key position, and about the
  refused call on a column in that position.

  A refusal can be the target's own comparison of a call's plan with its rows
  (no refusal of Polars). For such a refusal, the target asks about the call on
  a column in the position where the case holds it. This answer counts only with
  evidence of three facts. First, Polars' plan and rows differ as the tables
  say. Second, Polars refuses the call there. Third, Polars allows two things
  there: a call whose plan and rows agree, and the column alone.

  The tables refuse some calls without knowing the dtype of an argument, with
  the reason that Polars gives for another dtype. For such a call, the target
  asks about the part as written. This form counts if Polars refuses it at the
  refused call and allows the part before that call alone. For this form, the
  target does not compare the reasons.

  A refusal in Polars' own words can be inside a predicate of a condition that
  has an `otherwise`. Polars drops this predicate where the values of the
  condition are one expression. For such a refusal, the target asks about the
  case with the last value of each condition made a fill forward of what it
  was. If Polars refuses this case for the tables' reason, this shows that
  Polars skips the predicate. For a call judged by its parts as below, a refusal
  for any reason shows the same. This refusal counts only where Polars allows
  the same case with the predicate that holds the refused call made `false`.

  The rule that a condition's predicate be a `Boolean` can refuse a predicate
  of a dtype for which the target can ask no column. This rule can also refuse
  one where no column is available, as in a pivot's aggregate. For such a
  predicate, the target asks about the condition alone, with what follows the
  condition removed. Polars can refuse this condition in the predicate and allow
  it with the predicate made `false`. Such a result shows that a sort key of one
  value or a fold to `true` is why Polars never evaluated the predicate.

  The tables judge some calls by each of their values beside a companion:
  `replace`, `replace_strict`, `is_between`, `is_close` and `dt.replace`. Such a
  call counts when Polars refuses the part at the call or in what it is given,
  whatever words Polars uses. This is because the value that the tables refused
  first is not always the one that Polars meets.

  The limit for a literal asks the same of the case run again with columns. For
  a comparison that follows the null literal, the limit accepts either of two
  refusals. One refusal has the tables' reason. The other refusal is at the call
  or in what the call is given.

  The replay shows the probe and its result. Where the probe settles nothing,
  Polars allows it, refuses it for another reason or at another call, or the
  evidence is missing. The case is then one of the other kinds.

  Keep a case that the probe settles as
  `regressions/stricter-<what it shows>.case`. The normal run replays this case
  and expects it to say so. Do not add a limit for such a case. A part that
  Polars skips is not a limit of the tables, because the editor holds every part
  to its types.

  The probe is in `allowed_fuzz/probe.rs`. If a part has no probe, write one for
  it in that file. Add tests with the new probe. The tests show that if Polars
  allows the probe, refuses it for another reason, or refuses it at another
  call, the probe settles nothing. Further tests show that a refusal that a
  control meets too does not settle a mismatch.

  Polars skips a part for a cause, and evaluates it where that cause is absent.
  `allowed_fuzz/masks.rs` holds each cause as a pair of cases that differ in the
  cause alone. These pairs make sure that the target settles a part only where
  the cause is present.
- **A count that is the rows or one value by chance**: the tables refuse a
  count of values that the data or the arguments decide. The refusal comes from
  the rules `values-meet-in-count` and `window-input-is-not-counted`, or from
  `it cannot end here` for a count. Polars allows the step, because the count is
  the table's rows or one value. `head(10)` of three rows is an example, and so
  is `mode` of a column with one most common value.

  The target settles such a case by itself. It reduces the step to the one item
  that holds the refused location. It runs that item again on twelve rows, on
  four rows that tie and on three rows with a null in every column. It also runs
  the item with 2 as the argument that decides its count. Where Polars refuses
  one of these runs for lengths, the target counts the case as stricter by
  design.

  An item with counts at more than one location settles nothing. Report it. The
  probe above asks about a sort key of one value that Polars drops, where Polars
  refuses the part alone for lengths. For a dropped part whose count is by
  chance, the target asks about the part apart from the case.

  Keep a case that is stricter by design as
  `regressions/by-design-<what it shows>.case`. The normal run replays it and
  expects it to say so.

  A count can stay the rows with any rows, as the most common values of the
  indices that sort a column do. Such a count is not a case of this kind. The
  limit `a-count-no-rows-change` excuses it, because the sample's rows, the
  controls above and every other input keep it at the rows or one value. If this
  limit does not excuse such a case, report it, because the walk could know it.
- **A case the tables say they do not cover**: the tables allow the case and
  Polars refuses it, or Polars evaluates a part and accepts it. Examples of such
  a part are a literal that Polars broadcasts and the nulls that the sample's
  rows leave. The probes do not show such an acceptance.

  A finding of a campaign first becomes a cell or an axis of a grid on the
  shared helper. A commit that fails adds this cell or axis. Then a fix of the
  walk in the next commit settles the finding, or a `Known` line with a true
  reason does. A kept case does not replace the cell.

  A limit is the answer only where the cause is outside what a grid can express.
  Three causes are of this kind. In the first, the data decide the outcome on
  rows that the grid's sample cannot fix. In the second, Polars names refusals
  in a nondeterministic order. In the third, the cause is in the harness itself.

  A limit has a control that Polars runs. A match of the refusal's words never
  replaces this control. Add or extend a `Limit` in `allowed_fuzz/limits.rs`.
  Give it the sentence that says what the tables were not measured on. Say this
  in
  [the explanation](../../../../docs/explanation.md#what-the-tables-are-checked-against)
  too.

  A limit excuses a case only where it is the cause. The feature that a limit is
  about can be present beside another cause, such as a literal beside a part
  that Polars skips. Where this can occur, gate the limit on the case run again
  without the feature. The limits for an `explode` and for a literal do this.

  Also show such a limit with two cases that differ in the cause alone. One of
  the two has the cause. A control is evidence only where it can be built and
  differs from the case itself. Such a limit needs this evidence to apply to a
  case.

  Keep the case as `regressions/uncovered-<limit>.case`. The normal run replays
  it and expects the limit to excuse it. Every limit has a case with this name.
  A limit can also have other cases, filed as
  `regressions/uncovered-<limit>--<what it shows>.case`. Where another limit
  also explains such a case, `--also-<limit>` follows `<what it shows>`.
- **A mistake of the generator**: Polars refuses the case for what no table is
  about, such as a value that depends on the rows. Correct
  `allowed_fuzz/generate.rs`. Say why in a comment there.
- **The asker differing from the engine**: the finding
  `asker-differs-from-the-engine` of the property `asker-agrees-with-engine`.
  This finding is not a disagreement between the tables and Polars. For a step
  that the walk refuses, the target asks Polars through
  `crates/dageist-polars/fuzz/src/ask.rs`. This asker is a copy of what the step
  engine builds.

  For a case whose step the walk allows, the target asks both the engine and the
  asker. It then compares their answers: whether and where Polars refuses the
  step, in what words, and the dtype of every expression. It compares the words
  of a refusal of the rows without the values that they name. For a refusal of
  the schema, the comparison is exact.

  Read the two answers in the finding. Replay the case. Find which of the two
  builds the step another way.

  If the engine's builder changed, the copy is the one that differs. The builder
  is in `document/run.rs` and in the patterns and durations of
  `document/model.rs`. The copy then follows the builder. The other possibility
  is a refusal of the engine that the asker lacks. If Polars panics without it,
  that refusal belongs in the asker.

  Add the case as a test in `allowed_fuzz/observe.rs` with the fix. Do not
  excuse such a case with a limit. A limit is about the tables, and this finding
  is about the target.

With `DAGEIST_FUZZ_STRICT=1`, the limits and the probe excuse nothing. This
shows what each of them would otherwise report. The tally printed with
`--nocapture` counts the cases that a limit excused. It also counts those
refused where Polars does not evaluate the part.

At its end, the tally gives six totals. They are the cases that agreed, and
those that both the tables and Polars refused for different reasons. Next are
those that a limit excused, and those refused where Polars does not evaluate the
part. Last are those that a stricter rule refused, and those that disagreed.
Thus a limit that excuses most of what a campaign makes is visible.

A case that the tables and Polars both refuse for different reasons is not a
finding. The allowance is right, but Polars never judged what the tables
refused. So the tally counts the case apart from the cases that agreed. The
outcome of such a case names both reasons.
