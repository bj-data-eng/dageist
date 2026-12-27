# The Structure Of The View

The view is a React application. Tailwind CSS styles it, and Vite bundles it.
[The packages page](../../../../docs/reference/packages.md) lists its npm packages. The
`package.json` of each package declares the dependencies that the package may have.

## The Parts

The packages page gives the role of each package. The
[product boundary](../../../../AGENTS.md#product-boundary) gives the rules for the shell, the host
package, the features and the authority of Rust. The facts below are in neither.

- The package `@dageist/host` has two implementations of the contract: over Tauri, and over
  [the bridge](../../dageist-host/SKILL.md) in a plain browser. For this reason the view runs in a
  browser against the bridge during development.
- A feature uses the class names that the design package gives it. The design package draws the
  ground and the flow of a row of code, its lines and the cells of a grid of parameters. Its styles
  come with these components.
- The host holds the document of the step editor, and the engine makes each edit of it. A feature
  holds interface state, such as the selection or the open menu.

The lint gate checks the boundaries. [`boundaries.mjs`](../../../../ui/scripts/boundaries.mjs),
[`.oxlintrc.json`](../../../../ui/.oxlintrc.json) and
[the guide of the repository](../../../../AGENTS.md#command-inventory) hold the rules.

## Components Copied As Source

Some components come as source, and each copy is changed to fit the lint and the colors of the
view.

- The folder `ui/packages/design/src/shadcn/` holds components from
  [shadcn/ui](https://ui.shadcn.com), which Radix Primitives supports. The side panel is one of
  them.
- The folder `ui/packages/canvas/src/react-flow-ui/` holds the node and handle components of
  [React Flow UI](https://reactflow.dev/ui). They draw the boxes on
  [React Flow](https://reactflow.dev).

A README beside each folder lists the origin of each file and every change. The shell's stylesheet
sets the color names of shadcn/ui, such as `sidebar` and `card`, to the tokens of the view.

## The Window Frame

[`native-feel.ts`](../../../../ui/apps/desktop/src/native-feel.ts) and the base rules of
[`styles.css`](../../../../ui/apps/desktop/src/styles.css) make the window behave as an application.
A click selects no text outside the text fields. The pointer stays an arrow. The edges do not
stretch when a page scrolls past them.

On macOS, the application window draws the title bar over the page. The controls of the window are
at the `trafficLightPosition` in
[`tauri.conf.json`](../../../../crates/dageist-tauri/tauri.conf.json), and the toggle of the side
panel stands beside them. Other platforms keep the native title bar. A browser has no window
controls, so the shell shows the name of the application there.

The application window turns off the menu and the keys of the browser, such as reload and print.
A browser keeps them, because the page is in development.

## The Color Scheme

The view is dark by design. A browser can recolor a page and make faint text brighter some time
after it is drawn. For this reason, the head of the page and its stylesheet declare the color scheme
`dark only`, which asks the browser to keep the colors. A library that declares a color scheme of
its own, as React Flow does, gets the same declaration in the styles of the package that uses it.

## Keyboard And Assistive Technology

The view works from the keyboard. What it draws does not announce what it cannot do. The source
holds the behavior of each part:

- [`Popover.tsx`](../../../../ui/packages/design/src/Popover.tsx) holds the rules of a popover for
  focus, the arrow keys, Enter and Escape. A list opened from a row of another list counts as part
  of that row.
- [`Ordered.tsx`](../../../../ui/packages/steps/src/Ordered.tsx) and
  [`Expression.tsx`](../../../../ui/packages/steps/src/Expression.tsx) hold the drag-and-drop
  areas. These areas respond to a pointer, so they leave out the accessibility plugin of dnd kit.
  The plugin writes keyboard instructions and role descriptions that these areas cannot keep.
- [`TableGrid.tsx`](../../../../ui/packages/table/src/TableGrid.tsx) draws the grid of the table
  viewer as a table for assistive technology. It reports the whole count of rows and columns and the
  index of each row and cell. The cells take no focus. The scroller is a tab stop, and the arrow
  keys, Page Up, Page Down, Home and End scroll it.
- [`ToggleButton.tsx`](../../../../ui/packages/design/src/ToggleButton.tsx) says that it is disabled
  and stays focusable. The mode buttons of the table viewer use it while a table opens.

## The Host Contract

The module comments of [`contract.ts`](../../../../ui/packages/host/src/contract.ts),
[`decode.ts`](../../../../ui/packages/host/src/decode.ts) and
[`tauri.ts`](../../../../ui/packages/host/src/tauri.ts) document the contract, the decoders and
the Tauri global. [The host configuration](../../dageist-host/references/host-configuration.md)
says why the global exists.

Snapshots tie the decoders to the host. Tests of the host write the snapshots in
`ui/packages/host/fixtures/` from the real answers, and the tests of the decoders read them. A
change of shape fails the snapshot check in Rust and a decoder in the view.
[The host snapshots page](../../../../docs/reference/host-snapshots.md) lists each snapshot, its
refresh command and the steps after a refresh.

The requests go the other way.
[`requests.test.ts`](../../../../ui/packages/host/src/requests.test.ts) sends one request of every
kind through both transports and writes them to `requests.json` in the same folder. The tests of the
host read each one with the types that serve it. A name that changes on one side fails a test.
[The same page](../../../../docs/reference/host-snapshots.md#requests-of-the-view) gives the steps
after a change to a request.

The words of each closed list, such as the rules and the positions of an expression, are constants
in `contract.ts`.
[`vocabulary.test.ts`](../../../../ui/packages/host/src/vocabulary.test.ts) compares them with the
engine's own list of variants. A variant that the engine adds fails this test.

## What The Editor Model Decides

The pure functions of the `model/` folder of `@dageist/steps` decide what the editor can do with a
part of an expression. The components call these functions and draw the answer. See
[what the editor cannot express](what-the-editor-cannot-express.md). The
[checks reference](check-and-run-the-view.md#the-checks) says which code has tests.
