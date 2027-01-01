# Prepare A Polars Issue

Each Polars bug that dageist finds first has one issue in dageist, with the
sections of Polars' own bug form. The user files the bug from that issue. This
page says where the issues are, how a finding becomes one, and what follows
after the user files it.

## Where The Issues Are

[#292](https://github.com/bj-data-eng/dageist/issues/292) is the root, and the
`Known` lines cite it. Its body is an index. The index also has a line for each
finding that has no issue. Below it:

| Issue | Holds |
| --- | --- |
| [#711](https://github.com/bj-data-eng/dageist/issues/711) | The bugs that dageist filed in Polars' tracker |
| [#712](https://github.com/bj-data-eng/dageist/issues/712) | The two lists of bugs that are not filed |
| [#838](https://github.com/bj-data-eng/dageist/issues/838), below #712 | Wrong results with no error, lost data and crashes |
| [#839](https://github.com/bj-data-eng/dageist/issues/839), below #712 | Panics, refusals of a correct call and wrong planned dtypes |

The issue of each bug has a type that gives its state: `upstream-issue-draft`,
`upstream-issue-filed` or `upstream-issue-closed`. Its field `Upstream Repo`
names the project, `Polars`. The repository guide gives its labels.

The priority label of a draft is an estimate of the label that Polars'
maintainers would give:

| Label | Label of Polars | Usual bugs |
| --- | --- | --- |
| `P0` | `P-critical` | Rare: most often a regression that breaks a common query. A less severe regression is `P1` or `P2` |
| `P1` | `P-high` | A silent wrong result or lost data from common input, and a panic, a memory fault or a deadlock that common input reaches |
| `P2` | `P-medium` | A panic, a wrong planned dtype or a refused correct call in a usual call. A panic or a missing error after a likely mistake in an argument. A wrong result from unusual input |
| `P3` | `P-low` | A fault that only a contrived call, an extreme value or a meaningless argument reaches, and a minor fault in a message, a type hint, a display or performance |

A filed bug keeps the label of its draft until Polars labels it. Then
`upstream.py` gives its issue the level of Polars. A bug that was filed without
a draft has no estimate.

GitHub allows 100 sub-issues for one issue. The sub-issues of #838 and #839 are
in the order in which to file them, the highest priority first. Within one
priority, file those of #838 before those of #839.

## The Working Folder

`tmp/polars-issues/` of the main checkout holds the texts and the tools. Run the
tools with `python3` from this folder. `post.py`, `tracker/arrange.py` and
`upstream.py apply` write to dageist's tracker. No tool posts in Polars'
tracker.

- `inbox/`: the scripts that wait for this procedure. `inbox/done/` holds those
  that have an issue or a recorded reason;
- `cases/<number>_<name>/`: the text of one issue, in parts. The docstring of
  `case.py` lists the files;
- `cases-filed/`: the cases of the bugs that the user filed;
- `cases-dropped/`: the cases that got no issue, or whose issue is closed;
- `comments/`: drafts of comments for Polars' tracker, which the user posts;
- `tracker/`: the order of the issues, the briefs for the agents,
  `priority-examples.md`, which lists bugs that Polars' maintainers labelled,
  and `known-lines.json`, which gives the issue or the row for each line of code
  that cites #292.

| Tool | Work |
| --- | --- |
| `case.py run <number>` | Runs the reproductions on the release and on the build of Polars' main, with a limit of time and memory |
| `case.py render <number>` | Builds the text of the issue |
| `post.py post <number>` | Creates the dageist issue of a case, or updates it where the case changed |
| `post.py filed <number> <Polars number>` | Moves the issue of a case to #711 after the user filed the bug |
| `post.py close <number> <reason>` | Closes the issue of a bug that is not filed after all |
| `tracker/arrange.py` | Puts the issues of #838 and #839 in the order of `tracker/order.py` |
| `tracker/index292.py` | Writes the body of #292 to `tracker/292-now.md` |
| `upstream.py plan`, `upstream.py apply` | Read the state of each filed bug from Polars' tracker, then update its dageist issue |

The case folder is the source of an issue that is not filed. Change the case,
and run `post.py post`. The next update replaces an edit that was made on
GitHub.

## Prepare A Finding

1. Read the script and its bounds. If a later step shows that Polars has no
   fault, write the reason in the header of the script, tell the user, and
   continue at step 13.
2. Run it on the release, with `tmp/python`, and on the [build of Polars'
   main](#build-polars-main), with `tmp/python-main`. Use
   `pisct run --timeout-seconds`.
3. Find the cause in the source of Polars. Name a function after you have read
   it.
4. Compare the cause with every bug that dageist holds. One cause is one issue.
   Two symptoms of one missing check are one issue. One symptom from two places
   in the code can be two issues, and each of them names the other.
   Compare it with the rows of `tracker/index292.py` too.
   - If the finding belongs to a bug that is not filed, change that case. Add
     the number of the script to `drafts.txt`, and the grid file to
     `tracking.md`. Judge its priority again. Continue at step 7.
   - If the bug is filed, continue with [the steps for a filed
     bug](#add-a-finding-to-a-filed-bug), also where main has fixed it.
   - If the finding belongs to a row, add the grid file to that row. Continue at
     step 12.
   - If no issue and no row holds the finding and main has fixed it, continue at
     step 11. Do the same for a fault that only a debug build of Polars shows.
5. Search Polars' tracker for earlier reports and for fixes since the release.
   Use two or three words for each search, because a quoted phrase hides
   results. A bug that others reported, or that an open pull request changes,
   gets no issue. The same applies to a behavior that the documentation, a
   maintainer or a test of Polars shows as intended. For both, continue at
   step 11.
6. Reduce the reproduction and write the case. Its number is the lowest number
   of the scripts that it covers. Write the priority and its reason to
   `priority.txt`. To select the level, compare the bug with those in
   `tracker/priority-examples.md`.
7. Run `case.py run`, and compare the output of both builds with each statement
   of the text. Run `case.py render`.
8. Get an independent review of the case. The reviewer also looks for overlap
   and for earlier reports, and judges the priority. Correct the case. Where the
   substance changed, get a new review.
9. Add the number to `tracker/order.py`, at its place among the bugs of its
   priority. If a finding changes the place of an existing case, move its
   number. `SILENT` is the list of #838, and `OTHER` that of #839.
10. Run `post.py post`, then `tracker/arrange.py`. Continue at step 12.
11. Add the finding to the list of `tracker/index292.py` that gives its reason:
    `FIXED` on main, reported by `OTHERS`, `INTENDED`, or seen in a `DEBUG`
    build. If only dageist judges a behavior as intended, say so in the row.
    Name the grid files without their path and `.rs`. The tool stops at a name
    that `origin/main` does not hold.
12. Run `tracker/index292.py`. It stops and names each entry of
    `known-lines.json` whose issue or row is gone. Give such an entry its new
    place, or delete it if its line of code is gone. Post the result with
    `gh issue edit 292 --repo bj-data-eng/dageist --body-file
    tracker/292-now.md`.
13. Move the script to `inbox/done/`.

### Add A Finding To A Filed Bug

1. Add the finding to the item "**More forms:**" in the `notes` of the bug in
   `filed.json`, or make that item. Name each grid file as `<name>.rs` in code
   font.
2. If the build of main still shows the finding, draft a comment for Polars in
   `comments/`, and tell the user.
3. Run `upstream.py plan`, then `upstream.py apply`.
4. Continue at step 12 of [Prepare A Finding](#prepare-a-finding).

## Write The Text

- Keep it short. It has one main reproduction and at most two more, all
  minimal. Its description is two or three short paragraphs. They give the
  cause, with its file and function, and say in one sentence what else it
  reaches. The expected behavior is one line. Coverage tables, dtype lists,
  engine tables, caveats and reviews go into `Tracking` or into local notes.
- Where the wrong result is silent, the first reproduction shows that result.
- The title states the wrong behavior in one line. It names the engine as
  "streaming engine" or "in-memory engine" where one engine is affected. Do not
  write "default engine", because Polars' labeller reads the title.
- In the sections of Polars' form, `#N` is an item of Polars' tracker. GitHub
  links it when the text is there. The description names related issues and pull
  requests of Polars, including the earlier reports from dageist.
- `description.md` ends with the line below. `case.py` adds the footer after it.

  ```text
  Reproduced on <release> and main at [<short sha>](https://github.com/pola-rs/polars/commit/<full sha>) (<commit date>).
  ```

- `Log output` is the output of the example when it runs with
  `POLARS_VERBOSE=1`. `case.py` shortens the Python traceback to its last line,
  because its paths show local names.
- `Tracking` is the last section, and it stays in dageist. It is a list: the
  state upstream, what dageist does about the bug, more forms and related issues.
  Its first item begins with `**Upstream:**`, and `post.py filed` replaces that
  item. The section names each grid file with a `Known` line of the bug in code
  font, because the index of #292 reads these names. In this section, `#N` is an
  item of dageist. A Polars item is a link through `redirect.github.com`, which
  adds no entry to the timeline of that item.

## File A Bug

The user files each bug through the web form of Polars, whose template sets the
triage labels. Do not give the user a prefilled link, because it resets the
form.

Before the user files a bug:

1. [Build Polars' main](#build-polars-main) again if its commit is older than a
   week, and run the reproductions.
2. Search Polars' tracker again.
3. If main has fixed the bug, or another person has reported it, do not file it.
   Close its issue as [the next section](#follow-a-bug) says.
4. Correct the line "Reproduced on", and update the issue with `post.py post`.

The user copies each section into its field. The code fence of `Log output`
stays out, because the form adds one.

After the user files it:

1. Run `post.py filed <number> <Polars number>`.
2. Run `upstream.py plan`.
3. Run `upstream.py apply`. It copies the posted text, sets the type, writes
   `Tracking` and copies the priority of Polars, if it gave one.
4. Add the Polars number to `tracking.md` of each case that names this issue
   under `Related`. Add it to `description.md` too, where that item says so. Run
   `post.py post` for each of these cases.
5. Run `tracker/index292.py`, and post the result.

## Follow A Bug

- Run `upstream.py plan` and `upstream.py apply` to bring the state and the
  priority of the filed bugs up to date. Count a bug as fixed when the fix is on
  Polars' main.
- If Polars fixes or refuses a bug before the user files it, or another person
  reports it, run `post.py close`. Give the version, the statement or the report
  as the reason. Add the bug to the lists of `tracker/index292.py`. Run that
  tool, and post the result.
- The issue of a filed bug stays open until `vendor/polars` holds the fix. If
  Polars refuses the bug, close the issue as not planned.

When Polars [moves to a new release](move-polars.md):

1. Install the new release in `tmp/python`, with the approval of the user.
2. Change `RELEASE` and `RELEASED` in `upstream.py`. Write `logs/versions.txt`
   again with `pl.show_versions()`.
3. Run `case.py run` for each case that is not filed. Close the issue of each
   fixed one with `post.py close`. For each other case, correct the line
   "Reproduced on" and run `post.py post`.
4. Run the reproductions of each filed bug that Polars closed. The text of each
   is in `tracker/filed/`. Close the issue of each fixed one as completed.
5. Correct the `Known` lines and the rules that name a fixed bug.
6. Recheck the lists of `tracker/index292.py`. Run that tool, and post the
   result.

## Build Polars' Main

`tmp/polars-main` holds the source of Polars' main branch, and
`tmp/python-main` the Python environment with its build. The build still reports
the version of the last release, so the commit identifies it.

Before the download, get the approval of the user. Then run these commands from
`tmp/polars-main`:

```sh
git fetch --depth 1 origin main
git checkout --detach FETCH_HEAD
pisct run --timeout-seconds 3000 -- env CARGO_TARGET_DIR=$PWD/target \
  ../python-main/bin/maturin build --profile fast-release \
  -m py-polars/runtime/polars-runtime-32/Cargo.toml \
  -i ../python-main/bin/python -o ../polars-main-dist/<short sha>
../python-main/bin/pip install --force-reinstall --no-deps \
  ../polars-main-dist/<short sha>/*.whl
../python-main/bin/pip install --force-reinstall --no-deps ./py-polars
```

After the build, write its commit and date to `MAIN` in `upstream.py`. The body
of #292 names this commit.
