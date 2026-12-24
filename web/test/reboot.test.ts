import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { rebootNow } from '../src/reboot/now.ts';

test('an immediate reboot sends one confirmed POST independent of the schedule', async (t) => {
  const fetch = t.mock.method(globalThis, 'fetch', async () => new Response(null, { status: 204 }));
  assert.equal(await rebootNow(), 'accepted');
  assert.equal(fetch.mock.callCount(), 1);
  const [url, options] = fetch.mock.calls[0].arguments;
  assert.equal(url, '/api/reboot/now');
  assert.equal(options?.method, 'POST');
  assert.deepEqual(JSON.parse(String(options?.body)), { confirm: true });
  assert.equal(new Headers(options?.headers).get('X-Pug-Request'), '1');
});

test('an interrupted reboot response leaves the result open for verification', async (t) => {
  const fetch = t.mock.method(globalThis, 'fetch', async () => {
    throw new TypeError('Connection reset');
  });
  assert.equal(await rebootNow(), 'unknown');
  assert.equal(fetch.mock.callCount(), 1);
  for (const status of [502, 504]) {
    fetch.mock.mockImplementationOnce(async () => new Response(null, { status }));
    assert.equal(await rebootNow(), 'unknown');
  }
  assert.equal(fetch.mock.callCount(), 3);
});

test('an explicit reboot failure retains the server message', async (t) => {
  const error = '重启失败, 请检查 Pug 日志';
  t.mock.method(globalThis, 'fetch', async () => Response.json({ error }, { status: 500 }));
  await assert.rejects(rebootNow(), { message: error });
});
