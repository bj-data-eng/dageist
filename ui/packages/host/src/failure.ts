/**
 * @file How a failed command reaches the view. The host rejects a command
 * with its kind beside its message, and both hosts reject with a `HostError`
 * that carries the kind, so that a feature decides on the kind and never on
 * the message.
 */

import type { ErrorKind, Host } from './contract';
import { ERROR_KINDS } from './contract';
import { DecodeError, ROOT, readProperty, readRecord, readString, readWord } from './decode';

/** A command the host answered with a failure, and what kind it is. */
export class HostError extends Error {
  /**
   * @param command The command that failed, by the name the host registers it under.
   * @param kind What the command ended in.
   * @param detail What went wrong, in words.
   */
  constructor(
    readonly command: string,
    readonly kind: ErrorKind,
    detail: string,
    options?: ErrorOptions,
  ) {
    super(`${command}: ${detail}`, options);
    this.name = 'HostError';
  }
}

/**
 * What a failure says of the engine: it stopped and can be started again, it ran out of memory and
 * can be started again, Polars panicked on the work and the next request meets a new worker, or it
 * cannot start.
 */
export type EngineState = 'stopped' | 'outOfMemory' | 'panicked' | 'unavailable';

/**
 * What `reason` says of the engine, by the kind of the failure and never by its message, or `null`
 * when it says nothing: a failure of another kind, or something that is not the host's.
 */
export function engineStateOf(reason: unknown): EngineState | null {
  if (!(reason instanceof HostError)) return null;
  switch (reason.kind) {
    case 'engineStopped':
      return 'stopped';
    case 'engineOutOfMemory':
      return 'outOfMemory';
    case 'enginePanicked':
      return 'panicked';
    case 'engineUnavailable':
      return 'unavailable';
    case 'noSuchStep':
    case 'notRun':
    case 'refused':
    case 'limit':
    case 'stale':
    case 'unknownName':
    case 'failed':
      return null;
    default:
      return reason.kind satisfies never;
  }
}

/** What a failure says of the engine, and what a window may do about it. */
export interface EngineFailure {
  readonly state: EngineState;
  /** What the host said, as it said it. */
  readonly detail: string;
  /** Whether the engine can be started again, so that a window offers Retry. */
  readonly retry: boolean;
}

/**
 * What `reason` says of the engine, or `null` when it says nothing. The engine can be started
 * again where it stopped or ran out of memory. Where Polars panicked the next request meets a new
 * worker already, and where the engine is unavailable it cannot be started.
 */
export function engineFailureOf(reason: unknown): EngineFailure | null {
  const state = engineStateOf(reason);
  if (state === null) return null;
  const detail = wordsOf(reason);
  switch (state) {
    case 'stopped':
    case 'outOfMemory':
      return { state, detail, retry: true };
    case 'panicked':
    case 'unavailable':
      return { state, detail, retry: false };
    default:
      return state satisfies never;
  }
}

/**
 * Whether a command failed because what the host answered was not the shape the contract gives, as
 * against a command that did not reach the host or that the host failed. Both hosts keep the
 * refusal of the decoder as the cause of what they reject with.
 */
export function isUnreadableAnswer(reason: unknown): boolean {
  return reason instanceof Error && reason.cause instanceof DecodeError;
}

/** What asking the host to start the engine again came to. */
export type Restarted =
  | { readonly ready: true }
  /** The engine could not be started; `error` is what the host rejected with. */
  | { readonly ready: false; readonly error: unknown };

/** Asks the host to start the engine again, and says whether it is ready. */
export async function restartEngine(host: Pick<Host, 'retryEngine'>): Promise<Restarted> {
  try {
    await host.retryEngine();
    return { ready: true };
  } catch (error) {
    return { ready: false, error };
  }
}

/** A failure as the host sends it: its kind, and its message. */
export interface Failure {
  readonly kind: ErrorKind;
  readonly message: string;
}

const readFailure = readRecord(['kind', 'message'], (properties, path): Failure => ({
  kind: readProperty(properties, path, 'kind', readWord(ERROR_KINDS)),
  message: readProperty(properties, path, 'message', readString),
}));

/**
 * Reads what the host rejected a command with.
 *
 * @throws {DecodeError} When it is not a failure of the contract, saying where and why.
 */
export function decodeFailure(value: unknown): Failure {
  return readFailure(value, ROOT);
}

/** What `reason` says in words, when it says anything. */
function wordsOf(reason: unknown): string {
  if (reason instanceof Error) return reason.message;
  if (typeof reason === 'object' && reason !== null && 'message' in reason) {
    return String(reason.message);
  }
  return String(reason);
}

/**
 * Turns what a command rejected with into the `HostError` the view sees. A
 * failure of the contract keeps its kind. Anything else, such as the message
 * Tauri words itself for arguments it cannot read, is a `failed` command that
 * keeps what it said, and what was wrong with it as a failure.
 */
export function hostError(command: string, reason: unknown): HostError {
  if (reason instanceof Error || typeof reason !== 'object' || reason === null) {
    return new HostError(command, 'failed', wordsOf(reason), { cause: reason });
  }
  try {
    const { kind, message } = decodeFailure(reason);
    return new HostError(command, kind, message, { cause: reason });
  } catch (error) {
    if (!(error instanceof DecodeError)) throw error;
    return new HostError(command, 'failed', `${wordsOf(reason)} (${error.message})`, {
      cause: reason,
    });
  }
}
