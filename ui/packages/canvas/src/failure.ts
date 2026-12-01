/**
 * @file What the canvas says when the host cannot give the graph, and how it asks the engine to
 * start again. The kind of the failure decides, never its words: the words are the host's own and
 * are shown as they are.
 */

import type { Host } from '@dageist/host';
import { engineStateOf } from '@dageist/host';

/** What the canvas draws of a failure to give the graph. */
export interface LoadFailure {
  /** What happened, in a line of the canvas's own. */
  readonly summary: string;
  /** What the host said of it, or `null` when the summary says it. */
  readonly detail: string | null;
  /** Whether the engine can be started again, so the canvas offers to. */
  readonly retry: boolean;
}

/** Says what went wrong, in words. */
function wordsOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** Returns what the canvas draws of `error`. */
export function loadFailureOf(error: unknown): LoadFailure {
  const state = engineStateOf(error);
  switch (state) {
    case 'stopped':
      return { summary: 'The engine stopped.', detail: wordsOf(error), retry: true };
    case 'unavailable':
      return { summary: 'The engine cannot be started.', detail: wordsOf(error), retry: false };
    case null:
      return { summary: `The host did not answer: ${wordsOf(error)}`, detail: null, retry: false };
    default:
      return state satisfies never;
  }
}

/**
 * Asks the host to start the engine again. It gives `null` once the engine is ready, and what is
 * to be drawn of the failure when it is not.
 */
export async function restartEngine(host: Pick<Host, 'retryEngine'>): Promise<LoadFailure | null> {
  try {
    await host.retryEngine();
    return null;
  } catch (error) {
    return loadFailureOf(error);
  }
}
