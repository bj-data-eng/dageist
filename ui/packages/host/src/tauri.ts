/**
 * @file The host reached through Tauri's IPC. This is the only module in the
 * view that knows Tauri exists.
 */

import type { BlockRequest, Host } from './contract';
import { DecodeError } from './decode';
import { decodeCatalogue } from './decode-catalogue';
import { decodeNode, decodeRows } from './decode-node';
import {
  decodeFits,
  decodeOffers,
  decodeOptions,
  decodeReadings,
  decodeStepEntries,
  decodeWraps,
} from './decode-offers';
import { decodeDocumentState, decodeEditAnswer } from './decode-document';
import {
  decodeChosenFile,
  decodeChosenFolder,
  decodeGraph,
  decodeGraphEditAnswer,
  decodeLayoutRevision,
} from './decode-graph';
import { decodeBlock } from './decode-block';
import { decodeRetried } from './decode-engine';
import { decodeMemory } from './decode-memory';
import { decodeIdentity, decodeTable } from './decode-sample';
import { deliverMessage, sealMessage } from './envelope';
import { hostError } from './failure';

/*
 * The Tauri host injects `window.__TAURI__` because `app.withGlobalTauri` is enabled. It is
 * absent when the view is opened in a plain browser. Only the members the view uses are
 * declared, and only here, so no other package can name them.
 */

interface TauriCore {
  invoke<T>(command: string, args?: Record<string, unknown>): Promise<T>;
}

/** An event one window sends and every window can listen to. */
interface TauriEvent<T> {
  readonly payload: T;
}

interface TauriEvents {
  emit(event: string, payload?: unknown): Promise<void>;
  listen<T>(event: string, handler: (event: TauriEvent<T>) => void): Promise<() => void>;
}

/** What the Tauri host injects into the window. */
interface TauriGlobal {
  readonly core: TauriCore;
  readonly event: TauriEvents;
}

/** Returns what Tauri injected into the window, or `undefined` in a plain browser. */
function injectedTauri(): TauriGlobal | undefined {
  // The host's configuration promises this shape whenever the global exists.
  // oxlint-disable-next-line typescript/no-unsafe-type-assertion
  return (window as { readonly __TAURI__?: TauriGlobal }).__TAURI__;
}

/** Returns the Tauri host, or `null` when the page is open in a plain browser. */
export function tauriHost(): Host | null {
  const found = injectedTauri();
  if (found === undefined) return null;
  const { core, event: events } = found;

  /** Invokes `command` and gives what it answered, which is not yet known to be anything. */
  async function invoke(command: string, args?: Record<string, unknown>): Promise<unknown> {
    try {
      return await core.invoke<unknown>(command, args);
    } catch (error) {
      throw hostError(command, error);
    }
  }

  /** Invokes `command` and reads what it answered with `decode`, which refuses a shape the contract lacks. */
  async function invokeDecoded<T>(
    command: string,
    decode: (value: unknown) => T,
    args?: Record<string, unknown>,
  ): Promise<T> {
    const answer = await invoke(command, args);
    try {
      return decode(answer);
    } catch (error) {
      if (error instanceof DecodeError) throw hostError(command, error);
      throw error;
    }
  }

  return {
    coreIdentity: async () => invokeDecoded('core_identity', decodeIdentity),
    operationCatalogue: async () => invokeDecoded('operation_catalogue', decodeCatalogue),
    graph: async () => invokeDecoded('graph', decodeGraph),
    retryEngine: async () => {
      // The command answers `null` once the engine is ready, so there is nothing more to read.
      await invokeDecoded('retry_engine', decodeRetried);
    },
    engineMemory: async () => invokeDecoded('engine_memory', decodeMemory),
    editGraph: async (revision, edit) =>
      invokeDecoded('edit_graph', decodeGraphEditAnswer, { revision, edit }),
    setNodeBounds: async (revision, node, bounds) =>
      invokeDecoded('set_node_bounds', decodeLayoutRevision, { revision, node, bounds }),
    chooseFile: async (purpose) => invokeDecoded('choose_file', decodeChosenFile, { purpose }),
    chooseFolder: async () => invokeDecoded('choose_folder', decodeChosenFolder),
    openWorkspace: async (folder) => invokeDecoded('open_workspace', decodeGraph, { folder }),
    nodeInputs: async (node) => invokeDecoded('node_inputs', decodeNode, { node }),
    nodeDocument: async (node) => invokeDecoded('node_document', decodeDocumentState, { node }),
    editDocument: async (node, revision, edits) =>
      invokeDecoded('edit_document', decodeEditAnswer, { node, revision, edits }),
    rowsAfterStep: async (node, revision, step, limit) =>
      invokeDecoded('rows_after_step', decodeRows, { node, revision, step, limit }),
    offersAt: async (insertionPoint) =>
      invokeDecoded('offers_at', decodeOffers, {
        contextPositions: insertionPoint.contextPositions,
        after: insertionPoint.after,
        scalarAtSchemaResolution: insertionPoint.scalarAtSchemaResolution,
      }),
    wrapsAt: async (insertionPoint) =>
      invokeDecoded('wraps_at', decodeWraps, {
        contextPositions: insertionPoint.contextPositions,
        after: insertionPoint.after,
        scalarAtSchemaResolution: insertionPoint.scalarAtSchemaResolution,
      }),
    candidateFits: async (request) =>
      invokeDecoded('candidate_fits', decodeFits, {
        rootContextPositions: request.rootContextPositions,
        argument: request.argument,
        candidates: request.candidates,
      }),
    readLiteral: async (request) =>
      invokeDecoded('read_literal', decodeReadings, {
        text: request.text,
        target: request.target,
        rootContextPositions: request.rootContextPositions,
        argument: request.argument,
      }),
    optionOffers: async (entry, chosen) =>
      invokeDecoded('option_offers', decodeOptions, { entry, chosen }),
    stepEntries: async (request) =>
      invokeDecoded('step_entries', decodeStepEntries, {
        columns: request.columns,
        tables: request.tables,
      }),
    openSampleWorkingWindow: async (keys) =>
      invokeDecoded('open_sample_working_window', decodeTable, { keys }),
    openSampleResult: async () => invokeDecoded('open_sample_result', decodeTable),
    fetchTableBlock: async (request: BlockRequest) =>
      invokeDecoded('table_block', (answer) => decodeBlock(answer, request.columns), {
        offset: request.offset,
        length: request.length,
        columns: request.columns,
      }),
    openWindow: async (name) => {
      // The command answers nothing, so there is nothing to read.
      await invoke('open_view_window', { name });
    },
    broadcast: (topic, message) => {
      // A message that cannot be sent is one the other window never sees; it asks again.
      void events.emit(`dageist:${topic}`, sealMessage(message)).catch(() => undefined);
    },
    listen: (topic, listener) => {
      // Tauri delivers an event to the window that sent it too; the envelope leaves those out.
      const stop = events.listen<unknown>(`dageist:${topic}`, ({ payload }) => {
        deliverMessage(payload, listener);
      });
      return () => {
        void stop.then((unlisten) => {
          unlisten();
        });
      };
    },
  };
}
