import { afterEach, describe, expect, it, vi } from 'vitest';

import { BRIDGE_START_COMMAND, BridgeUnavailableError, bridgeHost } from './bridge';
import fitsFixture from '../fixtures/fits-argument.json';
import memoryFixture from '../fixtures/memory.json';
import nodeFixture from '../fixtures/node-inputs.json';
import offersFixture from '../fixtures/offers-value.json';
import optionsFixture from '../fixtures/options.json';
import literalFixture from '../fixtures/literal-expression.json';
import documentFixture from '../fixtures/node-document.json';
import editedFixture from '../fixtures/edit-edited.json';
import stepEntriesFixture from '../fixtures/step-entries.json';
import rowsFixture from '../fixtures/step-rows.json';
import blockFixture from '../fixtures/table-block-working-window.json';
import workingWindowFixture from '../fixtures/table-working-window.json';
import wrapsFixture from '../fixtures/wraps-value.json';
import { readBlockFixture } from '../test-support/block-fixture';
import { withProperty } from '../test-support/tamper';

/** What the page sent to `fetch`: where, and with what. */
interface Sent {
  readonly path: string;
  readonly method: string | undefined;
  readonly contentType: string | null;
  readonly body: unknown;
}

const sent: Sent[] = [];

/** Makes `fetch` answer with `answer`, and records what it was asked. */
function bridgeAnswers(answer: () => Response | Promise<Response>): void {
  sent.length = 0;
  vi.stubGlobal(
    'fetch',
    vi.fn((input: RequestInfo | URL, init?: RequestInit) => {
      sent.push({
        path: input instanceof Request ? input.url : String(input),
        method: init?.method,
        contentType: new Headers(init?.headers).get('content-type'),
        body: typeof init?.body === 'string' ? (JSON.parse(init.body) as unknown) : init?.body,
      });
      return Promise.resolve(answer());
    }),
  );
}

function jsonResponse(value: unknown, status = 200): Response {
  return new Response(JSON.stringify(value), {
    status,
    headers: { 'Content-Type': 'application/json' },
  });
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('the retry of the engine through the bridge', () => {
  it('posts retry_engine with no arguments and resolves when the engine answers null', async () => {
    bridgeAnswers(() => jsonResponse(null));

    await expect(bridgeHost().retryEngine()).resolves.toBeUndefined();

    expect(sent).toEqual([
      {
        path: '/bridge/retry_engine',
        method: 'POST',
        contentType: 'application/json',
        body: {},
      },
    ]);
  });

  it('refuses an answer that is not the null of a ready engine', async () => {
    bridgeAnswers(() => jsonResponse({ ready: true }));

    await expect(bridgeHost().retryEngine()).rejects.toThrow('retry_engine: $: must be null');
  });

  it.each(['engineStopped', 'engineOutOfMemory', 'engineUnavailable', 'enginePanicked'] as const)(
    'rejects with the kind %s when the engine could not be started',
    async (kind) => {
      bridgeAnswers(() => jsonResponse({ kind, message: 'engine restart failed: no worker' }, 422));

      await expect(bridgeHost().retryEngine()).rejects.toMatchObject({
        kind,
        message: 'retry_engine: engine restart failed: no worker',
      });
    },
  );
});

describe('the reading of the memory through the bridge', () => {
  it('posts engine_memory with no arguments and decodes what the host wrote', async () => {
    bridgeAnswers(() => jsonResponse(memoryFixture.stopped));

    await expect(bridgeHost().engineMemory()).resolves.toEqual({
      machine: { used: '9.5 GB', total: '16.0 GB', percent: 59 },
      engine: null,
    });

    expect(sent).toEqual([
      {
        path: '/bridge/engine_memory',
        method: 'POST',
        contentType: 'application/json',
        body: {},
      },
    ]);
  });

  it('refuses an answer that is not a reading of the memory', async () => {
    bridgeAnswers(() => jsonResponse({ machine: null, engine: null }));

    await expect(bridgeHost().engineMemory()).rejects.toThrow('engine_memory: $.machine: must be');
  });
});

describe('the host that calls the bridge', () => {
  it('posts the arguments of a command as JSON to its path and decodes the answer', async () => {
    bridgeAnswers(() => jsonResponse(documentFixture));

    const state = await bridgeHost().nodeDocument('00000000-0000-7000-8000-000000000006');

    expect(state.revision).toBe(1);
    expect(sent).toEqual([
      {
        path: '/bridge/node_document',
        method: 'POST',
        contentType: 'application/json',
        body: { node: '00000000-0000-7000-8000-000000000006' },
      },
    ]);
  });

  it('sends an empty object for a command that takes no arguments', async () => {
    bridgeAnswers(() => jsonResponse(nodeFixture));

    const node = await bridgeHost().nodeInputs('00000000-0000-7000-8000-000000000006');

    expect(node.source?.name).toBe('documents');
    expect(sent[0]).toMatchObject({ path: '/bridge/node_inputs', body: {} });
  });

  it('names the arguments of the offers commands as the host does', async () => {
    const insertionPoint = {
      contextPositions: [{ kind: 'outer', name: 'select' }],
      after: { kind: 'value', dtype: 'Datetime(us)', resultLength: 'frameLength' },
      scalarAtSchemaResolution: false,
    } as const;
    bridgeAnswers(() => jsonResponse(offersFixture));
    const offers = await bridgeHost().offersAt(insertionPoint);
    bridgeAnswers(() => jsonResponse(fitsFixture));
    const request = {
      rootContextPositions: null,
      argument: { entry: 'Expr.dt.offset_by', parameter: 'by', insertionPoint },
      candidates: [{ kind: 'column', dtype: 'String' }],
    } as const;
    const fits = await bridgeHost().candidateFits(request);
    const fitsSent = [...sent];
    bridgeAnswers(() => jsonResponse(optionsFixture));
    const chosen = [{ parameter: 'how', word: 'cross' }];
    const found = await bridgeHost().optionOffers('LazyFrame.join', chosen);

    expect(offers.entries).toHaveLength(466);
    expect(fits.fits).toHaveLength(3);
    expect(found.options.length).toBeGreaterThan(0);
    expect(fitsSent[0]).toMatchObject({
      path: '/bridge/candidate_fits',
      body: request,
    });
    expect(sent[0]).toMatchObject({
      path: '/bridge/option_offers',
      body: { entry: 'LazyFrame.join', chosen },
    });
  });

  it('sends the context position of the expression so far to ask which functions may hold it', async () => {
    bridgeAnswers(() => jsonResponse(wrapsFixture));
    const insertionPoint = {
      contextPositions: [{ kind: 'outer', name: 'select' }],
      after: { kind: 'value', dtype: 'Int64', resultLength: 'frameLength' },
      scalarAtSchemaResolution: false,
    } as const;

    const wraps = await bridgeHost().wrapsAt(insertionPoint);

    expect(wraps.entries.map((entry) => entry.entry)).toContain('polars.coalesce');
    expect(sent[0]).toMatchObject({ path: '/bridge/wraps_at', body: insertionPoint });
  });

  it('sends the columns and the tables a new step is added on, and decodes the entries of the steps that can be added', async () => {
    bridgeAnswers(() => jsonResponse(stepEntriesFixture));
    const request = { columns: ['document_id', 'owner'], tables: ['step_names'] };

    const found = await bridgeHost().stepEntries(request);

    expect(found.entries.map((entry) => entry.entry)).toContain('LazyFrame.join');
    expect(sent[0]).toMatchObject({ path: '/bridge/step_entries', body: request });
  });

  it('sends an entered string with the literal target it is entered for and the slot it stands in', async () => {
    bridgeAnswers(() => jsonResponse(literalFixture));
    const request = {
      text: '1.5',
      target: { kind: 'expression' },
      rootContextPositions: null,
      argument: {
        entry: 'Expr.dt.offset_by',
        parameter: 'by',
        insertionPoint: {
          contextPositions: [{ kind: 'outer', name: 'select' }],
          after: { kind: 'value', dtype: 'Datetime(us)', resultLength: 'frameLength' },
          scalarAtSchemaResolution: false,
        },
      },
    } as const;

    const read = await bridgeHost().readLiteral(request);

    expect(read.readings).toHaveLength(2);
    expect(sent[0]).toMatchObject({ path: '/bridge/read_literal', body: request });
  });

  it('sends the context position of the offers as the named context positions and what the expression has', async () => {
    bridgeAnswers(() => jsonResponse(offersFixture));
    const insertionPoint = {
      contextPositions: [{ kind: 'outer', name: 'select' }],
      after: { kind: 'root' },
      scalarAtSchemaResolution: false,
    } as const;
    await bridgeHost().offersAt(insertionPoint);

    expect(sent[0]).toMatchObject({ path: '/bridge/offers_at', body: insertionPoint });
  });

  it('names the arguments of the rows and the sample commands as the host does', async () => {
    bridgeAnswers(() => jsonResponse(rowsFixture));
    await bridgeHost().rowsAfterStep('00000000-0000-7000-8000-000000000006', 1, 'days_open', 7);
    bridgeAnswers(() => jsonResponse(workingWindowFixture));
    const table = await bridgeHost().openSampleWorkingWindow(10);

    expect(table).toEqual(workingWindowFixture);
    expect(sent[0]).toMatchObject({
      path: '/bridge/open_sample_working_window',
      body: { keys: 10 },
    });
  });

  it('posts its edits as one list with the revision they were made against and decodes what they came to', async () => {
    bridgeAnswers(() => jsonResponse(editedFixture));

    const answer = await bridgeHost().editDocument('00000000-0000-7000-8000-000000000006', 1, [
      { kind: 'removeStep', step: { stepIndex: 0, stepId: 'sort', path: [] } },
    ]);

    expect(answer.status).toBe('edited');
    expect(sent[0]).toMatchObject({
      path: '/bridge/edit_document',
      body: {
        revision: 1,
        edits: [{ kind: 'removeStep', step: { stepIndex: 0, stepId: 'sort', path: [] } }],
      },
    });
  });

  it('asks for a block with the rows and the columns and decodes the frame it is answered with', async () => {
    const { request, frame } = readBlockFixture(blockFixture);
    bridgeAnswers(
      () => new Response(frame, { headers: { 'Content-Type': 'application/vnd.dageist.block' } }),
    );

    const block = await bridgeHost().fetchTableBlock(request);

    expect(block.numbers).toEqual(['4', '5', '6', '7', '8', '9', '10']);
    expect(block.report).toBe('7 rows × 5 columns · 1.6 KB · built in 850 µs');
    expect(block.columns).toHaveLength(5);
    expect(sent[0]).toMatchObject({
      path: '/bridge/table_block',
      body: { offset: 3, length: 7, columns: request.columns },
    });
  });

  it('refuses a block that is not a frame, with its path', async () => {
    bridgeAnswers(() => new Response(new Uint8Array([0xff, 0xff, 0xff, 0xff])));

    await expect(
      bridgeHost().fetchTableBlock({ offset: 0, length: 3, columns: ['document_id'] }),
    ).rejects.toThrow(/table_block: \$: has a header of 4294967295 bytes/u);
  });

  it('rejects with the message a failed command sent, under its name', async () => {
    bridgeAnswers(() =>
      jsonResponse({ kind: 'limit', message: 'a preview holds at most 1000 rows' }, 422),
    );

    await expect(
      bridgeHost().rowsAfterStep('00000000-0000-7000-8000-000000000006', 1, 'a', 5000),
    ).rejects.toThrow('rows_after_step: a preview holds at most 1000 rows');
  });

  it('refuses an answer of a shape the contract lacks, with its path', async () => {
    bridgeAnswers(() => jsonResponse(withProperty(nodeFixture, [], 'unexpected', 1)));

    await expect(bridgeHost().nodeInputs('00000000-0000-7000-8000-000000000006')).rejects.toThrow(
      /node_inputs: \$/u,
    );
  });

  it('refuses an answer that is not JSON', async () => {
    bridgeAnswers(() => new Response('<html></html>', { status: 200 }));

    await expect(bridgeHost().nodeInputs('00000000-0000-7000-8000-000000000006')).rejects.toThrow(
      'node_inputs: the response is not JSON',
    );
  });

  it('says how to start the bridge when nothing can be reached', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(() => Promise.reject(new TypeError('Failed to fetch'))),
    );

    const failure = await bridgeHost()
      .coreIdentity()
      .then(
        () => null,
        (error: unknown) => error,
      );

    expect(failure).toBeInstanceOf(BridgeUnavailableError);
    expect(String(failure instanceof Error ? failure.message : failure)).toContain(
      BRIDGE_START_COMMAND,
    );
  });

  it('says how to start the bridge when the development server cannot forward to it', async () => {
    // The development server answers a refused connection to the bridge with plain text.
    bridgeAnswers(
      () => new Response('', { status: 500, headers: { 'Content-Type': 'text/plain' } }),
    );

    await expect(bridgeHost().operationCatalogue()).rejects.toBeInstanceOf(BridgeUnavailableError);
  });
});
