/**
 * @file The items that a parameter holds one value for each of, such as the keys of a sort for its
 * `descending`, as the list of that parameter names them.
 */

import type { CallView } from '@dageist/host';

import { itemsOf } from './conditions';
import { expressionOf, namedArgumentOf, shapeOf } from './doc';

/** An item that a parameter holds a value for, as the list of that parameter shows it. */
export interface LabelledItem {
  /** What the item is called: its column, or else its index in the list it is drawn in. */
  readonly label: string;
  /**
   * Its index as the engine counts the items the document holds, which an edit of its value names.
   * An item that is not picked is counted and not shown, so this is not the index among those shown.
   */
  readonly index: number;
}

/**
 * Returns the items a parameter that follows the parameter `of` holds one value for each of: the
 * keys of a step or a method that sorts, each by the name of its column or else its index, those of
 * `more_by` after those of `by`, and the columns of `set_sorted`, which are the names of `column`
 * and then those of `more_columns`.
 */
export function keyLabels(call: CallView, of: string): readonly LabelledItem[] {
  const keys = namedArgumentOf(call, of);
  if (keys?.kind === 'columns') {
    const more = namedArgumentOf(call, 'more_columns');
    const items = more?.kind === 'list' ? more.items : [];
    return [keys, ...items]
      .flatMap((item) => (item.kind === 'columns' ? item.names : []))
      .map((label, index) => ({ label, index }));
  }
  const more = of === 'by' ? namedArgumentOf(call, 'more_by') : undefined;
  return [...itemsOf(keys), ...itemsOf(more)].flatMap((item, index) => {
    const expression = expressionOf(item);
    const shape = expression === null ? null : shapeOf(expression);
    if (shape === null || shape.kind === 'unset') return [];
    return [{ label: shape.kind === 'column' ? shape.name : `key ${String(index + 1)}`, index }];
  });
}
