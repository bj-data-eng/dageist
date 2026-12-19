---
name: dageist-view
description: Build, change and check dageist's React view under ui/ - its features, the Pieces prototypes, the host contract it reaches the engine through - in a browser first and in the application window where only the window will do. Use for any work under ui/ and for briefs that implement or review it.
---

# Dageist View

The repository guide sets the view's boundary, its packages and its required
checks. [The how-to](../../../docs/how-to.md#check-the-view) has the commands;
this skill holds the choices those leave open. TypeScript follows
`pisct:pragmatic-typescript`.

## Work In A Browser First

- Show and check a change in a browser, through Vite's development server and
  the bridge, as [the how-to](../../../docs/how-to.md#work-on-the-view-in-a-browser)
  describes. A build of the view takes seconds; a build of the host takes
  minutes. Open the application window only for what the window alone has, as
  [the how-to](../../../docs/how-to.md#work-on-the-view-in-the-application-window)
  lists. The bridge and the development server run until they are stopped:
  start them with a bounded lifetime and stop them afterwards.
- A capability only the native host gives, such as a second window, is built
  for real in the Tauri host and put in the contract of `@dageist/host`. The
  browser gets a thin stand-in behind the same contract, such as a new tab,
  never a second implementation. The feature's view code is the same in both.
- When the user watches the same browser pane, hover and click tests run in a
  separate background tab, never in theirs.

## The Pieces Page

The Pieces page, at
`http://localhost:5173/#pieces`, is where a part of the step editor is tried
in several versions before one is built: plain HTML, CSS and a little
JavaScript under `ui/apps/desktop/public/pieces/`, with no model, React or
data. Adding a version stays cheap: one list entry in `pieces.js`, one CSS
block in `pieces.css`. Work on one piece at a time, as the user names it.

- While versions are compared there, "try A" or "see A with ..." means show it
  on the Pieces page as cards. Change the real editor only when the user names
  it or says a version is chosen.
- After changing files under `public/pieces/`, reload the page with
  `location.reload()`. Navigating to the same `#pieces` address leaves the
  frame running the old script and styles.

## Libraries And Faces

- Placement of a popover, a dropdown, a tooltip or an arrow uses Floating UI's
  middleware in `Popover` of `@dageist/design`, never measurements written by
  hand. When the user names a library for a job, adopt it when that job is
  first built.
- Primitive components are copied from shadcn/ui and the canvas's boxes from
  React Flow UI, as source, as
  [the explanation](../../../docs/explanation.md#how-the-view-is-divided)
  describes. Copy only components in use, keep each copy close to upstream,
  list every change in the README beside it, and check a React Flow UI piece
  against the React Flow version in use before porting it.
- Mono text is JetBrains Mono and other text is Inter, both packaged with the
  view. Every CSS rule that names the mono face sets
  `font-variant-ligatures: none` beside it, because the `font` shorthand
  resets it.
- Each new runtime library and each copied source is attributed in
  `NOTICE.md` with its licence under `licenses/`.

## Tests

The view's data layers are tested and its drawing is not, while the drawing
changes during design. Decoders of what the host sends live with the contract
in `ui/packages/host`; the functions that prepare it for display live in each
feature's `model/` as TypeScript with no React or DOM. Both are tested with
Vitest against the fixtures written from Rust, with expectations written by
hand, and a correction to them starts with its failing test, as in Rust.
Components only consume prepared values.
