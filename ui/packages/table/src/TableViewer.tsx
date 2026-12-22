/**
 * @file The table viewer: opens the sample table in one of two modes and
 * shows it in a grid.
 *
 * In memory, the engine holds a limited number of keys, with every row of
 * each. From Parquet, the table stays in its Parquet files, and the engine
 * reads each block from disk as the grid asks for it.
 */

import { useCallback, useEffect, useState } from 'react';

import { Panel, ToggleButton } from '@dageist/design';
import type { Host, TableView } from '@dageist/host';

import { describeShape } from './describe';
import { TableGrid } from './TableGrid';

/** The keys held in memory, each with every row of it. */
const WORKING_WINDOW_KEYS = 500;

/** A way of looking at the sample table. */
type Mode = 'workingWindow' | 'result';

/** What one mode is called and how it is opened and described. */
interface ModeInfo {
  readonly label: string;
  readonly title: string;
  readonly opening: string;
  readonly source: string;
  readonly open: (host: Host) => Promise<TableView>;
}

const MODES: Readonly<Record<Mode, ModeInfo>> = {
  workingWindow: {
    label: 'In memory',
    title: 'Sample table · in memory',
    opening: 'Opening the sample table in memory…',
    source: `${String(WORKING_WINDOW_KEYS)} keys, with every row of each, held in memory`,
    open: async (host) => host.openSampleWorkingWindow(WORKING_WINDOW_KEYS),
  },
  result: {
    label: 'From Parquet',
    title: 'Sample table · from Parquet',
    opening: 'Opening the sample table from Parquet…',
    source: 'read from Parquet as you scroll',
    open: async (host) => host.openSampleResult(),
  },
};

const MODE_ORDER: readonly Mode[] = ['workingWindow', 'result'];

/** How opening a table ended. */
type Outcome =
  | { readonly status: 'open'; readonly view: TableView }
  | { readonly status: 'failed'; readonly message: string };

/** The outcome of opening one mode, and what its grid last reported. */
interface Settled {
  readonly mode: Mode;
  readonly outcome: Outcome;
  readonly report: string;
}

/** What the table viewer needs. */
export interface TableViewerProps {
  /** Where the table's shape and blocks come from. */
  readonly host: Host;
}

/** Shows the sample table, with a switch between holding it in memory and reading it from Parquet. */
export function TableViewer({ host }: TableViewerProps): React.JSX.Element {
  const [mode, setMode] = useState<Mode>('workingWindow');
  const [settled, setSettled] = useState<Settled | null>(null);
  const info = MODES[mode];
  // The host holds one open table, so a mode is only shown once its own open
  // has finished, and the switch waits until then.
  const current = settled?.mode === mode ? settled : null;

  useEffect(() => {
    let live = true;
    const settle = (outcome: Outcome): void => {
      if (live) setSettled({ mode, outcome, report: '' });
    };
    const open = async (): Promise<void> => {
      try {
        const view = await MODES[mode].open(host);
        settle({ status: 'open', view });
      } catch (error) {
        settle({ status: 'failed', message: String(error) });
      }
    };
    void open();
    return () => {
      live = false;
    };
  }, [host, mode]);

  const onReport = useCallback((report: string) => {
    setSettled((previous) => (previous === null ? previous : { ...previous, report }));
  }, []);

  const modeBar = MODE_ORDER.map((entry) => (
    <ToggleButton
      key={entry}
      pressed={entry === mode}
      disabled={current === null}
      onPress={() => {
        setMode(entry);
      }}
    >
      {MODES[entry].label}
    </ToggleButton>
  ));

  if (current === null) {
    return (
      <Panel
        mark="▦"
        title={info.opening}
        details={['The first run generates the sample table, which takes a while.']}
        actions={modeBar}
      >
        {null}
      </Panel>
    );
  }
  if (current.outcome.status === 'failed') {
    return (
      <Panel
        mark="▦"
        title="The sample table could not be opened"
        details={[current.outcome.message]}
        actions={modeBar}
      >
        {null}
      </Panel>
    );
  }
  const { view } = current.outcome;
  const shape = describeShape(view.figures, info.source);
  return (
    <Panel
      mark="▦"
      title={info.title}
      details={current.report === '' ? [shape] : [shape, current.report]}
      actions={modeBar}
    >
      <TableGrid
        key={mode}
        view={view}
        label={info.title}
        fetchBlock={host.fetchTableBlock}
        onReport={onReport}
      />
    </Panel>
  );
}
