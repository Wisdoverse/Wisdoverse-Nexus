const assert = require('node:assert/strict');
const { test } = require('node:test');
const { setImmediate: nextTurn } = require('node:timers/promises');
const { AxiosError } = require('axios');
const { NexisClient } = require('../dist');

const limit = (seconds) => new AxiosError('Synthetic rate limit', 'ERR_BAD_REQUEST', undefined, undefined, {
  status: 429,
  headers: { 'retry-after': seconds },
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
