/**
 * @file The strip that shows what the node is connected to. These inputs are
 * everything the steps can refer to besides the columns they make: there are
 * no variables. The host reports them; the view keeps none.
 */

import { Ground, Peek } from '@dageist/design';

import { useNode } from './EngineProvider';
import { countedWords } from './model/counted';
import { inputDetail, inputLines, sourceLines } from './model/inputs';

/** Lists the node's inputs, each with its kind and dtype. */
export function InputsStrip(): React.JSX.Element {
  const node = useNode();
  return (
    <Ground className="mb-3 flex flex-wrap items-center gap-1.5 text-xs">
      <span className="pr-1 font-semibold tracking-wide text-muted">Inputs</span>
      {node.source === null ? null : (
        <Peek
          describedAs={`Input ${node.source.name}: show its columns`}
          lines={sourceLines(node.source)}
          code={false}
        >
          <span data-tone="table" className="text-(--tone)">
            {node.source.name}
          </span>{' '}
          <span className="text-[11px] text-muted">
            {countedWords(node.source.columns.length, 'column')}
          </span>
        </Peek>
      )}
      {node.inputs.map((input) => (
        <Peek
          key={input.name}
          describedAs={`Input ${input.name}: show ${input.kind === 'table' ? 'its columns' : 'its dtype and values'}`}
          lines={inputLines(input)}
          code={false}
        >
          <span data-tone={input.kind === 'table' ? 'table' : 'input'} className="text-(--tone)">
            {input.name}
          </span>{' '}
          <span className="text-[11px] text-muted">{inputDetail(input)}</span>
        </Peek>
      ))}
    </Ground>
  );
}
