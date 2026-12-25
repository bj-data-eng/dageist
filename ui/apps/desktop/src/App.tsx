/**
 * @file The shell: the composition root that decides which host the view
 * talks to and which feature is on screen. Features never import each other;
 * they meet only here.
 */

import { useEffect, useMemo, useState } from 'react';

import { FlowCanvas } from '@dageist/canvas';
import { Panel, SidebarProvider, cx } from '@dageist/design';
import type { GraphView, Host } from '@dageist/host';
import { bridgeHost, tauriHost } from '@dageist/host';
import { StepsGallery, StepsWindow, StepsWorkspace } from '@dageist/steps';
import { TableViewer } from '@dageist/table';

import { MemoryStatus } from './MemoryStatus';
import { behaveLikeAnApplication, windowChrome } from './native-feel';
import { AppSidebar, SidebarToggle, TOP_ROW } from './Sidebar';

/** A feature the shell can put on screen. */
type Workspace = 'steps' | 'flow' | 'table' | 'pieces' | 'gallery';

/** A workspace, what the side panel calls it and the glyph beside its name. */
interface WorkspaceTab {
  readonly id: Workspace;
  readonly label: string;
  readonly mark: string;
}

const WORKSPACES: readonly WorkspaceTab[] = [
  { id: 'flow', label: 'Graph', mark: '⌗' },
  { id: 'steps', label: 'Transform', mark: 'ƒx' },
  { id: 'table', label: 'Sample table', mark: '▦' },
  { id: 'pieces', label: 'Step editor prototypes', mark: '◇' },
  // The gallery checks the editor and says what it lacks, so the built application has none.
  ...(import.meta.env.DEV
    ? [{ id: 'gallery', label: 'Step editor gallery', mark: '▤' } as const]
    : []),
];

/**
 * Returns the workspace the address names after its `#`, or the flow.
 * The address keeps the workspace, so reloading the page stays on it.
 */
function startingWorkspace(): Workspace {
  const named = window.location.hash.slice(1);
  return WORKSPACES.find((entry) => entry.id === named)?.id ?? 'flow';
}

/** What the status badge says about the host. */
interface HostStatus {
  readonly message: string;
  readonly tone: 'pending' | 'ready' | 'failed';
}

/** The token Tauri replaces with a style nonce when it serves the page. */
const NONCE_PLACEHOLDER = '__TAURI_STYLE_NONCE__';

/**
 * Returns the nonce the content security policy accepts for injected styles,
 * or `null` in a plain browser, where there is no policy and no nonce.
 */
function readStyleNonce(): string | null {
  const content = document.querySelector('meta[name="style-nonce"]')?.getAttribute('content');
  return content === null || content === undefined || content === NONCE_PLACEHOLDER
    ? null
    : content;
}

/** Returns the host to use: Tauri when it is there, the local bridge in a plain browser. */
function findHost(): Host {
  return tauriHost() ?? bridgeHost();
}

const STYLE_NONCE = readStyleNonce();

/**
 * Whether this page is the steps window and not the main one. The address
 * says so after its `?`, which is how the host opens that window.
 */
const IS_STEPS_WINDOW = new URLSearchParams(window.location.search).get('window') === 'steps';

/**
 * Whether the page is drawn in the application's own window, which has the
 * Tauri host, and not in a browser, which reaches the host through the
 * bridge.
 */
const IN_APPLICATION_WINDOW = tauriHost() !== null;
const WINDOW_CHROME = windowChrome(IN_APPLICATION_WINDOW);
const HAS_OVERLAID_CONTROLS = WINDOW_CHROME === 'mac-overlay';

// The traffic lights in tauri.conf.json end about 74 px from the left.
const CONTROLS_ROOM = 'pl-[88px]';

/** The transform whose steps are edited: its id, the name it shows, and the graph's revision. */
interface Editing {
  readonly node: string;
  readonly name: string;
  readonly graph: number;
}

/**
 * Returns the transform of `view` whose steps are edited: the one chosen, while the graph has
 * it, and otherwise the graph's first transform. Its name and the revision are the graph's.
 */
function editingOf(view: GraphView | null, chosen: string | null): Editing | null {
  if (view === null) return null;
  const transforms = view.nodes.filter((node) => node.kind === 'transform');
  const edited = transforms.find((node) => node.id === chosen) ?? transforms[0];
  return edited === undefined ? null : { node: edited.id, name: edited.name, graph: view.revision };
}

/** The topic on which the main window says which transform's steps are edited. */
const EDITING_TOPIC = 'editing';
/** The topic on which the steps window asks the main window which that is. */
const EDITING_ASKED_TOPIC = 'editing-asked';

/**
 * Reads what the main window said on `EDITING_TOPIC`: `{ editing }`, the transform whose steps
 * are edited, or `null` when the graph has none. Gives `undefined` for a message of another shape.
 */
function readEditing(message: unknown): Editing | null | undefined {
  if (typeof message !== 'object' || message === null || !('editing' in message)) return undefined;
  const { editing } = message;
  if (editing === null) return null;
  if (typeof editing !== 'object' || !('node' in editing) || !('name' in editing)) return undefined;
  if (!('graph' in editing)) return undefined;
  const { node, name, graph } = editing;
  return typeof node === 'string' && typeof name === 'string' && typeof graph === 'number'
    ? { node, name, graph }
    : undefined;
}

/** Draws the application window. */
export function App(): React.JSX.Element {
  const [host, setHost] = useState<Host | null>(null);
  const [status, setStatus] = useState<HostStatus>({
    message: 'Connecting to the host…',
    tone: 'pending',
  });
  const [workspace, setWorkspace] = useState<Workspace>(startingWorkspace);
  // A workspace is mounted when it is first shown and then stays mounted, so
  // switching away and back keeps what was being done in it.
  const [visited, setVisited] = useState<readonly Workspace[]>(() => [startingWorkspace()]);
  // The graph the canvas last drew, and the transform chosen on it, in the main window.
  const [graphView, setGraphView] = useState<GraphView | null>(null);
  const [chosen, setChosen] = useState<string | null>(null);
  // How many workspaces were opened, which draws the canvas anew for each, and why the last one
  // asked for was not.
  const [opened, setOpened] = useState(0);
  const [openProblem, setOpenProblem] = useState<string | null>(null);
  // Whether a folder is being chosen or a workspace opened, during which the action waits.
  const [opening, setOpening] = useState(false);
  // What the main window said is edited, in the steps window.
  const [heard, setHeard] = useState<Editing | null>(null);
  // The same transform at the same revision is the same value, so a box moved on the canvas,
  // which changes only the layout, is not news to the steps window.
  const edited = editingOf(graphView, chosen);
  // Whether the canvas has drawn a graph yet, before which the main window says nothing.
  const drawn = graphView !== null;
  const [shownNode, shownName, shownGraph] = [edited?.node, edited?.name, edited?.graph];
  const shown = useMemo(
    () =>
      shownNode === undefined || shownName === undefined || shownGraph === undefined
        ? null
        : { node: shownNode, name: shownName, graph: shownGraph },
    [shownNode, shownName, shownGraph],
  );
  const editing = IS_STEPS_WINDOW ? heard : shown;
  const examples = useMemo(
    () => graphView?.nodes.filter((node) => node.kind === 'transform') ?? [],
    [graphView],
  );

  useEffect(() => {
    if (IS_STEPS_WINDOW) document.title = 'dageist · steps';
  }, []);

  // In the application's window the browser's own menu and keys are off. In a
  // browser they stay, for the preview is a page being worked on.
  useEffect(() => (IN_APPLICATION_WINDOW ? behaveLikeAnApplication() : undefined), []);

  useEffect(() => {
    let live = true;
    const connect = async (): Promise<void> => {
      try {
        const found = findHost();
        // The host opens windows and carries messages whether or not the core answers.
        if (live) setHost(found);
        const identity = await found.coreIdentity();
        if (!live) return;
        setStatus({ message: `${identity.name} ${identity.version}`, tone: 'ready' });
      } catch (error) {
        if (live) {
          const reason = error instanceof Error ? error.message : String(error);
          setStatus({ message: `Host unavailable: ${reason}`, tone: 'failed' });
        }
      }
    };
    void connect();
    return () => {
      live = false;
    };
  }, []);

  // The main window tells the steps window which transform is edited, or that none is, each time
  // it changes and when the steps window asks.
  useEffect(() => {
    if (host === null || IS_STEPS_WINDOW || !drawn) return undefined;
    host.broadcast(EDITING_TOPIC, { editing: shown });
    return host.listen(EDITING_ASKED_TOPIC, () => {
      host.broadcast(EDITING_TOPIC, { editing: shown });
    });
  }, [host, shown, drawn]);
  // The steps window edits what the main window says, and asks it once it can hear the answer.
  useEffect(() => {
    if (host === null || !IS_STEPS_WINDOW) return undefined;
    const stop = host.listen(EDITING_TOPIC, (message) => {
      const said = readEditing(message);
      if (said !== undefined) setHeard(said);
    });
    host.broadcast(EDITING_ASKED_TOPIC, {});
    return stop;
  }, [host]);

  const [sidebarOpen, setSidebarOpen] = useState(true);

  // Asks for a folder and opens the workspace in it. The canvas is drawn anew from its graph, and
  // the steps follow the graph's first transform, as they do when the application starts.
  const openWorkspace = (): void => {
    if (host === null || opening) return;
    setOpening(true);
    setOpenProblem(null);
    const open = async (): Promise<void> => {
      const folder = await host.chooseFolder();
      if (folder === null) return;
      await host.openWorkspace(folder);
      // The graph of the workspace let go names nodes the one opened may not have, so nothing is
      // edited until the canvas draws the opened graph.
      setGraphView(null);
      setChosen(null);
      setOpened((count) => count + 1);
    };
    open()
      .catch((error: unknown) => {
        setOpenProblem(error instanceof Error ? error.message : String(error));
      })
      .finally(() => {
        setOpening(false);
      });
  };

  const show = (next: Workspace): void => {
    setWorkspace(next);
    window.history.replaceState(null, '', `#${next}`);
    if (!visited.includes(next)) setVisited([...visited, next]);
  };
  // A workspace that is not on screen keeps its box, collapsed to no height,
  // because a box that is removed from layout forgets how far it was scrolled.
  const frame = (id: Workspace): string =>
    cx(
      'flex min-h-0 justify-center',
      id === workspace ? 'flex-1' : 'invisible h-0 overflow-hidden',
    );

  if (IS_STEPS_WINDOW) {
    return (
      <main className="flex h-full flex-col bg-canvas bg-dots p-4">
        {host === null || editing === null ? (
          <Panel
            mark="ƒx"
            title={host === null ? 'Host not connected' : 'Waiting for the main window'}
            details={[
              host === null ? status.message : 'The main window chooses the transform to edit.',
            ]}
          >
            {null}
          </Panel>
        ) : (
          <StepsWindow
            host={host}
            node={editing.node}
            name={editing.name}
            graph={editing.graph}
            styleNonce={STYLE_NONCE}
          />
        )}
      </main>
    );
  }

  const statusLine = (
    <div className="flex flex-col gap-2">
      <output className="flex items-center gap-2">
        <span
          aria-hidden="true"
          className={cx(
            'size-1.5 rounded-full',
            status.tone === 'ready' && 'bg-ready',
            status.tone === 'failed' && 'bg-danger',
            status.tone === 'pending' && 'bg-muted',
          )}
        />
        {status.message}
      </output>
      <MemoryStatus host={host} shown={sidebarOpen} />
    </div>
  );

  // The side panel stands at the left, and the flow canvas fills the rest of
  // the window as its background. Every other workspace is drawn over the
  // canvas. With the panel hidden, the window's controls, the toggle and the
  // workspace's name float over the canvas's top left corner.
  return (
    <SidebarProvider
      open={sidebarOpen}
      onOpenChange={setSidebarOpen}
      className="h-full min-h-0 overflow-hidden bg-canvas"
    >
      <AppSidebar
        workspaces={WORKSPACES}
        current={workspace}
        onShow={show}
        status={statusLine}
        onOpenWorkspace={host === null || opening ? null : openWorkspace}
        openProblem={openProblem}
        dragWindow={HAS_OVERLAID_CONTROLS}
      />
      {/*
       * The toggle has one place, fixed beside the window's controls and drawn
       * above the side panel, so it stays still while the panel slides in or
       * out beneath it. The workspaces are chosen in the panel only.
       */}
      <div
        data-tauri-drag-region={HAS_OVERLAID_CONTROLS || undefined}
        className={cx(
          'fixed top-0 left-0 z-20 flex items-center gap-1',
          TOP_ROW,
          HAS_OVERLAID_CONTROLS ? CONTROLS_ROOM : 'pl-4',
        )}
      >
        {/* The browser preview has no native application title bar. */}
        {WINDOW_CHROME === 'browser' && (
          <span className="mr-2 text-[14px] font-semibold text-ink">dageist</span>
        )}
        <SidebarToggle />
      </div>
      <div className="relative min-w-0 flex-1 bg-dots">
        {/* Under another workspace the canvas takes no keys, clicks or focus. */}
        <div className="absolute inset-0" inert={workspace !== 'flow'}>
          {host !== null && (
            <FlowCanvas
              key={opened}
              host={host}
              onEditSteps={(node) => {
                setChosen(node);
                show('steps');
              }}
              onGraph={setGraphView}
            />
          )}
        </div>
        <main
          className={cx(
            'absolute inset-x-0 top-[52px] bottom-0 flex min-h-0 flex-col px-7 pb-6',
            workspace === 'flow' && 'pointer-events-none',
          )}
        >
          {visited.includes('steps') && (
            <div className={frame('steps')} inert={workspace !== 'steps'}>
              {host === null || editing === null ? (
                <Panel
                  mark="ƒx"
                  title={host === null ? 'Host not connected' : 'No transform in the graph'}
                  details={[
                    host === null
                      ? status.message
                      : 'Add a transform node on the canvas to edit its steps.',
                  ]}
                >
                  {null}
                </Panel>
              ) : (
                <StepsWorkspace
                  host={host}
                  node={editing.node}
                  name={editing.name}
                  graph={editing.graph}
                  styleNonce={STYLE_NONCE}
                />
              )}
            </div>
          )}
          {visited.includes('table') && (
            <div className={frame('table')} inert={workspace !== 'table'}>
              {host === null || status.tone !== 'ready' ? (
                <Panel mark="▦" title="Host not connected" details={[status.message]}>
                  {null}
                </Panel>
              ) : (
                <TableViewer host={host} />
              )}
            </div>
          )}
          {/* The gallery holds many editors, so it is there only while it is on screen. */}
          {import.meta.env.DEV && workspace === 'gallery' && (
            <div className={frame('gallery')}>
              {host === null || graphView === null ? (
                <Panel mark="▤" title="No workspace is open yet" details={[status.message]}>
                  {null}
                </Panel>
              ) : (
                <StepsGallery
                  key={opened}
                  host={host}
                  examples={examples}
                  graph={graphView.revision}
                  styleNonce={STYLE_NONCE}
                />
              )}
            </div>
          )}
          {visited.includes('pieces') && (
            <div className={frame('pieces')} inert={workspace !== 'pieces'}>
              {/* The prototypes are plain HTML and CSS, tried out apart from the features. */}
              {/* oxlint-disable-next-line react/iframe-missing-sandbox -- the frame shows a page of this application, from its own origin */}
              <iframe
                title="Design prototypes of the step editor's controls"
                src="pieces/index.html"
                className="h-full flex-1 rounded-xl border border-line bg-panel"
              />
            </div>
          )}
        </main>
      </div>
    </SidebarProvider>
  );
}
