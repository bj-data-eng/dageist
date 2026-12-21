---
name: dageist-host
description: This skill tells how to change, build and check the dageist Tauri host in crates/dageist-tauri. The scope covers the IPC commands, the bridge, the frame of a table block, the host configuration and the application icons. Use this skill for all work in that crate and for briefs that implement or review it.
---

# Dageist Host

The repository guide sets the product boundary and lists the commands that check
the host. The module comments of the crate say what each module does. The
references below give the procedures. This skill holds the choices that they
leave open:

- [change-a-command.md](references/change-a-command.md): add or change an IPC
  command, and what its change reaches.
- [check-the-host.md](references/check-the-host.md): what the host tests
  cover, the check through a real worker and the check of the bridge behind
  the development server.
- [build-and-launch.md](references/build-and-launch.md): build the view, the
  host and its engine worker, and start them.
- [host-configuration.md](references/host-configuration.md): the settings that
  `tauri.conf.json` cannot explain.
- [regenerate-the-icons.md](references/regenerate-the-icons.md): make the
  raster icons from `icon.svg`.

## Keep The Host Thin

- Put application behavior in the core or in the crates that the core depends
  on. The host translates their values into commands, windows and serializable
  views. The module comment of
  [main.rs](../../../crates/dageist-tauri/src/main.rs) says when the host gains
  a command.
- Write each count, size and time as a string in the host, with the functions
  of [figures.rs](../../../crates/dageist-tauri/src/figures.rs). The engine
  writes each cell and each dtype. The one figure that the view writes is the
  time that it waited for a block. The module comment of
  [block.rs](../../../crates/dageist-tauri/src/block.rs) holds the frame of a
  block.

## Serve Both Transports

- Add each command to the application and to the bridge, except a command that
  opens a window. The module comment of
  [bridge.rs](../../../crates/dageist-tauri/src/bridge.rs) gives the reason and
  the safety measures that you keep.
- Change a command in both transports together. The tests of the bridge and
  the tests of the application compare their answers with the snapshots in
  `ui/packages/host/fixtures/`.

## Test With Hand-Written Values

- Write each expected value of a command test by hand, from the rows of the
  sample or of the timing corpus. Never copy a value from the answer under
  test.
- Refresh a snapshot only when the shape of an answer changed on purpose. Then
  follow the steps on
  [the host snapshots page](../../../docs/reference/host-snapshots.md).
- Run the host tests against the in-process engine first. Run the check
  through a real worker when a change touches the engine client, the worker
  start or the recovery of a stopped worker.
