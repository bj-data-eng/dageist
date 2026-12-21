# Measure The Boundary

The boundary adds a process, a pipe and a wire between an edit and Polars. Three measurements show
what it costs. Time an edit through the whole response. Count the engine calls that an edit makes.
Time the rebuild after a change. When you compare two engines, keep the workload, the profile and the
checks of the response the same.

## The Time Of An Edit

The driver [measure_edits.py](../../../../crates/dageist-tauri/tests/measure_edits.py) times edits
through the bridge of a host test executable. Its module docstring gives the build commands, the
workloads, the checks of each reply, the report and the options of a comparison with the worker.
The workloads come from the
[recipe](../../../../crates/dageist-tauri/tests/corpus/edit-latency.json).

Build in this order: the view, the host test executable in the `measure` profile, and the standalone
worker for a comparison. The host embeds the view, so this build comes first. Run each build under
`pisct run --timeout-seconds 3600 --`. The `measure` profile builds Polars as its release runs, so a
build takes a long time. The comparison with the worker uses the
[Python oracle](../../dageist-polars/references/set-up-the-python-oracle.md). To time the engine
without the application, use the example `measure` of `dageist-polars`, as
[Time The Engine Without The Application](../../dageist-host/references/check-the-host.md#time-the-engine-without-the-application)
says.

## The Number Of Calls

Use a separate build with temporary instrumentation. Count the calls across the process boundary
and inside the worker. Start the count at an accepted edit request. Write
a summary at its end. Count the entries to these operations:

- the graph walk of the session
- the builds of expressions and steps
- the resolutions of schemas and expressions
- the collections of working windows, steps and pivots

Count the questions about literals, patterns, durations, time zones and ranges as a separate group.
Record the counts that are zero. Keep the counted request apart from the setup edits of the driver.
Take the elapsed times from an uninstrumented build.

## The Time To Rebuild

Warm the build that you measure in the development profile. Change the same source file of the
editor before each rebuild. Record these times:

- the compile time of the editor library
- the compile time of the final executable
- the link time of the final executable
- the time of the whole command

Keep the instrumentation of the compiler and the linker outside shipped binaries. Repeat the
measurement after a change to the adapter. The result shows which units rebuilt and which linked
Polars.
