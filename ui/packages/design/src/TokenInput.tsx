/**
 * @file The block that is entered: a name, a string or a numeric literal. It is a
 * block like any other at rest and an input while it is used. It reports
 * its value only when the edit is finished, on Enter or when it is left, and
 * puts back what it held when what was typed cannot be taken.
 */

import { useEffect, useRef } from 'react';

import { cx } from './cx';

/** What is typed into a block: a name, a string shown between quotation marks, or a numeric literal. */
export type TokenInputKind = 'name' | 'string' | 'numeric';

/** What a token input shows and reports. */
export interface TokenInputProps {
  readonly value: string;
  readonly kind: TokenInputKind;
  /** What the block is, for assistive technology. */
  readonly label: string;
  /** Whether what the block holds cannot be worked out. */
  readonly wrong?: boolean;
  /** Whether to start typing in the block as soon as it is shown. */
  readonly focusNow?: boolean;
  /** Reports whether typed input may be kept. Input that may not is put back as it was. */
  readonly accepts?: (input: string) => boolean;
  readonly onCommit: (value: string) => void;
}

/** Returns the width of a field that holds `value`: its text, and the room that WebKit keeps for the caret. */
function widthOf(value: string): string {
  return `calc(${String(Math.max(value.length, 1))}ch + 2px)`;
}

/** Shows `value` in a block that can be entered, and calls `onCommit` when an edit is finished. */
export function TokenInput({
  value,
  kind,
  label,
  wrong = false,
  focusNow = false,
  accepts,
  onCommit,
}: TokenInputProps): React.JSX.Element {
  const inputRef = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (!focusNow) return;
    inputRef.current?.focus();
    inputRef.current?.select();
  }, [focusNow]);

  return (
    <label data-kind={kind} className={cx('dg-token-input', wrong && 'dg-wrong')}>
      <input
        // Remounting on a new value discards any unfinished edit.
        key={value}
        ref={inputRef}
        type="text"
        inputMode={kind === 'numeric' ? 'numeric' : 'text'}
        aria-label={label}
        defaultValue={value}
        spellCheck={false}
        style={{ width: widthOf(value) }}
        onInput={(event) => {
          // The input stays as wide as what it holds, and says so when that cannot be taken.
          const input = event.currentTarget;
          input.style.width = widthOf(input.value);
          input.setAttribute(
            'aria-invalid',
            String(accepts !== undefined && !accepts(input.value)),
          );
        }}
        onBlur={(event) => {
          const input = event.currentTarget;
          if (input.value === value) return;
          if (accepts !== undefined && !accepts(input.value)) {
            input.value = value;
            input.style.width = widthOf(value);
            input.setAttribute('aria-invalid', 'false');
            return;
          }
          onCommit(input.value);
        }}
        onKeyDown={(event) => {
          if (event.key === 'Escape') event.currentTarget.value = value;
          if (event.key === 'Enter' || event.key === 'Escape') event.currentTarget.blur();
        }}
      />
    </label>
  );
}
