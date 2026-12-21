import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { QueryClient } from '@tanstack/react-query';
import { replaceSession } from '../src/api/client.ts';
import type { SystemInfo } from '../src/api/types.ts';
import { edit, isStale, overlaps, rebase, submission } from '../src/system/draft.ts';
import { publish } from '../src/api/revision.ts';
import { update } from '../src/system/update.ts';

const original: SystemInfo = {
  revision: 'r1', hostname: 'alpha', timezone: 'UTC', timezones: ['UTC', 'Asia/Shanghai'], time: 10,
};
const changed: SystemInfo = { ...original, revision: 'r2', timezone: 'Asia/Shanghai' };

function delayed<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => { resolve = done; });
  return { promise, resolve };
}

test('background refresh never promotes the old draft to a new revision', () => {
  const draft = edit(null, original, { hostname: 'beta' });
  const typedMore = edit(draft, changed, { hostname: 'beta-2' });
  assert.ok(typedMore);
  assert.equal(typedMore.base.revision, 'r1');
  assert.deepEqual(typedMore.values, { hostname: 'beta-2', timezone: 'UTC' });
  assert.equal(isStale(typedMore, changed), true);
  assert.equal(submission(typedMore, changed), null);
  assert.equal(submission(null, changed), null);
});

test('explicit merge keeps remote values for untouched and reverted fields', () => {
  const draft = edit(null, original, { hostname: 'beta', timezone: 'Asia/Tokyo' });
  const undone = edit(draft, original, { timezone: 'UTC' });
  assert.ok(undone);
  assert.equal(overlaps(undone, changed, 'timezone'), false);
  const rebased = rebase(undone, changed);
  assert.deepEqual(submission(rebased, changed), {
    hostname: 'beta', timezone: 'Asia/Shanghai', revision: 'r2',
  });
  assert.equal(submission(rebased, { ...changed, revision: 'r3' }), null);
});

test('a same-field conflict requires explicit rebase, identical edits become clean', () => {
  const draft = edit(null, original, { timezone: 'Asia/Tokyo' });
  assert.ok(draft);
  assert.equal(overlaps(draft, changed, 'timezone'), true);
  assert.equal(submission(draft, changed), null);
  assert.deepEqual(submission(rebase(draft, changed), changed), {
    hostname: 'alpha', timezone: 'Asia/Tokyo', revision: 'r2',
  });
  const same = { ...changed, timezone: 'Asia/Tokyo' };
  assert.equal(overlaps(draft, same, 'timezone'), false);
  assert.equal(rebase(draft, same), null);
});

test('409 supplies current data and sends no automatic retry', async (t) => {
  const fetch = t.mock.method(globalThis, 'fetch', async () =>
    Response.json({ error: '版本冲突', current: changed }, { status: 409 }));
  const draft = edit(null, original, { hostname: 'beta' });
  const data = submission(draft, original)!;
  assert.deepEqual(await update(data), { current: changed, saved: false });
  assert.equal(fetch.mock.callCount(), 1);
  const options = fetch.mock.calls[0].arguments[1]!;
  assert.equal(options.method, 'PUT');
  assert.deepEqual(JSON.parse(String(options.body)), { revision: 'r1', hostname: 'beta', timezone: 'UTC' });
});

test('a late focus GET cannot replace the PUT readback', async () => {
  const client = new QueryClient();
  const pending = delayed<SystemInfo>();
  const refresh = client.fetchQuery({ queryKey: ['system'], queryFn: () => pending.promise }).catch(() => {});
  publish(client, 'system', changed);
  pending.resolve(original);
  await refresh;
  assert.deepEqual(client.getQueryData(['system']), changed);
  client.clear();
});

test('a late response from a prior session is discarded after login', async (t) => {
  const client = new QueryClient();
  const pending = delayed<Response>();
  t.mock.method(globalThis, 'fetch', () => pending.promise);
  const oldWrite = update(original);
  replaceSession(client, null);
  replaceSession(client, { username: 'admin' });
  pending.resolve(Response.json(changed));
  await assert.rejects(oldWrite, { name: 'AbortError' });
  assert.deepEqual(client.getQueryData(['session']), { username: 'admin' });
  client.clear();
});
