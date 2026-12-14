import { describe, expect, it } from 'vitest';

import type { CatalogueView } from '@dageist/host';
import { decodeCatalogue } from '@dageist/host';

import catalogueFixture from '../../host/fixtures/catalogue.json';
import { catalogueOf } from './catalogueOf';

const view: CatalogueView = decodeCatalogue(catalogueFixture);

/** A host that answers only the catalogue, from `answers` in turn, and counts the questions. */
function hostAnswering(answers: ReadonlyArray<CatalogueView | Error>): {
  host: { readonly operationCatalogue: () => Promise<CatalogueView> };
  asked: () => number;
} {
  let count = 0;
  const host = {
    operationCatalogue: async () => {
      const answer = answers[Math.min(count, answers.length - 1)];
      count += 1;
      if (answer === undefined) throw new Error('no answer scripted');
      if (answer instanceof Error) throw answer;
      return answer;
    },
  };
  return { host, asked: () => count };
}

describe('the catalogue asked of a host', () => {
  it('is asked once however many times it is wanted', async () => {
    const { host, asked } = hostAnswering([view]);
    const first = await catalogueOf(host);
    const second = await catalogueOf(host);
    const together = await Promise.all([catalogueOf(host), catalogueOf(host)]);
    expect(asked()).toBe(1);
    expect(second).toBe(first);
    expect(together[0]).toBe(first);
  });

  it('is asked of each host, the one that never asked included', async () => {
    const one = hostAnswering([view]);
    const other = hostAnswering([view]);
    await catalogueOf(one.host);
    await catalogueOf(other.host);
    expect(one.asked()).toBe(1);
    expect(other.asked()).toBe(1);
  });

  it('is asked again after a failure, which is not kept', async () => {
    const { host, asked } = hostAnswering([new Error('not there yet'), view]);
    await expect(catalogueOf(host)).rejects.toThrow('not there yet');
    const catalogue = await catalogueOf(host);
    expect(asked()).toBe(2);
    expect(catalogue.entries.size).toBeGreaterThan(0);
  });
});
