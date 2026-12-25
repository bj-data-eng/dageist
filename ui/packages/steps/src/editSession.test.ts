import { describe, expect, it } from 'vitest';

import type { DocumentStateView, EditAnswerView, EditRequest } from '@dageist/host';
import { decodeDocumentState, HostError } from '@dageist/host';

import documentFixture from '../../host/fixtures/node-document.json';
import { deferred } from '../test-support/deferred';
import type { SessionListener, SessionPort } from './editSession';
import { createSession } from './editSession';
import type { FailureView } from './model/failure';

const base = decodeDocumentState(documentFixture);

/** The fixture's document, said to be at `revision`. */
function at(revision: number): DocumentStateView {
  return { ...base, revision };
}

/** An answer that says the edit was made and the document is now at `revision`. */
function edited(revision: number): EditAnswerView {
  return { status: 'edited', ...at(revision) };
}

const REMOVE: EditRequest = {
  kind: 'removeStep',
  step: { stepIndex: 0, stepId: 'sort', path: [] },
};
const RENAME: EditRequest = {
  kind: 'setArgument',
  location: {
    stepIndex: 0,
    stepId: 'nested',
    path: [
      { kind: 'parameter', name: 'named_exprs' },
      { kind: 'key', index: 0 },
    ],
  },
  value: { kind: 'columns', names: ['total'] },
};
const MOVE: EditRequest = {
  kind: 'moveStep',
  step: { stepIndex: 1, stepId: 'step_index', path: [] },
  to: 0,
};

/** What a session told its window, and what it asked the host. */
interface Seen {
  readonly held: number[];
  readonly notices: string[];
  readonly failures: Array<FailureView | null>;
  restarts: number;
  readonly broadcast: number[];
  readonly asked: Array<{ revision: number; kinds: string[] }>;
  loads: number;
}

/** A session over a host that answers `answers` to each edit in turn and `loaded` to each load. */
function sessionOver(
  answers: ReadonlyArray<EditAnswerView | Error | Promise<EditAnswerView>>,
  loaded: ReadonlyArray<DocumentStateView | Promise<DocumentStateView>> = [at(1)],
  restarted: ReadonlyArray<FailureView | null> = [null],
) {
  const record: Seen = {
    held: [],
    notices: [],
    failures: [],
    restarts: 0,
    broadcast: [],
    asked: [],
    loads: 0,
  };
  let nextAnswer = 0;
  const port: SessionPort = {
    load: async () => {
      const answer = loaded[Math.min(record.loads, loaded.length - 1)];
      record.loads += 1;
      if (answer === undefined) throw new Error('no load scripted');
      return answer;
    },
    restart: async () => {
      const answer = restarted[Math.min(record.restarts, restarted.length - 1)];
      record.restarts += 1;
      if (answer === undefined) throw new Error('no restart scripted');
      return answer;
    },
    edit: async (revision, edits) => {
      record.asked.push({ revision, kinds: edits.map((edit) => edit.kind) });
      const answer = answers[nextAnswer];
      nextAnswer += 1;
      if (answer === undefined) throw new Error('no answer scripted');
      if (answer instanceof Error) throw answer;
      return answer;
    },
  };
  const listener: SessionListener = {
    held: (state) => {
      record.held.push(state.revision);
    },
    failure: (failure) => {
      record.failures.push(failure);
    },
    notice: (words) => {
      record.notices.push(words);
    },
    edited: (revision) => {
      record.broadcast.push(revision);
    },
  };
  return { session: createSession(port, listener), record };
}

describe('an action made on the document a window drew', () => {
  it('is made against the revision it was drawn at, not the newest one the window holds', async () => {
    const { session, record } = sessionOver([edited(3)], [at(2)]);
    await session.load();

    const sent = await session.act(1, [REMOVE]);

    // The window holds revision 2 but the person acted on what was drawn at 1.
    expect(record.asked).toEqual([{ revision: 1, kinds: ['removeStep'] }]);
    expect(sent.status).toBe('edited');
  });

  it('is sent as stale when the host has moved on, and the document is asked for again', async () => {
    const stale = new HostError(
      'edit_document',
      'stale',
      'the document is at revision 2 now, not 1',
    );
    const { session, record } = sessionOver([stale], [at(2)]);

    const sent = await session.act(1, [REMOVE]);

    expect(sent).toEqual({ status: 'stale' });
    expect(record.loads).toBe(1);
    expect(record.held).toEqual([2]);
    expect(record.notices).toEqual([
      'The steps changed before the edit was made, so it was not made. Try again.',
    ]);
  });

  it('cannot be made before the document has been had', async () => {
    const { session, record } = sessionOver([]);

    const sent = await session.act(null, [REMOVE]);

    expect(sent).toEqual({ status: 'failed', reason: 'The steps are not loaded yet.' });
    expect(record.asked).toEqual([]);
  });

  it('are made one after another, each started when the one before has been answered', async () => {
    const first = deferred<EditAnswerView>();
    const { session, record } = sessionOver([first.promise, edited(3)]);

    const one = session.act(1, [REMOVE]);
    const two = session.act(2, [MOVE]);
    await Promise.resolve();
    // The second waits while the first is out.
    expect(record.asked).toEqual([{ revision: 1, kinds: ['removeStep'] }]);

    first.resolve(edited(2));
    await Promise.all([one, two]);

    expect(record.asked).toEqual([
      { revision: 1, kinds: ['removeStep'] },
      { revision: 2, kinds: ['moveStep'] },
    ]);
  });
});

describe('an action made on the document drawn before a rename', () => {
  it('is made on the document the rename gave, however it was queued', async () => {
    const { session, record } = sessionOver([edited(2), edited(3)]);

    // The press that ends the typing of a name sends both before either is answered.
    const sent = await Promise.all([session.rename(1, RENAME), session.act(1, [MOVE])]);

    expect(record.asked.map(({ revision }) => revision)).toEqual([1, 2]);
    expect(sent.map(({ status }) => status)).toEqual(['edited', 'edited']);
    expect(record.notices).toEqual([]);
  });

  it('is made on what several renames gave, from any of the documents between them', async () => {
    const { session, record } = sessionOver([edited(2), edited(3), edited(4)]);

    await session.rename(1, RENAME);
    await session.rename(1, RENAME);
    await session.act(2, [MOVE]);

    expect(record.asked.map(({ revision }) => revision)).toEqual([1, 2, 3]);
  });

  it('is made on what it was drawn at once an edit that is no rename has followed', async () => {
    const { session, record } = sessionOver([edited(2), edited(3), edited(4), edited(5)]);

    await session.rename(1, RENAME);
    await session.act(2, [MOVE]);
    await session.rename(3, RENAME);
    // A step has moved since 1, so the host is asked at 1 and can refuse the action.
    await session.act(1, [REMOVE]);

    expect(record.asked.map(({ revision }) => revision)).toEqual([1, 2, 3, 1]);
  });

  it('is made on what the rename gave where the report of the rename is of an older graph', async () => {
    const { session, record } = sessionOver([edited(2), edited(3)], [at(2)]);
    session.seeGraph(base.graphRevision + 1);

    // The document is asked for again, and it is still the one that the rename gave.
    await session.rename(1, RENAME);
    await session.act(1, [MOVE]);

    expect(record.loads).toBeGreaterThan(0);
    expect(record.asked.map(({ revision }) => revision)).toEqual([1, 2]);
  });

  it('is made on what it was drawn at once another document has been had', async () => {
    const { session, record } = sessionOver([edited(2), edited(3)], [at(7)]);

    await session.rename(1, RENAME);
    await session.load();
    await session.act(1, [REMOVE]);

    expect(record.asked.map(({ revision }) => revision)).toEqual([1, 1]);
  });

  it('is made on what it was drawn at where the rename was refused', async () => {
    const refused = new HostError('edit_document', 'stale', 'the document is at 2 now, not 1');
    const { session, record } = sessionOver([refused, refused], [at(2)]);

    await session.rename(1, RENAME);
    await session.act(1, [REMOVE]);

    expect(record.asked.map(({ revision }) => revision)).toEqual([1, 1]);
  });
});

describe('an answer made at an older graph revision than the window has seen', () => {
  const NEWER = { ...at(2), graphRevision: 5 };
  const OLDER: EditAnswerView = { status: 'edited', ...at(2), graphRevision: 4 };

  it('is not drawn: the window asks for the document again and draws that', async () => {
    const { session, record } = sessionOver([OLDER], [at(1), NEWER]);
    await session.load();
    session.seeGraph(5);
    const sent = await session.act(1, [REMOVE]);
    expect(sent.status).toBe('edited');
    expect(record.held).toEqual([1, 2]);
    expect(record.loads).toBe(2);
    expect(record.broadcast).toEqual([2]);
  });

  it('is not drawn after a report made at a newer graph revision was', async () => {
    const { session, record } = sessionOver([OLDER], [{ ...at(1), graphRevision: 5 }, NEWER]);
    await session.load();
    await session.act(1, [REMOVE]);
    expect(record.loads).toBe(2);
    expect(record.held).toEqual([1, 2]);
  });

  it('is drawn when it was made at the revision seen or a newer one', async () => {
    const { session, record } = sessionOver(
      [
        { status: 'edited', ...NEWER },
        { status: 'edited', ...at(3), graphRevision: 6 },
      ],
      [at(1)],
    );
    await session.load();
    session.seeGraph(5);
    await session.act(1, [REMOVE]);
    await session.act(2, [REMOVE]);
    expect(record.loads).toBe(1);
    expect(record.held).toEqual([1, 2, 3]);
  });
});

describe('an action that is several edits', () => {
  it('is sent as one request that the host makes whole', async () => {
    const { session, record } = sessionOver([edited(2)]);

    const sent = await session.act(1, [REMOVE, MOVE]);

    expect(record.asked).toEqual([{ revision: 1, kinds: ['removeStep', 'moveStep'] }]);
    expect(sent.status === 'edited' && sent.state.revision).toBe(2);
    expect(record.held).toEqual([2]);
    expect(record.broadcast).toEqual([2]);
  });

  it('is refused whole where the engine refuses one of its edits, and says which and why', async () => {
    const refused: EditAnswerView = {
      status: 'refused',
      revision: 1,
      index: 1,
      location: { stepIndex: 0, stepId: 'sort', path: [] },
      problem: { kind: 'absent' },
      message: 'nothing is there',
    };
    const { session, record } = sessionOver([refused]);

    const sent = await session.act(1, [REMOVE, MOVE]);

    expect(record.asked).toHaveLength(1);
    expect(sent).toEqual({
      status: 'refused',
      index: 1,
      problem: { kind: 'absent' },
      message: 'nothing is there',
    });
    expect(record.notices).toEqual(['nothing is there']);
    expect(record.held).toEqual([]);
    expect(record.broadcast).toEqual([]);
  });

  it('does not tell the person of a refusal that only asks for a value', async () => {
    const needs: EditAnswerView = {
      status: 'refused',
      revision: 1,
      index: 0,
      location: { stepIndex: 0, stepId: 'sort', path: [] },
      problem: { kind: 'needsValue', parameter: 'descending' },
      message: 'descending needs a value',
    };
    const { session, record } = sessionOver([needs]);

    const sent = await session.act(1, [REMOVE]);

    expect(sent.status).toBe('refused');
    expect(record.notices).toEqual([]);
  });

  it('is stale as a whole where the host has moved on, and none of it is made', async () => {
    const stale = new HostError(
      'edit_document',
      'stale',
      'the document is at revision 4 now, not 1',
    );
    const { session, record } = sessionOver([stale], [at(4)]);

    const sent = await session.act(1, [REMOVE, MOVE]);

    expect(sent).toEqual({ status: 'stale' });
    expect(record.asked).toEqual([{ revision: 1, kinds: ['removeStep', 'moveStep'] }]);
    expect(record.held).toEqual([4]);
  });

  it('does not take a failure of the host for a stale revision', async () => {
    const failure = new HostError('edit_document', 'failed', 'could not run the document');
    const { session, record } = sessionOver([failure], [at(2)]);

    const sent = await session.act(1, [REMOVE]);

    expect(sent).toEqual({ status: 'failed', reason: failure.message });
    expect(record.notices).toEqual([failure.message]);
  });

  it('fails as a whole where the host cannot be asked, and says what went wrong', async () => {
    const { session, record } = sessionOver([new Error('no network')]);

    const sent = await session.act(1, [REMOVE, MOVE]);

    expect(sent).toEqual({ status: 'failed', reason: 'no network' });
    expect(record.asked).toHaveLength(1);
    expect(record.notices).toEqual(['no network']);
  });

  it('asks for the document again after the host could not be asked, since what was drawn may be old', async () => {
    const { session, record } = sessionOver([new Error('no network')], [at(4)]);

    await session.act(1, [REMOVE]);

    expect(record.loads).toBe(1);
    expect(record.held).toEqual([4]);
  });
});

describe('the document asked for', () => {
  it('is taken whatever revision it is at, as after the host has been restarted', async () => {
    const { session, record } = sessionOver([], [at(5), at(1)]);

    await session.load();
    await session.load();

    expect(record.held).toEqual([5, 1]);
  });

  it('is ignored when a later request was made before it came, whichever way they arrive', async () => {
    const older = deferred<DocumentStateView>();
    const newer = deferred<DocumentStateView>();
    const { session, record } = sessionOver([], [older.promise, newer.promise]);

    const first = session.load();
    const second = session.load();
    newer.resolve(at(7));
    await second;
    older.resolve(at(6));
    await first;

    expect(record.held).toEqual([7]);
  });

  it('is ignored when an edit was answered after it was asked for', async () => {
    const slow = deferred<DocumentStateView>();
    const { session, record } = sessionOver([edited(3)], [slow.promise]);

    const loading = session.load();
    await session.act(2, [REMOVE]);
    slow.resolve(at(2));
    await loading;

    expect(record.held).toEqual([3]);
  });

  it('says nothing of a failure that a later request overtook, however late it comes', async () => {
    const late = deferred<DocumentStateView>();
    const { session, record } = sessionOver([], [late.promise, at(7)]);

    const first = session.load();
    await session.load();
    late.reject(new Error('the bridge went away'));
    await first;

    expect(record.held).toEqual([7]);
    expect(record.failures).toEqual([null]);
  });

  it('says why it could not be had, and says no more once it can', async () => {
    const { session, record } = sessionOver([], [at(1)]);
    const failing = createSession(
      {
        load: async () => {
          throw new Error('the bridge is not running');
        },
        restart: async () => null,
        edit: async () => {
          throw new Error('unused');
        },
      },
      {
        held: () => undefined,
        failure: (failure) => {
          record.failures.push(failure);
        },
        notice: () => undefined,
        edited: () => undefined,
      },
    );

    await failing.load();
    await session.load();

    expect(record.failures).toEqual([
      { summary: 'the bridge is not running', detail: null, retry: false },
      null,
    ]);
  });

  it('says the engine stopped and offers to start it, when that is why it could not be had', async () => {
    const stopped = new HostError('node_document', 'engineStopped', 'the worker exited');
    const seen: Array<FailureView | null> = [];
    const failing = createSession(
      {
        load: async () => {
          throw stopped;
        },
        restart: async () => null,
        edit: async () => {
          throw new Error('unused');
        },
      },
      {
        held: () => undefined,
        failure: (failure) => {
          seen.push(failure);
        },
        notice: () => undefined,
        edited: () => undefined,
      },
    );

    await failing.load();

    expect(seen).toEqual([
      { summary: 'The engine stopped.', detail: 'node_document: the worker exited', retry: true },
    ]);
  });

  it('is asked for once the engine has been started again, and says no more of the failure', async () => {
    const { session, record } = sessionOver([], [at(4)], [null]);

    await session.retry();

    expect(record.restarts).toBe(1);
    expect(record.loads).toBe(1);
    expect(record.held).toEqual([4]);
    expect(record.failures).toEqual([null]);
  });

  it('is not asked for when the engine could not be started, which is what the window says', async () => {
    const unavailable: FailureView = {
      summary: 'The engine cannot be started.',
      detail: 'retry_engine: incompatible worker',
      retry: false,
    };
    const { session, record } = sessionOver([], [at(4)], [unavailable]);

    await session.retry();

    expect(record.restarts).toBe(1);
    expect(record.loads).toBe(0);
    expect(record.held).toEqual([]);
    expect(record.failures).toEqual([unavailable]);
  });

  it('is asked for again when another window says it is at a lower revision, as after a restart', async () => {
    const { session, record } = sessionOver([], [at(5), at(1)]);
    await session.load();

    session.heard(1);
    await Promise.resolve();
    await Promise.resolve();

    expect(record.loads).toBe(2);
    expect(record.held).toEqual([5, 1]);
  });

  it('is asked for again when another window says it is at another revision, and not at the same one', async () => {
    const { session, record } = sessionOver([], [at(2), at(3)]);
    await session.load();

    session.heard(2);
    session.heard(3);
    await Promise.resolve();
    await Promise.resolve();

    expect(record.loads).toBe(2);
  });
});

describe('a closed session', () => {
  it('tells its window nothing more', async () => {
    const answer = deferred<EditAnswerView>();
    const { session, record } = sessionOver([answer.promise]);

    const sending = session.act(1, [REMOVE]);
    session.close();
    answer.resolve(edited(2));
    await sending;

    expect(record.held).toEqual([]);
    expect(record.broadcast).toEqual([2]);
  });
});
