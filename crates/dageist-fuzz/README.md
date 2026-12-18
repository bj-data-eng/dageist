# dageist-fuzz

`dageist-fuzz` runs bounded verification and retains reproducible evidence.
Each consuming crate owns its cases and semantic expectations. This framework
supplies common generation helpers, exhaustive grids, coverage engine adapters, process
execution, evidence storage, replay, reduction and campaign control. It does
not decide whether a catalogue rule, a pipeline step or a Polars result is
correct.
Benchmarking is outside the current scope.

## Provenance

This crate is a port of `surgeist-fuzz` from the
[Surgeist](https://github.com/bj-data-eng/surgeist) repository (MIT, the same
owner), taken at commit `bf5d30dd9272337b265a34a9793a6c28b309fb23`, with its
tests and its controlled author fixture. The port renames Surgeist identifiers
to Dageist ones and moves the three source-evidence values it used from
`surgeist-generator`, `RelativePath`, `Sha256Digest` and `SourceRevision`, into
this crate; it takes no other part of that package. It aligns its shared
dependencies with the root lock file, so `toml` is 1.2.1 where Surgeist used
0.9.8.

## Author a case once

Implement `CaseTarget` in the owner's fuzz package. `generate` interprets coverage engine
entropy and materializes a concrete case; `encode` and `decode` define the
versioned canonical replay format; `evaluate` checks independently justified
properties. The same evaluator is used by property testing, coverage testing
and replay. `reduction_candidates` optionally supplies smaller domain-valid
cases. Every evaluation starts with fresh state.

For raw input, the codec can preserve bytes directly. Structured input needs
an explicit lossless codec. Arbitrary's byte stream is generation entropy; it
is not that codec. Preserve code units, ordering, stable fixture identities,
operation sequences and context that affect the result. Increment the codec
revision when its interpretation changes and the generator revision when
generation changes. Unsupported revisions are rejected, without migration
machinery.

The [controlled author fixture](tests/fixtures/subject/fuzz/) demonstrates this
workflow. Its toy predicates deliberately contain detectable failures. These
are framework smoke controls, not properties of any production crate.

### Register the owner package

Use an owner-local package such as `crates/dageist-polars/fuzz/`, named
`dageist-polars-fuzz`. Add it to the root workspace outside `default-members`.
It may depend on its production owner and on this framework; production code
must not depend on the fuzz package. Keep the product's single root lockfile.

Declare one descriptor file in the package manifest:

```toml
[package.metadata.dageist-fuzz]
descriptor = "fuzz.toml"
```

The descriptor has schema `1`, a nonempty `targets` list and a `fixtures` list
of contained owner-local paths. Each target declares an owner-qualified ID,
binary, properties and requirement sources, codec and generator identities,
encoding, input bounds, build features/capabilities, minimum evaluated count
and generation-rejection allowance. See the executable fixture's
[descriptor](tests/fixtures/subject/fuzz/fuzz.toml) for the complete schema.
Each requirement source is a URL or a path to an existing file relative to the
Cargo workspace root, optionally followed by `#fragment`; discovery rejects a
missing, non-file or escaping path. It also validates package ownership,
binary/feature names and fixture paths.
It uses Cargo metadata and the declared file, with no central target list.

An owner binary normally calls `worker::serve(&target)`. The framed protocol
captures canonical bytes before evaluation, then returns the observation.
With its explicit coverage feature, the same named binary uses libfuzzer-sys's
safe `fuzz_target!` macro and `CoverageDriver::libfuzzer_entry_framed`. The
ordinary build remains a replay worker; the separately instrumented build is
the coverage executable. Keep libfuzzer-sys optional in the owner package.
The shared framework does not link libFuzzer into ordinary builds.
Construct campaign drivers with `CoverageDriver::for_campaign`: the command
passes a positive attempt limit, and the adapter reserves one attempt before
generation or evaluation, including initial corpus inputs. Once exhausted,
subsequent callbacks produce no owner calls or observations. Unchecked product
observations and generation errors still consume an attempt; they do not become
successful evaluations merely to fill the budget.

### Define meaningful expectations

Properties name the requirement or independent oracle they verify. Expected
product rejection counts as an evaluation only when the owner identifies
actual checked properties; an unchecked rejection is an observation.
Generation discard is separate. No evaluated cases means no verification.
Generated runs must meet their declared minimum count and rejection allowance.

Use `generation::Budget` to admit byte, text, node, depth, edge and operation
costs before construction. Its flat `OrderedForest` checks references and
traverses iteratively. It describes fixture topology, not pipeline-graph or
table semantics. Generic payloads must supply their own resource charges and
control their own allocation, traversal and destruction. Budget accounting is
not a claim to bound allocator overhead or arbitrary product memory.

The `property` feature provides real proptest strategies and a bounded runner,
plus proptest-state-machine authoring support. The `coverage` feature supplies
Arbitrary helpers and the coverage adapter. Numeric helpers preserve exceptional
floating-point bit patterns and integer boundary values. UTF-16 helpers preserve
unpaired code units; UTF-8 helpers reject invalid input instead of rewriting it.

## Enumerate a grid

A campaign samples a space and keeps what fails; a grid, in `grid`, enumerates
a space and accounts for every cell of it. Build `Choices` for each axis, each
choice labelled, with what the axis leaves out named by `leave_out` or
`keep_unless` and its reason, and with `thin` or `one_of_each` saying how a
quick run keeps fewer choices. A run judges every cell unless
`DAGEIST_GRID_SCALE=quick` asks for the choices each thinned axis keeps
(`Scale::of_run`). A `Grid` is the product
of its axes: each cell is made from its number when a thread takes it, so a
grid of millions holds none of them, and `Grid::judge` gives every cell to the
consumer's judge on several threads, ending the process with the cell's name
where one passes `DAGEIST_GRID_DEADLINE_SECS`.

The judge returns a `Judged` outcome whose `Kind` the consumer defines: which
kinds are agreement, counted and not kept, and which count as judged.
`Verdicts::assert_agree` takes `Known` lines, each a kind, a `Pattern` of the
cells' labels, the words said of them and a reason. Every run checks for a
cell no line names or a line specific to the grid that names an axis it lacks.
A full run also checks for stale lines and too few judged cells. A sample or
an axis with choices removed can skip the cells that would satisfy those two
checks.

A judge may give a cell a second judge, another implementation that judges it
too, and say with `Judged::second_judge` what became of the cell's turn with it.
`Verdicts::tally` records outcomes by kind, line and what decided them, the
cells by what became of their turn with a second judge (and that no cell was
given to one), what each axis left out or thinned, and how long the run took.
`assert_agree` prints the tally and writes it as JSON where
`DAGEIST_GRID_TALLY_DIR` is set.
`Grid::sample(cells)`, or `DAGEIST_GRID_SAMPLE=<cells>` for every grid of a run,
judges about that many cells spread over every axis and projects how long the
whole grid takes on the same threads. `Grid::draw` picks a cell from `Entropy`,
so a campaign can sample the space a grid enumerates.

The engine's grids are in `crates/dageist-polars/fuzz/`, whose judge, axes and
world are the consumer's side of this contract.

## Evidence and replay

Failures retain canonical input bytes separately from strict JSON metadata.
The metadata records the target/codec/generator, source revision, lockfile and
executable digests, toolchain, coverage engine, sanitizer, platform, features, providers,
finite run settings and observation. A seed alone cannot reproduce a structured
case and is never substituted for its concrete bytes.

Unknown process termination after capture has a separate `CaptureArtifact`.
It retains the concrete input and process evidence without inventing a property
or failure key. Termination before capture reports unavailable evidence.
Diagnostic output and cleanup status remain explicit.

`ArtifactStore` operates on a caller-owned root with entry, byte, input and
metadata quotas. Handle-relative no-follow operations reject path escapes and
symlinks. Evidence bundles are immutable; the commit marker is published last.
Every published run records its terminal outcome separately from counts and
cleanup. `report` includes these validated records, preserving cancellation,
resource stops and insufficient evaluation even when their counts coincide.
An interrupted reduction retains an incomplete report and its previously
verified best input; a response cannot confirm a candidate after failed cleanup
or abnormal process termination.

Interrupted bundles are reported as partial recovery material and cannot be
loaded as complete evidence. A duplicate is accepted only if its bytes and
metadata match. Concurrent writers wait up to five seconds for the publication
lock; persistent contention reports a resource stop before writing. Do not use
generated corpus directories as crash archives.

Exact replay requires the recorded build identity. Comparing with a changed
build is an explicit operation that writes a separate comparison record and
preserves the original. Keep checked-in seeds and promoted regressions separate
from writable corpus, captures and findings. Promotion is a manual owner action:
review the case, add a focused expectation with its requirement source, then
commit it in the consuming crate.

## Reduction

Reduction reconfirms the original and each accepted result against the exact
property, class and stable discriminator. Different failures, expected rejection
and generation discard do not qualify. Repeated confirmations expose observed
flakiness. Attempt, time and output limits bound the search; cancellation retains
the best verified result. The report preserves the original, accepted chain and
replay observations. It does not promise a global minimum.

Raw inputs use bounded deletion and byte simplification. Structured cases use
owner candidates so identities, references and context stay valid. Canonical
bytes are verified separately when re-encoding changes the submitted bytes.
Campaigns use isolated replays through the common process executor;
`reduce_direct` is only an in-process convenience and cannot interrupt a hung
owner call. An unqualified panic/crash key cannot prove the same bug and is
unsupported for semantic reduction.

For a raw case captured from a coverage build, `minimize --coverage-engine-proposal`
first asks that recorded coverage engine for a smaller candidate, then verifies it through
ordinary owner replay. This requires a dated nightly and a whole-second
`--case-ms`. It also verifies that passing the raw canonical bytes back through
owner generation yields exactly those bytes. Structured cases use owner
candidates instead. Coverage engine proposal output is recorded separately from replay
observations and consumes the same total output and wall budgets. `--cases`
bounds attempts per coverage engine process; the coverage engine can launch child processes during
reduction. `--attempts` bounds ordinary confirmation replays, while the shared
wall deadline bounds the complete operation and descendant cleanup remains
separately bounded.

`minimize --corpus /absolute/path/to/retained-entropy` asks the recorded coverage engine
to reduce coverage inputs. It copies the originals, writes a separate proposed
corpus and records the process outcome in `proposal.json`. A successful proposal
can be supplied to `run --restart-corpus`; failure artifacts and the original
corpus remain unchanged. The corpus and raw proposal modes are mutually
exclusive. Both use explicit storage bounds and the selected coarse coverage engine
memory guard, without claiming an OS memory limit.

Tooling probes confirmed that `cargo-fuzz tmin` can switch to an unrelated
panic and `cmin` can remove crashing corpus seeds. Their exit status alone is
not evidence of same-failure reduction or preservation of failures.

## Execution and limits

The initial process backend supports Apple-Silicon macOS. It runs one owned
process group, transports bounded stdin/stdout/stderr without blocking helper
threads, observes cancellation and deadlines, escalates TERM to KILL when
needed, reaps the child and checks descendant group disappearance. Cleanup
failure remains distinct from the worker result. It never discovers unrelated
processes for termination.

Memory policy must be explicit. This backend supports accepted unbounded
memory and rejects a required hard limit before spawning. RSS sampling is
unavailable and reported as such. Input/structure admission, duration, output
and storage limits are enforced at their stated boundaries; they are not a
hard whole-process memory ceiling.

Coverage observations stream through a length-prefixed strict JSON decoder.
The decoder retains one bounded frame and the exact current canonical case;
successful evaluations contribute aggregate counts and checked properties.
They do not create one immutable canonical corpus artifact per evaluation.
Coverage engine stderr retains a bounded diagnostic tail and reports truncation. Buffered
tool and replay calls keep their finite output quotas. Source coverage reports
additionally require compiler LLVM tools; sanitizer-guided feedback does not.

## Run a finite campaign

The command uses `clap` for subcommands, generated help, and argument errors.
Build it explicitly:

```sh
cargo build --offline --locked -p dageist-fuzz --features execution --bin dageist-fuzz
target/debug/dageist-fuzz --help
target/debug/dageist-fuzz check --help
```

Prepare a clean, committed source checkout separately from active implementation.
The command does not create or update that checkout. Put campaign output outside
it. Toolchains and owner dependencies must already be available: discovery and
builds run offline, locked, and with one Cargo job. The framework never downloads
a tool or dependency during a campaign. Its locked Cargo build invokes the
libFuzzer target directly; `cargo-fuzz` is available for separate owner tooling
but is not a hidden build or installation step.

For an owner that has registered `dageist-example::bytes`, use:

```sh
fuzz_source=/absolute/path/to/clean/source
fuzz_work=/absolute/path/to/owned/campaign
target/debug/dageist-fuzz list --source "$fuzz_source" --crate dageist-example
target/debug/dageist-fuzz validate --source "$fuzz_source" --crate dageist-example
target/debug/dageist-fuzz check --source "$fuzz_source" --work "$fuzz_work" \
  --target dageist-example::bytes --toolchain 1.99.1 \
  --memory-policy unbounded --cases 100 --wall-ms 30000 --case-ms 1000
target/debug/dageist-fuzz run --source "$fuzz_source" --work "$fuzz_work" \
  --target dageist-example::bytes --toolchain nightly-2026-09-01 \
  --memory-policy unbounded --cases 1000 --wall-ms 30000 --case-ms 1000
```

The example owner is a placeholder. The checked-in executable example uses
`dageist-fixture::bytes` or `dageist-fixture::structured` with
`--manifest crates/dageist-fuzz/tests/fixtures/subject/Cargo.toml`.
Review the owner's requirement sources and independent expectations before
interpreting its successful result. `check --input /absolute/canonical.case`
replays the supplied case; `run --input /absolute/entropy.seed` supplies generation
entropy. Structured entropy is not a canonical case file.

`check --regressions /absolute/owner/fuzz/regressions` evaluates every selected
regular file once in deterministic path order. The directory must belong to a
registered fixture path; traversal and symlinks are rejected. Set `--cases` high
enough to admit all selected files. An empty directory reports `empty` without
falling back to generated cases. Checked-in regressions remain immutable.

Each command prints a JSON summary on stdout and a short human summary on stderr.
Exit codes are: `0` sufficient observed evaluations, `1` finding, `2` invalid or
unsupported request, `3` infrastructure failure, `4` cancellation, `5` resource
stop, `6` insufficient evaluations, and `7` empty selection. These distinguish
test results from operational failure; none establishes exhaustive correctness.

The default is one worker. `--workers N` explicitly partitions check/run budgets
across at most eight workers. Instrumented per-case deadlines are enforced in
whole seconds; `run` rejects a `--case-ms` value that is not a multiple of 1000.
The shared supervisor separately enforces the exact campaign wall deadline.
`--memory-policy unbounded` accepts this backend's stated memory capability;
required hard limits are rejected. The coverage engine's RSS guard is coarse and is not
OS memory enforcement. No RSS sample is fabricated.

`--storage-bytes` and `--storage-entries` bound the immutable artifact store.
`--session-bytes` and `--session-entries` separately bound mutable coverage
session data, including active and retained coverage engine entropy inputs, diagnostic
tails, progress checkpoints and temporary replacement space. Admission accounts
for the input ceiling and round attempt ceiling before starting the coverage engine.
Configurations unable to admit a round and required exact evidence are rejected.
Build products are outside these evidence quotas. A stopped or failed publication
cannot be reported as successfully retained evidence. Preserve originals when
making space; never replace a failure archive with a minimized coverage corpus.

## Run continuous coverage

Use `run --continuous` to run finite coverage engine rounds within one logical campaign:

```sh
target/debug/dageist-fuzz run --source "$fuzz_source" --work "$fuzz_work" \
  --target dageist-example::bytes --toolchain nightly-2026-09-01 \
  --memory-policy unbounded --continuous --case-ms 1000 \
  --round-cases 1000 --round-ms 30000 --retained-entries 64 \
  --session-bytes 268435456 --session-entries 4096 --log-bytes 65536 \
  --progress-ms 1000 --cancel-file /absolute/path/to/cancel-request
```

Continuous mode stops on cancellation, a finding, a resource limit or an
infrastructure failure. It accepts one worker and conflicts with explicit
`--cases` or `--wall-ms`. Other commands reject continuous mode. Finite `run`
retains its defaults of 100 total cases and a 30,000 ms campaign wall limit;
`check`, replay, reduction and finite parallel workers retain their existing
roles. Both finite and continuous coverage use the same streaming and retention
machinery.

All of the following controls must be positive:

| Control | Default | Meaning |
| --- | --- | --- |
| `--round-cases` | 1000 | Owner attempts admitted in one coverage engine round |
| `--round-ms` | 30000 | Coverage engine round wall deadline in milliseconds |
| `--retained-entries` | 64 | Maximum retained coverage engine entropy inputs |
| `--session-bytes` | 268435456 | Mutable session file byte budget |
| `--session-entries` | 4096 | Mutable session entry budget |
| `--log-bytes` | 65536 | Retained coverage engine diagnostic tail bytes |
| `--progress-ms` | 1000 | Minimum periodic checkpoint interval in milliseconds |

`--round-cases` must be at least three to admit coverage engine startup, a retained seed
and a mutation. Session admission may lower the effective round and retention
limits to fit the simultaneous storage envelope; the checkpoint reports the
effective limits. The per-case deadline must fit the round deadline.

The source and build identity are pinned once, checked between rounds and reused.
After each coverage engine has completed process cleanup, the campaign selects a bounded
entropy corpus for the next round. Selection is deterministic and favors smaller
inputs; the progress checkpoint discloses dropped entries and bytes. A capped
corpus can lose coverage diversity. Restarting the coverage engine over retained entropy
is a fresh coverage engine run and does not preserve its in-memory coverage state.

The summary's run directory contains `session-state/progress.json`. This
replaceable checkpoint records mode, completed rounds, aggregate evaluated and
generation-rejected counts, checked properties, source/build identity, round
budgets, retention/drop facts, streamed output byte totals, diagnostic truncation,
elapsed coverage engine campaign time and terminal status.
It is replaced periodically and at round completion or termination. The
checkpoint size and the number of session directories do not grow with the
number of rounds. Interrupted replacement remains recovery material rather than
confirmed progress; it does not promise resumable coverage engine state.

Findings and incomplete-case captures remain immutable exact evidence. A
terminal run record is published once for the logical campaign. That record
describes the final bounded round, including in finite campaigns spanning several
rounds; the checkpoint and command summary carry the campaign's aggregate counts.
A round deadline permits another round only after clean protocol completion
with no pending case. Malformed or
truncated output, missing capture, failed cleanup and evidence quota exhaustion
remain explicit stop outcomes.

## Replay campaign evidence

The summary links an immutable artifact such as `failures/<identity>`. Reuse its
source, target, toolchain, and feature selection for exact replay and reduction:

```sh
target/debug/dageist-fuzz replay --source "$fuzz_source" --work "$fuzz_work" \
  --target dageist-example::bytes --toolchain 1.99.1 \
  --memory-policy unbounded --artifact failures/IDENTITY
target/debug/dageist-fuzz minimize --source "$fuzz_source" --work "$fuzz_work" \
  --target dageist-example::bytes --toolchain 1.99.1 \
  --memory-policy unbounded --artifact failures/IDENTITY \
  --attempts 100 --confirmations 2 --wall-ms 30000 --case-ms 1000
target/debug/dageist-fuzz report --source "$fuzz_source" --work "$fuzz_work"
```

`replay --comparison` explicitly selects another clean source revision, records
the new observation, and preserves the original. `minimize` requires an exact
build and records both its actual limits and the original run configuration.
Process captures without semantic failure keys can be replayed, but cannot be
claimed as same-failure reductions.

SIGINT/SIGTERM cancel a running command. Alternatively, supply
`--cancel-file /absolute/path/to/not-yet-existing-file` and create that file when
you want cancellation. The command awaits owned process cleanup. A cleanup
failure remains visible even if a property finding was observed.
Use a corpus path from the command summary's `corpora` list with
`run --restart-corpus /absolute/path/to/retained-entropy`. This starts a new
recorded run using a compatible prior corpus and its build metadata. It does not restore
the coverage engine's in-memory state.

Promote a regression manually after inspecting its independent property and
replaying the exact case. `ArtifactStore` provides explicit export methods that
copy the case and metadata to a caller-owned store under the same quotas; they
do not include repository source or build caches. No command accepts regressions,
edits production source, files issues, or uploads artifacts automatically.

## Build and verify

The framework is a workspace member outside `default-members`, so name it in
every Cargo command. No production crate depends on it. Build its command front
door explicitly with `--features execution`. Ordinary library checks do not
require a C++ compiler or nightly compiler. Coverage owners require a supported
nightly, libfuzzer-sys and a C++ compiler. The admitted tool combination is
recorded in the fixture lockfile and source; tool acquisition is a setup action,
never a hidden campaign step.

```sh
cargo test --offline --locked -p dageist-fuzz
cargo test --offline --locked -p dageist-fuzz --all-features
cargo clippy --offline --locked -p dageist-fuzz --all-targets --all-features --no-deps -- -F unsafe-code -D warnings
cargo test --offline --locked -p dageist-fuzz --features execution --test campaign -- --ignored
```

The ignored workflow tests build isolated committed fixture checkouts and
exercise real instrumented targets. The streaming control generates exactly
1,024 zero bytes per case: its 20,000-evaluation finite test exceeds the former
16 MiB output ceiling by canonical payload alone, checks exact aggregate counts
and bounded retained state, and verifies that successful cases are not archived.
The continuous control awaits a fresh checkpoint with at least three completed
rounds before requesting cancellation, then checks cleanup, terminal evidence,
restart provenance and a source change after an observed round. These are
functional acceptance tests, not benchmarks; build/setup time is separate from
recorded campaign elapsed time.

See [crate guidance](AGENTS.md) for focused checks and the
[repository notice](../../NOTICE.md) for this crate's direct dependency
attribution. When several Cargo commands run at the same time, give each one
build job with `-j 1`, as the [repository guide](../../AGENTS.md) directs.

### Resolved coverage engine identity

Coverage preflight resolves the selected owner manifest offline with the build's
explicit features and target platform. It requires exactly one `libfuzzer-sys`
normal dependency at version 0.4.13 in that owner's enabled dependency graph.
Missing, ambiguous or unsupported versions fail before campaign output is
created. Unrelated workspace packages and development/build dependencies cannot
satisfy that requirement. Build records use this verified version; replay and
coverage engine proposals perform the same admission check.
