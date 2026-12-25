/**
 * @file How a window sends its edits and takes the document: the part of the editor that is not
 * React. The host holds the document and its revision. An action is made against the revision of
 * the document the person saw when they did it, never the newest one the window holds, because the
 * locations in an edit are built from what was drawn: against a newer document they would land on
 * a step the person never saw. A rename moves nothing, so every location is the same after it: an
 * action made on the document drawn before a rename of this window is made on the document that the
 * rename gave. The press that ends the typing of a name is such an action. An action that is
 * several edits is sent as one request, which the host makes whole or not at all. What the host
 * says of the document is taken whatever revision it is at, since a host that has been restarted is
 * at a lower one; only an answer that a later request has overtaken is dropped. An answer to an edit
 * made at an older revision of the graph than the session has seen is not drawn either: its report
 * was made from inputs that are no longer the transform's, so the document is asked for again.
 */

import type { DocumentStateView, EditAnswerView, EditRequest, ProblemView } from '@dageist/host';
import { HostError } from '@dageist/host';

import { handlingOf } from './model/edits';
import type { FailureView } from './model/failure';
import { failureOf } from './model/failure';
import { isOlderThanSeen, newestSeen } from './model/graphRevisions';

/** What an action came to, for the part of the editor that did it. */
export type Sent =
  /** The edits were made, and this is the document they gave. */
  | { readonly status: 'edited'; readonly state: DocumentStateView }
  /** The engine refused one edit, for this kind of reason, which the editor may decide on. None was made. */
  | {
      readonly status: 'refused';
      /** Which edit of the action it was, counting from zero. */
      readonly index: number;
      readonly problem: ProblemView;
      readonly message: string;
    }
  /** The document had changed since the action was made, and has been asked for again. */
  | { readonly status: 'stale' }
  /** The host could not be asked. */
  | { readonly status: 'failed'; readonly reason: string };

/** What the session asks of the host. */
export interface SessionPort {
  /** Asks for the document, its revision and its report. */
  readonly load: () => Promise<DocumentStateView>;
  /** Asks the host to start the engine again, once it stopped. */
  readonly restart: () => Promise<FailureView | null>;
  /** Makes `edits` as one against `revision`. */
  readonly edit: (revision: number, edits: Action) => Promise<EditAnswerView>;
}

/** What the session tells its window. */
export interface SessionListener {
  /** The document the window is to draw. */
  readonly held: (state: DocumentStateView) => void;
  /** Why the document could not be had, or `null` once it has been. */
  readonly failure: (failure: FailureView | null) => void;
  /** What an edit that did not go through said, in words. */
  readonly notice: (words: string) => void;
  /** An edit was made and the document is now at `revision`, for the other windows to be told. */
  readonly edited: (revision: number) => void;
}

/** One or more edits that make one action of the person. */
export type Action = readonly [EditRequest, ...EditRequest[]];

/** The document of a window and the edits made to it. */
export interface Session {
  /** Asks the host for the document, which is then the window's whatever its revision is. */
  readonly load: () => Promise<void>;
  /**
   * Asks the host to start the engine again, and for the document once it has. Where the engine
   * could not be started, the failure is the window's, and the document is not asked for.
   */
  readonly retry: () => Promise<void>;
  /**
   * Makes `edits` as one request against `drawn`, the revision of the document the person saw, or
   * against the one that renames of this window alone have made of it since: all of them are made
   * or none is. `null` is for a window that has no document yet.
   */
  readonly act: (drawn: number | null, edits: Action) => Promise<Sent>;
  /** Makes `edit`, which gives a thing another name and moves nothing, against `drawn`. */
  readonly rename: (drawn: number | null, edit: EditRequest) => Promise<Sent>;
  /** Says that the graph is at `revision`, which a report made at an older one is not drawn after. */
  readonly seeGraph: (revision: number) => void;
  /** Says that another window has made the document be at `said`. */
  readonly heard: (said: number) => void;
  /** Ends the session: its window is gone and is told nothing more. */
  readonly close: () => void;
}

/** What went wrong, in words. */
function wordsOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** What an action comes to before the window has a document. */
export const NOT_LOADED: Sent = { status: 'failed', reason: 'The steps are not loaded yet.' };

/** The words for an edit made against a document that has since changed. */
const CHANGED_SINCE = 'The steps changed before the edit was made, so it was not made. Try again.';

/** Opens the session of one window over `port`, which tells `listener` what it learns. */
export function createSession(port: SessionPort, listener: SessionListener): Session {
  let held: number | null = null;
  // The newest revision of the graph the window has been told of or been sent a report at.
  let graphSeen: number | null = null;
  let open = true;
  // Counts the requests whose answers decide what the window holds: a request for the document, and
  // an answer to an edit. An answer to a request for the document counts only if nothing came
  // after the request, so that one that overlaps another or arrives late cannot put back what a
  // newer answer replaced.
  let stamp = 0;
  // The revisions the last renames led through, oldest first: every location in the document is the
  // same at each of them.
  let alike: readonly number[] = [];
  // Each action waits for the one before it.
  let queue: Promise<unknown> = Promise.resolve();

  const hold = (state: DocumentStateView): void => {
    held = state.revision;
    // A document that no rename of this window gave ends what the renames say of the locations.
    if (state.revision !== alike.at(-1)) alike = [];
    graphSeen = newestSeen(graphSeen, state.graphRevision);
    if (!open) return;
    listener.held(state);
    listener.failure(null);
  };

  const load = async (): Promise<void> => {
    stamp += 1;
    const mine = stamp;
    try {
      const state = await port.load();
      if (mine === stamp) hold(state);
    } catch (error) {
      if (mine === stamp && open) listener.failure(failureOf(error));
    }
  };

  const retry = async (): Promise<void> => {
    const failed = await port.restart();
    if (failed !== null) {
      if (open) listener.failure(failed);
      return;
    }
    await load();
  };

  const tell = (words: string): void => {
    if (open) listener.notice(words);
  };

  const run = async (drawn: number | null, edits: Action, renames: boolean): Promise<Sent> => {
    if (drawn === null) return NOT_LOADED;
    // The host still refuses the edit where anything but the renames has changed the document.
    const against = alike.includes(drawn) ? (alike.at(-1) ?? drawn) : drawn;
    try {
      const answer = await port.edit(against, edits);
      if (answer.status === 'refused') {
        // A refusal that only asks for an option's value is not a mistake: the editor asks for its
        // value.
        if (handlingOf(answer.problem) === 'tell') tell(answer.message);
        return {
          status: 'refused',
          index: answer.index,
          problem: answer.problem,
          message: answer.message,
        };
      }
      if (renames) {
        alike = [...(alike.at(-1) === against ? alike : [against]), answer.revision];
      }
      if (isOlderThanSeen(answer.graphRevision, graphSeen)) {
        // The edit was made, but its report is of inputs the graph has since changed: the other
        // windows are told, and this one asks for the document at the graph it has seen.
        listener.edited(answer.revision);
        await load();
        return { status: 'edited', state: answer };
      }
      stamp += 1;
      hold(answer);
      listener.edited(answer.revision);
      return { status: 'edited', state: answer };
    } catch (error) {
      if (error instanceof HostError && error.kind === 'stale') {
        tell(CHANGED_SINCE);
        await load();
        return { status: 'stale' };
      }
      tell(wordsOf(error));
      // What was drawn may be old, as after the host was restarted: ask for the document again.
      await load();
      return { status: 'failed', reason: wordsOf(error) };
    }
  };

  const enqueue = async (drawn: number | null, edits: Action, renames: boolean): Promise<Sent> => {
    const next = queue.then(
      () => run(drawn, edits, renames),
      () => run(drawn, edits, renames),
    );
    queue = next;
    return next;
  };

  return {
    load,
    retry,
    act: async (drawn, edits) => enqueue(drawn, edits, false),
    rename: async (drawn, edit) => enqueue(drawn, [edit], true),
    seeGraph: (revision) => {
      graphSeen = newestSeen(graphSeen, revision);
    },
    heard: (said) => {
      if (said !== held) void load();
    },
    close: () => {
      open = false;
    },
  };
}
