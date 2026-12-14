/**
 * @file The operation catalogue, asked of a host once. The catalogue is what the engine can do, which
 * never changes while the host runs, so every fetch the editor makes after the first, as for each
 * change of the graph, is the answer it already has. The cache holds nothing else and is the host's:
 * a host that is gone takes it along. A request that failed is not kept, so the next asks again.
 */

import type { Host } from '@dageist/host';

import type { Catalogue } from './model/catalogue';
import { indexCatalogue } from './model/catalogue';

/** What the catalogue is asked of. */
type CatalogueHost = Pick<Host, 'operationCatalogue'>;

const asked = new WeakMap<CatalogueHost, Promise<Catalogue>>();

/** Returns the catalogue of `host`, asking it the first time only. */
export function catalogueOf(host: CatalogueHost): Promise<Catalogue> {
  const had = asked.get(host);
  if (had !== undefined) return had;
  const fetching = host.operationCatalogue().then(indexCatalogue);
  asked.set(host, fetching);
  fetching.catch(() => {
    if (asked.get(host) === fetching) asked.delete(host);
  });
  return fetching;
}
