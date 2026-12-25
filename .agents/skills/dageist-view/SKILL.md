---
name: dageist-view
description: This skill tells how to build, change and check the dageist React view under ui/. The scope includes the features, the versions on the Pieces page and the host contract through which the view reaches the engine. Work in a browser first, and in the application window for the items that need it. Use this skill for all work under ui/ and for briefs that implement or review it.
---

# Dageist View

The repository guide sets the boundary of the view, its packages and its
required checks. [The checks reference](references/check-and-run-the-view.md)
says what each check adds to the guide and how to run the view. This skill holds
the choices that the guide and the references leave open. TypeScript follows
`pisct:pragmatic-typescript`.

## Work In A Browser First

- Show a change in a browser. Check the change in the same browser. Use the
  development server of Vite and the bridge, as
  [the checks reference](references/check-and-run-the-view.md#work-in-a-browser)
  describes. The view builds in seconds, and the host builds in minutes.
  [The same reference](references/check-and-run-the-view.md#work-in-the-application-window)
  lists the items that need the application window. Open the window for these
  items.
- Some capabilities, such as a second window, come from the native host alone.
  Make a real implementation of such a capability in the Tauri host. Put the
  capability in the contract of `@dageist/host`. In the browser, use a thin
  stand-in behind that contract, such as a new tab. Never write a second
  implementation there. The view code of the feature is the same in the host
  and in the browser.

## The Pieces Page

The Pieces page, at `http://localhost:5173/#pieces`, is the place to try
several versions of a part of the step editor before one is made. It is plain
HTML, CSS and a small quantity of JavaScript under
`ui/apps/desktop/public/pieces/`. It is independent of React, of the packages
of the view and of the host commands. A new version stays cheap to add: one
list entry in `pieces.js` and one CSS block in `pieces.css`. Work on one part
at a time, as the user names it.

- While versions are compared on the Pieces page, "try A" or "see A with ..."
  means: show A there as cards. Change the real editor only when the user names
  it or chooses a version.
- After you change files under `public/pieces/`, reload the page with
  `location.reload()`. If you navigate to the same `#pieces` address, the frame
  keeps the old script and styles.
- When the browser pane is shared, run hover and click checks of the page in a
  separate background tab.

## The Gallery

The gallery, at `http://localhost:5173/#gallery`, draws the step editor itself. It shows each
transform of the open workspace in an editor that works, one group at a time. Use it to see how
the parts of the editor look, how they work and how they fit together. The page is in the
development server only, because it names the actions that the editor lacks.

- The examples are the workspace [samples/gallery/](../../../samples/gallery/workspace.json).
  Serve it as
  [the checks reference](references/check-and-run-the-view.md#open-the-gallery) says.
- After a change to a component of the step editor, look at each group that draws the part.
- Give each new part or state of the editor an example. `gallery.test.ts` fails for a part of
  [the table of parts](references/what-the-editor-cannot-express.md#the-table-of-parts) that no
  example draws.

## Libraries And Faces

- In the packages of the view, place each popover, dropdown, tooltip and arrow
  with Floating UI's middleware. This middleware is in `Popover` of
  `@dageist/design`. Never place these items with measurements written by
  hand.
- The primitive components come from shadcn/ui, and the boxes of the canvas
  come from React Flow UI. Both are copied as source, as
  [the structure reference](references/view-structure.md#components-copied-as-source)
  describes. Copy only the components that are in use. Keep each copy close to
  upstream. List every change in the README beside it. Before you port a React
  Flow UI component, compare it with the React Flow release in use.
- Mono text uses JetBrains Mono, and all other text uses Inter. Both are
  packaged with the view. Every CSS rule that names the mono face also sets
  `font-variant-ligatures: none`, because the `font` shorthand resets that
  property.
- Attribute each new runtime library and each copied source in `NOTICE.md`,
  with its licence under `licenses/`.

## Tests

As [the checks reference](references/check-and-run-the-view.md#the-checks)
describes, the tests of the view cover its data layers and leave its drawing
without tests. Start a correction to a
tested layer with its failing test, as in Rust. Components use prepared values
only.

## References

- [The structure of the view](references/view-structure.md): the parts, the
  boundaries, the copied components, the window frame, the keyboard behavior and
  the host contract.
- [The decisions of the step editor](references/step-editor.md): what the editor
  draws and why.
- [What the editor cannot express](references/what-the-editor-cannot-express.md):
  the declared gaps and the corpus.
- [Check and run the view](references/check-and-run-the-view.md): the checks, the
  browser, the application window, the formatter and the suppression of a lint
  finding.
