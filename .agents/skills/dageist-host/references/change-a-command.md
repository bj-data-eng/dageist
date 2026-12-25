# Change A Command

The host serves each IPC command of the view through two transports. The
application serves it through Tauri, and the bridge serves it over HTTP to a
browser. A change to a command reaches the parts below. Change all of them
together.

## The Parts

1. **The answering function.** Write the answer as a plain function in the
   module of the command, such as `node_view` in
   [node.rs](../../../../crates/dageist-tauri/src/node.rs). It takes the
   workspace or the engine as arguments.
2. **The Tauri binding.** Bind the function with `#[tauri::command]`. A command
   that asks the engine or saves to disk runs on the blocking pool, through
   `native_ipc::blocking`. The scheduling test in
   [commands/tests.rs](../../../../crates/dageist-tauri/src/commands/tests.rs)
   says why. Start the work with the `request` of its `Work` in
   [budget.rs](../../../../crates/dageist-tauri/src/budget.rs). Every engine call
   of the command then shares one deadline.
3. **The registration.** List the command in `registered!` in
   [commands.rs](../../../../crates/dageist-tauri/src/commands.rs). This list
   holds the name that the view invokes.
4. **The bridge.** Add the command to `Command` in
   [bridge.rs](../../../../crates/dageist-tauri/src/bridge.rs): the variant, its
   place in `ALL`, its name and its arm in `run`. Give it an arguments struct
   with `deny_unknown_fields`. The bridge does not serve a command that opens a
   window. Add the name of such a command to `WINDOW_COMMANDS` in the bridge
   tests instead.
5. **The view's contract.** Add the request and view types to
   [contract.ts](../../../../ui/packages/host/src/contract.ts) and a decoder
   beside it in `ui/packages/host/src/`. Call the command from `tauri.ts` and
   from `bridge.ts`. A decoder refuses a value of the wrong shape.
6. **The tests.** Ask the command in `asked` in the scheduling test of
   [commands/tests.rs](../../../../crates/dageist-tauri/src/commands/tests.rs),
   or name it in `NOT_ASKED` with the reason. Add a snapshot for a new view to
   the registry in
   [snapshot.rs](../../../../crates/dageist-tauri/src/snapshot.rs). The
   [host snapshots page](../../../../docs/reference/host-snapshots.md) gives the
   refresh steps.
7. **The requests of the view.** Add the request to
   [requests.test.ts](../../../../ui/packages/host/src/requests.test.ts). The
   type check fails until this test sends each command, each field and each kind
   of the unions that have an `everyKind` list there. Give a new union a list of
   its own, and send an object that can be null at least once as an object. Then
   refresh `requests.json`, as the
   [host snapshots page](../../../../docs/reference/host-snapshots.md#requests-of-the-view)
   says.

These tests hold the parts together:

- One test holds the commands that the bridge serves equal to the registered
  commands, except the window commands.
- One test requires that each command is asked in the scheduling test or has a
  reason in `NOT_ASKED`.
- The tests of `requests.json` hold what the view sends to what the host serves.
  A command, a kind or a field that has another name on one side fails one of
  them.

## Rules That Each Command Follows

- **Revisions.** A request that changes or reads by revision names the
  revision that it is for. The comment of `first_revision` in
  [document.rs](../../../../crates/dageist-tauri/src/document.rs) says where the
  count starts. The comment of `edit_view` in the same file says how a list of
  edits is made whole or not at all.
- **Working rows.** The steps of a transform run on its working rows, which are
  the first rows of the table that the steps start from. `WORKING_ROWS` in the
  core sets how many.
- **Failures.** A failed command answers with an `ErrorView`. The `kind` of it
  is in the closed list `ErrorKind` in
  [failure.rs](../../../../crates/dageist-tauri/src/failure.rs), and the view
  decides on the kind. A new kind needs an entry in `ErrorKind::ALL` and in
  `ERROR_KINDS` of `contract.ts`. Tauri refuses arguments of the wrong type
  with its own message, which the view takes as `failed`. The bridge answers
  them with a `400`.
- **Messages between windows.** The windows talk through the `broadcast` and
  `listen` functions of the host contract, not through a command. The
  `tauri.ts` and `browser-windows.ts` files of `ui/packages/host/src/` carry
  them.
