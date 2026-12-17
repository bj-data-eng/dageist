/**
 * @file The parts a row of code is set from: the ground it stands on, the
 * flow its words run in, a method of an expression, a dtype, the cells of a
 * grid of parameters, a word that cannot be pressed, a setting chosen from a
 * short list and what shows that a thing is being dragged. Each is drawn in
 * the styles of `tokens.css`, so what holds a row writes no class name of its
 * own for any of them.
 */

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
 * The line of code a row is written in. A list on it is folded to the room it
 * has, which is measured from the end of the flow.
 */
export function Flow({ children }: { readonly children: React.ReactNode }): React.JSX.Element {
  return (
    <div data-dg-flow className="dg-code">
      {children}
    </div>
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
  children,
}: {
  readonly tone: Tone;
  readonly look: Look;
  readonly children: React.ReactNode;
}): React.JSX.Element {
  return (
    <span data-tone={tone} data-look={look} className="dg-token dg-fixed">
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
