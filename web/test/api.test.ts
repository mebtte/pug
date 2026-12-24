import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { ApiError, message, readSession, request } from '../src/api/client.ts';

test('mutations send only same-origin credentials with the CSRF marker', async (t) => {
  const fetch = t.mock.method(globalThis, 'fetch', async () => new Response(null, { status: 204 }));
  await request('logout', 'POST', {});
  const [url, options] = fetch.mock.calls[0].arguments;
  assert.equal(url, '/api/logout');
  assert.ok(options);
  assert.equal(options.method, 'POST');
  assert.equal(options.credentials, 'same-origin');
  assert.deepEqual(options.headers, { 'Content-Type': 'application/json', 'X-Pug-Request': '1' });
  assert.equal(options.body, '{}');
});

test('only an unauthenticated session returns null', async (t) => {
  let status = 401;
  t.mock.method(globalThis, 'fetch', async () => Response.json({ error: '失效' }, { status }));
  assert.equal(await readSession(), null);
  status = 503;
  await assert.rejects(readSession(), (err) => err instanceof ApiError && err.status === 503);
});

test('update errors retain server details', async (t) => {
  const failures = [
    [404, '当前仓库还没有公开的正式版本'],
    [502, '检查更新失败, 请检查网络或代理设置'],
  ] as const;
  const fetch = t.mock.method(globalThis, 'fetch');
  for (const [status, error] of failures) {
    fetch.mock.mockImplementationOnce(async () => Response.json({ error }, { status }));
    await assert.rejects(request('update'), (err) =>
      err instanceof ApiError && err.status === status && message(err) === error);
  }
});
