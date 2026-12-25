import { strict as assert } from 'node:assert';
import { test, type TestContext } from 'node:test';
import { setImmediate } from 'node:timers/promises';
import { runningUpgrade, startUpgrade, waitForUpgrade } from '../src/settings/upgrade.ts';

const current = '1.2.3';
const version = '1.3.0';
const target = { id: 'a'.repeat(32), version };

function clock(t: TestContext) {
  let now = 0;
  t.mock.timers.enable({ apis: ['setTimeout'] });
  t.mock.method(performance, 'now', () => now);
  return async (ms: number) => {
    await setImmediate();
    now += ms;
    t.mock.timers.tick(ms);
  };
}

test('a confirmed upgrade pins the release and keeps its own ID even after a gateway failure', async t => {
  for (const status of [202, 408, 502, 503, 504]) {
    const api = t.mock.method(globalThis, 'fetch', async () => Response.json({}, { status }));
    const submitted = await startUpgrade(version);
    assert.match(submitted.id, /^[a-f0-9]{32}$/);
    assert.equal(submitted.version, version);
    assert.equal(api.mock.callCount(), 1);
    const [url, options] = api.mock.calls[0].arguments;
    assert.equal(url, '/api/update');
    assert.equal(options?.method, 'POST');
    assert.equal(new Headers(options?.headers).get('X-Pug-Request'), '1');
    assert.deepEqual(JSON.parse(String(options?.body)), { ...submitted, confirm: true });
    api.mock.restore();
  }
});

test('a rejected upgrade preserves the server error', async t => {
  for (const status of [403, 422, 423, 500]) {
    const api = t.mock.method(globalThis, 'fetch', async () => Response.json({ error: '拒绝升级' }, { status }));
    await assert.rejects(startUpgrade(version), { message: '拒绝升级', status });
    api.mock.restore();
  }
});

test('a lost POST response and a service restart trigger only reads until the exact job commits', async t => {
  const tick = clock(t);
  const samples: (Response | Error)[] = [new TypeError('connection reset')];
  const api = t.mock.method(globalThis, 'fetch', async () => {
    const sample = samples.shift();
    if (sample instanceof Error) throw sample;
    return sample!;
  });
  const submitted = await startUpgrade(version);
  samples.push(
    Response.json({ current, job: null }),
    Response.json({ current: version, job: { ...target, state: 'succeeded' } }),
    Response.json({ current: version, job: { ...submitted, version: '1.4.0', state: 'succeeded' } }),
    new TypeError('offline'),
    new Response(null, { status: 503 }),
    Response.json({ current: version, job: { ...submitted, state: 'running' } }),
    Response.json({ current: version, job: { ...submitted, state: 'succeeded' } }),
  );
  const result = waitForUpgrade(submitted, new AbortController().signal);
  for (let i = 0; i < 6; i++) await tick(2_000);
  assert.deepEqual(await result, { state: 'succeeded', current: version });
  assert.deepEqual(api.mock.calls.map(({ arguments: [url, init] }) => [url, init?.method]),
    [['/api/update', 'POST'], ...Array(7).fill(['/api/update/status', 'GET'])]);
});

test('only a running job resumes on entry, and a failed or rolled back release never reports success', async t => {
  const signal = new AbortController().signal;
  const job = { ...target, state: 'running' };
  t.mock.method(globalThis, 'fetch', async () => Response.json({ current, job }));
  assert.deepEqual(await runningUpgrade(signal), job);
  job.state = 'failed';
  assert.equal(await runningUpgrade(signal), null);
  assert.deepEqual(await waitForUpgrade(target, signal), { state: 'failed', current });
  job.state = 'unknown';
  assert.deepEqual(await waitForUpgrade(target, signal), { state: 'unknown', current });
  job.state = 'succeeded';
  assert.equal(await runningUpgrade(signal), null);
  assert.deepEqual(await waitForUpgrade(target, signal), { state: 'unknown', current });
});

test('checks stop at the deadline or when leaving settings', async t => {
  const tick = clock(t);
  const api = t.mock.method(globalThis, 'fetch', async () => { throw new TypeError('offline'); });
  const controller = new AbortController();
  const timeout = waitForUpgrade(target, controller.signal);
  await tick(600_000);
  assert.deepEqual(await timeout, { state: 'unknown' });
  const cancelled = waitForUpgrade(target, controller.signal);
  controller.abort();
  await tick(2_000);
  await cancelled;
  assert.equal(api.mock.callCount(), 2);
});
