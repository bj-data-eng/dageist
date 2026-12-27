/**
 * @file The parts a row of code is set from: the ground it stands on, the
 * flow its words run in, a method of an expression, a dtype, the cells of a
 * grid of parameters, a word that cannot be pressed, a setting chosen from a
 * short list and what shows that a thing is being dragged. Each is drawn in
 * the styles of `tokens.css`, so what holds a row writes no class name of its
 * own for any of them.
 */

import { useEffect, useState } from 'react';

import { arrange, useArranged } from './arrange';
import { cx } from './cx';
import type { Look, Tone } from './Token';

/** What the words of a row stand on, which the colours of the words are told against. */
export function Ground({
  code = false,
  className,
  children,
  ...rest
}: React.ComponentPropsWithRef<'div'> & {
  /** Whether what stands on it is written as code, in the face of code. */
  readonly code?: boolean;
}): React.JSX.Element {
  return (
    <div {...rest} className={cx('dg-ground', code && 'dg-code', className)}>
      {children}
    </div>
  );
}

/**
 * The line of code a row is written in. What it holds is arranged to the room it has, which is
 * measured to the end of the flow: a long chain has a line for each method, and a long list folds.
 */
export function Flow({ children }: { readonly children: React.ReactNode }): React.JSX.Element {
  const [flow, setFlow] = useState<HTMLDivElement | null>(null);
  useArranged(flow);
  // It is arranged again whenever it changes size.
  useEffect(() => {
    if (flow === null) return undefined;
    const watcher = new ResizeObserver(() => {
      arrange(flow);
    });
    watcher.observe(flow);
    return () => {
      watcher.disconnect();
    };
  }, [flow]);
  return (
    <div ref={setFlow} data-dg-flow className="dg-code">
      {children}
    </div>
  );
}

/**
 * A line of code, as {@link Flow} draws it, with `end` at the end of its row: beside it, or on a line
 * of its own where the code needs the room.
 */
export function Ended({
  end,
  children,
}: {
  readonly end: React.ReactNode;
  readonly children: React.ReactNode;
}): React.JSX.Element {
  return (
    <div className="dg-ended">
      <Flow>{children}</Flow>
      <div className="dg-end">{end}</div>
    </div>
  );
}

/**
 * The methods of an expression, each a {@link Method}. They stand on the line of what comes before
 * them where all of them fit on it, and each on a line of its own where they do not.
 */
export function Chain({ children }: { readonly children: React.ReactNode }): React.JSX.Element {
  const [chain, setChain] = useState<HTMLSpanElement | null>(null);
  useArranged(chain);
  return (
    <span ref={setChain} className="dg-chain">
      {/* The mark stays on the line that what comes before the chain ends on. */}
      <i aria-hidden="true" className="dg-chain-start" />
      {children}
    </span>
  );
}

/** One method of an expression: the caret before a method and the method with what it takes. */
export function Method({
  ref,
  children,
}: {
  readonly ref?: React.Ref<HTMLSpanElement>;
  readonly children: React.ReactNode;
}): React.JSX.Element {
  return (
    <span ref={ref} className="dg-link">
      {children}
    </span>
  );
}

/**
 * What says what a value is, such as the name of an argument or a key with its colon, and the value.
 * The two go to the next line together. A value that is wider than the line wraps beside what says
 * what it is, and stands under it where a word of the value has no room there.
 */
export function Paired({
  lead,
  children,
}: {
  readonly lead: React.ReactNode;
  readonly children: React.ReactNode;
}): React.JSX.Element {
  return (
    <span className="dg-paired">
      <span className="dg-lead">{lead}</span>
      <span>{children}</span>
    </span>
  );
}

/**
 * A new name with its equals sign, and what it holds. The name goes to the next line with what it
 * holds where a line would part them.
 */
export function Assigned({
  name,
  children,
}: {
  readonly name: React.ReactNode;
  readonly children: React.ReactNode;
}): React.JSX.Element {
  return (
    <span className="dg-assigned">
      <span className="dg-name">{name}</span>
      {children}
    </span>
  );
}

/** The dtype of what a step reports, in the quiet face of a type. */
export function Dtype({ children }: { readonly children: React.ReactNode }): React.JSX.Element {
  return <span className="dg-dtype">{children}</span>;
}

/** Holds the parameters of a method as a grid of names and the values that follow them. */
export function ParameterGrid({
  children,
}: {
  readonly children: React.ReactNode;
}): React.JSX.Element {
  return <span className="dg-parts">{children}</span>;
}

/** The cell of a grid of parameters that holds a name, or nothing where a row has none. */
export function ParameterName({
  children,
}: {
  readonly children?: React.ReactNode;
}): React.JSX.Element {
  return <span className="dg-part-name">{children}</span>;
}

/** The cell of a grid of parameters that holds what follows a name. */
export function ArgumentCell({
  children,
}: {
  readonly children: React.ReactNode;
}): React.JSX.Element {
  return <span className="dg-part-value">{children}</span>;
}

/** A word written as a block that is not pressed, because what it says is fixed. */
export function FixedWord({
  tone,
  look,
  title,
  children,
}: {
  readonly tone: Tone;
  readonly look: Look;
  /** A note on the word, shown when it is pointed at. */
  readonly title?: string;
  readonly children: React.ReactNode;
}): React.JSX.Element {
  return (
    <span data-tone={tone} data-look={look} title={title} className="dg-token dg-fixed">
      {children}
    </span>
  );
}

/** A setting chosen from a short list, drawn inside the list of a parameter. */
export function GivenSelect(props: React.ComponentPropsWithRef<'select'>): React.JSX.Element {
  return <select {...props} className="dg-given" />;
}

/**
 * Holds what can be dragged, and shows that it is being dragged.
 */
export function Dragged({
  ref,
  dragged,
  block = false,
  children,
}: {
  /** Receives the element, which the drag is attached to. */
  readonly ref?: (element: HTMLElement | null) => void;
  /** Whether it is being dragged to another index. */
  readonly dragged: boolean;
  /** Whether it stands in a line of its own and not among words. */
  readonly block?: boolean;
  readonly children: React.ReactNode;
}): React.JSX.Element {
  const className = cx(dragged && 'dg-dragged');
  return block ? (
    <div ref={ref} className={className}>
      {children}
    </div>
  ) : (
    <span ref={ref} className={className}>
      {children}
    </span>
  );
}

/** How a thing that can be dragged is held: by its first word, or by the button of a row of a list. */
export const GRIP = {
  firstWord: '.dg-token',
  rowButton: '.dg-offer-pick',
} as const;
