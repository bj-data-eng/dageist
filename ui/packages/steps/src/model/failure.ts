/**
 * @file What a window says of a failure of the host, and how it asks the engine to start again. The
 * kind of the failure decides, never its words: the words are the host's own and are shown as
 * they are.
 */

import type { EngineState, Host } from '@dageist/host';
import { engineFailureOf, restartEngine as restart } from '@dageist/host';

/** What a window draws of a failure: what happened, the host's words for it, and whether to offer a retry. */
export interface FailureView {
  /** What happened, in a line of the window's own. */
  readonly summary: string;
  /** What the host said of it, or `null` when the summary is all there is. */
  readonly detail: string | null;
  /** Whether the engine can be started again, so the window offers to. */
  readonly retry: boolean;
}

/** What a window says of each state of the engine. */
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

/** Returns what a window draws of `error`. */
export function failureOf(error: unknown): FailureView {
  const engine = engineFailureOf(error);
  if (engine === null) return { summary: wordsOf(error), detail: null, retry: false };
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
export async function restartEngine(host: Pick<Host, 'retryEngine'>): Promise<FailureView | null> {
  const restarted = await restart(host);
  return restarted.ready ? null : failureOf(restarted.error);
}
