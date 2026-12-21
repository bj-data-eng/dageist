# Build Profiles And Build Checks

The root [Cargo.toml](../../../../Cargo.toml) has three profiles. Comments in the manifest give the
settings of each. This page gives the reason for each setting, the measurements behind it and the
checks that a build needs. The [skill](../SKILL.md#build-polars-as-its-release-does) gives the rule
for the settings that work on size or speed may change.

## The debug build

The profile `dev` optimises at level 1, the crates of dageist and Polars alike. It keeps debug
assertions and overflow checks on.

Polars is nearly all of what a build compiles. It is also nearly all of the time that the tests
take, and the walk of a step document is most of the rest. An unoptimised build runs the tests
several times slower than a release build. Level 1 runs them about as fast as a release build. It
rebuilds a change to the engine in about a third of the time.

Two other settings are slower. Optimising only the dependencies leaves the walk slow. Level 3 for
the dependencies builds twice as long and runs the grids slower than level 1. A debugger that must
show each variable needs `CARGO_PROFILE_DEV_OPT_LEVEL=0`.

A debug build of Polars is a different program from the application. Polars panics on an integer
overflow where the release wraps, and it runs its own `debug_assert` and `cfg(debug_assertions)`
code. It also enlarges the stacks of the `recursive` crate, as the
[start-up module](../../../../crates/dageist-polars/src/startup.rs) says. It runs at another speed,
which can show or hide a defect that depends on timing.

The errors that Polars returns are the same in both builds, such as a schema refusal or a failed
cast. [The campaigns reference](../../dageist-fuzz/references/campaigns.md) says how the campaign
target handles the difference.

## The release build

The profile `release` uses the settings that Polars builds its Python wheels with. These are the
profile `dist-release` of `vendor/polars/Cargo.toml`, which the workflow
`vendor/polars/.github/workflows/release-python.yml` builds with. The settings are fat link-time
optimisation, one codegen unit and no debug information. The symbols are stripped. The profile
also optimises `sqlparser` and `polars-sql` for size, as the Polars release does.

Polars is nearly all of the binary, so these settings decide its size. The table compares them on
one program, on an 8-core Apple silicon machine that ran the builds beside the measurements. The
figures are approximate, and their ratios are the result. The working window is the time that the
host command `open_sample_window` needs to open 50,000 keys of a generated 2 GB Parquet sample.
Each build ran in turn, and the table gives the median.

| Build | Binary | gzip | Working window | Clean build |
| --- | --- | --- | --- | --- |
| Cargo's default release settings | 187 MB | | 1.06 s | 14 min |
| The same, stripped | 133 MB | 39 MB | the same | |
| Fat LTO, one codegen unit, no debug information, stripped | 103.6 MB | 36 MB | 0.99 s | 28 min |
| The same, `opt-level = "s"` | 71.2 MB | 24 MB | about 20% slower | 15 min |
| The same, `opt-level = "z"` | 45.7 MB | 20 MB | about 70% slower | 18.5 min |

The third row is the release profile. It gives 55% of the size at the same speed, for a clean
build that takes twice as long. Optimising for size costs too much of the speed of Polars.

The builds of the table ran on a busy machine. With the SQL crates optimised for size, a clean
release build takes about 13 minutes on a quiet machine. The stripped binary is about 114 MB. A
change to the host relinks the whole program in about 8 minutes.

## The profile measure

The profile `measure` is Polars as its release runs it: optimised, and built without debug
assertions and overflow checks. Its link-time optimisation and codegen units are Cargo's defaults,
which are thin local LTO and 16 units. These settings change speed and leave behaviour as it is. The
tables of allowed combinations are measured in this profile. The fuzz campaigns, the fixed seed and
the replay of the kept cases run in it too.

The table compares the candidates for the profiles `dev` and `measure`. Each candidate was built
clean into a target of its own. A campaign has seed `2409001` and 2000 cases. The grids are the
grid tests of the engine. A dash means that the candidate was not timed.

| Profile | Clean build | Rebuild of the engine | Campaign, default threads | Tables | Grids | Target |
| --- | --- | --- | --- | --- | --- | --- |
| Debug, unoptimised | 2.6 min | 22.5 s | 11.5 s | 74.3 s | 113 s | 21 GB |
| Debug, level 1 | 7.9 min | 8.2 s | 2.1 s | 17.5 s | 15.1 s | 21 GB |
| Debug, dependencies at level 3 | 16.4 min | 11.4 s | 3.7 s | 19.7 s | 48.6 s | 23 GB |
| Debug, dependencies at level 1 | 7.4 min | 8.7 s | 3.6 s | 18.4 s | 32.0 s | 21 GB |
| Release behaviour, level 1 (`measure`) | 8.2 min | 9.3 s | 2.1 s | 16.3 s | 15.7 s | 14 GB |
| Release behaviour, level 2 | 10.9 min | 9.4 s | 1.9 s | 16.1 s | — | 16 GB |
| Release behaviour, level 3 | 11.5 min | 10.1 s | 1.9 s | 16.4 s | 13.2 s | 16 GB |
| Release behaviour, level 3, thin LTO | 53 min | 48 min | 1.7 s | 21.3 s | — | 89 GB |
| Release behaviour, dependencies only at level 3 | 8.3 min | 8.2 s | 3.2 s | 16.7 s | — | 15 GB |

The tables are the same in every profile. A campaign needs about 150 MB at its peak, or about
200 MB in the unoptimised build. It uses about one core, because each case is a table of three
rows. For this reason, eight campaigns run side by side on this machine before it is full.

Level 1 runs a campaign as fast as levels 2 and 3, and it builds in three quarters of their time.
For this reason, `measure` uses level 1. Thin link-time optimisation makes each rebuild a link of
the whole program. The incremental loop of work on the catalogue cannot afford this cost.

## The application side

Each package of the workspace but the adapter `dageist-polars`, the harness `dageist-polars-fuzz`
and the host is on the application side. A new package is on this side until the check says
otherwise. A package on the application side has no Polars crate in its dependency tree. Run the
check from the repository root:

```sh
python3 api/check-application-side.py
```

The [script](../../../../api/check-application-side.py) holds the rule and its one exception. A
failure prints the first path from each package to Polars, such as
`dageist-editor -> dageist-polars -> polars`, and exits with status 1. The
[command inventory](../../../../AGENTS.md#command-inventory) lists the check with the other audits.

A test that needs Polars belongs to the harness or to the adapter. A test of an application-side
package uses the fakes and builders of
[dageist-test-support](../../../../crates/dageist-test-support/src/lib.rs), which has no Polars.

## The feature test-util

The feature `test-util` of the adapter is off by default and has no entry in the audited API. The
module doc of [lib.rs](../../../../crates/dageist-polars/src/lib.rs) says what it makes public and
the one check that it adds to a test build. The adapter's own tests, the harness, the tests of the
core and the tests of the host turn it on in their dependency.

## The allocator

Each executable that runs Polars declares the Polars allocator. Build the view so that the host can
embed it. Then run the check from the repository root:

```sh
npm --prefix ui run build
python3 api/check-polars-allocators.py
```

The [script](../../../../api/check-polars-allocators.py) fails on each binary, test or example that
lacks the declaration, and it names the targets that it checks. Its `EXEMPT` list gives a reason for
each target that may stay without one.

The standalone worker and the adapter's measurement example declare the allocator without a
condition. The host declares it under `cfg(any(test, feature = "embedded-polars"))`, so the
default host build uses the ordinary allocator. The startup tests of the adapter check allocation
and a real spill separately.
