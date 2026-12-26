/**
 * @file The document the editor draws, and how it changes it. The host holds the node's document
 * and its revision; a window asks for both, draws them, and says what the person did as an edit
 * made against the revision it drew, or the one that renames of this window alone have made of it
 * since. The engine makes the edit, so a window never builds or changes a document: it sends the
 * edit and draws what the host answers with. An action that is several edits, such as a join's table
 * and then its right keys, is sent as one request holding its edits in order, which the host makes
 * whole or refuses, naming the edit it refused.
 *
 * When another window has changed the document, the host refuses an edit made against the old
 * revision. The window then asks for the document again, and the person does it again against
 * what is there.
 */

import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react';

import { singleFlight } from '@dageist/design';
import type {
  DocumentStateView,
  EditRequest,
  FrameRequest,
  Host,
  InsertionPointRequest,
  RootRequest,
  ValueRequest,
} from '@dageist/host';

import type { Action, Session, Sent } from './editSession';
import { NOT_LOADED, createSession } from './editSession';
import type { FailureView } from './model/failure';
import { failureOf, restartEngine } from './model/failure';
import type { Path, StepAt } from './model/doc';
import { locationOf } from './model/doc';

/** The topic the windows tell each other that the document changed on. */
const TOPIC = 'document';

/** What the editor holds of the document, and how it sends an action. */
export interface Editor {
  /** The document, its revision and its report, or `null` until the host has sent them. */
  readonly state: DocumentStateView | null;
  /** Why the document could not be had, or `null`. */
  readonly failure: FailureView | null;
  /** What the last edit that did not go through said, in words, or `null`. */
  readonly notice: string | null;
  /** Forgets the notice. */
  readonly dismiss: () => void;
  /** Starts the engine again after it stopped, and asks for the document once it has. */
  readonly retry: () => Promise<void>;
  /**
   * Makes the edits of one action, the first against `drawn`, the revision of the document the
   * person saw, or the one that renames of this window alone have made of it since, and each after
   * it against what the one before gave.
   */
  readonly act: (drawn: number | null, edits: Action) => Promise<Sent>;
  /** Makes `edit`, which gives a thing another name and moves nothing, against `drawn`. */
  readonly rename: (drawn: number | null, edit: EditRequest) => Promise<Sent>;
}

/**
 * Holds the node's document for one window: asks the host for it, asks again when another window
 * says it changed it, and sends the person's actions in order.
 */
export function useEditor(host: Host, node: string, graph: number): Editor {
  const [state, setState] = useState<DocumentStateView | null>(null);
  const [failure, setFailure] = useState<FailureView | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const session = useRef<Session | null>(null);
  // The graph revision the window has loaded the document at, which a session made later begins
  // from.
  const loadedAt = useRef(graph);

  useEffect(() => {
    const made = createSession(
      {
        load: async () => host.nodeDocument(node),
        restart: async () => restartEngine(host),
        edit: async (revision, edits) => host.editDocument(node, revision, edits),
      },
      {
        held: setState,
        failure: setFailure,
        notice: setNotice,
        edited: (revision) => {
          host.broadcast(TOPIC, { node, revision });
        },
      },
    );
    session.current = made;
    made.seeGraph(loadedAt.current);
    void made.load();
    const stop = host.listen(TOPIC, (message) => {
      if (typeof message !== 'object' || message === null) return;
      // A change to another transform's document is not this one's.
      if (!('node' in message) || message.node !== node) return;
      const said = 'revision' in message ? message.revision : null;
      if (typeof said === 'number') made.heard(said);
    });
    // A window that has been away, or whose host was restarted, may draw an old document: ask
    // again when it is looked at.
    const looked = (): void => {
      if (document.visibilityState === 'visible') void made.load();
    };
    window.addEventListener('focus', looked);
    document.addEventListener('visibilitychange', looked);
    return () => {
      window.removeEventListener('focus', looked);
      document.removeEventListener('visibilitychange', looked);
      made.close();
      session.current = null;
      stop();
    };
  }, [host, node]);

  // What the steps run on is what the graph binds to them, so a changed graph is a changed report:
  // the document is asked for again at each revision of the graph after the one it was loaded at.
  useEffect(() => {
    if (loadedAt.current === graph) return;
    loadedAt.current = graph;
    session.current?.seeGraph(graph);
    void session.current?.load();
  }, [graph]);

  const act = useCallback(async (drawn: number | null, edits: Action): Promise<Sent> => {
    const open = session.current;
    return open === null ? NOT_LOADED : open.act(drawn, edits);
  }, []);

  const rename = useCallback(async (drawn: number | null, edit: EditRequest): Promise<Sent> => {
    const open = session.current;
    return open === null ? NOT_LOADED : open.rename(drawn, edit);
  }, []);

  const dismiss = useCallback(() => {
    setNotice(null);
  }, []);

  // A second click while the engine is being started again does nothing.
  const restart = useRef<() => void>(() => undefined);
  useEffect(() => {
    const guarded = singleFlight(
      async () => {
        await session.current?.retry();
      },
      (error) => {
        setFailure(failureOf(error));
      },
    );
    restart.current = () => {
      void guarded();
    };
  }, []);
  const retry = useCallback(async (): Promise<void> => {
    restart.current();
  }, []);

  return useMemo(
    () => ({ state, failure, notice, dismiss, retry, act, rename }),
    [state, failure, notice, dismiss, retry, act, rename],
  );
}

const EditorContext = createContext<Editor | null>(null);

export const EditorProvider = EditorContext.Provider;

/** Returns the editor of the window. It is only there below an `EditorProvider`. */
export function useEditorHandle(): Editor {
  const editor = useContext(EditorContext);
  if (editor === null) throw new Error('The editor is used outside an EditorProvider.');
  return editor;
}

/** The step being drawn: where it is in the document, and its name. */
const StepContext = createContext<StepAt | null>(null);

export const StepProvider = StepContext.Provider;

/** Returns the step being drawn. It is only there below a `StepProvider`. */
export function useStepAt(): StepAt {
  const step = useContext(StepContext);
  if (step === null) throw new Error('A step part is used outside a StepProvider.');
  return step;
}

/** The edits of the steps of the document, which name a step by where it is. */
export interface ListEdits {
  /** Adds a step of `entry`, in the form the engine adds it in on `frame`, as the `at`th. */
  readonly addStep: (at: number, entry: string, frame: FrameRequest) => Promise<Sent>;
  /** Makes the step `step` a step of `entry`, made afresh. */
  readonly swapStep: (step: StepAt, entry: string, frame: FrameRequest) => Promise<Sent>;
  readonly removeStep: (step: StepAt) => Promise<Sent>;
  /** Moves the step `step` to the index `to`. */
  readonly moveStep: (step: StepAt, to: number) => Promise<Sent>;
}

/**
 * Returns the edits of the list of steps. Each is made on the document this render draws, which is
 * the one the person acted on, or on what renames of this window alone have made of it since.
 */
export function useListEdits(): ListEdits {
  const { act, state } = useEditorHandle();
  const drawn = state?.revision ?? null;
  return useMemo(
    () => ({
      addStep: async (at, entry, frame) => act(drawn, [{ kind: 'addStep', at, entry, frame }]),
      swapStep: async (step, entry, frame) =>
        act(drawn, [{ kind: 'swapStep', step: locationOf(step, []), entry, frame }]),
      removeStep: async (step) => act(drawn, [{ kind: 'removeStep', step: locationOf(step, []) }]),
      moveStep: async (step, to) =>
        act(drawn, [{ kind: 'moveStep', step: locationOf(step, []), to }]),
    }),
    [act, drawn],
  );
}

/**
 * The edits inside one step as the requests that make them; a location is the way down from the
 * step.
 */
export interface StepRequests {
  readonly setArgument: (path: Path, value: ValueRequest) => EditRequest;
  readonly clearArgument: (path: Path) => EditRequest;
  /**
   * Adds the option `parameter` of the call at `path`, with the first value the engine gives it.
   */
  readonly addOption: (path: Path, parameter: string) => EditRequest;
  /** Sets the value of `parameter` for the `item`th of the keys it follows. */
  readonly setForItem: (
    path: Path,
    parameter: string,
    item: number,
    value: ValueRequest,
  ) => EditRequest;
  readonly insertItem: (path: Path, at: number, item: ValueRequest) => EditRequest;
  readonly removeItem: (path: Path) => EditRequest;
  /** Moves the item at `path` to the index `to` among the items of its list. */
  readonly moveItem: (path: Path, to: number) => EditRequest;
  /** Puts a new test, which the engine makes, into the list at `path`. */
  readonly insertPredicate: (path: Path, at: number) => EditRequest;
  /** Puts a new group of the function `entry`, holding one test, into the list of conditions at `path`. */
  readonly insertGroup: (path: Path, at: number, entry: string) => EditRequest;
  /** Makes every test of the list of conditions at `path` the tests of one group of `entry`. */
  readonly groupItems: (path: Path, entry: string) => EditRequest;
  /** Takes the group at `path`, an item of a list of conditions, apart into that list. */
  readonly ungroupItem: (path: Path) => EditRequest;
  /** Makes the group at `path` a group of `entry`, with the tests it held. */
  readonly swapGroup: (path: Path, entry: string) => EditRequest;
  /** Puts a further case into the condition at `path`, as the `at`th after the first, before its `otherwise`. */
  readonly insertCase: (path: Path, at: number) => EditRequest;
  /** Takes the `at`th further case of the condition at `path` away. */
  readonly removeCase: (path: Path, at: number) => EditRequest;
  readonly insertPair: (
    path: Path,
    at: number,
    key: ValueRequest,
    value: ValueRequest,
  ) => EditRequest;
  readonly removePair: (path: Path) => EditRequest;
  /** Moves the entry whose key or value is at `path` to the index `to` among the entries. */
  readonly movePair: (path: Path, to: number) => EditRequest;
  readonly setRoot: (path: Path, root: RootRequest) => EditRequest;
  readonly setRootFunction: (path: Path, entry: string) => EditRequest;
  /**
   * Makes the function `entry` the root of the expression. Its first value is the expression up to
   * the method at `path`, or the old root alone where `path` is the root. The methods after `path`
   * carry on after it.
   */
  readonly wrapExpression: (path: Path, entry: string) => EditRequest;
  readonly insertMethod: (
    path: Path,
    at: number,
    entry: string,
    insertionPoint: InsertionPointRequest | null,
  ) => EditRequest;
  readonly swapMethod: (
    path: Path,
    entry: string,
    insertionPoint: InsertionPointRequest | null,
  ) => EditRequest;
  readonly removeMethod: (path: Path) => EditRequest;
  readonly moveMethod: (path: Path, to: number) => EditRequest;
  /** Puts a call of `entry` on the group by into the step, as the `at`th after the call that groups. */
  readonly insertGroupCall: (at: number, entry: string) => EditRequest;
  /** Makes the call after the call that groups at `path` a call of `entry`. */
  readonly swapGroupCall: (path: Path, entry: string) => EditRequest;
  /** Takes the call after the call that groups at `path` away. */
  readonly removeGroupCall: (path: Path) => EditRequest;
}

/** Returns the requests of the edits inside the step `at`. */
function requestsOf(at: StepAt): StepRequests {
  return {
    setArgument: (path, value) => ({ kind: 'setArgument', location: locationOf(at, path), value }),
    clearArgument: (path) => ({ kind: 'clearArgument', location: locationOf(at, path) }),
    addOption: (path, parameter) => ({ kind: 'addOption', call: locationOf(at, path), parameter }),
    setForItem: (path, parameter, item, value) => ({
      kind: 'setForItem',
      call: locationOf(at, path),
      parameter,
      item,
      value,
    }),
    insertItem: (path, index, item) => ({
      kind: 'insertItem',
      list: locationOf(at, path),
      at: index,
      item,
    }),
    removeItem: (path) => ({ kind: 'removeItem', item: locationOf(at, path) }),
    moveItem: (path, to) => ({ kind: 'moveItem', item: locationOf(at, path), to }),
    insertPredicate: (path, index) => ({
      kind: 'insertPredicate',
      list: locationOf(at, path),
      at: index,
    }),
    insertGroup: (path, index, entry) => ({
      kind: 'insertGroup',
      list: locationOf(at, path),
      at: index,
      entry,
    }),
    groupItems: (path, entry) => ({ kind: 'groupItems', list: locationOf(at, path), entry }),
    ungroupItem: (path) => ({ kind: 'ungroupItem', item: locationOf(at, path) }),
    swapGroup: (path, entry) => ({ kind: 'swapGroup', group: locationOf(at, path), entry }),
    insertCase: (path, index) => ({
      kind: 'insertCase',
      condition: locationOf(at, path),
      at: index,
    }),
    removeCase: (path, index) => ({
      kind: 'removeCase',
      condition: locationOf(at, path),
      at: index,
    }),
    insertPair: (path, index, key, value) => ({
      kind: 'insertPair',
      pairs: locationOf(at, path),
      at: index,
      key,
      value,
    }),
    removePair: (path) => ({ kind: 'removePair', pair: locationOf(at, path) }),
    movePair: (path, to) => ({ kind: 'movePair', pair: locationOf(at, path), to }),
    setRoot: (path, root) => ({ kind: 'setRoot', expression: locationOf(at, path), root }),
    setRootFunction: (path, entry) => ({
      kind: 'setRootFunction',
      expression: locationOf(at, path),
      entry,
    }),
    wrapExpression: (path, entry) => ({
      kind: 'wrapExpression',
      location: locationOf(at, path),
      entry,
    }),
    insertMethod: (path, index, entry, insertionPoint) => ({
      kind: 'insertMethod',
      expression: locationOf(at, path),
      at: index,
      entry,
      insertionPoint,
    }),
    swapMethod: (path, entry, insertionPoint) => ({
      kind: 'swapMethod',
      method: locationOf(at, path),
      entry,
      insertionPoint,
    }),
    removeMethod: (path) => ({ kind: 'removeMethod', method: locationOf(at, path) }),
    moveMethod: (path, to) => ({ kind: 'moveMethod', method: locationOf(at, path), to }),
    insertGroupCall: (index, entry) => ({
      kind: 'insertGroupCall',
      step: locationOf(at, []),
      at: index,
      entry,
    }),
    swapGroupCall: (path, entry) => ({ kind: 'swapGroupCall', call: locationOf(at, path), entry }),
    removeGroupCall: (path) => ({ kind: 'removeGroupCall', call: locationOf(at, path) }),
  };
}

/** The edits of the step being drawn, each one action of the person. */
export type StepEdits = {
  readonly [Name in keyof StepRequests]: StepRequests[Name] extends (
    ...given: infer Given
  ) => EditRequest
    ? (...given: Given) => Promise<Sent>
    : never;
} & {
  /**
   * Makes several edits as one action: one request, which the host makes whole or not at all.
   */
  readonly together: (build: (requests: StepRequests) => Action) => Promise<Sent>;
  /**
   * Gives the thing whose name is at `path` the name `name`. The press that ends the typing of the
   * name can be an action of its own, made before the rename is drawn, and it is made too.
   */
  readonly rename: (path: Path, name: string) => Promise<Sent>;
};

/**
 * Returns the edits of the step being drawn. Each is made on the document this render draws, which
 * is the one the person acted on, or on what renames of this window alone have made of it since.
 */
export function useStepEdits(): StepEdits {
  const { act, rename, state } = useEditorHandle();
  const step = useStepAt();
  const drawn = state?.revision ?? null;
  return useMemo(() => {
    const make = requestsOf(step);
    return {
      setArgument: async (path, value) => act(drawn, [make.setArgument(path, value)]),
      clearArgument: async (path) => act(drawn, [make.clearArgument(path)]),
      addOption: async (path, parameter) => act(drawn, [make.addOption(path, parameter)]),
      setForItem: async (path, parameter, item, value) =>
        act(drawn, [make.setForItem(path, parameter, item, value)]),
      insertItem: async (path, index, item) => act(drawn, [make.insertItem(path, index, item)]),
      removeItem: async (path) => act(drawn, [make.removeItem(path)]),
      moveItem: async (path, to) => act(drawn, [make.moveItem(path, to)]),
      insertPredicate: async (path, index) => act(drawn, [make.insertPredicate(path, index)]),
      insertGroup: async (path, index, entry) => act(drawn, [make.insertGroup(path, index, entry)]),
      groupItems: async (path, entry) => act(drawn, [make.groupItems(path, entry)]),
      ungroupItem: async (path) => act(drawn, [make.ungroupItem(path)]),
      swapGroup: async (path, entry) => act(drawn, [make.swapGroup(path, entry)]),
      insertCase: async (path, index) => act(drawn, [make.insertCase(path, index)]),
      removeCase: async (path, index) => act(drawn, [make.removeCase(path, index)]),
      insertPair: async (path, index, key, value) =>
        act(drawn, [make.insertPair(path, index, key, value)]),
      removePair: async (path) => act(drawn, [make.removePair(path)]),
      movePair: async (path, to) => act(drawn, [make.movePair(path, to)]),
      setRoot: async (path, root) => act(drawn, [make.setRoot(path, root)]),
      setRootFunction: async (path, entry) => act(drawn, [make.setRootFunction(path, entry)]),
      wrapExpression: async (path, entry) => act(drawn, [make.wrapExpression(path, entry)]),
      insertMethod: async (path, index, entry, insertionPoint) =>
        act(drawn, [make.insertMethod(path, index, entry, insertionPoint)]),
      swapMethod: async (path, entry, insertionPoint) =>
        act(drawn, [make.swapMethod(path, entry, insertionPoint)]),
      removeMethod: async (path) => act(drawn, [make.removeMethod(path)]),
      moveMethod: async (path, to) => act(drawn, [make.moveMethod(path, to)]),
      insertGroupCall: async (index, entry) => act(drawn, [make.insertGroupCall(index, entry)]),
      swapGroupCall: async (path, entry) => act(drawn, [make.swapGroupCall(path, entry)]),
      removeGroupCall: async (path) => act(drawn, [make.removeGroupCall(path)]),
      together: async (build) => act(drawn, build(make)),
      rename: async (path, name) =>
        rename(drawn, make.setArgument(path, { kind: 'columns', names: [name] })),
    };
  }, [act, drawn, rename, step]);
}
