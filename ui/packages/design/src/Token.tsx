/**
 * @file The word: a button written as nothing but its letters, in the colour
 * of what it names. Everything that can be changed in a line of "code" is
 * one, so a column, a method, a value and a comparison are told apart by
 * colour, as in a code editor, and not by a box. A word that is pointed at
 * takes a faint flat fill and nothing else. The quiet things that stand
 * between words are here too: a word that names a parameter, a caret and an
 * equals sign.
 */

import { useState } from 'react';

import { useArranged } from './arrange';
import { cx } from './cx';

/** What a block names, which decides its colour. */
export type Tone =
  | 'column'
  | 'function'
  /** A root function of an expression, which is written in a colour of its own. */
  | 'call'
  | 'value'
  | 'compare'
  | 'input'
  | 'table'
  | 'ink'
  | 'verb'
  | 'add';

/**
 * How a block is written: plainly, as a verb, as a comparison, as a string
 * between drawn quotation marks, as no value yet, or as three dots.
 */
export type Look = 'plain' | 'verb' | 'compare' | 'quoted' | 'none' | 'dots';

/** What a block shows and reports. */
export interface TokenProps {
  readonly label: string;
  readonly tone: Tone;
  readonly look: Look;
  /** What the block is, for assistive technology, when its label alone does not say. */
  readonly describedAs?: string;
  /** Whether what the block holds cannot be worked out. */
  readonly wrong?: boolean;
  /** Whether the block is a faint word that waits where the next thing goes. */
  readonly waits?: boolean;
  /** Whether the list the block opens is open, for a block that opens one. */
  readonly expanded?: boolean;
  /** Receives the button, for a caller that places something against it or drags by it. */
  readonly buttonRef?: (element: HTMLButtonElement | null) => void;
  readonly onPress: (button: HTMLButtonElement) => void;
}

/** Shows `label` as a word that can be pressed. */
export function Token({
  label,
  tone,
  look,
  describedAs,
  wrong = false,
  waits = false,
  expanded,
  buttonRef,
  onPress,
}: TokenProps): React.JSX.Element {
  return (
    <button
      ref={buttonRef}
      type="button"
      data-tone={tone}
      data-look={look}
      aria-label={describedAs}
      aria-expanded={expanded}
      className={cx('dg-token', wrong && 'dg-wrong', waits && 'dg-waits')}
      onClick={(event) => {
        onPress(event.currentTarget);
      }}
    >
      {label}
    </button>
  );
}

/**
 * A quiet word that names the parameter after it, as `by` does after Sort
 * table. It is not pressed.
 */
export function Word({
  children,
  title,
}: {
  readonly children: string;
  /** A note on the word, shown when it is pointed at. */
  readonly title?: string;
}): React.JSX.Element {
  return (
    <i className="dg-quiet" title={title}>
      {children}
    </i>
  );
}

/** The caret between one part of an expression and the next. */
export function Seam(): React.JSX.Element {
  return (
    <i aria-hidden="true" className="dg-quiet">
      ›
    </i>
  );
}

/** The comma between two things, which stands directly after the first. */
export function Comma(): React.JSX.Element {
  return <i className="dg-quiet dg-tight">,</i>;
}

/** The colon between a key and its value, which stands directly after the key. */
export function Colon(): React.JSX.Element {
  return <i className="dg-quiet dg-tight">:</i>;
}

/** The name of an argument and its equals sign, which stand directly before the value. */
export function ArgumentName({ children }: { readonly children: string }): React.JSX.Element {
  return <i className="dg-quiet dg-argument">{`${children}=`}</i>;
}

/** The brackets that things stand in: square ones for a list, curly ones for a dictionary, round ones for a call and for an expression inside another. */
export type BracketKind = 'list' | 'dictionary' | 'call' | 'group';

const BRACKETS = {
  list: ['[', ']'],
  dictionary: ['{', '}'],
  call: ['(', ')'],
  group: ['(', ')'],
} as const satisfies Readonly<Record<BracketKind, readonly [string, string]>>;

/** The bracket before the things. That of a call stands directly after its name. */
export function OpenBracket({ kind }: { readonly kind: BracketKind }): React.JSX.Element {
  return (
    <i className={cx('dg-quiet dg-open', kind === 'call' && 'dg-call')}>{BRACKETS[kind][0]}</i>
  );
}

/** The bracket after the things. It stays with the last word before it where a line has room for both. */
export function CloseBracket({ kind }: { readonly kind: BracketKind }): React.JSX.Element {
  const [bracket, setBracket] = useState<HTMLElement | null>(null);
  // The word before it can be another after a drawing.
  useArranged(bracket);
  return (
    <i ref={setBracket} className="dg-quiet dg-close">
      {BRACKETS[kind][1]}
    </i>
  );
}

/**
 * Round brackets with what stands in them: what a function is given, directly after its name, or an
 * expression inside another. They stand on the line where it has room for all of them. Where it has
 * not, or where `onLines` says so, what is in them is set in on lines of its own and the closing
 * bracket stands below, as code is.
 */
export function Enclosed({
  kind,
  onLines = false,
  bare = false,
  children,
}: {
  readonly kind: 'call' | 'group';
  /** Whether what is in them has lines of its own whatever room there is. */
  readonly onLines?: boolean;
  /** Whether there are no brackets now, for a thing that can come to stand in them. */
  readonly bare?: boolean;
  readonly children: React.ReactNode;
}): React.JSX.Element {
  return (
    <>
      {!bare && <OpenBracket kind={kind} />}
      <span data-dg-on-lines={onLines ? '' : undefined} className={cx(!bare && 'dg-enclosed')}>
        {children}
      </span>
      {!bare && <CloseBracket kind={kind} />}
    </>
  );
}

/**
 * What is said of a thing beside it on its line, in the face of text: a note, or what is wrong. It
 * keeps the room after it that a word does, which a closing bracket is tucked into.
 */
export function Remark({
  children,
  wrong = false,
}: {
  readonly children: React.ReactNode;
  readonly wrong?: boolean;
}): React.JSX.Element {
  return (
    <span className={cx('dg-remark pr-1.5 font-sans text-xs', wrong ? 'text-wrong' : 'text-muted')}>
      {children}
    </span>
  );
}

/** The equals sign between the name a step makes and what it holds. */
export function Equals(): React.JSX.Element {
  return <i className="dg-quiet">=</i>;
}
