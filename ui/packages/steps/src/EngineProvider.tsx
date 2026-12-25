/**
 * @file What the editor is made of, fetched once for a window and handed to
 * every part of it that needs it: the catalogue of operations the host
 * serves, and what the node is connected to. While they load, or if they
 * cannot be had, the window says so in a plain line instead of showing an
 * editor with no catalogue and no inputs to offer.
 */

import { createContext, useCallback, useContext, useEffect, useRef, useState } from 'react';

import { Panel, singleFlight } from '@dageist/design';
import type { Host, NodeView } from '@dageist/host';

import { catalogueOf } from './catalogueOf';
import { FailureNotice } from './FailureNotice';
import type { Catalogue } from './model/catalogue';
import type { FailureView } from './model/failure';
import { failureOf, restartEngine } from './model/failure';

/** What the editor is made of. */
interface ParameterGrid {
  readonly host: Host;
  readonly catalogue: Catalogue;
  readonly node: NodeView;
}

/** What fetching the parts from `host` has come to. */
interface Fetched {
  readonly host: Host;
  /** The graph's revision the inputs were fetched at. */
  readonly graph: number;
  readonly outcome:
    | { readonly state: 'failed'; readonly failure: FailureView }
    | { readonly state: 'ready'; readonly parts: ParameterGrid };
}

const PartsContext = createContext<ParameterGrid | null>(null);

function useParts(): ParameterGrid {
  const parts = useContext(PartsContext);
  if (parts === null) throw new Error('The editor is used outside an EngineProvider.');
  return parts;
}

/** Returns the catalogue. It is only there below an `EngineProvider` that has it. */
export function useCatalogue(): Catalogue {
  return useParts().catalogue;
}

/** Returns what the node is connected to. It is only there below an `EngineProvider` that has it. */
export function useNode(): NodeView {
  return useParts().node;
}

/** Returns the host the editor asks the engine through. It is only there below an `EngineProvider` that has the parts. */
export function useHost(): Host {
  return useParts().host;
}

/** What the provider needs. */
export interface EngineProviderProps {
  readonly host: Host;
  /** The id of the transform whose inputs are fetched. */
  readonly node: string;
  /** The graph's revision: the inputs are fetched again when it changes. */
  readonly graph: number;
  /** What the window is called while the parts are not there. */
  readonly title: string;
  /**
   * Whether the editor is one of several on a page, which say that their parts are not there in a
   * line and not in a panel of their own.
   */
  readonly inline?: boolean;
  readonly children: React.ReactNode;
}

/**
 * Fetches the catalogue and the inputs of the transform `node` from `host` and draws `children`
 * once they are there. The catalogue is fetched once per host; the inputs are fetched again at each
 * revision of the graph.
 */
export function EngineProvider({
  host,
  node: id,
  graph,
  title,
  inline = false,
  children,
}: EngineProviderProps): React.JSX.Element {
  const [fetched, setFetched] = useState<Fetched | null>(null);
  // Counts the fetches, so that only the newest is taken, and none once the window is gone.
  const newest = useRef(0);

  const fetchParts = useCallback((): void => {
    newest.current += 1;
    const mine = newest.current;
    // The catalogue is asked of the host once; only the inputs are asked again.
    Promise.all([catalogueOf(host), host.nodeInputs(id)])
      .then(([catalogue, node]) => {
        if (mine !== newest.current) return;
        setFetched({
          host,
          graph,
          outcome: { state: 'ready', parts: { host, catalogue, node } },
        });
      })
      .catch((error: unknown) => {
        if (mine !== newest.current) return;
        setFetched({
          host,
          graph,
          outcome: { state: 'failed', failure: failureOf(error) },
        });
      });
  }, [host, id, graph]);

  useEffect(() => {
    fetchParts();
    return () => {
      newest.current += 1;
    };
  }, [fetchParts]);

  // Starts the engine again and fetches the parts once it has; where it cannot be started, that is
  // what the window says.
  // A second click while the engine is being started again does nothing. The action is made again
  // for each host and graph it starts the engine of.
  const restart = useRef<() => void>(() => undefined);
  useEffect(() => {
    const guarded = singleFlight(
      async () => {
        const asked = newest.current;
        const failure = await restartEngine(host);
        // The window was closed, or the parts were asked for again, while the engine started.
        if (newest.current !== asked) return;
        if (failure === null) {
          fetchParts();
        } else {
          newest.current += 1;
          setFetched({ host, graph, outcome: { state: 'failed', failure } });
        }
      },
      (error) => {
        setFetched({ host, graph, outcome: { state: 'failed', failure: failureOf(error) } });
      },
    );
    restart.current = () => {
      void guarded();
    };
  }, [host, graph, fetchParts]);
  const retry = (): void => {
    restart.current();
  };

  // What was fetched from another host is not what this one serves. What was fetched at an
  // earlier revision of the graph is shown until the inputs at this one arrive.
  const outcome = fetched?.host === host ? fetched.outcome : null;
  if (outcome?.state === 'ready') {
    return <PartsContext.Provider value={outcome.parts}>{children}</PartsContext.Provider>;
  }
  if (inline) {
    return outcome === null ? (
      <p className="m-0 text-xs text-muted">Loading…</p>
    ) : (
      <FailureNotice failure={outcome.failure} onRetry={retry} className="m-0 text-xs text-wrong" />
    );
  }
  if (outcome === null) {
    return (
      <Panel
        mark="ƒx"
        title={title}
        details={['Loading the catalogue of operations and the inputs…']}
      >
        {null}
      </Panel>
    );
  }
  return (
    <Panel
      mark="ƒx"
      title={title}
      details={['The catalogue of operations and the inputs could not be loaded.']}
    >
      <FailureNotice
        failure={outcome.failure}
        onRetry={retry}
        className="m-0 px-5 py-3 text-[13px] text-wrong"
      />
    </Panel>
  );
}
