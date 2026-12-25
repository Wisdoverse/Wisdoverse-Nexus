const assert = require('node:assert/strict');
const { test } = require('node:test');
const { setImmediate: nextTurn } = require('node:timers/promises');
const { AxiosError } = require('axios');
const { NexisClient } = require('../dist');

const limit = (seconds) => new AxiosError('Synthetic rate limit', 'ERR_BAD_REQUEST', undefined, undefined, {
  status: 429,
  headers: seconds === undefined ? {} : { 'retry-after': seconds },
});

test('paces event reads, honors Retry-After, and resumes the same exclusive cursor', async ({ mock }) => {
  mock.timers.enable({ apis: ['setTimeout'] });
  const client = new NexisClient({ baseUrl: 'https://example.test' });
  const cursors = [];
  client.getAgentEvents = async (_room, _run, after) => {
    cursors.push(after);
    if (cursors.length === 1) return { events: [{ sequence: 1 }], status: 'running' };
    if (cursors.length === 2) throw limit('3');
    return { events: [{ sequence: 1 }, { sequence: 2 }], status: 'completed' };
  };
  const events = client.observeAgentRun('room', 'run');
  assert.deepEqual(await events.next(), { value: { sequence: 1 }, done: false });
  const pending = events.next();
  mock.timers.tick(999);
  await nextTurn();
  assert.deepEqual(cursors, [0]);
  mock.timers.tick(1);
  await nextTurn();
  assert.deepEqual(cursors, [0, 1]);
  mock.timers.tick(2999);
  await nextTurn();
  assert.deepEqual(cursors, [0, 1]);
  mock.timers.tick(1);
  assert.deepEqual(await pending, { value: { sequence: 2 }, done: false });
  assert.deepEqual(await events.next(), { value: undefined, done: true });
  assert.deepEqual(cursors, [0, 1, 1]);
});

test('caller abort interrupts a rate-limited event read wait', async () => {
  const client = new NexisClient({ baseUrl: 'https://example.test' });
  const controller = new AbortController();
  let reads = 0;
  client.getAgentEvents = async () => { reads++; throw limit('120'); };
  const pending = client.observeAgentRun('room', 'run', { signal: controller.signal }).next();
  await nextTurn();
  controller.abort();
  await assert.rejects(pending, { name: 'AbortError' });
  assert.equal(reads, 1);
});

const clockStart = Date.UTC(2026, 0, 1);
const terminalStatuses = ['completed', 'failed', 'cancelled'];

function observationSchedule(poll, retry, boundaries, status) {
  const [first, second, third, last] = boundaries;
  const eventLog = Array.from({ length: last }, (_, index) => ({
    sequence: index + 1,
    kind: index + 1 === last ? status : 'delta',
    text: `event-${index + 1}`,
    timestamp: clockStart + index,
  }));

  const retryAt = 2 * poll.ms;
  const nextRetryAt = retryAt + retry.ms;
  const nextPageAt = nextRetryAt + poll.minimumRetryMs;
  const page = (at, cursor, end, pageStatus) => ({
    at, cursor, end,
    batch: { events: eventLog.slice(cursor ? cursor - 1 : 0, end), status: pageStatus },
  });
  const reads = [
    page(0, 0, first, 'queued'),
    page(poll.ms, first, second, 'running'),
    { at: retryAt, cursor: second, retryAfter: retry.header },
    { at: nextRetryAt, cursor: second, retryAfter: '0' },
    page(nextPageAt, second, third, 'running'),
    page(nextPageAt + poll.ms, third, last, status),
  ];
  return { eventLog, reads };
}

async function checkObservationSchedule(mock, pollMs, schedule, timeoutMs) {
  mock.timers.enable({ apis: ['Date', 'setTimeout'], now: clockStart });
  // Node's test clock does not drive the native AbortSignal.timeout timer.
  mock.method(AbortSignal, 'timeout', (ms) => {
    const controller = new AbortController();
    setTimeout(() => controller.abort(new DOMException('Observation expired', 'TimeoutError')), ms);
    return controller.signal;
  });

  const client = new NexisClient({ baseUrl: 'https://example.test' });
  const controller = new AbortController();
  const actualReads = [];
  const actualEvents = [];
  const { eventLog, reads } = schedule;
  client.getAgentEvents = async (_room, _run, cursor) => {
    const read = reads[actualReads.length];
    actualReads.push({ at: Date.now() - clockStart, cursor });
    assert.ok(read, 'the observer read past the scheduled terminal page');
    if (!read.batch) throw limit(read.retryAfter);
    return read.batch;
  };
  let outcome;
  (async () => {
    for await (const event of client.observeAgentRun('room', 'run', {
      pollMs, timeoutMs, signal: controller.signal,
    })) {
      actualEvents.push(event);
    }
  })().then(() => { outcome = 'terminal'; }, (error) => { outcome = error.name; });

  const expectedReads = reads.filter(({ at }) => at < timeoutMs);
  const expectedRequests = expectedReads.map(({ at, cursor }) => ({ at, cursor }));
  const advanceTo = async (ms) => {
    mock.timers.tick(clockStart + ms - Date.now());
    await nextTurn();
  };
  try {
    await nextTurn();
    assert.deepEqual(actualReads, expectedRequests.slice(0, 1));
    for (const [index, { at }] of expectedReads.entries()) {
      if (index === 0) continue;
      await advanceTo(at - 1);
      assert.deepEqual(actualReads, expectedRequests.slice(0, index));
      assert.equal(outcome, undefined);
      await advanceTo(at);
      assert.deepEqual(actualReads, expectedRequests.slice(0, index + 1));
    }
    const endsAtTimeout = expectedReads.length < reads.length;
    if (endsAtTimeout) {
      await advanceTo(timeoutMs - 1);
      assert.equal(outcome, undefined);
      await advanceTo(timeoutMs);
    }
    assert.equal(outcome, endsAtTimeout ? 'AbortError' : 'terminal');
    assert.deepEqual(actualReads, expectedRequests);
    const delivered = expectedReads.findLast(({ batch }) => batch).end;
    assert.deepEqual(actualEvents, eventLog.slice(0, delivered));
  } finally {
    controller.abort();
  }
}

for (const poll of [{ ms: 20, minimumRetryMs: 1000 }, { ms: 1250, minimumRetryMs: 1250 }]) {
  const retries = [
    { name: 'delay seconds', header: '2', ms: 2000 },
    {
      name: 'HTTP date',
      header: new Date(clockStart + 5000).toUTCString(),
      ms: 5000 - 2 * poll.ms,
    },
    { name: 'missing header', header: undefined, ms: poll.minimumRetryMs },
  ];
  for (const retry of retries) {
    for (const boundaries of [[1, 1, 3, 4], [0, 2, 2, 5]]) {
      for (const status of terminalStatuses) {
        test(`observes ${status} with poll ${poll.ms}, ${retry.name}, and pages ${boundaries}`, ({ mock }) => {
          const schedule = observationSchedule(poll, retry, boundaries, status);
          return checkObservationSchedule(mock, poll.ms, schedule, 10_000);
        });
      }
    }
  }
  for (const [phase, timeoutMs] of [['poll', poll.ms - 1], ['retry', 2 * poll.ms + 1]]) {
    test(`expires during ${phase} with poll ${poll.ms}`, ({ mock }) => {
      const schedule = observationSchedule(poll, retries[0], [1, 1, 3, 4], 'completed');
      return checkObservationSchedule(mock, poll.ms, schedule, timeoutMs);
    });
  }
}
