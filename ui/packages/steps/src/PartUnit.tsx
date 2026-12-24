/**
 * @file The unit a part of a step with side actions is drawn in: its words, and the side actions
 * that the list of the word that names it ends with. A component says which part it draws and makes
 * the actions, and the table in `model/parts.ts` says which it must make. A word that names what a
 * part holds also says where the part stands, and its list ends with the actions of both. This is
 * the only file that gives the design package's `SyntaxUnit` its actions.
 */

import type { SideAction } from '@dageist/design';
import { SyntaxUnit } from '@dageist/design';

import type {
  FormPart,
  Part,
  PlacePart,
  SideActionName,
  SideActionsOf,
  WholePart,
} from './model/parts';
import { SIDE_ACTIONS, isOffered } from './model/parts';

/** One of the parts `Of` and its side actions: exactly those that its row in the table offers. */
type ActionsOf<Of extends Part> = {
  readonly [Name in Of]: {
    readonly part: Name;
    readonly made: SideActionsOf<Name, SideAction>;
  };
}[Of];

/** Where a part stands, and the actions it has there. */
export type PlaceActions = ActionsOf<PlacePart>;

/**
 * The parts one word names: one that says both what it holds and where it stands, or what it holds
 * and then each place it stands in, or a place alone, for a word whose own list says the rest.
 */
type NamedParts =
  | readonly [ActionsOf<WholePart>]
  | readonly [ActionsOf<FormPart>, PlaceActions, ...PlaceActions[]]
  | readonly [PlaceActions];

/** What a component makes of a side action: one thing to press, one for each move, or none now. */
type Made = Readonly<Partial<Record<SideActionName, SideAction | readonly SideAction[] | null>>>;

/**
 * Returns the side actions of `parts` in the order a list ends with them. An object can hold more
 * than its type says, so an action that the table does not offer is left out here as well.
 */
function inOrder(parts: NamedParts): readonly SideAction[] {
  const named: ReadonlyArray<ActionsOf<Part>> = parts;
  return SIDE_ACTIONS.flatMap((name) =>
    named.flatMap(({ part, made }) => {
      const all: Made = made;
      return isOffered(part, name) ? (all[name] ?? []) : [];
    }),
  );
}

interface PartUnitProps {
  readonly parts: NamedParts;
  /** Whether the part is being dragged to another index. */
  readonly dragged?: boolean;
  readonly children: React.ReactNode;
}

/** Holds `children` as the words of one part. */
export function PartUnit({ parts, dragged = false, children }: PartUnitProps): React.JSX.Element {
  return (
    <SyntaxUnit actions={inOrder(parts)} dragged={dragged}>
      {children}
    </SyntaxUnit>
  );
}
