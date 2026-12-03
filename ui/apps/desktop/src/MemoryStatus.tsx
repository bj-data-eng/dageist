/**
 * @file The memory the machine uses and the engine worker holds, drawn at the foot of the side
 * panel beside the host's status. The host reads and writes every figure; this only asks for them
 * at a steady interval while they can be seen, and draws the text it is sent.
 */

import { useEffect, useState } from 'react';

import { isUnreadableAnswer, type Host, type MemoryView } from '@dageist/host';

/** How long the shell waits after a reading is shown before it asks for the next. */
const READING_INTERVAL_MS = 2000;

/**
 * The latest reading of the memory, or `null` before the first and after one that failed. It asks
 * again every `READING_INTERVAL_MS` after the last answer, one question at a time, and asks no
 * more while `active` is false or the page is hidden, which is when nothing shows the figures.
 */
function useMemoryReading(host: Host | null, active: boolean): MemoryView | null {
  const [reading, setReading] = useState<MemoryView | null>(null);

  useEffect(() => {
    if (host === null || !active) return undefined;
    let live = true;
    let asking = false;
    let timer: number | undefined;

    const ask = async (): Promise<void> => {
      asking = true;
      try {
        const answer = await host.engineMemory();
        if (live) setReading(answer);
      } catch (error) {
        // The figures are a courtesy: a reading that failed is not shown, and the next is asked.
        // An answer the view could not read is a fault in what host and view agree on, which a
        // failed command is not, so it is reported where a developer looks and still not shown.
        if (isUnreadableAnswer(error)) {
          console.error('The memory reading could not be read', error);
        }
        if (live) setReading(null);
      }
      asking = false;
      if (live && !document.hidden) {
        timer = window.setTimeout(() => {
          timer = undefined;
          void ask();
        }, READING_INTERVAL_MS);
      }
    };

    const onVisibility = (): void => {
      if (document.hidden) {
        window.clearTimeout(timer);
        timer = undefined;
      } else if (!asking && timer === undefined) {
        void ask();
      }
    };

    document.addEventListener('visibilitychange', onVisibility);
    if (!document.hidden) void ask();
    return () => {
      live = false;
      window.clearTimeout(timer);
      document.removeEventListener('visibilitychange', onVisibility);
    };
  }, [host, active]);

  return reading;
}

/** What `MemoryStatus` needs to know. */
export interface MemoryStatusProps {
  /** The host to ask, or `null` until it is found. */
  readonly host: Host | null;
  /** Whether the figures can be seen, as when the side panel is open. */
  readonly shown: boolean;
}

/** Draws the memory of the machine and of the engine worker, or nothing before it is read. */
export function MemoryStatus({ host, shown }: MemoryStatusProps): React.JSX.Element | null {
  const reading = useMemoryReading(host, shown);
  if (reading === null) return null;
  const { machine, engine } = reading;
  return (
    <div className="flex flex-col gap-1">
      <div
        className="flex items-baseline justify-between gap-2"
        title="Memory in use on the machine, of the memory the application may use"
      >
        <span>Memory</span>
        <span className="text-ink">
          {machine.used} of {machine.total}
        </span>
      </div>
      <div aria-hidden="true" className="h-1 overflow-hidden rounded-full bg-line">
        <div className="h-full bg-accent" style={{ width: `${String(machine.percent)}%` }} />
      </div>
      {engine === null ? (
        <div>Engine not running</div>
      ) : (
        <div
          className="flex flex-wrap gap-x-2"
          title="The engine worker's size in memory, what the engine counts as its own, and the memory it stops at"
        >
          <span>Engine</span>
          {engine.size !== null && <span className="text-ink">{engine.size}</span>}
          {engine.counted !== null && <span>counts {engine.counted}</span>}
          {engine.limit !== null && <span>stops at {engine.limit}</span>}
        </div>
      )}
    </div>
  );
}
