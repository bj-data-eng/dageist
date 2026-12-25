/**
 * @file The items that a parameter holds one value for each of, such as the keys of a sort for its
 * `descending`, as the list of that parameter names them.
 */

import type { CallView } from '@dageist/host';

import { expressionOf, namedArgumentOf, shapeOf } from './doc';

/**
 * Returns the items a parameter that follows the parameter `of` holds one value for each of: the
 * keys of a sort that are given, each by the name of its column or else its index in the list, and
 * the columns of `set_sorted`, which are the names of `column` and then those of `more_columns`.
 */
export function keyLabels(call: CallView, of: string): readonly string[] {
  const keys = namedArgumentOf(call, of);
  if (keys?.kind === 'columns') {
    const more = namedArgumentOf(call, 'more_columns');
    const items = more?.kind === 'list' ? more.items : [];
    return [keys, ...items].flatMap((item) => (item.kind === 'columns' ? item.names : []));
  }
  if (keys?.kind !== 'list') return [];
  return keys.items.flatMap((item, index) => {
    const expression = expressionOf(item);
    const shape = expression === null ? null : shapeOf(expression);
    if (shape === null || shape.kind === 'unset') return [];
    return [shape.kind === 'column' ? shape.name : `key ${String(index + 1)}`];
  });
}
