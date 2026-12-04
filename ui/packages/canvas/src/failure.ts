/**
 * @file What the canvas says when the host cannot give the graph, and how it asks the engine to
 * start again. The kind of the failure decides, never its words: the words are the host's own and
 * are shown as they are.
 */

import type { EngineState, Host } from '@dageist/host';
import { engineFailureOf, restartEngine as restart } from '@dageist/host';

/** What the canvas draws of a failure to give the graph. */
export interface LoadFailure {
  /** What happened, in a line of the canvas's own. */
  readonly summary: string;
  /** What the host said of it, or `null` when the summary says it. */
  readonly detail: string | null;
  /** Whether the engine can be started again, so the canvas offers to. */
  readonly retry: boolean;
}

/** What the canvas says of each state of the engine. */
const ENGINE_SUMMARY: Record<EngineState, string> = {
  stopped: 'The engine stopped.',
  outOfMemory: 'The engine ran out of memory.',
  panicked: 'Polars panicked.',
  unavailable: 'The engine cannot be started.',
};

/** Says what went wrong, in words. */
function wordsOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** Returns what the canvas draws of `error`. */
export function loadFailureOf(error: unknown): LoadFailure {
  const engine = engineFailureOf(error);
  if (engine === null) {
    return { summary: `The host did not answer: ${wordsOf(error)}`, detail: null, retry: false };
  }
  return {
    summary: ENGINE_SUMMARY[engine.state],
    detail: engine.detail,
    retry: engine.retry,
  };
}

/**
 * Asks the host to start the engine again. It gives `null` once the engine is ready, and what is
 * to be drawn of the failure when it is not.
 */
export async function restartEngine(host: Pick<Host, 'retryEngine'>): Promise<LoadFailure | null> {
  const restarted = await restart(host);
  return restarted.ready ? null : loadFailureOf(restarted.error);
}
