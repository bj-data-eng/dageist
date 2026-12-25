/**
 * @file The gallery of the step editor: the steps of every transform of the open workspace, each in
 * an editor of its own, for a person who checks how the parts look, how they work and how they fit
 * together. It draws one group of examples at a time, so that a few editors are held at once. With
 * each example it says which parts the example draws and which actions the editor does not offer
 * on them yet, so that a known gap is told from a new fault.
 */

import { useMemo, useState } from 'react';

import { Panel, cx } from '@dageist/design';
import type { Host } from '@dageist/host';

import { DraftsProvider } from './drafts';
import { EditorProvider } from './editor';
import { EngineProvider, useCatalogue } from './EngineProvider';
import { FailureNotice } from './FailureNotice';
import { InputsStrip } from './InputsStrip';
import { StepList } from './StepList';
import type { GalleryExample, GroupedExample } from './model/gallery';
import { exampleParts, groupExamples, partWords } from './model/gallery';
import { partsShown } from './model/shown';
import type { DocumentEditor } from './window';
import { useDocumentEditor } from './window';

export type { GalleryExample } from './model/gallery';

/** What the gallery needs from the shell. */
export interface StepsGalleryProps {
  readonly host: Host;
  /** The transforms of the open workspace, in its order. */
  readonly examples: readonly GalleryExample[];
  /** The graph's revision, which each editor asks again with when it changes. */
  readonly graph: number;
  /**
   * The nonce the page's content security policy accepts for injected styles,
   * or `null` when there is no policy. Dragging injects a few style rules.
   */
  readonly styleNonce: string | null;
}

/** Draws the examples of one group at a time, beside the list of the groups. */
export function StepsGallery({
  host,
  examples,
  graph,
  styleNonce,
}: StepsGalleryProps): React.JSX.Element {
  const groups = useMemo(() => groupExamples(examples), [examples]);
  const [chosen, setChosen] = useState<string | null>(null);
  const shown = groups.find((group) => group.name === chosen) ?? groups[0];
  return (
    <Panel
      mark="▤"
      title="Step editor gallery"
      details={[
        'Every transform of the open workspace, each in an editor that works. A change is made in the workspace that the host holds.',
      ]}
    >
      <div className="flex min-h-0 flex-1">
        <nav
          aria-label="Groups of examples"
          className="w-[220px] shrink-0 overflow-y-auto border-r border-line bg-raised py-2"
        >
          {groups.map((group) => (
            <button
              key={group.name}
              type="button"
              aria-current={group === shown || undefined}
              className={cx(
                'flex w-full cursor-pointer items-baseline gap-2 px-4 py-1.5 text-left text-[13px]',
                group === shown ? 'bg-panel font-semibold text-ink' : 'text-muted hover:text-ink',
              )}
              onClick={() => {
                setChosen(group.name);
              }}
            >
              <span className="min-w-0 flex-1">{group.name}</span>
              <span className="text-xs tabular-nums text-muted">{group.examples.length}</span>
            </button>
          ))}
        </nav>
        {/* Another group is drawn afresh, from its top. */}
        <div key={shown?.name} className="min-h-0 min-w-0 flex-1 overflow-y-auto px-5 py-4">
          {shown?.examples.map((example) => (
            <Example
              key={example.id}
              host={host}
              example={example}
              graph={graph}
              styleNonce={styleNonce}
            />
          ))}
        </div>
      </div>
    </Panel>
  );
}

interface ExampleProps extends Pick<StepsGalleryProps, 'host' | 'graph' | 'styleNonce'> {
  readonly example: GroupedExample;
}

/** Draws one example under its title. */
function Example({ host, example, graph, styleNonce }: ExampleProps): React.JSX.Element {
  return (
    <section aria-label={example.title} className="mb-9">
      <h2 className="m-0 mb-1 text-[15px] font-semibold first-letter:uppercase">{example.title}</h2>
      <EngineProvider host={host} node={example.id} graph={graph} title={example.title} inline>
        <ExampleEditor host={host} node={example.id} graph={graph} styleNonce={styleNonce} />
      </EngineProvider>
    </section>
  );
}

function ExampleEditor({
  host,
  node,
  graph,
  styleNonce,
}: Omit<ExampleProps, 'example'> & { readonly node: string }): React.JSX.Element {
  const held = useDocumentEditor(host, node, graph);
  const { editor, drafts, steps, run } = held;
  const [selectedId, setSelectedId] = useState<string | null>(null);
  return (
    <EditorProvider value={editor}>
      <DraftsProvider value={drafts}>
        <PartsLine steps={steps} />
        <InputsStrip />
        {editor.failure !== null && (
          <FailureNotice
            failure={editor.failure}
            onRetry={() => void editor.retry()}
            className="m-0 mb-3 text-xs text-wrong"
          />
        )}
        {editor.notice !== null && (
          <p className="m-0 mb-3 text-xs text-wrong">
            {editor.notice}{' '}
            <button type="button" className="cursor-pointer underline" onClick={editor.dismiss}>
              Dismiss
            </button>
          </p>
        )}
        {run !== null && (
          <StepList
            steps={steps}
            results={run.steps}
            source={run.source}
            selectedId={selectedId}
            styleNonce={styleNonce}
            onChoose={setSelectedId}
          />
        )}
      </DraftsProvider>
    </EditorProvider>
  );
}

/** Says which parts the example draws, and on request which actions they do not have yet. */
function PartsLine({ steps }: Pick<DocumentEditor, 'steps'>): React.JSX.Element | null {
  const catalogue = useCatalogue();
  const { parts, missing } = useMemo(
    () => exampleParts(partsShown(catalogue, steps)),
    [catalogue, steps],
  );
  if (parts.length === 0) return null;
  return (
    <div className="mb-2 text-xs text-muted">
      <p className="m-0">{`Parts: ${parts.map(partWords).join(', ')}`}</p>
      {missing.length > 0 && (
        <details>
          <summary className="cursor-pointer">
            {`Not offered yet: ${String(missing.length)} ${missing.length === 1 ? 'action' : 'actions'}`}
          </summary>
          <ul className="m-0 mt-1 mb-2 list-disc pl-5">
            {missing.map(({ part, action, reason }) => (
              <li key={`${part}:${action}`}>
                <span className="text-ink">{`${partWords(part)}: ${action}`}</span>
                {` — ${reason.replaceAll('`', '')}`}
              </li>
            ))}
          </ul>
        </details>
      )}
    </div>
  );
}
